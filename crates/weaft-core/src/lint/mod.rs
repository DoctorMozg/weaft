//! Lint passes. Each pass is a free function returning `Vec<Diagnostic>`; there is no
//! trait or plugin system in v0.1 (YAGNI). [`run`] aggregates them all.

pub mod ask_user;
pub mod budget;
mod config;
pub mod layout;
pub mod plugin;
mod portable;
mod represented;
pub mod required;
pub mod targets;
mod unknown_field;
pub mod unused;

use crate::companions::SourceDiscovery;
use crate::compile::lint_artifact_enabled_for;
use crate::diag::{Diagnostic, FieldPath, Severity, project_relative};
use crate::ir::{Artifact, Project, ProjectInfo, Targets, Unit};
use crate::pipeline::map::mapped_value_findings;
use crate::pipeline::resolve::{Placement, Resolved, Scope, resolve};
use crate::{overrides, params};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use weaft_hosts::capability::{self, FieldRule, FieldSource, HostCapabilities};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{WLC003, WLC005, WLT001};
use yaml_serde::Value;

/// Run the lint passes, apply strict escalation, apply the manifest lint configuration, and keep
/// only diagnostics whose plugin satisfies `include` (`None` for flat/project-level units and
/// untagged warnings must return `true`). Parse-time warnings (`project.warnings`) come first.
pub fn run(
    project: &Project,
    strict: bool,
    include: &dyn Fn(Option<&str>) -> bool,
) -> Vec<Diagnostic> {
    let mut out = collect(project, strict, include, &SourceDiscovery::new(project));
    apply_config(project, &mut out);
    out
}

/// Collect core findings before selector overrides are applied. Budget and unused-parameter lint
/// share the caller's `sources`, so one invocation walks the project once.
pub fn collect(
    project: &Project,
    strict: bool,
    include: &dyn Fn(Option<&str>) -> bool,
    sources: &SourceDiscovery,
) -> Vec<Diagnostic> {
    collect_with_host_view(project, strict, include, sources, &registered_host)
}

type HostView<'a> = &'a dyn Fn(&'static HostCapabilities) -> &'static HostCapabilities;

fn registered_host(host: &'static HostCapabilities) -> &'static HostCapabilities {
    host
}

#[derive(Default)]
struct Conditions<'a> {
    disabled: HashSet<(&'a Path, &'static str)>,
    errors: Vec<Diagnostic>,
    /// The `--param` overrides of the linted environment.
    overrides: &'a [(String, String)],
}

impl<'a> Conditions<'a> {
    fn evaluate(
        project: &'a Project,
        host_view: HostView<'_>,
        include: &dyn Fn(Option<&str>) -> bool,
    ) -> Self {
        Self::evaluate_with_params(project, host_view, include, &[])
    }

    /// A condition that reads a parameter whose override failed is skipped without a finding;
    /// the parameter error itself is reported once by the budget pass.
    fn evaluate_with_params(
        project: &'a Project,
        host_view: HostView<'_>,
        include: &dyn Fn(Option<&str>) -> bool,
        overrides: &'a [(String, String)],
    ) -> Self {
        let mut conditions = Self {
            overrides,
            ..Self::default()
        };
        for unit in project.units() {
            let values = params::resolve_for_selection(&unit.info().parameters, overrides);
            let scope = Scope::for_unit(unit);
            for artifact in unit.artifacts() {
                if artifact.frontmatter.when.is_none() {
                    continue;
                }
                for host in artifact_hosts(unit, &artifact.frontmatter.targets)
                    .into_iter()
                    .map(host_view)
                {
                    match lint_artifact_enabled_for(artifact, host, &values) {
                        Ok(Some(true)) => continue,
                        Ok(Some(false) | None) => {},
                        Err(error) => {
                            if include(unit.plugin_name())
                                || merged_contributor(unit, &resolve(artifact, host, scope))
                            {
                                let message = match &error {
                                    crate::diag::WeftError::Render { source, .. } => {
                                        format!("{error}: {source}")
                                    },
                                    _ => error.to_string(),
                                };
                                conditions.errors.push(
                                    Diagnostic::error(&WLT001, message)
                                        .with_host(host.id)
                                        .with_plugin(unit.plugin_name())
                                        .with_location(project_relative(
                                            &artifact.source_path,
                                            &project.root,
                                        )),
                                );
                            }
                        },
                    }
                    conditions.disabled.insert((&artifact.source_path, host.id));
                }
            }
        }
        conditions
    }

    fn includes(&self, artifact: &Artifact, host: &HostCapabilities) -> bool {
        !self
            .disabled
            .contains(&(artifact.source_path.as_path(), host.id))
    }
}

/// Collect findings using the compiler's selected view of each declared host.
/// The resolver receives the host after declaration and flavor selection.
pub fn collect_with_host_view(
    project: &Project,
    strict: bool,
    include: &dyn Fn(Option<&str>) -> bool,
    sources: &SourceDiscovery,
    host_view: HostView<'_>,
) -> Vec<Diagnostic> {
    collect_with_params(project, strict, include, sources, host_view, &[])
}

/// [`collect_with_host_view`] for one environment: `overrides` are parsed `--param` values.
#[expect(
    clippy::too_many_arguments,
    reason = "additive to `collect_with_host_view`, whose public signature is kept"
)]
pub fn collect_with_params(
    project: &Project,
    strict: bool,
    include: &dyn Fn(Option<&str>) -> bool,
    sources: &SourceDiscovery,
    host_view: HostView<'_>,
    overrides: &[(String, String)],
) -> Vec<Diagnostic> {
    let mut conditions = Conditions::evaluate_with_params(project, host_view, include, overrides);
    let mut out = project.warnings.clone();
    out.extend(plugin::check(project));
    out.extend(required::check_with_overrides(project, overrides));
    out.extend(targets::check_with_host_view(
        project,
        host_view,
        &conditions,
    ));
    out.extend(layout::check(project));
    out.extend(ask_user::check(project));
    out.extend(portable::check_with_overrides(project, overrides));
    out.retain(|d| include(d.plugin.as_deref()));
    out.append(&mut conditions.errors);
    out.extend(field_findings(
        project,
        include,
        (host_view, &conditions),
        |unit, artifact| {
            represented::check_artifact_for_hosts(unit, artifact, (host_view, &conditions), |_| {
                true
            })
        },
    ));
    out.extend(field_findings(
        project,
        include,
        (host_view, &conditions),
        unknown_field::check_artifact,
    ));
    // Selected overrides and mapped values never render, so a broken body cannot hide them.
    out.extend(
        unused::check_with_conditions(project, sources, host_view, &conditions)
            .into_iter()
            .filter(|d| include(d.plugin.as_deref()))
            .chain(effective_overrides(
                project,
                include,
                host_view,
                &conditions,
            ))
            .chain(
                budget::check_with_host_view(project, include, sources, host_view, &conditions)
                    .into_iter()
                    .filter(|d| include(d.plugin.as_deref())),
            ),
    );
    if strict {
        for diagnostic in &mut out {
            if diagnostic.severity == Severity::Warning && diagnostic.rule().escalates() {
                diagnostic.severity = Severity::Error;
            }
        }
    }
    out
}

/// Keep field findings from excluded plugins only where their artifact contributes to a merge.
fn field_findings(
    project: &Project,
    include: &dyn Fn(Option<&str>) -> bool,
    (host_view, conditions): (HostView<'_>, &Conditions<'_>),
    pass: impl Fn(Unit<'_>, &Artifact) -> Vec<Diagnostic>,
) -> Vec<Diagnostic> {
    per_unit(project, |unit| {
        let included = include(unit.plugin_name());
        let scope = Scope::for_unit(unit);
        unit.artifacts()
            .iter()
            .flat_map(|artifact| {
                let mut findings = pass(unit, artifact);
                if !included && !findings.is_empty() {
                    let hosts: Vec<_> = artifact_hosts(unit, &artifact.frontmatter.targets)
                        .into_iter()
                        .map(host_view)
                        .filter(|host| conditions.includes(artifact, host))
                        .filter(|host| merged_contributor(unit, &resolve(artifact, host, scope)))
                        .collect();
                    findings.retain(|d| keep_merged_field(d, artifact, &hosts));
                }
                findings
            })
            .collect()
    })
}

/// Apply the authored-field passes to a dependency role on its beneficiary's host.
pub fn reached_role_field_findings(
    unit: Unit<'_>,
    artifact: &Artifact,
    host: &HostCapabilities,
) -> Vec<Diagnostic> {
    represented::check_artifact_for_hosts(
        unit,
        artifact,
        (&registered_host, &Conditions::default()),
        |candidate| candidate.id == host.id,
    )
    .into_iter()
    .chain(unknown_field::check_artifact(unit, artifact))
    .map(|finding| {
        let finding = if finding.host.is_none() {
            finding.with_host(host.id)
        } else {
            finding
        };
        finding
            .with_plugin(unit.plugin_name())
            .with_project_source(&artifact.source_path, &unit.project.root)
    })
    .collect()
}

/// The caller has already intersected unit and artifact hosts.
fn merged_contributor(unit: Unit<'_>, resolved: &Resolved<'_>) -> bool {
    unit.plugin.is_some()
        && unit.project.info.targets.supports(resolved.host_id)
        && resolved.writes_file()
        && resolved.layout.merge
}

fn keep_merged_field(
    finding: &Diagnostic,
    artifact: &Artifact,
    hosts: &[&HostCapabilities],
) -> bool {
    if hosts.is_empty() || ![&WLC003, &WLC005].contains(&finding.rule()) {
        return false;
    }
    // A host in an override path is part of the source. Only top-level advice is host-scoped.
    let top_level = finding.advisory_identity().and_then(|identity| {
        artifact.frontmatter.fields.keys().find(|key| {
            let top_level = finding.clone().with_leaf(FieldPath::top_level(key));
            top_level.advisory_identity().as_ref() == Some(&identity)
        })
    });
    top_level.is_none_or(|key| {
        hosts
            .iter()
            .any(|host| finding.field_covers(Some(host.id), key))
    })
}

/// Select each included artifact's override block for every host that compiles it, with the
/// unit's parameters. Excluded merge contributors retain only WLC016.
fn effective_overrides(
    project: &Project,
    include: &dyn Fn(Option<&str>) -> bool,
    host_view: HostView<'_>,
    conditions: &Conditions<'_>,
) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for unit in project.units() {
        let plugin = unit.plugin_name();
        let included = include(plugin);
        let declared = &unit.info().parameters;
        // A failed override is reported as a parameter error; selection skips what reads it.
        let params = params::resolve_for_selection(declared, conditions.overrides);
        let scope = Scope::for_unit(unit);
        for artifact in unit.artifacts() {
            for host in artifact_hosts(unit, &artifact.frontmatter.targets)
                .into_iter()
                .map(host_view)
                .filter(|host| conditions.includes(artifact, host))
            {
                let resolved = resolve(artifact, host, scope);
                if !included && !merged_contributor(unit, &resolved) {
                    continue;
                }
                if !matches!(
                    resolved.placement,
                    Placement::Project | Placement::Package | Placement::Inline
                ) {
                    continue;
                }
                let (view, errors) = overrides::select_resolved_for_diagnostics(
                    artifact,
                    &resolved,
                    declared,
                    &params.values,
                    &params.unresolved,
                );
                out.extend(errors.into_iter().map(|d| {
                    d.with_plugin(plugin)
                        .with_project_source(&artifact.source_path, &project.root)
                }));
                if let Some(view) = view.filter(|_| included) {
                    out.extend(mapped_value_findings(
                        &resolved,
                        artifact,
                        &view,
                        &project.root,
                    ));
                }
            }
        }
    }
    out
}

/// Apply configured levels and report config validation findings.
pub fn apply_config(project: &Project, findings: &mut Vec<Diagnostic>) {
    config::apply(project, findings);
}

/// Profiles selected in the compiler manifest.
pub fn profiles(project: &Project) -> Vec<&'static str> {
    config::profiles(project)
}

/// Apply manifest `lint.rules` / `lint.allow` overrides to findings emitted outside [`run`]
/// (such as the CLI's build dry-run) without re-emitting lint-config validation findings.
pub fn apply_config_rules(project: &Project, findings: &mut Vec<Diagnostic>) {
    config::apply_rules_only(project, findings);
}

/// The hosts a project targets: its declared `supported` list, or every implicit target if
/// the list is empty. Unknown ids are skipped here (reported by [`targets::check`]).
pub fn project_hosts(project: &Project) -> Vec<&'static HostCapabilities> {
    info_hosts(&project.info)
}

/// The hosts one `ProjectInfo` targets; an empty `supported` list means every implicit target.
pub fn info_hosts(info: &ProjectInfo) -> Vec<&'static HostCapabilities> {
    if info.targets.supported.is_empty() {
        capability::all()
            .iter()
            .filter(|host| host.implicit_target)
            .filter_map(|host| info.targets.host(host.id))
            .collect()
    } else {
        let mut seen = HashSet::new();
        info.targets
            .supported
            .iter()
            .filter_map(|id| info.targets.host(id))
            .filter(|host| seen.insert(host.id))
            .collect()
    }
}

/// A unit's effective hosts: the one host list compile, lint, tokens and assets all read.
pub fn unit_hosts(unit: Unit<'_>) -> Vec<&'static HostCapabilities> {
    info_hosts(unit.info())
}

/// Effective hosts for one artifact: the unit's hosts intersected with the artifact's own
/// `targets.supported`.
pub fn artifact_hosts(
    unit: Unit<'_>,
    artifact_targets: &Targets,
) -> Vec<&'static HostCapabilities> {
    unit_hosts(unit)
        .into_iter()
        .filter(|h| artifact_targets.supports(h.id))
        .collect()
}

/// Run a unit-scoped pass over every unit, tagging each finding with the unit's plugin.
fn per_unit(project: &Project, pass: impl Fn(Unit<'_>) -> Vec<Diagnostic>) -> Vec<Diagnostic> {
    project
        .units()
        .into_iter()
        .flat_map(|unit| {
            pass(unit)
                .into_iter()
                .map(move |d| d.with_plugin(unit.plugin_name()))
        })
        .collect()
}

/// The two positions from which a rule can emit an authored value.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FieldPosition {
    TopLevel,
    Override,
}

/// Constants and transforms supply their own values, even when their keys match.
fn authored_position(rule: &FieldRule) -> Option<FieldPosition> {
    if rule.emitted.is_none()
        || (rule.transform && rule.canonical != FieldSource::TopLevel("tools"))
    {
        return None;
    }

    match rule.canonical {
        FieldSource::TopLevel(_) | FieldSource::TopLevelFlag { .. } => {
            Some(FieldPosition::TopLevel)
        },
        FieldSource::TargetOverride(_) => Some(FieldPosition::Override),
        FieldSource::Const { .. } => None,
    }
}

/// Discover canonical keys from the whole registry, including unselected hosts.
fn known_fields(kind: ArtifactKind) -> BTreeSet<&'static str> {
    let mut known: BTreeSet<_> = capability::all()
        .iter()
        .copied()
        .chain([&capability::PI_SUBAGENTS])
        .flat_map(|host| host.kinds.get(kind).field_map.0)
        .filter(|rule| authored_position(rule).is_some())
        .map(|rule| rule.canonical.key())
        .collect();
    if kind == ArtifactKind::Subagent {
        known.extend(crate::profiles::PROFILE_FIELDS);
    }
    known
}

/// Override rows added after the top-level known-name policy was fixed (ADR-0032 D6). They make
/// a key known at override positions only, so the same key at the top level stays unknown.
const OVERRIDE_ONLY: &[&str] = &[
    "argument_hint",
    "disable_model_invocation",
    "user_invocable",
    "max_turns",
    "color",
    "omit_claude_md",
    "memory",
    "isolation",
    "model_reasoning_effort",
];

/// The names a top-level key is checked against: [`known_fields`] without [`OVERRIDE_ONLY`].
fn top_level_known(kind: ArtifactKind) -> BTreeSet<&'static str> {
    let mut known = known_fields(kind);
    known.retain(|key| !OVERRIDE_ONLY.contains(key));
    known
}

/// Drop each per-key advisory whose leaf an error-level guard of the same source, artifact, host
/// and plugin already names. Run it after rule configuration, which may relax a guard.
pub fn drop_guarded_advisories(findings: &mut Vec<Diagnostic>) {
    let guards: HashSet<_> = findings
        .iter()
        .filter_map(Diagnostic::guard_identity)
        .collect();
    if guards.is_empty() {
        return;
    }
    // Compute the retained positions before mutating the findings borrowed by the index.
    let keep: Vec<_> = findings
        .iter()
        .map(|finding| {
            !finding
                .advisory_identity()
                .is_some_and(|identity| guards.contains(&identity))
        })
        .collect();
    let mut keep = keep.into_iter();
    findings.retain(|_| keep.next() == Some(true));
}

/// Empty values and false flags carry no intent for the field lint rules.
fn is_set(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::Sequence(items) => !items.is_empty(),
        Value::String(text) => !text.is_empty(),
        _ => true,
    }
}

#[cfg(test)]
mod field_test_support {
    use super::{Diagnostic, Project, run};
    use crate::ir::{Artifact, ProjectInfo};
    use weaft_hosts::kind::ArtifactKind;
    use weaft_hosts::rules::{WLC003, WLC004, WLC005};

    /// Keep authored values and positions intact, including an absent tools field.
    pub(super) fn project(kind: ArtifactKind, fields: &str, hosts: &[&str]) -> Project {
        let frontmatter =
            yaml_serde::from_str(&format!("name: example\ndescription: Demo.\n{fields}\n"))
                .expect("valid fixture frontmatter");
        let root = std::env::temp_dir().join(format!("weaft-field-lint-{}", std::process::id()));
        Project {
            info: ProjectInfo {
                targets: crate::ir::Targets {
                    supported: hosts.iter().map(ToString::to_string).collect(),
                    ..Default::default()
                },
                ..yaml_serde::from_str("name: demo\nversion: '0.1.0'\n")
                    .expect("valid fixture manifest")
            },
            artifacts: vec![Artifact {
                kind,
                frontmatter,
                body: "Demo body.".to_owned(),
                source_path: root.join("example.md"),
            }],
            root,
            collection: None,
            warnings: Vec::new(),
        }
    }

    /// Keep unrelated pass results out of the field-rule assertions.
    pub(super) fn findings(project: &Project, strict: bool) -> Vec<Diagnostic> {
        run(project, strict, &|_| true)
            .into_iter()
            .filter(|finding| [&WLC003, &WLC004, &WLC005].contains(&finding.rule()))
            .collect()
    }
}

/// ADR-0007: `run` aggregates `layout::check`, so `duplicate_skill` / `missing_skill_md` surface
/// in `weaft lint` and the build's lint step. Uses a coexistence project (`skills/dup.md` +
/// `skills/dup/SKILL.md`) to prove the registration, not just that `layout::check` works alone.
#[cfg(test)]
mod layout_registration_tests {
    use super::run;
    use crate::ir::{Meta, Project, ProjectInfo, Targets};
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn fresh_root(tag: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("weaft-layoutrun-{}-{}", tag, std::process::id()));
        drop(fs::remove_dir_all(&root));
        fs::create_dir_all(&root).expect("create temp project root");
        root
    }

    fn write_under(root: &Path, relative: &str, contents: &str) {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create folder");
        }
        fs::write(&path, contents).expect("write file");
    }

    fn project_at(root: PathBuf) -> Project {
        Project {
            info: ProjectInfo {
                name: "p".into(),
                version: "0.1.0".into(),
                description: String::new(),
                meta: Meta::default(),
                targets: Targets::default(),
                parameters: BTreeMap::new(),
                model_profiles: BTreeMap::new(),
                template_imports: Vec::new(),
                shared_resources: Vec::new(),
                settings: None,
                mcp_servers: BTreeMap::new(),
                ignore: Vec::new(),
                plugin: None,
                lint: None,
                plugins_dir: None,
                marketplace: None,
            },
            artifacts: Vec::new(),
            root,
            collection: None,
            warnings: Vec::new(),
        }
    }

    #[test]
    fn layout_check_is_registered_in_run() {
        // A coexistence project must surface a `duplicate_skill` diagnostic through the aggregate
        // `lint::run` — proving `layout::check` is wired in, not merely correct standalone.
        let root = fresh_root("registered");
        write_under(
            &root,
            "skills/dup.md",
            "---\nname: dup\ndescription: flat.\n---\nflat.\n",
        );
        write_under(
            &root,
            "skills/dup/SKILL.md",
            "---\nname: dup\ndescription: dir.\n---\ndir.\n",
        );
        let project = project_at(root.clone());

        let diags = run(&project, false, &|_| true);
        assert!(
            diags
                .iter()
                .any(|d| d.rule() == &weaft_hosts::rules::WLX002),
            "lint::run must surface a duplicate_skill diagnostic for a coexistence project \
             (layout pass registered); got: {diags:?}",
        );

        drop(fs::remove_dir_all(&root));
    }
}

/// Core lint looks up selected native model values with declared defaults, without rendering.
#[cfg(test)]
mod effective_lookup_tests {
    use super::collect;
    use crate::companions::SourceDiscovery;
    use crate::diag::Severity;
    use crate::plugin::test_support::Tree;
    use weaft_hosts::kind::ArtifactKind;
    use weaft_hosts::rules::WLC017;

    #[test]
    fn collect_reports_rejected_effective_native_model_without_render() {
        let tree = Tree::collection("effective-lookup", "targets: {supported: [codex]}\n");
        tree.file(
            "plugins/demo/plugin.yaml",
            "description: Demo.\nversion: 0.1.0\nauthor: {name: Fixture}\nparameters:\n  fast: {type: bool, default: true}\n",
        );
        tree.file(
            "plugins/demo/agents/reviewer.md",
            "---\nname: reviewer\ndescription: Reviews files.\ntargets:\n  codex:\n    when:\n      fast:\n        model: \" gpt-6.2-sol \"\n---\n{{ host.nope }}\n",
        );
        let project = tree.load().expect("fixture loads");

        let findings = collect(&project, false, &|_| true, &SourceDiscovery::new(&project));
        let rejected: Vec<_> = findings.iter().filter(|d| d.rule() == &WLC017).collect();
        assert_eq!(rejected.len(), 1, "{findings:?}");
        let finding = rejected[0];
        assert_eq!(finding.severity, Severity::Warning);
        let artifact = finding.artifact.as_ref().expect("artifact attribution");
        assert_eq!(artifact.kind, ArtifactKind::Subagent);
        assert_eq!(artifact.name, "reviewer");
        assert_eq!(finding.plugin.as_deref(), Some("demo"));
        assert_eq!(finding.host.as_deref(), Some("codex"));
        assert!(
            finding.message.contains("targets.codex.when.fast.model"),
            "{finding:?}"
        );
        // Backticks delimit the rejected value, so its surrounding whitespace is visible.
        assert!(finding.message.contains("` gpt-6.2-sol `"), "{finding:?}");
        // Source paths come from `PathBuf::display`, which uses backslashes on Windows.
        let location = finding
            .location
            .as_deref()
            .expect("source file location")
            .replace('\\', "/");
        assert!(
            location.ends_with("plugins/demo/agents/reviewer.md"),
            "{finding:?}"
        );
    }
}

/// Parse-time warnings lead the lint output, ahead of every pass.
#[cfg(test)]
mod project_warnings_tests {
    use super::run;
    use crate::diag::Diagnostic;
    use crate::plugin::test_support::collection_project;
    use weaft_hosts::rules::WLP009;

    #[test]
    fn run_prepends_project_warnings() {
        let root = std::env::temp_dir().join(format!("weaft-lint-warn-{}", std::process::id()));
        let mut project = collection_project(&root, &[("alpha", Vec::new())]);
        project
            .warnings
            .push(Diagnostic::warning(&WLP009, "`plugins/x` is not a plugin"));
        let out = run(&project, true, &|_| true);
        assert_eq!(out[0].rule(), &WLP009);
        assert!(!out[0].is_error(), "strict must not escalate WLP009");
        assert_eq!(out.iter().filter(|d| d.rule() == &WLP009).count(), 1);
    }

    #[test]
    fn run_filters_excluded_plugin_and_skips_its_budget_render() {
        use crate::plugin::test_support::prose;
        use weaft_hosts::kind::ArtifactKind;
        use weaft_hosts::rules::WLT001;

        let root = std::env::temp_dir().join(format!("weaft-lint-filter-{}", std::process::id()));
        let mut project = collection_project(
            &root,
            &[
                (
                    "alpha",
                    vec![prose(ArtifactKind::Skill, "ok", "", "Hello.\n")],
                ),
                (
                    "beta",
                    vec![prose(
                        ArtifactKind::Skill,
                        "broken",
                        "",
                        "{% include \"missing.md\" %}\n",
                    )],
                ),
            ],
        );
        project
            .warnings
            .push(Diagnostic::warning(&WLP009, "`plugins/x` is not a plugin"));

        let filtered = run(&project, false, &|p| p.is_none_or(|name| name == "alpha"));
        assert!(
            filtered.iter().all(|d| d.rule() != &WLT001),
            "excluded plugin must not be rendered by budget::check; got: {filtered:?}"
        );
        assert!(
            filtered.iter().any(|d| d.rule() == &WLP009),
            "untagged warnings stay under a plugin filter; got: {filtered:?}"
        );

        let all = run(&project, false, &|_| true);
        assert!(
            all.iter()
                .any(|d| d.rule() == &WLT001 && d.plugin.as_deref() == Some("beta")),
            "unfiltered run must surface beta's render error; got: {all:?}"
        );
    }
}

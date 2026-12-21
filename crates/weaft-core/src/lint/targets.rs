//! Target-validity lints: unknown target ids (hard errors) and the disposition-driven drop
//! warning.
//!
//! The drop rule is a single generic pass over [`weaft_hosts::capability::Disposition`]: for
//! every artifact genuinely *present* in `project.artifacts`, each host the artifact targets is
//! resolved; a host whose capability cell resolves [`weaft_hosts::capability::Disposition::Drop`] yields one warning naming
//! both the artifact and the host (C-SUPPORT-DISPOSITION). This replaces the two bespoke v1
//! warnings that hardcoded `supports_assets` / `supports_subagents` bools.
//!
//! Scope is **present artifacts only**: an undeclared config kind synthesizes no artifact
//! (only declared singletons are materialized), so it never floods the lint. The hard-byte budget
//! check is *not* here — it needs the merged bytes, so it lives in `weaft-cli/merge_and_check`.

use crate::diag::Diagnostic;
use crate::fs;
use crate::ir::{Artifact, Project, Targets, Unit};
use crate::pipeline::emit::output_path;
use crate::pipeline::resolve::{Placement, Scope, resolve};
use crate::plugin::diags;
use weaft_hosts::capability::{self, HostCapabilities};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

pub fn check(project: &Project) -> Vec<Diagnostic> {
    let conditions = super::Conditions::evaluate(project, &super::registered_host, &|_| true);
    let mut out = check_with_host_view(project, &super::registered_host, &conditions);
    out.extend(conditions.errors);
    out
}

pub(super) fn check_with_host_view(
    project: &Project,
    host_view: super::HostView<'_>,
    conditions: &super::Conditions<'_>,
) -> Vec<Diagnostic> {
    let mut out = Vec::new();

    // Unknown target ids — hard errors — across the project and every artifact.
    check_ids(&project.info.targets, None, &mut out);
    out.extend(super::per_unit(project, |unit| {
        check_unit(unit, host_view, conditions)
    }));
    out
}

/// Artifact ids, drops and empty intersections for one unit, against its effective hosts.
fn check_unit(
    unit: Unit<'_>,
    host_view: super::HostView<'_>,
    conditions: &super::Conditions<'_>,
) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for artifact in unit.artifacts() {
        check_ids(&artifact.frontmatter.targets, Some(artifact), &mut out);
    }

    // Placement-driven warnings (drops, opencode pending, outside-package, inline-assets),
    // scoped to present artifacts.
    for artifact in unit.artifacts() {
        for host in super::artifact_hosts(unit, &artifact.frontmatter.targets) {
            let host = host_view(host);
            if conditions.includes(artifact, host) {
                out.extend(placement_warnings(unit, artifact, host));
            }
        }
    }

    // Empty-intersection warning: an artifact with a non-empty `supported` list that shares
    // no host with the project's effective set will never be compiled. This is always a
    // configuration mistake, not an intentional no-op.
    for artifact in unit.artifacts() {
        let explicit = &artifact.frontmatter.targets.supported;
        if !explicit.is_empty()
            && super::artifact_hosts(unit, &artifact.frontmatter.targets).is_empty()
        {
            out.push(
                Diagnostic::warning(
                    &rules::WLC002,
                    format!(
                        "{} `{}` targets {:?} but none overlap the project's effective host set; \
                         it will never be compiled",
                        artifact.kind.serde_name(),
                        artifact.frontmatter.name,
                        explicit,
                    ),
                )
                .with_artifact(artifact.kind, &artifact.frontmatter.name),
            );
        }
    }

    out
}

/// Placement warnings for one `(unit, artifact, host)` triple: drops, pending opencode cells,
/// project-scope files written outside a host's packages, and inlined skills with `assets/`.
fn placement_warnings(
    unit: Unit<'_>,
    artifact: &Artifact,
    host: &HostCapabilities,
) -> Vec<Diagnostic> {
    let resolved = resolve(artifact, host, Scope::for_unit(unit));
    match resolved.placement {
        Placement::Drop => vec![drop_warning(artifact, host.id).with_plugin(unit.plugin_name())],
        Placement::Pending => vec![diags::opencode_pending(artifact, unit.plugin_name())],
        Placement::Project if unit.project.is_collection() && host.package.is_some() => {
            let path = output_path(&resolved, &artifact.frontmatter.name);
            vec![diags::outside_package(
                artifact,
                host.id,
                &path,
                unit.plugin_name(),
            )]
        },
        Placement::Inline if artifact.kind == ArtifactKind::Skill => {
            let Some(plugin) = unit.plugin_name() else {
                return Vec::new();
            };
            let has_assets = fs::list_assets(unit.source_dir()).is_ok_and(|a| !a.is_empty());
            if has_assets {
                vec![diags::inline_assets(artifact, host.id, plugin)]
            } else {
                Vec::new()
            }
        },
        Placement::Project | Placement::Package | Placement::Inline => Vec::new(),
    }
}

/// Share the placement rule with build so both commands identify drops the same way.
fn drop_warning(artifact: &Artifact, host_id: &str) -> Diagnostic {
    Diagnostic::warning(
        &rules::WLC001,
        format!(
            "{} `{}` targets `{host_id}`, which cannot represent its kind; it will be skipped",
            artifact.kind.serde_name(),
            artifact.frontmatter.name,
        ),
    )
    .with_artifact(artifact.kind, &artifact.frontmatter.name)
}

/// Validate both declared targets and override keys, which build otherwise ignores when unknown.
fn check_ids(targets: &Targets, artifact: Option<&Artifact>, out: &mut Vec<Diagnostic>) {
    let ids = targets.supported.iter().map(|id| (id, "target"));
    let overrides = targets.overrides.keys().map(|id| (id, "override target"));
    for (id, label) in ids.chain(overrides) {
        if capability::by_id(id).is_none() {
            let diagnostic =
                Diagnostic::error(&rules::WLF002, format!("unknown {label} id `{id}`")).with_help(
                    format!("known targets: {}", capability::known_ids().join(", ")),
                );
            out.push(match artifact {
                Some(artifact) => {
                    diagnostic.with_artifact(artifact.kind, &artifact.frontmatter.name)
                },
                None => diagnostic.with_location("weaft.yaml"),
            });
        }
    }
}

/// Disposition-driven drop warnings, drop scope and registry-derived help.
///
/// One generic disposition rule covers all nine kinds: for every artifact present in
/// `project.artifacts`, a `(artifact, host)` pair whose capability cell resolves
/// [`weaft_hosts::capability::Disposition::Drop`] yields a single drop warning naming both the
/// artifact and the host (C-SUPPORT-DISPOSITION). The scope is **present artifacts only**: an
/// undeclared config kind synthesizes no artifact, so it never floods the lint with warnings.
///
/// The "known targets:" help on the [`rules::WLF002`] diagnostic is derived from
/// [`weaft_hosts::capability::known_ids`] rather than a hardcoded literal.
///
/// A declared config singleton whose cell drops (e.g. `Settings` on cursor/agents-md) yields
/// exactly one drop warning.
///
/// They build an in-memory [`Project`] from kind-tagged [`Artifact`]s (the same fixture shape the
/// sibling `ask_user` tests use), so no on-disk scaffolding is needed. The `root` is a path with
/// no `assets/` dir, keeping the legacy asset branch silent so each test isolates the drop rule.
#[cfg(test)]
mod disposition_drop_tests {
    use super::*;
    use crate::ir::{
        Agent, AgentMeta, Artifact, Meta, Project, ProjectInfo, Skill, SkillMeta, Targets,
    };
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use weaft_hosts::capability;
    use weaft_hosts::kind::ArtifactKind;

    fn targets(supported: &[&str]) -> Targets {
        Targets {
            supported: supported.iter().map(|s| (*s).to_string()).collect(),
            overrides: BTreeMap::new(),
        }
    }

    fn skill(name: &str, supported: &[&str]) -> Skill {
        Skill {
            frontmatter: SkillMeta {
                name: name.into(),
                description: "d".into(),
                targets: targets(supported),
            },
            body: "body".into(),
            source_path: PathBuf::from(format!("skills/{name}.md")),
        }
    }

    fn agent(name: &str, supported: &[&str]) -> Agent {
        Agent {
            frontmatter: AgentMeta {
                name: name.into(),
                description: "d".into(),
                tools: Vec::new(),
                model: None,
                readonly: None,
                is_background: None,
                targets: targets(supported),
            },
            body: "body".into(),
            source_path: PathBuf::from(format!("agents/{name}.md")),
        }
    }

    /// A project from raw kind-tagged artifacts (so a singleton can be included alongside file
    /// artifacts). `root` is a synthetic path with no `assets/` dir, so the legacy asset branch
    /// stays silent and each test isolates the disposition drop rule.
    fn project(artifacts: Vec<Artifact>, supported: &[&str]) -> Project {
        Project {
            info: ProjectInfo {
                name: "p".into(),
                version: "0".into(),
                description: String::new(),
                meta: Meta::default(),
                targets: targets(supported),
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
            artifacts,
            root: PathBuf::from("/weaft-nonexistent-root"),
            collection: None,
            warnings: Vec::new(),
        }
    }

    /// Drop warnings: warnings that name a host id the project targets, i.e. the
    /// disposition-driven `(present artifact, host) -> Drop` diagnostics (independent of the exact
    /// diagnostic code). The legacy asset branch is silent here (no `assets/` dir), so
    /// the only warnings a populated project produces are drops.
    fn drop_warnings(diags: &[Diagnostic]) -> Vec<&Diagnostic> {
        diags
            .iter()
            .filter(|d| !d.is_error())
            .filter(|d| {
                capability::known_ids()
                    .iter()
                    .any(|id| d.message.contains(id))
            })
            .collect()
    }

    #[test]
    fn agents_md_subagent_drop_uses_the_generic_disposition_rule() {
        // The generic drop warning must name both the artifact and `agents-md`.
        let p = project(
            vec![Artifact::from_agent(agent("code-reviewer", &["agents-md"]))],
            &["agents-md"],
        );
        let diags = check(&p);

        let drops = drop_warnings(&diags);
        assert_eq!(
            drops.len(),
            1,
            "exactly one drop warning for the agents-md subagent; got: {diags:?}",
        );
        let drop = drops[0];
        assert!(
            drop.message.contains("code-reviewer"),
            "the drop warning must name the artifact `code-reviewer`; got: {:?}",
            drop.message,
        );
        assert!(
            drop.message.contains("agents-md"),
            "the drop warning must name the host `agents-md`; got: {:?}",
            drop.message,
        );

        assert_eq!(drop.rule(), &rules::WLC001);
    }

    #[test]
    fn declared_settings_singleton_targeting_cursor_drops_with_a_warning() {
        // A *declared* config singleton (Settings) whose cell on the target host is Drop (cursor
        // has no Settings cell) must produce exactly one drop warning.
        let settings =
            Artifact::from_singleton(ArtifactKind::Settings, "settings", yaml_serde::Value::Null);
        let p = project(
            vec![Artifact::from_skill(skill("greet", &["cursor"])), settings],
            &["cursor"],
        );
        let diags = check(&p);

        let drops = drop_warnings(&diags);
        assert_eq!(
            drops.len(),
            1,
            "a declared Settings singleton targeting cursor must drop with exactly one warning; \
             got: {diags:?}",
        );
        assert!(
            drops[0].message.contains("settings") && drops[0].message.contains("cursor"),
            "the singleton drop warning must name both `settings` and `cursor`; got: {:?}",
            drops[0].message,
        );
        // The natively-supported Skill on cursor must NOT drop — only the singleton does.
        assert!(
            !drops[0].message.contains("greet"),
            "a natively-supported skill must not produce a drop warning; got: {:?}",
            drops[0].message,
        );
    }

    #[test]
    fn undeclared_config_kinds_produce_no_drop_warning_flood() {
        // Scope guard: a project that declares NO plugin/hook/ignore/command/mcp singletons
        // must produce no drop warnings for those kinds, even on claude-code where every one of
        // those cells is Drop. Only *present* artifacts can drop. The project here is a single
        // natively-supported skill, so there must be zero drop warnings at all.
        let p = project(
            vec![Artifact::from_skill(skill("greet", &["claude-code"]))],
            &["claude-code"],
        );
        let diags = check(&p);

        assert!(
            drop_warnings(&diags).is_empty(),
            "undeclared config kinds must not flood the lint with drop warnings; got: {diags:?}",
        );
        // And specifically none of the always-Drop claude-code config kinds may be named.
        for kind in ["plugin", "hook", "ignore", "command", "mcp_server"] {
            assert!(
                !diags.iter().any(|d| d.message.contains(kind)),
                "no warning may mention the undeclared `{kind}` kind; got: {diags:?}",
            );
        }
    }

    #[test]
    fn one_declared_drop_does_not_drag_in_undeclared_kinds() {
        // Combined scope assertion (flood guard): with a present Settings singleton
        // and a present skill on agents-md, exactly the singleton + the (agents-md) subagent-style
        // drops fire — and crucially NOT the undeclared plugin/hook/ignore kinds. Here only the
        // skill (Native on agents-md) and the settings singleton (Drop on agents-md) are present,
        // so there must be exactly one drop warning (settings), and zero for undeclared kinds.
        let settings =
            Artifact::from_singleton(ArtifactKind::Settings, "settings", yaml_serde::Value::Null);
        let p = project(
            vec![
                Artifact::from_skill(skill("greet", &["agents-md"])),
                settings,
            ],
            &["agents-md"],
        );
        let diags = check(&p);

        let drops = drop_warnings(&diags);
        assert_eq!(
            drops.len(),
            1,
            "only the present Settings singleton drops on agents-md (the skill is Native); \
             undeclared kinds must not appear, got: {diags:?}",
        );
        assert!(
            drops[0].message.contains("settings"),
            "the single drop must be the declared settings singleton; got: {:?}",
            drops[0].message,
        );
        for kind in ["plugin", "hook", "ignore", "command"] {
            assert!(
                !diags.iter().any(|d| d.message.contains(kind)),
                "undeclared `{kind}` must not be dragged into the drop set; got: {diags:?}",
            );
        }
    }

    #[test]
    fn unknown_target_help_is_registry_derived() {
        // C-REGISTRY: the `UnknownTarget` help on the unknown-id error must be derived from
        // `capability::known_ids()`, not a hardcoded literal. Pinning that every known id appears
        // in the help makes a drift between the matrix and the help string fail.
        let p = project(
            vec![Artifact::from_skill(skill("greet", &["not-a-real-host"]))],
            &["not-a-real-host"],
        );
        let diags = check(&p);

        let unknown = diags
            .iter()
            .find(|d| d.rule() == &rules::WLF002)
            .expect("an unknown target id must raise the UnknownTarget error");
        let help = unknown
            .help
            .as_deref()
            .expect("the unknown-target error must carry a help string");
        for id in capability::known_ids() {
            assert!(
                help.contains(id),
                "the unknown-target help must list every registry id (derived from known_ids()); \
                 `{id}` is missing from: {help:?}",
            );
        }
    }
}

#[cfg(test)]
mod override_key_tests {
    use super::*;
    use crate::ir::{Artifact, Meta, Project, ProjectInfo, Skill, SkillMeta, Targets};
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    fn skill_with_override(name: &str, supported: &[&str], override_key: &str) -> Artifact {
        Artifact::from_skill(Skill {
            frontmatter: SkillMeta {
                name: name.into(),
                description: "d".into(),
                targets: Targets {
                    supported: supported.iter().map(ToString::to_string).collect(),
                    overrides: BTreeMap::from([(
                        override_key.to_string(),
                        yaml_serde::Value::Null,
                    )]),
                },
            },
            body: "body".into(),
            source_path: PathBuf::from(format!("skills/{name}.md")),
        })
    }

    fn simple_project(artifacts: Vec<Artifact>, supported: &[&str]) -> Project {
        Project {
            info: ProjectInfo {
                name: "p".into(),
                version: "0".into(),
                description: String::new(),
                meta: Meta::default(),
                targets: Targets {
                    supported: supported.iter().map(ToString::to_string).collect(),
                    overrides: BTreeMap::new(),
                },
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
            artifacts,
            root: PathBuf::from("/weaft-nonexistent-root"),
            collection: None,
            warnings: Vec::new(),
        }
    }

    #[test]
    fn unknown_override_key_is_flagged_as_error() {
        // A typo in an override key (`claud-code:` instead of `claude-code:`) is silently
        // ignored at build time — the author's per-target customizations vanish. The lint
        // must surface this as a hard error naming the typo'd key.
        let p = simple_project(
            vec![skill_with_override("greet", &["claude-code"], "claud-code")],
            &["claude-code"],
        );
        let diags = check(&p);

        let unknown_errors: Vec<_> = diags
            .iter()
            .filter(|d| d.rule() == &rules::WLF002 && d.is_error())
            .collect();
        assert!(
            !unknown_errors.is_empty(),
            "a typo'd override key must produce a WLF002 error; got: {diags:?}",
        );
        assert!(
            unknown_errors
                .iter()
                .any(|d| d.message.contains("claud-code")),
            "the WLF002 error must name the typo'd key; got: {diags:?}",
        );
    }

    #[test]
    fn valid_override_key_produces_no_error() {
        let p = simple_project(
            vec![skill_with_override(
                "greet",
                &["claude-code"],
                "claude-code",
            )],
            &["claude-code"],
        );
        let diags = check(&p);

        assert!(
            diags.iter().all(|d| d.rule() != &rules::WLF002),
            "a valid override key must not produce any WLF002 error; got: {diags:?}",
        );
    }

    #[test]
    fn override_key_error_help_lists_known_targets() {
        let p = simple_project(
            vec![skill_with_override("greet", &["claude-code"], "not-a-host")],
            &["claude-code"],
        );
        let diags = check(&p);

        let unknown = diags
            .iter()
            .find(|d| d.rule() == &rules::WLF002 && d.message.contains("not-a-host"))
            .expect("must find WLF002 error for the bad override key");
        let help = unknown
            .help
            .as_deref()
            .expect("WLF002 error must carry help text");
        for id in capability::known_ids() {
            assert!(
                help.contains(id),
                "the help for an unknown override key must list every registry id; \
                 `{id}` missing from: {help:?}",
            );
        }
    }
}

#[cfg(test)]
mod empty_intersection_tests {
    use super::*;
    use crate::ir::{Artifact, Meta, Project, ProjectInfo, Skill, SkillMeta, Targets};
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    fn targets_list(supported: &[&str]) -> Targets {
        Targets {
            supported: supported.iter().map(ToString::to_string).collect(),
            overrides: BTreeMap::new(),
        }
    }

    fn skill_artifact(name: &str, supported: &[&str]) -> Artifact {
        Artifact::from_skill(Skill {
            frontmatter: SkillMeta {
                name: name.into(),
                description: "d".into(),
                targets: targets_list(supported),
            },
            body: "body".into(),
            source_path: PathBuf::from(format!("skills/{name}.md")),
        })
    }

    fn project_for(artifacts: Vec<Artifact>, project_supported: &[&str]) -> Project {
        Project {
            info: ProjectInfo {
                name: "p".into(),
                version: "0".into(),
                description: String::new(),
                meta: Meta::default(),
                targets: targets_list(project_supported),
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
            artifacts,
            root: PathBuf::from("/weaft-nonexistent-root"),
            collection: None,
            warnings: Vec::new(),
        }
    }

    #[test]
    fn disjoint_artifact_and_project_targets_warns() {
        // Artifact targets `cursor` but the project only targets `claude-code` — the artifact
        // will never be compiled. This must produce a WLC002 warning.
        let p = project_for(vec![skill_artifact("greet", &["cursor"])], &["claude-code"]);
        let diags = check(&p);

        let warns: Vec<_> = diags
            .iter()
            .filter(|d| d.rule() == &rules::WLC002)
            .collect();
        assert_eq!(
            warns.len(),
            1,
            "one empty-intersection warning for the disjoint artifact; got: {diags:?}",
        );
        assert!(
            warns[0].message.contains("greet"),
            "the warning must name the artifact; got: {:?}",
            warns[0].message,
        );
    }

    #[test]
    fn overlapping_targets_produce_no_warning() {
        let p = project_for(
            vec![skill_artifact("greet", &["claude-code"])],
            &["claude-code"],
        );
        let diags = check(&p);

        assert!(
            diags.iter().all(|d| d.rule() != &rules::WLC002),
            "an artifact that overlaps the project hosts must not warn; got: {diags:?}",
        );
    }

    #[test]
    fn artifact_with_empty_supported_list_does_not_warn() {
        // An empty `supported` list means "all project hosts" — never an empty intersection.
        let p = project_for(vec![skill_artifact("greet", &[])], &["claude-code"]);
        let diags = check(&p);

        assert!(
            diags.iter().all(|d| d.rule() != &rules::WLC002),
            "an artifact with an empty `supported` list must not warn; got: {diags:?}",
        );
    }
}

#[cfg(test)]
mod placement_warning_tests {
    use super::placement_warnings;
    use crate::plugin::test_support::Tree;
    use weaft_hosts::capability;
    use weaft_hosts::rules;

    #[test]
    fn lint_inline_assets_forced_on() {
        let with_assets = Tree::collection("inline-assets-yes", "");
        with_assets
            .prose("plugins/alpha/skills/s/SKILL.md")
            .file("plugins/alpha/assets/n.txt", "note\n");
        let project = with_assets.load().unwrap();
        let unit = project.units()[1];
        let skill = &unit.artifacts()[0];

        let diags = placement_warnings(unit, skill, &capability::OPENCODE);
        assert_eq!(diags.len(), 1, "{diags:?}");
        assert_eq!(diags[0].rule(), &rules::WLP014);
        assert_eq!(diags[0].plugin.as_deref(), Some("alpha"));
        assert!(diags[0].message.contains("skill `s`"), "{diags:?}");
        assert!(diags[0].message.contains("opencode"), "{diags:?}");

        let without_assets = Tree::collection("inline-assets-no", "");
        without_assets.prose("plugins/alpha/skills/s/SKILL.md");
        let project = without_assets.load().unwrap();
        let unit = project.units()[1];
        let skill = &unit.artifacts()[0];

        let diags = placement_warnings(unit, skill, &capability::OPENCODE);
        assert!(diags.is_empty(), "{diags:?}");
    }
}

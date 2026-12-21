//! Token-budget lint. Renders each present artifact for each supported host and compares the
//! token count against that `(host, kind)` cell's soft token budget. Also surfaces render
//! failures (including undefined `host.*` references caught by strict-undefined mode) as hard
//! errors.
//!
//! Core keeps **only** the soft-token branch: the hard-byte cap needs the merged
//! emitted bytes, which core cannot see, so it is enforced in `weaft-cli/merge_and_check`. The
//! per-artifact gate is the kind-cell disposition — an artifact a host drops (e.g. an agents-md
//! subagent) is skipped here, exactly as it is at emit time — not the legacy `supports_subagents`
//! bool.
//!
//! Budgets are weaft heuristics, not host-documented limits (see `capability.rs`).

use crate::companions::SourceDiscovery;
use crate::compile::{self, RenderCtx};
use crate::diag::Diagnostic;
use crate::dispatch::RoleLookup;
use crate::ir::{Artifact, Project, Unit};
use crate::params;
use crate::pipeline::resolve::{Scope, resolve};
use weaft_hosts::budget::{Budget, BudgetUnit};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::rules;
use weaft_hosts::tokens;

/// Fraction of the budget at which a warning fires.
const WARN_AT: f64 = 0.80;

pub fn check(
    project: &Project,
    include: &dyn Fn(Option<&str>) -> bool,
    sources: &SourceDiscovery,
) -> Vec<Diagnostic> {
    let conditions = super::Conditions::evaluate(project, &super::registered_host, include);
    let mut out = check_with_host_view(
        project,
        include,
        sources,
        &super::registered_host,
        &conditions,
    );
    out.extend(conditions.errors);
    out
}

pub(super) fn check_with_host_view(
    project: &Project,
    include: &dyn Fn(Option<&str>) -> bool,
    sources: &SourceDiscovery,
    host_view: super::HostView<'_>,
    conditions: &super::Conditions<'_>,
) -> Vec<Diagnostic> {
    // A bad project-level value is reported once, untagged, rather than again by every plugin
    // that inherits it; a plugin unit then reports only its own parameter errors.
    if let Err(e) = params::resolve(&project.info.parameters, conditions.overrides) {
        return vec![Diagnostic::error(&rules::WLT001, e.to_string())];
    }
    project
        .units()
        .into_iter()
        .filter(|unit| include(unit.plugin_name()))
        .flat_map(|unit| {
            let hosts: Vec<_> = super::unit_hosts(unit).into_iter().map(host_view).collect();
            check_unit(unit, sources, &hosts, conditions)
                .into_iter()
                .map(move |d| d.with_plugin(unit.plugin_name()))
        })
        .collect()
}

/// The pass for one unit; [`super::per_unit`] tags each finding with the unit's plugin.
fn check_unit(
    unit: Unit<'_>,
    sources: &SourceDiscovery,
    hosts: &[&HostCapabilities],
    conditions: &super::Conditions<'_>,
) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let overrides = conditions.overrides;

    let resolved = match params::resolve(&unit.info().parameters, overrides) {
        Ok(p) => p,
        Err(e) => {
            out.push(Diagnostic::error(&rules::WLT001, e.to_string()));
            return out;
        },
    };

    let scope = Scope::for_unit(unit);
    let lookups: Vec<_> = hosts
        .iter()
        .map(|&host| (host, RoleLookup::new(unit, host, &resolved, overrides)))
        .collect();
    for artifact in unit.artifacts() {
        for (host, lookup) in &lookups {
            if !artifact.frontmatter.targets.supports(host.id)
                || !conditions.includes(artifact, host)
            {
                continue;
            }
            let cell = resolve(artifact, host, scope);
            // Only artifacts that write a file on this host and scope are checked for soft
            // token budgets (Drop, Pending and Inline write no standalone file).
            if !cell.writes_file() {
                continue;
            }
            // Only the soft-token branch lives in core; a `Bytes`+`Hard` cell (codex AGENTS.md)
            // is checked on the merged file in `weaft-cli`, not here.
            let Some(budget) = soft_token_budget(cell.cell.budget) else {
                continue;
            };
            match compile::render_scoped(
                artifact,
                &RenderCtx::with_sources(unit, host, &resolved, sources),
                lookup,
            ) {
                Ok(body) => out.extend(check_one(artifact, host.id, &budget, &body)),
                Err(e) => out.push(render_error(artifact, host.id, &e)),
            }
        }
    }

    out
}

/// The cell's budget if it is a soft *token* budget, else `None`. Byte budgets (checked in the
/// cli merge stage) and hard budgets are not the core lint's concern.
fn soft_token_budget(budget: Option<Budget>) -> Option<Budget> {
    let budget = budget?;
    matches!(budget.unit, BudgetUnit::Tokens(_)).then_some(budget)
}

/// Build the soft-token diagnostic for one rendered body, or `None` if it is comfortably within
/// budget. The over-budget rule escalates under strict lint, while the 80–100% advisory stays a warning.
fn check_one(
    artifact: &Artifact,
    host_id: &str,
    budget: &Budget,
    body: &str,
) -> Option<Diagnostic> {
    let BudgetUnit::Tokens(tokenizer) = budget.unit else {
        return None; // not a token budget; nothing for the soft-token lint to do
    };
    let limit = budget.limit;
    let count = tokens::count(body, tokenizer);
    let pct = count as f64 / limit as f64;

    if count > limit {
        let msg = format!(
            "{count}/{limit} tokens ({:.0}%) — over the {host_id} budget",
            pct * 100.0
        );
        Some(
            Diagnostic::warning(&rules::WLB001, msg)
                .with_artifact(artifact.kind, &artifact.frontmatter.name)
                .with_host(host_id)
                .with_help("trim the body or move detail into assets/ (Claude) or fragments"),
        )
    } else if pct >= WARN_AT {
        Some(
            Diagnostic::warning(
                &rules::WLB002,
                format!(
                    "{count}/{limit} tokens ({:.0}%) — approaching budget",
                    pct * 100.0
                ),
            )
            .with_artifact(artifact.kind, &artifact.frontmatter.name)
            .with_host(host_id),
        )
    } else {
        None
    }
}

fn render_error(artifact: &Artifact, host_id: &str, e: &crate::diag::WeftError) -> Diagnostic {
    Diagnostic::error(&rules::WLT001, format!("{e}"))
        .with_artifact(artifact.kind, &artifact.frontmatter.name)
        .with_host(host_id)
        .with_help("check `host.*` references and `{% include %}` paths")
}

/// Soft-token-only budget lint in core (warn without `--strict`, error with).
///
/// Core keeps only the soft-token branch (the hard-byte branch lives in
/// `weaft-cli/merge_and_check`) and gates each artifact on its kind-cell disposition. These tests
/// pin the exact severity flip across `--strict` plus the over-budget artifact name, so a change
/// that always errors, never warns, or stops checking skills fails.
#[cfg(test)]
mod soft_token_tests {
    use super::check;
    use crate::companions::SourceDiscovery;
    use crate::diag::{Diagnostic, Severity};
    use crate::ir::{Artifact, Meta, Project, ProjectInfo, Skill, SkillMeta, Targets};
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use weaft_hosts::rules;

    /// A body comfortably over the claude-code 8000-token soft budget. cl100k counts most words
    /// as ~1 token, so ~12k whitespace-separated words is safely over 8000 tokens.
    fn over_budget_body() -> String {
        let mut s = String::with_capacity(120_000);
        for i in 0..12_000 {
            s.push_str("word");
            s.push_str(&i.to_string());
            s.push(' ');
        }
        s
    }

    fn skill(name: &str, body: &str, supported: &[&str]) -> Skill {
        Skill {
            frontmatter: SkillMeta {
                name: name.into(),
                description: "d".into(),
                targets: Targets {
                    supported: supported.iter().map(|s| (*s).to_string()).collect(),
                    overrides: BTreeMap::new(),
                },
            },
            body: body.into(),
            source_path: PathBuf::from(format!("skills/{name}.md")),
        }
    }

    fn project(skills: Vec<Skill>) -> Project {
        Project {
            info: ProjectInfo {
                name: "p".into(),
                version: "0".into(),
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
            artifacts: skills.into_iter().map(Artifact::from_skill).collect(),
            root: PathBuf::from("/weaft-nonexistent-root"),
            collection: None,
            warnings: Vec::new(),
        }
    }

    /// The over-budget diagnostics for the named skill.
    fn over_budget_diags<'a>(diags: &'a [Diagnostic], name: &str) -> Vec<&'a Diagnostic> {
        diags
            .iter()
            .filter(|d| d.rule() == &rules::WLB001)
            .filter(|d| d.artifact.as_ref().is_some_and(|a| a.name == name))
            .collect()
    }

    #[test]
    fn codex_soft_budget_counts_rendered_dispatch_text() {
        use crate::compile::{self, RenderCtx};
        use crate::dispatch::RoleLookup;
        use crate::ir::ArtifactMeta;
        use weaft_hosts::budget::{Budget, BudgetSeverity, BudgetUnit};
        use weaft_hosts::capability::CODEX;
        use weaft_hosts::kind::ArtifactKind;
        use weaft_hosts::tokens;

        let source = "{{ dispatch('reviewer') }}\n";
        let mut project = project(vec![skill("entry", source, &["codex"])]);
        project.artifacts.push(Artifact {
            kind: ArtifactKind::Subagent,
            frontmatter: ArtifactMeta {
                name: "reviewer".into(),
                description: "Budget test role.".into(),
                targets: Targets::default(),
                when: None,
                kind_override: None,
                fields: Default::default(),
            },
            body: "Private role body. ".repeat(1_000),
            source_path: project.root.join("agents/reviewer.md"),
        });
        let unit = project.units()[0];
        let params = crate::params::resolve(&unit.info().parameters, &[]).unwrap();
        let ctx = RenderCtx::for_unit(unit, &CODEX, &params);
        let lookup = RoleLookup::new(unit, &CODEX, &params, &[]);
        let artifact = &unit.artifacts()[0];
        let rendered = compile::render_scoped(artifact, &ctx, &lookup).unwrap();
        let count = tokens::count(&rendered, CODEX.tokenizer);
        assert!(
            count > tokens::count(source, CODEX.tokenizer) + 1,
            "{rendered}"
        );
        assert!(!rendered.contains("Private role body."), "{rendered}");

        let sources = SourceDiscovery::new(&project);
        let mut host = CODEX;
        for (limit, rule) in [(count - 1, &rules::WLB001), (count, &rules::WLB002)] {
            host.kinds.0[ArtifactKind::Skill.index()].budget = Some(Budget {
                unit: BudgetUnit::Tokens(CODEX.tokenizer),
                limit,
                severity: BudgetSeverity::Soft,
                source: "synthetic Codex skill budget",
            });
            let diagnostics = super::check_unit(unit, &sources, &[&host], &Default::default());
            let [diag] = diagnostics.as_slice() else {
                panic!("expected one budget diagnostic, got {diagnostics:?}");
            };
            assert_eq!(diag.rule(), rule, "{diag:?}");
            assert_eq!(diag.host.as_deref(), Some(CODEX.id), "{diag:?}");
            assert_eq!(diag.artifact.as_ref().unwrap().name, "entry");
            assert!(
                diag.message.contains(&format!("{count}/{limit}")),
                "{diag:?}"
            );
        }
    }

    #[test]
    fn soft_token_overflow_warns_without_strict() {
        // An over-budget skill on claude-code (8000-token soft cap) must produce a budget WARNING
        // when strict is false — advisory, non-blocking.
        let p = project(vec![skill("huge", &over_budget_body(), &["claude-code"])]);
        let diags = check(&p, &|_| true, &SourceDiscovery::new(&p));

        let budget = over_budget_diags(&diags, "huge");
        assert_eq!(
            budget.len(),
            1,
            "exactly one budget diagnostic for the over-budget skill; got: {diags:?}",
        );
        assert_eq!(
            budget[0].severity,
            Severity::Warning,
            "a soft-token overflow without --strict must be a warning, not an error",
        );
    }

    #[test]
    fn soft_token_overflow_errors_with_strict() {
        // The same over-budget skill must be promoted to a budget ERROR under --strict (the soft
        // budget's only blocking mode in core). Pinning both severities across the strict flag is
        // the stricter contract that keeps the soft-token-only contract meaningful.
        let p = project(vec![skill("huge", &over_budget_body(), &["claude-code"])]);
        let diags = crate::lint::run(&p, true, &|_| true);

        let budget = over_budget_diags(&diags, "huge");
        assert_eq!(
            budget.len(),
            1,
            "exactly one budget diagnostic for the over-budget skill under --strict; got: {diags:?}",
        );
        assert!(
            budget[0].is_error(),
            "a soft-token overflow under --strict must be a blocking error",
        );
    }

    #[test]
    fn one_budget_pass_discovers_sources_once() {
        use crate::companions::DISCOVERIES;
        let hosts = ["claude-code", "cursor"];
        let p = project(vec![
            skill("first", "a few words", &hosts),
            skill("second", "a few more words", &hosts),
        ]);
        DISCOVERIES.with(|count| count.set(0));
        assert!(check(&p, &|_| true, &SourceDiscovery::new(&p)).is_empty());
        assert_eq!(DISCOVERIES.with(std::cell::Cell::get), 1);
    }

    #[test]
    fn one_lint_invocation_discovers_sources_once() {
        use crate::companions::DISCOVERIES;
        use crate::compile::{RenderCtx, render};
        let hosts = ["claude-code", "cursor"];
        let p = project(vec![
            skill("first", "a few words", &hosts),
            skill("second", "a few more words", &hosts),
        ]);
        let params = crate::params::resolve(&p.info.parameters, &[]).unwrap();
        DISCOVERIES.with(|count| count.set(0));
        let sources = SourceDiscovery::new(&p);
        crate::lint::collect(&p, false, &|_| true, &sources);
        // The CLI dry run hands this discovery to every render through `CompileInput`.
        for unit in p.units() {
            for artifact in unit.artifacts() {
                for host in crate::lint::artifact_hosts(unit, &artifact.frontmatter.targets) {
                    render(
                        artifact,
                        &RenderCtx::with_sources(unit, host, &params, &sources),
                    )
                    .unwrap();
                }
            }
        }
        assert_eq!(DISCOVERIES.with(std::cell::Cell::get), 1);
        DISCOVERIES.with(|count| count.set(0));
        crate::lint::run(&p, false, &|_| true);
        assert_eq!(DISCOVERIES.with(std::cell::Cell::get), 1);
    }

    #[test]
    fn within_budget_skill_produces_no_budget_diagnostic() {
        // A tiny skill body cannot exceed the soft cap, so the budget lint must stay silent for it
        // (boundary symmetry: the warn/error tests above only fire on genuine overflow).
        let p = project(vec![skill("tiny", "just a few words", &["claude-code"])]);
        let diags = check(&p, &|_| true, &SourceDiscovery::new(&p));

        assert!(
            diags.is_empty(),
            "a within-budget skill must produce no budget diagnostic; got: {diags:?}",
        );
    }
}

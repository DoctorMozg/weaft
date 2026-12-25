//! Soft-token-only budget lint in core (warn without `--strict`, error with).
//!
//! Core keeps only the soft-token branch (the hard-byte branch lives in
//! `weaft-cli/merge_and_check`) and gates each artifact on its kind-cell disposition. These tests
//! pin the exact severity flip across `--strict` plus the over-budget artifact name, so a change
//! that always errors, never warns, or stops checking skills fails.

use super::check;
use crate::companions::SourceDiscovery;
use crate::diag::{Diagnostic, Severity};
use crate::ir::{Artifact, Meta, Project, ProjectInfo, Targets};
use crate::lint::field_test_support::artifact;
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_hosts::kind::ArtifactKind;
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

fn skill(name: &str, body: &str, supported: &[&str]) -> Artifact {
    artifact(
        ArtifactKind::Skill,
        name,
        body,
        Targets {
            supported: supported.iter().map(|s| (*s).to_string()).collect(),
            overrides: BTreeMap::new(),
        },
        PathBuf::from(format!("skills/{name}.md")),
    )
}

fn project(skills: Vec<Artifact>) -> Project {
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
        artifacts: skills,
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

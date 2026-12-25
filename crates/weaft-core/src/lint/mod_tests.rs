//! Parse-time warnings lead the lint output, ahead of every pass; guard filtering keeps order.

use super::run;
use crate::diag::Diagnostic;
use crate::test_support::{Tree, collection_project};
use std::path::Path;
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
    use crate::test_support::prose;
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

mod guard_filter {
    use super::super::drop_guarded_advisories;
    use crate::diag::{Diagnostic, FieldPath};
    use crate::lint::test_support::{findings, project};
    use weaft_hosts::kind::ArtifactKind::{Skill, Subagent};
    use weaft_hosts::rules::{WLC003, WLC018};

    /// ADR-0032 D6: a guard replaces only its own file's advisory, even when a same-named
    /// subagent elsewhere reports the same top-level leaf with the same short context.
    #[test]
    fn a_guard_replaces_only_the_advisory_from_its_own_source() {
        let mut project = project(Subagent, "readonly: true", &["antigravity"]);
        let mut second = project.artifacts[0].clone();
        second.source_path = project.root.join("second.md");
        project.artifacts.push(second);
        let advisories = findings(&project, false);
        assert_eq!(advisories.len(), 2, "{advisories:?}");
        let guard = |file: &str| {
            Diagnostic::error(
                &WLC018,
                "cannot represent the authored `readonly` restriction",
            )
            .with_artifact(Subagent, "example")
            .with_host("antigravity")
            .guarding(FieldPath::top_level("readonly"))
            .with_project_source(&project.root.join(file), &project.root)
        };
        for (guarded, kept) in [
            (&["example.md"][..], 1),
            (&["second.md"], 1),
            (&["example.md", "second.md"], 0),
        ] {
            let mut all = advisories.clone();
            all.extend(guarded.iter().map(|file| guard(file)));
            drop_guarded_advisories(&mut all);
            let left = all.iter().filter(|d| d.rule() == &WLC003).count();
            assert_eq!(left, kept, "{guarded:?}: {all:?}");
        }
    }

    #[test]
    fn guard_filter_preserves_unmatched_findings_in_order() {
        let root = std::path::Path::new("project");
        let source = root.join("example.md");
        let leaf = FieldPath::override_leaf("antigravity", None, "readonly");
        let advisory = |message| {
            Diagnostic::warning(&WLC003, message)
                .with_artifact(Subagent, "example")
                .with_field(Some("antigravity"), "readonly")
                .with_plugin(Some("checks"))
                .with_source_identity(&source, root)
                .with_leaf(leaf.clone())
        };
        let guard = Diagnostic::error(&WLC018, "guard")
            .with_artifact(Subagent, "example")
            .with_host("antigravity")
            .with_plugin(Some("checks"))
            .with_project_source(&source, root)
            .guarding(leaf.clone());
        let mut relaxed = guard.clone();
        relaxed.severity = crate::diag::Severity::Warning;
        relaxed.message = "relaxed guard".to_owned();
        let messages = |all: &[Diagnostic]| -> Vec<String> {
            all.iter().map(|finding| finding.message.clone()).collect()
        };
        let mut unguarded = vec![advisory("first"), relaxed, advisory("last")];
        let before = messages(&unguarded);
        drop_guarded_advisories(&mut unguarded);
        assert_eq!(messages(&unguarded), before);

        let mut interleaved = vec![
            advisory("other host").with_host("claude-code"),
            advisory("covered before guard"),
            advisory("other plugin").with_plugin(Some("other")),
            advisory("other source").with_source_identity(&root.join("other.md"), root),
            guard,
            advisory("other kind").with_artifact(Skill, "example"),
            advisory("covered after guard"),
            advisory("other artifact").with_artifact(Subagent, "other"),
            advisory("other leaf").with_leaf(FieldPath::override_leaf(
                "antigravity",
                Some("fast"),
                "readonly",
            )),
        ];
        drop_guarded_advisories(&mut interleaved);
        assert_eq!(
            messages(&interleaved),
            [
                "other host",
                "other plugin",
                "other source",
                "guard",
                "other kind",
                "other artifact",
                "other leaf"
            ]
        );
    }
}

/// A Claude project with one finding in each budget band and one duplicate skill.
fn strict_lint_tree(tag: &str) -> Tree {
    let tree = Tree::new(tag, "targets:\n  supported: [claude-code]\n");
    // Each repeated word is one cl100k_base token, well away from the band boundaries.
    for (path, name, words) in [
        ("over.md", "over", 9_000),
        ("near.md", "near", 7_200),
        ("dup.md", "dup", 1),
        ("dup/SKILL.md", "dup", 1),
    ] {
        tree.file(
            &format!("skills/{path}"),
            &format!(
                "---\nname: {name}\ndescription: test skill.\n---\n{}\n",
                " word".repeat(words)
            ),
        );
    }
    tree
}

#[test]
fn lint_corpus_uses_live_weaft_rules() {
    use weaft_hosts::rules::Owner;

    let strict = strict_lint_tree("lint-rule-corpus");
    let quickstart = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/quickstart");
    for root in [quickstart, strict.root().to_path_buf()] {
        let project = crate::parse::load_project(&root).unwrap();
        let findings = run(&project, false, &|_| true);
        assert!(!findings.is_empty(), "expected lint findings in {root:?}");
        for finding in findings {
            let rule = finding.rule();
            assert_eq!(rule.owner(), Owner::Weaft, "{rule}");
            assert!(rule.is_live(), "{rule}");
        }
    }
}

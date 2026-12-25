//! Parse-time warnings lead the lint output, ahead of every pass.

use super::run;
use crate::diag::Diagnostic;
use crate::test_support::collection_project;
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

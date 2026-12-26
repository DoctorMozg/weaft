//! WLC019 for Codex role prompts follows the roles a run emits.

use super::*;

/// The one finding for `role`, which must name `plugin` as its owner.
#[track_caller]
fn role_line<'a>(run: &'a Run, plugin: &str, role: &str) -> &'a str {
    let context = format!("({role} → codex");
    let lines: Vec<_> = run
        .guard_lines()
        .into_iter()
        .filter(|line| line.contains(&context))
        .collect();
    assert_eq!(lines.len(), 1, "{role}: {}", run.stderr);
    assert!(
        lines[0].contains(&format!("[{plugin}] ")) && lines[0].contains("`tools`"),
        "{}",
        lines[0]
    );
    lines[0]
}

#[test]
fn a_filtered_build_reports_each_role_it_ships() {
    let fixture = role_inventory();
    let build = fixture.build(&["--plugin", "alpha"]).exits(0);
    for role in ["local", "idle", "reviewer"] {
        assert!(
            fixture.exists(&format!("out/codex/plugins/alpha/roles/{role}.md")),
            "{role}"
        );
    }
    role_line(&build, "alpha", "local");
    role_line(&build, "alpha", "idle");
    let reviewer = role_line(&build, "beta", "reviewer");
    assert!(reviewer.contains("`alpha`"), "{reviewer}");
    assert!(!reviewer.contains("`delta`"), "{reviewer}");
    assert_eq!(build.guard_lines().len(), 3, "{}", build.stderr);
}

#[test]
fn an_unfiltered_build_reports_a_shared_role_once_for_both_packages() {
    let fixture = role_inventory();
    let build = fixture.build(&[]).exits(0);
    role_line(&build, "alpha", "local");
    role_line(&build, "alpha", "idle");
    let reviewer = role_line(&build, "beta", "reviewer");
    let (alpha, delta) = (reviewer.find("`alpha`"), reviewer.find("`delta`"));
    assert!(alpha.is_some() && alpha < delta, "{reviewer}");
    assert_eq!(build.guard_lines().len(), 3, "{}", build.stderr);
    assert_eq!(
        fixture.build(&[]).exits(0).guard_lines(),
        build.guard_lines(),
        "repeated builds report the same findings"
    );
}

/// A Codex package whose skill dispatches a role that only Claude Code supports.
pub(super) fn excluded_role(body: &str) -> Fixture {
    let fixture = Fixture::collection("claude-code, codex", &["alpha"]);
    fixture.agent(
        "plugins/alpha/",
        "helper",
        &format!("{READER}targets: {{supported: [claude-code]}}\n"),
    );
    fixture.source("plugins/alpha/skills/entry/SKILL.md", "entry", "", body);
    fixture
}

pub(super) const ALWAYS: &str = "{{ dispatch('helper') }}";

pub(super) const ON_CLAUDE: &str =
    "Entry.\n{% if host_is('claude-code') %}{{ dispatch('helper') }}{% endif %}";

#[test]
fn an_excluded_role_needs_a_conditional_caller() {
    let failed = excluded_role(ALWAYS).build(&["--target", "codex"]).exits(1);
    assert!(
        failed.stderr.contains("is excluded for codex"),
        "{}",
        failed.stderr
    );
    failed.has_no_losses();
    let fixed = excluded_role(ON_CLAUDE);
    fixed.build(&["--target", "codex"]).exits(0).has_no_losses();
    assert!(!fixed.exists("out/codex/plugins/alpha/roles/helper.md"));
}

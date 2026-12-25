use super::field_lint_support::{context, findings, names_path, typed_frontmatter};

use super::*;

const MANIFEST: &str = "targets: {supported: [claude-code]}\nparameters:\n  fast: {type: bool, default: false}\n  deep: {type: bool, default: true}\n";

const DENIED: [&str; 3] = ["Write", "Edit", "NotebookEdit"];

fn readonly_lines<'a>(stderr: &'a str, agent: &str) -> Vec<&'a str> {
    findings(stderr, "WLC004")
        .into_iter()
        .filter(|line| line.contains(&format!("({agent}")))
        .collect()
}

/// Each build emits its selected list as authored beside the fixed denylist: the default
/// declaration picks `default`, and `param` picks `selected`.
fn assert_emitted(fixture: &Fixture, tag: &str, param: &str, selected: &[&str], default: &[&str]) {
    let default_tag = format!("{tag}-default");
    fixture.build(&default_tag).assert().success();
    let mut selected_build = fixture.build(tag);
    selected_build.args(["--param", param]).assert().success();
    for (out, tools) in [(default_tag.as_str(), default), (tag, selected)] {
        let agent = typed_frontmatter(out, &fixture.read(&format!("{out}/{CLAUDE_AGENT}")));
        assert_eq!(agent["tools"], json!(tools), "{out}: {agent}");
        assert_eq!(agent["disallowedTools"], json!(DENIED), "{out}: {agent}");
    }
}

#[test]
fn readonly_inactive_list_reports_denied_write() {
    let fixture = Fixture::new("readonly-inactive-write", MANIFEST);
    fixture.agent(
            "reviewer",
            "readonly: true\ntools: [Read, Grep]\ntargets:\n  claude-code:\n    when:\n      fast: {tools: [Read, Write]}\n",
        );
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    let lines = readonly_lines(&lint.stderr, "reviewer");
    assert_eq!(lines.len(), 1, "{}", lint.stderr);
    assert!(
        names_path(lines[0], "targets.claude-code.when.fast.tools")
            && lines[0].contains("removes Write")
            && !lines[0].contains("launch"),
        "{}",
        lint.stderr
    );
    assert_emitted(
        &fixture,
        "readonly-inactive-write-fast",
        "fast=true",
        &["Read", "Write"],
        &["Read", "Grep"],
    );
}

#[test]
fn readonly_inactive_all_denied_list_reports_launch_risk() {
    let fixture = Fixture::new("readonly-inactive-launch", MANIFEST);
    fixture.agent(
            "reviewer",
            "readonly: true\ntools: [Read]\ntargets:\n  claude-code:\n    when:\n      fast: {tools: [Write]}\n",
        );
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    let lines = readonly_lines(&lint.stderr, "reviewer");
    assert_eq!(lines.len(), 1, "{}", lint.stderr);
    assert!(
        names_path(lines[0], "targets.claude-code.when.fast.tools")
            && lines[0].contains("removes Write")
            && lines[0].contains("launch"),
        "{}",
        lint.stderr
    );
    assert_emitted(
        &fixture,
        "readonly-inactive-launch-fast",
        "fast=true",
        &["Write"],
        &["Read"],
    );
}

#[test]
fn readonly_unclassified_tool_survives_denylist() {
    let fixture = Fixture::new("readonly-unclassified", MANIFEST);
    // `deep` defaults to true and selects the clean list; the direct list is reachable when it
    // is false.
    fixture.agent(
            "reviewer",
            "readonly: true\ntargets:\n  claude-code:\n    tools: [Read, FutureTool]\n    when:\n      deep: {tools: [Read, Grep]}\n",
        );
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    let lines = readonly_lines(&lint.stderr, "reviewer");
    assert_eq!(lines.len(), 1, "{}", lint.stderr);
    assert!(
        names_path(lines[0], "targets.claude-code.tools")
            && lines[0].contains("FutureTool")
            && lines[0].contains(&context("reviewer", "claude-code", AGENT)),
        "{}",
        lint.stderr
    );
    assert_emitted(
        &fixture,
        "readonly-unclassified-shallow",
        "deep=false",
        &["Read", "FutureTool"],
        &["Read", "Grep"],
    );
}

#[test]
fn readonly_reachable_missing_allowlist_reports_host_defaults() {
    let fixture = Fixture::new("readonly-missing", MANIFEST);
    // `open` has a list under the default `deep: true` and none when `deep` is false.
    fixture.agent(
        "open",
        "readonly: true\ntargets:\n  claude-code:\n    when:\n      deep: {tools: [Read]}\n",
    );
    fixture.agent(
        "covered",
        "readonly: true\ntools: [Write]\ntargets:\n  claude-code:\n    tools: [Read]\n",
    );
    fixture.agent("empty", "readonly: true\ntools: []\n");
    fixture.agent("denied", "readonly: true\ntools: [Write]\n");
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);

    let open = readonly_lines(&lint.stderr, "open");
    assert_eq!(open.len(), 1, "{}", lint.stderr);
    assert!(
        open[0].contains("default") && open[0].contains("tools") && open[0].ends_with("(open)"),
        "{}",
        lint.stderr
    );
    // A list on every selection, and an explicit empty list, leave no host-default gap.
    for silent in ["covered", "empty"] {
        assert!(
            readonly_lines(&lint.stderr, silent).is_empty(),
            "{silent}: {}",
            lint.stderr
        );
    }
    let denied = readonly_lines(&lint.stderr, "denied");
    assert_eq!(denied.len(), 1, "{}", lint.stderr);
    assert!(
        denied[0].contains("launch") && !denied[0].contains("default"),
        "{}",
        lint.stderr
    );
}

#[test]
fn readonly_top_level_and_conditional_lists_keep_their_paths_and_source() {
    let fixture = Fixture::new("readonly-authored-paths", MANIFEST);
    fixture.agent(
            "reviewer",
            "readonly: true\ntools: [Write]\ntargets:\n  claude-code:\n    when:\n      fast: {tools: [Write]}\n",
        );
    let lint = run(fixture.cmd("lint"));
    assert!(lint.success, "{}", lint.stderr);
    let lines = readonly_lines(&lint.stderr, "reviewer");
    assert_eq!(lines.len(), 2, "{}", lint.stderr);
    let attribution = context("reviewer", "claude-code", AGENT);
    for path in ["tools", "targets.claude-code.when.fast.tools"] {
        let quoted = format!("`{path}`");
        let [diagnostic] = lines
            .iter()
            .copied()
            .filter(|line| line.contains(&quoted))
            .collect::<Vec<_>>()[..]
        else {
            panic!("expected one WLC004 at {path}: {}", lint.stderr);
        };
        assert!(
            diagnostic.contains(&attribution)
                && diagnostic.contains("removes Write")
                && diagnostic.contains("launch"),
            "{diagnostic}"
        );
    }
}

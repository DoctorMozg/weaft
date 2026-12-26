//! Ordinary WLC019 warnings for guards a host projection leaves out.

use super::*;

const GUARD_LOSSES: [Loss<'_>; 13] = [
    Loss("manual", "cursor", "disable-model-invocation"),
    Loss("forked", "cursor", "context"),
    Loss("forked", "cursor", "paths"),
    Loss("forked", "cursor", "hooks"),
    Loss("reader", "cursor", "tools"),
    Loss("rev", "cursor", "tools"),
    Loss("rev", "cursor", "disallowedTools"),
    Loss("rev", "cursor", "permissionMode"),
    Loss("manual", "agents-md", "disable-model-invocation"),
    Loss("forked", "agents-md", "context"),
    Loss("forked", "agents-md", "paths"),
    Loss("forked", "agents-md", "hooks"),
    Loss("rev", "claude-code", "permissionMode"),
];

fn on(host: &str) -> Vec<Loss<'static>> {
    GUARD_LOSSES
        .into_iter()
        .filter(|loss| loss.1 == host)
        .collect()
}

#[test]
fn builds_and_lint_warn_once_per_lost_guard() {
    let fixture = Fixture::guards();
    let build = fixture.build(&[]).exits(0);
    build.has_losses("warning", &GUARD_LOSSES);
    assert!(fixture.exists("out/cursor/plugins/guards/agents/reader.md"));
    assert!(fixture.exists("out/agents-md/AGENTS.md"));
    let lint = fixture.run("lint", &[]).exits(0);
    lint.has_losses("warning", &GUARD_LOSSES);
}

#[test]
fn archives_and_previews_warn_for_their_target() {
    let fixture = Fixture::guards();
    for host in ["claude-code", "cursor", "agents-md"] {
        let zip = fixture.build(&["--zip", "--target", host]).exits(0);
        zip.has_losses("warning", &on(host));
        assert!(fixture.exists(&format!("out/{host}.zip")), "{host}");
        let preview = fixture.run("preview", &["--target", host]).exits(0);
        preview.has_losses("warning", &on(host));
        assert!(
            preview.stdout.starts_with("# preview: "),
            "{}",
            preview.stdout
        );
    }
}

#[test]
fn tokens_reports_no_guard_loss() {
    let tokens = Fixture::guards().run("tokens", &[]).exits(0);
    tokens.has_no_losses();
    assert!(tokens.stderr.is_empty(), "{}", tokens.stderr);
    assert!(
        tokens.stdout.contains("[guards] manual: "),
        "{}",
        tokens.stdout
    );
}

#[test]
fn plugin_agents_lose_hooks_and_permission_modes_that_projects_keep() {
    for mode in ["plan", "dontAsk"] {
        let fields = format!("permissionMode: {mode}\n{HOOKS}");
        let cursor = [
            Loss("rev", "cursor", "permissionMode"),
            Loss("rev", "cursor", "hooks"),
        ];
        let project = Fixture::flat("claude-code, cursor", "");
        project.agent("", "rev", &fields);
        project.build(&[]).exits(0).has_losses("warning", &cursor);

        let collection = Fixture::collection("claude-code, cursor", &["guards"]);
        collection.agent("plugins/guards/", "rev", &fields);
        let expected = [
            cursor[0],
            cursor[1],
            Loss("rev", "claude-code", "permissionMode"),
            Loss("rev", "claude-code", "hooks"),
        ];
        collection
            .build(&[])
            .exits(0)
            .has_losses("warning", &expected);
    }
}

#[test]
fn cursor_has_no_replacement_for_a_tool_allowlist() {
    for fields in [
        "tools: [Read]\ntargets:\n  cursor: {tools: null}\n",
        "readonly: true\ntools: [Read]\n",
        "tools: []\n",
    ] {
        let fixture = Fixture::flat("cursor", "");
        fixture.agent("", "reader", fields);
        fixture
            .build(&[])
            .exits(0)
            .has_losses("warning", &[Loss("reader", "cursor", "tools")]);
    }
}

#[test]
fn claude_scoped_tool_guards_stay_on_claude() {
    for block in ["{tools: [Read]}", "{disallowed_tools: [Write]}"] {
        let fixture = Fixture::flat("cursor", "");
        fixture.agent("", "scoped", &format!("targets:\n  claude-code: {block}\n"));
        // A portable list beside it proves the check ran on this host.
        fixture.agent("", "reader", READER);
        fixture
            .build(&[])
            .exits(0)
            .has_losses("warning", &[Loss("reader", "cursor", "tools")]);
    }
}

#[test]
fn nonrestrictive_values_and_grants_carry_no_guard() {
    let fixture = Fixture::flat(ALL_HOSTS, "");
    fixture.skill(
        "",
        "open",
        "disable-model-invocation: false\nuser-invocable: true\ndisallowed-tools: []\npaths: []\nhooks: {}\nallowed_tools: [Read]\n",
    );
    fixture.agent(
        "",
        "writer",
        "disallowedTools: []\nhooks: {}\npermissionMode: acceptEdits\nreadonly: false\n",
    );
    fixture.agent("", "reader", READER);
    fixture
        .build(&[])
        .exits(0)
        .has_losses("warning", &[Loss("reader", "cursor", "tools")]);
}

#[test]
fn only_content_that_reaches_the_output_is_checked() {
    let fixture = Fixture::collection(ALL_HOSTS, &["alpha", "beta"]);
    fixture.skill("plugins/alpha/", "open", "");
    fixture.skill(
        "plugins/beta/",
        "manual",
        "disable-model-invocation: true\n",
    );

    let merged = fixture
        .build(&["--target", "agents-md", "--plugin", "alpha"])
        .exits(0);
    assert!(
        fixture
            .read("out/agents-md/AGENTS.md")
            .contains("Body of manual.")
    );
    merged.has_losses(
        "warning",
        &[Loss("manual", "agents-md", "disable-model-invocation")],
    );

    let filtered = fixture
        .build(&["--target", "cursor", "--plugin", "alpha"])
        .exits(0);
    assert!(!fixture.exists("out/cursor/plugins/beta"));
    filtered.has_no_losses();
}

#[test]
fn excluded_artifacts_report_nothing() {
    let fixture = Fixture::flat("claude-code, cursor", "");
    exclude_from_cursor(&fixture);
    fixture.build(&[]).exits(0).has_no_losses();
    assert!(fixture.exists("out/claude-code/agents/reader.md"));
    assert!(!fixture.exists("out/cursor/agents/reader.md"));
    assert!(!fixture.exists("out/cursor/rules/manual.mdc"));
}

pub(super) fn exclude_from_cursor(fixture: &Fixture) {
    fixture.agent(
        "",
        "reader",
        &format!("{READER}targets: {{supported: [claude-code]}}\n"),
    );
    fixture.skill(
        "",
        "manual",
        "disable-model-invocation: true\nwhen: 'host_is(\"claude-code\")'\n",
    );
}

#[test]
fn antigravity_restrictions_keep_their_own_error() {
    let fixture = Fixture::flat("antigravity", "");
    fixture.agent("", "reader", READER);
    let build = fixture.build(&[]).exits(1);
    assert_eq!(build.lines("error", "WLC018").len(), 1, "{}", build.stderr);
    build.has_no_losses();
}

#[test]
fn pi_enforces_readonly_through_its_own_tool_list() {
    let fixture = Fixture(Scratch::tagged("guard-loss-pi"));
    fixture.0.write(
        "weaft.yaml",
        "name: guard-fixture\nversion: 0.1.0\ntargets: {supported: [pi], pi: {subagents: pi-subagents-0.90.0}}\n",
    );
    fixture.agent("", "reader", "readonly: true\ntools: [Read, Grep]\n");
    let build = fixture.build(&[]).exits(0);
    assert!(
        fixture
            .read("out/pi/.pi/agents/reader.md")
            .contains("\ntools: ")
    );
    build.has_no_losses();
}

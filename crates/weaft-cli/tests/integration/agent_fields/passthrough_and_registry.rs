use super::*;

#[test]
fn fr4_inline_reader_preserves_flat_opencode_skill_validation() {
    let fixture = flat_fixture("fr4-flat-reader", "opencode");
    fixture.source(
        SKILL,
        "Reviews.",
        "targets:\n  opencode:\n    allowed-tools: Read\n    when:\n      fast: {model: false, allowed_tools: 42}\n",
        "Review.",
    );
    let lint = run(fixture.cmd("lint"));
    assert_eq!(lint.code, Some(1), "{}", lint.stderr);
    for key in ["model", "allowed_tools"] {
        assert!(
            lint.stderr.lines().any(|line| {
                line.contains("WLC016")
                    && line.contains(&format!("targets.opencode.when.fast.{key}"))
            }),
            "{}",
            lint.stderr
        );
    }
    assert!(
        lint.stderr
            .contains("reads `allowed_tools` and emits it as `allowed-tools`"),
        "{}",
        lint.stderr
    );
}

mod pi_overrides {
    use super::*;

    #[test]
    fn pi_rejects_authored_overrides_in_inactive_branches() {
        let fixture = Fixture::new(
            "pi-inactive",
            "targets: {supported: [pi], pi: {subagents: pi-subagents-0.90.0}}\nparameters:\n  fast: {type: bool, default: false}\n",
        );
        fixture.agent("reviewer", "targets:\n  pi: {}\n");
        fixture.build("dist").assert().success();
        fixture.agent(
            "reviewer",
            "targets:\n  pi:\n    when:\n      fast: {model: flash}\n",
        );
        let build = run(fixture.build("rejected"));
        assert_eq!(build.code, Some(1), "{}", build.stderr);
        assert!(
            build
                .stderr
                .contains("pi subagent `reviewer`: cannot represent the authored")
                && build
                    .stderr
                    .contains("`targets.pi.when.fast.model` subagent override"),
            "{}",
            build.stderr
        );
        assert!(
            !fixture
                .0
                .join("rejected/pi/.pi/agents/reviewer.md")
                .exists()
        );
    }
}

mod model_passthrough {
    use super::*;

    /// Bytes emitted for a top-level subagent model before host model mapping existed.
    #[test]
    fn claude_cursor_and_opencode_pass_the_canonical_model_through() {
        let fixture = Fixture::new(
            "passthrough",
            "targets: {supported: [claude-code, cursor, opencode]}\n",
        );
        fixture.agent("reviewer", "model: opus\n");
        fixture.agent("vendor", "model: claude-opus-4-1\n");
        let build = run(fixture.build("dist"));
        assert!(build.success, "{}", build.stderr);
        assert!(!build.stderr.contains("WLC017"), "{}", build.stderr);
        for (name, model) in [("reviewer", "opus"), ("vendor", "claude-opus-4-1")] {
            let named = format!(
                "---\nname: {name}\ndescription: Reviews files.\nmodel: {model}\n---\n\nReview files.\n"
            );
            assert_eq!(
                fixture.read(&format!("dist/claude-code/agents/{name}.md")),
                named
            );
            assert_eq!(
                fixture.read(&format!("dist/cursor/agents/{name}.md")),
                named
            );
            assert_eq!(
                fixture.read(&format!("dist/opencode/.opencode/agent/{name}.md")),
                format!(
                    "---\ndescription: Reviews files.\nmode: subagent\nmodel: {model}\n---\n\nReview files.\n"
                )
            );
        }
    }
}

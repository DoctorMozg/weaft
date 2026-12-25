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

mod registry {
    use super::*;

    #[test]
    fn conditional_override_and_mapped_value_rules_are_registered_and_documented() {
        for (code, name, rule) in [
            ("WLC016", "conditional-override", &WLC016),
            ("WLC017", "model-value-unmapped", &WLC017),
        ] {
            let found = rules::by_code(code).unwrap_or_else(|| panic!("{code} is registered"));
            assert_eq!(found, rule);
            assert_eq!(found.name(), name);
            assert_eq!(found.category(), rules::Category::Capability);
            assert_eq!(found.owner(), rules::Owner::Weaft);
            assert!(found.is_live());
            let doc = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../docs/src/rules")
                .join(format!("{}.md", code.to_lowercase()));
            let text = fs::read_to_string(&doc)
                .unwrap_or_else(|error| panic!("reading {}: {error}", doc.display()));
            assert!(text.contains(name), "{code} doc lacks its name");
        }
        let conditional = fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/src/rules/wlc016.md"),
        )
        .unwrap();
        assert!(
            conditional.contains("targets.<host>.when.<param>.<field>"),
            "wlc016.md must show the full authored path form"
        );
    }
}

mod guard_rule_registry {
    use super::*;

    #[test]
    fn antigravity_restriction_and_main_agent_type_rules_are_mandatory() {
        for (code, name, category) in [
            (
                "WLC018",
                "antigravity-restriction",
                rules::Category::Capability,
            ),
            ("WLS015", "main-agent-type", rules::Category::Schema),
        ] {
            let rule = rules::by_code(code).unwrap_or_else(|| panic!("{code} is registered"));
            assert_eq!(rule.name(), name);
            assert_eq!(rule.category(), category);
            assert_eq!(rule.owner(), rules::Owner::Weaft);
            assert!(rule.is_live(), "{code}");
            assert!(!rule.configurable(), "{code}");
            assert!(!rule.escalates(), "{code}");
            let doc = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../docs/src/rules")
                .join(format!("{}.md", code.to_lowercase()));
            let text = fs::read_to_string(&doc)
                .unwrap_or_else(|error| panic!("reading {}: {error}", doc.display()));
            assert!(text.contains(name), "{code} doc lacks its name");
        }
    }

    #[test]
    fn override_rule_pages_document_direct_and_conditional_override_paths() {
        for page in ["wlc003.md", "wlc005.md"] {
            let doc = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../docs/src/rules")
                .join(page);
            let text = fs::read_to_string(&doc).unwrap();
            for form in ["targets.<host>.<key>", "targets.<host>.when.<param>.<key>"] {
                assert!(text.contains(form), "{page} lacks `{form}`");
            }
        }
    }
}

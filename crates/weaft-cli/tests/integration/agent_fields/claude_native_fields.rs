use super::field_lint_support::{assert_one_finding, findings, header_keys, typed_frontmatter};

use super::*;

const MANIFEST: &str = "targets: {supported: [claude-code, codex, opencode]}\nparameters:\n  t3: {type: bool, default: false}\n";

const CLAUDE_SKILL: &str = "claude-code/skills/review/SKILL.md";

fn typed(fixture: &Fixture, tag: &str, relative: &str) -> Json {
    typed_frontmatter(tag, &fixture.read(relative))
}

fn build_base_and_t3(fixture: &Fixture) {
    fixture.build("base").assert().success();
    fixture
        .build("t3")
        .args(["--param", "t3=true"])
        .assert()
        .success();
}

#[test]
fn claude_skill_fields_emit_hyphenated_with_their_authored_types() {
    let fixture = Fixture::new("claude-skill-rows", MANIFEST);
    fixture.source(
            SKILL,
            "Reviews.",
            "targets:\n  claude-code:\n    argument_hint: \"[path]\"\n    disable_model_invocation: true\n    user_invocable: false\n",
            "Review.",
        );
    fixture.build("dist").assert().success();
    let raw = fixture.read(&format!("dist/{CLAUDE_SKILL}"));
    assert_eq!(
        header_keys(&raw),
        [
            "name",
            "description",
            "argument-hint",
            "disable-model-invocation",
            "user-invocable"
        ],
        "{raw}"
    );
    let skill = typed(
        &fixture,
        "claude-skill-rows",
        &format!("dist/{CLAUDE_SKILL}"),
    );
    assert_eq!(skill["argument-hint"], json!("[path]"), "{skill}");
    assert_eq!(skill["disable-model-invocation"], json!(true), "{skill}");
    assert_eq!(skill["user-invocable"], json!(false), "{skill}");
}

#[test]
fn a_conditional_claude_skill_hint_emits_only_when_its_param_is_true() {
    let fixture = Fixture::new("claude-skill-when", MANIFEST);
    fixture.source(
            SKILL,
            "Reviews.",
            "targets:\n  claude-code:\n    when:\n      t3: {argument_hint: \"[t3 path]\", user_invocable: false}\n",
            "Review.",
        );
    build_base_and_t3(&fixture);
    let base = typed(
        &fixture,
        "claude-skill-when",
        &format!("base/{CLAUDE_SKILL}"),
    );
    for key in ["argument-hint", "user-invocable", "argument_hint", "when"] {
        assert!(base.get(key).is_none(), "{key}: {base}");
    }
    let t3 = typed(&fixture, "claude-skill-when", &format!("t3/{CLAUDE_SKILL}"));
    assert_eq!(t3["argument-hint"], json!("[t3 path]"), "{t3}");
    assert_eq!(t3["user-invocable"], json!(false), "{t3}");
}

#[test]
fn claude_subagent_fields_follow_the_existing_rows_with_native_casing_and_types() {
    let fixture = Fixture::new("claude-agent-rows", MANIFEST);
    fixture.agent(
            "reviewer",
            "tools: [Read]\nmodel: sonnet\nreadonly: true\nis_background: true\ntargets:\n  claude-code:\n    max_turns: 8\n    color: yellow\n    omit_claude_md: false\n    memory: project\n    isolation: worktree\n    when:\n      t3: {max_turns: 20, omit_claude_md: true}\n",
        );
    build_base_and_t3(&fixture);
    let raw = fixture.read(&format!("base/{CLAUDE_AGENT}"));
    assert_eq!(
        header_keys(&raw),
        [
            "name",
            "description",
            "tools",
            "model",
            "disallowedTools",
            "background",
            "maxTurns",
            "color",
            "omitClaudeMd",
            "memory",
            "isolation"
        ],
        "{raw}"
    );
    let base = typed(
        &fixture,
        "claude-agent-rows",
        &format!("base/{CLAUDE_AGENT}"),
    );
    for (key, value) in [
        ("maxTurns", json!(8)),
        ("color", json!("yellow")),
        ("omitClaudeMd", json!(false)),
        ("memory", json!("project")),
        ("isolation", json!("worktree")),
    ] {
        assert_eq!(base[key], value, "{key}: {base}");
    }
    let t3 = typed(&fixture, "claude-agent-rows", &format!("t3/{CLAUDE_AGENT}"));
    assert_eq!(t3["maxTurns"], json!(20), "{t3}");
    assert_eq!(t3["omitClaudeMd"], json!(true), "{t3}");
}

#[test]
fn claude_effort_prefers_the_override_keeps_the_canonical_value_and_has_no_default() {
    let fixture = Fixture::new("claude-effort", MANIFEST);
    fixture.agent(
        "both",
        "effort: high\ntargets:\n  claude-code: {effort: low}\n",
    );
    fixture.agent("canonical", "effort: high\n");
    fixture.agent("neither", "");
    fixture.agent(
        "switch",
        "effort: medium\ntargets:\n  claude-code:\n    when:\n      t3: {effort: max}\n",
    );
    build_base_and_t3(&fixture);
    for (out, name, expected) in [
        ("base", "both", Some("low")),
        ("base", "canonical", Some("high")),
        ("base", "neither", None),
        ("base", "switch", Some("medium")),
        ("t3", "switch", Some("max")),
    ] {
        let agent = fixture.read(&format!("{out}/claude-code/agents/{name}.md"));
        assert_eq!(field(&agent, "effort"), expected, "{out} {name}: {agent}");
    }
}

#[test]
fn claude_only_keys_in_codex_and_opencode_blocks_are_not_emitted_and_are_reported() {
    let fixture = Fixture::new("claude-keys-elsewhere", MANIFEST);
    fixture.source(
            SKILL,
            "Reviews.",
            "targets:\n  claude-code: {argument_hint: \"[path]\"}\n  codex: {argument_hint: \"[path]\", user_invocable: false}\n  opencode: {argument_hint: \"[path]\"}\n",
            "Review.",
        );
    fixture.agent(
            "reviewer",
            "targets:\n  claude-code: {max_turns: 8}\n  codex: {max_turns: 8, color: red}\n  opencode:\n    when:\n      t3: {max_turns: 8}\n",
        );
    build_base_and_t3(&fixture);
    let claude = typed(
        &fixture,
        "claude-keys-elsewhere",
        &format!("base/{CLAUDE_SKILL}"),
    );
    assert_eq!(claude["argument-hint"], json!("[path]"), "{claude}");
    let agent = typed(
        &fixture,
        "claude-keys-elsewhere",
        &format!("base/{CLAUDE_AGENT}"),
    );
    assert_eq!(agent["maxTurns"], json!(8), "{agent}");
    for out in ["base", "t3"] {
        for relative in [
            "codex/.agents/skills/review/SKILL.md",
            "opencode/.opencode/skills/review/SKILL.md",
            "codex/.codex/agents/reviewer.toml",
            "opencode/.opencode/agent/reviewer.md",
        ] {
            let emitted = fixture.read(&format!("{out}/{relative}"));
            for absent in ["argument", "invocable", "turns", "Turns", "color"] {
                assert!(!emitted.contains(absent), "{out}/{relative}: {emitted}");
            }
        }
    }
    assert_claude_keys_reported_elsewhere(&run(fixture.cmd("lint")).stderr);
}

/// Each Claude-only key under a Codex or `OpenCode` block is one WLC003; Claude reads its own.
fn assert_claude_keys_reported_elsewhere(stderr: &str) {
    for path in [
        "targets.codex.argument_hint",
        "targets.codex.user_invocable",
        "targets.opencode.argument_hint",
        "targets.codex.max_turns",
        "targets.codex.color",
        "targets.opencode.when.t3.max_turns",
    ] {
        assert_one_finding(stderr, "warning[WLC003 ", path, None);
    }
    assert!(
        findings(stderr, "WLC003")
            .iter()
            .chain(&findings(stderr, "WLC005"))
            .all(|line| !line.contains("targets.claude-code.")),
        "{stderr}"
    );
}

#[test]
fn native_cased_and_unmapped_claude_keys_are_not_emitted() {
    let fixture = Fixture::new("claude-native-keys", MANIFEST);
    fixture.source(
        SKILL,
        "Reviews.",
        "targets:\n  claude-code: {argument-hint: \"[x]\", user-invocable: false}\n",
        "Review.",
    );
    fixture.agent(
        "reviewer",
        "targets:\n  claude-code: {maxTurns: 8, omitClaudeMd: true, t3_tools: [Read]}\n",
    );
    fixture.build("dist").assert().success();
    let skill = fixture.read(&format!("dist/{CLAUDE_SKILL}"));
    assert_eq!(header_keys(&skill), ["name", "description"], "{skill}");
    let agent = fixture.read(&format!("dist/{CLAUDE_AGENT}"));
    assert_eq!(header_keys(&agent), ["name", "description"], "{agent}");
}

#[test]
fn existing_claude_passthrough_rows_keep_their_output() {
    let fixture = Fixture::new("claude-passthrough", MANIFEST);
    fixture.source(
        SKILL,
        "Reviews.",
        "targets:\n  claude-code: {allowed_tools: [Read, Grep], model: sonnet}\n",
        "Review.",
    );
    fixture.agent(
        "reviewer",
        "tools: [Read]\nmodel: sonnet\nreadonly: true\nis_background: true\n",
    );
    fixture.build("dist").assert().success();
    let raw_skill = fixture.read(&format!("dist/{CLAUDE_SKILL}"));
    assert_eq!(
        header_keys(&raw_skill),
        ["name", "description", "allowed-tools", "model"],
        "{raw_skill}"
    );
    let skill = typed_frontmatter("claude-passthrough-skill", &raw_skill);
    assert_eq!(skill["allowed-tools"], json!(["Read", "Grep"]), "{skill}");
    assert_eq!(skill["model"], json!("sonnet"), "{skill}");
    let raw_agent = fixture.read(&format!("dist/{CLAUDE_AGENT}"));
    assert_eq!(
        header_keys(&raw_agent),
        [
            "name",
            "description",
            "tools",
            "model",
            "disallowedTools",
            "background"
        ],
        "{raw_agent}"
    );
    let agent = typed_frontmatter("claude-passthrough-agent", &raw_agent);
    assert_eq!(agent["tools"], json!(["Read"]), "{agent}");
    assert_eq!(agent["model"], json!("sonnet"), "{agent}");
    assert_eq!(
        agent["disallowedTools"],
        json!(["Write", "Edit", "NotebookEdit"]),
        "{agent}"
    );
    assert_eq!(agent["background"], json!(true), "{agent}");
}

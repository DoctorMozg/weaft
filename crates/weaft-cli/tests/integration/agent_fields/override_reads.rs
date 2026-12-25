use super::*;

fn description_fixture(tag: &str) -> Fixture {
    let fixture = Fixture::new(
        tag,
        "targets: {supported: [claude-code, codex, antigravity]}\nparameters:\n  fast: {type: bool, default: false}\n",
    );
    fixture.source(
            SKILL,
            "Base skill.",
            "targets:\n  claude-code: {description: Claude skill.}\n  codex: {description: Codex skill.}\n  antigravity: {description: Antigravity skill.}\n",
            "Review.",
        );
    fixture.source(
            AGENT,
            "Base agent.",
            "targets:\n  claude-code: {tools: [Read, Grep]}\n  codex: {description: Codex agent.}\n  antigravity: {description: Antigravity agent.}\n",
            "Review files.",
        );
    fixture.source(
            "agents/switch.md",
            "Base switch.",
            "targets:\n  codex:\n    when:\n      fast: {description: Fast codex switch.}\n  antigravity:\n    when:\n      fast: {description: Fast antigravity switch.}\n",
            "Switch.",
        );
    fixture.source("agents/plain.md", "Base plain.", "", "Plain.");
    fixture
}

#[test]
fn codex_and_antigravity_descriptions_read_the_override_first() {
    let fixture = description_fixture("descriptions");
    fixture.build("dist").assert().success();

    let codex_skill = fixture.read("dist/codex/.agents/skills/review/SKILL.md");
    assert_eq!(field(&codex_skill, "description"), Some("Codex skill."));
    let antigravity_skill = fixture.read("dist/antigravity/.agents/skills/review/SKILL.md");
    assert_eq!(
        field(&antigravity_skill, "description"),
        Some("Antigravity skill.")
    );
    let codex_agent = fixture.read(&format!("dist/{CODEX_AGENT}"));
    assert_eq!(
        toml_value(&codex_agent, "description"),
        Some("Codex agent.")
    );
    let antigravity_agent = fixture.read(&format!("dist/{ANTIGRAVITY_AGENT}"));
    assert_eq!(
        field(&antigravity_agent, "description"),
        Some("Antigravity agent.")
    );
}

#[test]
fn hosts_without_an_override_first_row_keep_the_base_description() {
    let fixture = description_fixture("description-base");
    fixture.build("dist").assert().success();
    let claude_skill = fixture.read("dist/claude-code/skills/review/SKILL.md");
    assert_eq!(field(&claude_skill, "description"), Some("Base skill."));
    let claude_agent = fixture.read(&format!("dist/{CLAUDE_AGENT}"));
    assert_eq!(field(&claude_agent, "description"), Some("Base agent."));
    let codex_plain = fixture.read("dist/codex/.codex/agents/plain.toml");
    assert_eq!(toml_value(&codex_plain, "description"), Some("Base plain."));
    let antigravity_plain = fixture.read("dist/antigravity/.agents/agents/plain.md");
    assert_eq!(
        field(&antigravity_plain, "description"),
        Some("Base plain.")
    );
}

#[test]
fn conditional_descriptions_follow_the_selected_parameter() {
    let fixture = description_fixture("description-when");
    fixture.build("base").assert().success();
    fixture
        .build("fast")
        .args(["--param", "fast=true"])
        .assert()
        .success();
    for (out, codex, antigravity) in [
        ("base", "Base switch.", "Base switch."),
        ("fast", "Fast codex switch.", "Fast antigravity switch."),
    ] {
        let codex_agent = fixture.read(&format!("{out}/codex/.codex/agents/switch.toml"));
        assert_eq!(toml_value(&codex_agent, "description"), Some(codex));
        let antigravity_agent =
            fixture.read(&format!("{out}/antigravity/.agents/agents/switch.md"));
        assert_eq!(field(&antigravity_agent, "description"), Some(antigravity));
    }
}

#[test]
fn claude_subagent_tools_read_the_override_first() {
    let fixture = Fixture::new(
        "claude-tools",
        "targets: {supported: [claude-code]}\nparameters:\n  t3: {type: bool, default: false}\n",
    );
    fixture.agent(
            "reviewer",
            "tools: [Read]\ntargets:\n  claude-code:\n    tools: [Read, Grep]\n    when:\n      t3: {tools: [Read, Grep, Bash]}\n",
        );
    fixture.agent("plain", "tools: [Read]\n");
    fixture.agent("open", "");
    fixture.build("base").assert().success();
    fixture
        .build("t3")
        .args(["--param", "t3=true"])
        .assert()
        .success();

    let base = fixture.read("base/claude-code/agents/reviewer.md");
    assert!(base.contains("tools:\n- Read\n- Grep\n---"), "{base}");
    let t3 = fixture.read("t3/claude-code/agents/reviewer.md");
    assert!(t3.contains("tools:\n- Read\n- Grep\n- Bash\n---"), "{t3}");
    let plain = fixture.read("base/claude-code/agents/plain.md");
    assert!(plain.contains("tools:\n- Read\n---"), "{plain}");
    let open = fixture.read("base/claude-code/agents/open.md");
    assert!(!open.contains("tools:"), "{open}");
}

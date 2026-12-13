//! Antigravity and Pi behavior through the public compiler commands.

#![allow(clippy::unwrap_used)]

use assert_cmd::Command;
use predicates::prelude::*;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use weaft_hosts::sourcemap::fnv1a64_hex;

const ROOT: &str = "name: fixture\nversion: 0.1.0\n";
const ANTIGRAVITY: &str = "targets: {supported: [antigravity]}\n";
const PI: &str = "targets: {supported: [pi]}\n";
const PI_EXT: &str = "targets: {supported: [pi], pi: {subagents: pi-subagents-0.90.0}}\n";
const REVIEWER: &str = "agents/reviewer.md";
const SKILL: &str = "skills/review/SKILL.md";
const PI_SKILL: &str = "pi/.pi/skills/review/SKILL.md";
const PI_AGENT: &str = "pi/.pi/agents/reviewer.md";
const ANTIGRAVITY_AGENT: &str = "antigravity/.agents/agents/reviewer.md";
const DISPATCH: &str = "{% if host.supports.subagent %}Use {{ host.subagent_tool }} for review.{% else %}Review in this session.{% endif %}";

struct Fixture(PathBuf);

impl Fixture {
    fn new(tag: &str, settings: &str) -> Self {
        let root = std::env::temp_dir().join(format!("weaft-hosts-{tag}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let fixture = Self(root);
        fixture.manifest(settings);
        fixture
    }

    fn manifest(&self, settings: &str) {
        self.write("weaft.yaml", format!("{ROOT}{settings}"));
    }

    fn write(&self, relative: &str, contents: impl AsRef<[u8]>) {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn prompt(&self, relative: &str, name: &str, fields: &str, body: &str) {
        self.write(
            relative,
            format!("---\nname: {name}\ndescription: Reviews files.\n{fields}---\n{body}\n"),
        );
    }

    fn cmd(&self, subcommand: &str) -> Command {
        let mut command = Command::cargo_bin("weaft").unwrap();
        command
            .current_dir(&self.0)
            .args([subcommand, "--manifest-path", "weaft.yaml"]);
        command
    }

    fn build(&self, out: &str) -> Command {
        let mut command = self.cmd("build");
        command.args(["--out", out]);
        command
    }

    fn read(&self, out: &str, relative: &str) -> String {
        let path = self.0.join(out).join(relative);
        fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()))
    }

    fn built_path(&self, out: &str, relative: &str) -> PathBuf {
        self.0.join(out).join(relative)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.0));
    }
}

fn field<'a>(contents: &'a str, key: &str) -> Option<&'a str> {
    let header = contents
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .unwrap_or_else(|| panic!("expected Markdown frontmatter:\n{contents}"))
        .0;
    header.lines().find_map(|line| {
        let (name, value) = line.split_once(": ")?;
        (name == key).then_some(value)
    })
}

#[test]
fn antigravity_emits_modular_rules_skills_and_subagents() {
    let fixture = Fixture::new("antigravity", ANTIGRAVITY);
    fixture.prompt(SKILL, "review", "", DISPATCH);
    fixture.prompt(REVIEWER, "reviewer", "", "Review files.");
    fixture.prompt("instructions/first.md", "first", "", "First rule.");
    fixture.prompt("instructions/second.md", "second", "", "Second rule.");
    let asset = b"\0\xff\r\n";
    fixture.write("assets/references/fixture.bin", asset);

    fixture.build("dist").arg("--sourcemap").assert().success();
    for (name, text) in [("first", "First rule."), ("second", "Second rule.")] {
        let rule = fixture.read("dist", &format!("antigravity/.agents/rules/{name}.md"));
        assert_eq!(field(&rule, "trigger"), Some("always_on"), "{rule}");
        assert!(field(&rule, "name").is_none(), "{rule}");
        assert!(rule.contains(text), "{rule}");
    }
    for path in ["AGENTS.md", "GEMINI.md"] {
        assert!(!fixture.built_path("dist/antigravity", path).exists());
    }
    let skill_path = "antigravity/.agents/skills/review/SKILL.md";
    let skill = fixture.read("dist", skill_path);
    assert_eq!(field(&skill, "name"), Some("review"), "{skill}");
    assert_eq!(
        field(&skill, "description"),
        Some("Reviews files."),
        "{skill}"
    );
    assert!(skill.contains("Use invoke_subagent for review."), "{skill}");
    assert_eq!(
        fs::read(fixture.built_path(
            "dist/antigravity/.agents/skills/review",
            "references/fixture.bin"
        ))
        .unwrap(),
        asset
    );
    let agent = fixture.read("dist", ANTIGRAVITY_AGENT);
    assert_eq!(field(&agent, "name"), Some("reviewer"), "{agent}");
    assert_eq!(field(&agent, "subagent"), Some("true"), "{agent}");
    assert_eq!(field(&agent, "mainAgent"), Some("false"), "{agent}");

    fixture.build("again").arg("--sourcemap").assert().success();
    assert_eq!(skill, fixture.read("again", skill_path));
    let sidecar = ".weaft/antigravity.sourcemap.json";
    let map = fixture.read("dist", sidecar);
    assert_eq!(map, fixture.read("again", sidecar));
    let map: Value = serde_json::from_str(&map).unwrap();
    let files = map["files"].as_array().unwrap();
    assert_eq!(files.len(), 4, "{map}");
    assert!(
        files.iter().any(|file| {
            file["path"] == ".agents/skills/review/SKILL.md"
                && file["sources"][0]["source_path"] == SKILL
                && file["fnv1a64"] == fnv1a64_hex(skill.as_bytes())
        }),
        "{map}"
    );
}

#[test]
fn antigravity_rule_budget_applies_to_framed_utf8_bytes_in_all_validation_commands() {
    let fixture = Fixture::new("byte-limit", ANTIGRAVITY);
    let path = "instructions/boundary.md";
    let emitted = "antigravity/.agents/rules/boundary.md";
    fixture.prompt(path, "boundary", "", "x");
    fixture.build("sample").assert().success();
    let prefix = fixture.read("sample", emitted).len() - 1;

    let body_bytes = 24_000 - prefix;
    let mut body = "é".repeat(body_bytes / 2);
    if body_bytes % 2 == 1 {
        body.push('x');
    }
    fixture.prompt(path, "boundary", "", &body);
    fixture.build("exact").assert().success();
    assert_eq!(fixture.read("exact", emitted).len(), 24_000);
    fixture.cmd("preview").assert().success();
    fixture.cmd("lint").assert().success();

    body.push('x');
    fixture.prompt(path, "boundary", "", &body);
    for command in ["build", "preview", "lint"] {
        fixture.cmd(command).assert().failure().stderr(
            predicate::str::contains("24001")
                .and(predicate::str::contains("24000"))
                .and(predicate::str::contains("boundary")),
        );
    }
}

#[test]
fn pi_base_and_opt_in_select_matching_render_and_placement_across_commands() {
    let fixture = Fixture::new("pi", PI);
    fixture.prompt(SKILL, "review", "", DISPATCH);
    fixture.prompt(REVIEWER, "reviewer", "", "Review files.");
    fixture.write("assets/references/guide.md", "Guide.\n");

    for (variant, settings, fragment, enabled) in [
        ("base", PI, "Review in this session.", false),
        ("extension", PI_EXT, "Use subagent for review.", true),
    ] {
        fixture.manifest(settings);
        fixture.build(variant).arg("--sourcemap").assert().success();
        assert!(fixture.read(variant, PI_SKILL).contains(fragment));
        assert_eq!(fixture.built_path(variant, PI_AGENT).is_file(), enabled);
        assert_eq!(
            fixture.read(variant, "pi/.pi/skills/review/references/guide.md"),
            "Guide.\n"
        );
        let preview = fixture.cmd("preview").assert().success();
        let preview = String::from_utf8_lossy(&preview.get_output().stdout);
        assert!(preview.contains(fragment), "{preview}");
        assert_eq!(
            preview.contains(".pi/agents/reviewer.md"),
            enabled,
            "{preview}"
        );

        let tokens = fixture.cmd("tokens").assert().success();
        let tokens = String::from_utf8_lossy(&tokens.get_output().stdout);
        assert!(tokens.contains("(pi)"), "{tokens}");
        assert!(tokens.contains("  review:"), "{tokens}");
        assert_eq!(tokens.contains("reviewer (subagent)"), enabled, "{tokens}");

        let lint = fixture.cmd("lint").assert().success();
        let stderr = String::from_utf8_lossy(&lint.get_output().stderr);
        assert_eq!(
            stderr.contains("reviewer") && stderr.contains("dropped"),
            !enabled,
            "{stderr}"
        );
    }
}

#[test]
fn pi_unknown_extension_is_a_manifest_error_in_each_command() {
    let fixture = Fixture::new(
        "pi-option",
        "targets: {pi: {subagents: pi-subagents-0.91.0}}\n",
    );
    for command in ["build", "preview", "lint", "tokens"] {
        fixture
            .cmd(command)
            .assert()
            .failure()
            .stderr(predicate::str::contains("subagents").and(predicate::str::contains("0.91.0")));
    }
    assert!(!fixture.0.join("dist").exists());
}

#[test]
fn antigravity_and_pi_reject_unrepresentable_readonly_tool_constraints() {
    for (tag, settings, host, agent) in [
        (
            "antigravity-restricted",
            ANTIGRAVITY,
            "antigravity",
            ANTIGRAVITY_AGENT,
        ),
        ("pi-restricted", PI_EXT, "pi", PI_AGENT),
    ] {
        let fixture = Fixture::new(tag, settings);
        fixture.prompt(SKILL, "review", "", DISPATCH);
        for tools in ["[Read, Bash]", "[UnrecognizedTool]"] {
            fixture.prompt(
                REVIEWER,
                "reviewer",
                &format!("readonly: true\ntools: {tools}\n"),
                "Review files.",
            );
            for command in ["build", "preview", "lint"] {
                fixture.cmd(command).assert().failure().stderr(
                    predicate::str::contains(host).and(predicate::str::contains("reviewer")),
                );
            }
            assert!(!fixture.built_path("dist", agent).exists());
        }
    }
}

#[test]
fn pi_readonly_agents_use_the_pinned_extensions_parsed_tool_form() {
    let fixture = Fixture::new("pi-readonly", PI_EXT);
    fixture.prompt(
        REVIEWER,
        "reviewer",
        "readonly: true\ntools: [Read, Grep, Find, Ls]\n",
        "Read and search files. Summarize your findings.",
    );

    fixture.build("dist").assert().success();
    let definition = fixture.read("dist", PI_AGENT);
    assert_eq!(
        field(&definition, "tools").map(|value| value.trim_matches(['\'', '"'])),
        Some("read, grep, find, ls"),
        "{definition}"
    );
    for key in ["extensions", "subagentOnlyExtensions"] {
        assert!(
            matches!(field(&definition, key), Some("\"\"" | "''")),
            "missing explicit empty {key}: {definition}"
        );
    }
    assert!(field(&definition, "readonly").is_none(), "{definition}");
    assert!(
        definition.contains("Read and search files."),
        "{definition}"
    );
    fixture.cmd("lint").assert().success();
}

#[test]
fn an_explicit_empty_tool_list_cannot_be_reinterpreted_as_host_defaults() {
    for (tag, settings, host, agent) in [
        (
            "antigravity-empty",
            ANTIGRAVITY,
            "antigravity",
            ANTIGRAVITY_AGENT,
        ),
        ("pi-empty", PI_EXT, "pi", PI_AGENT),
    ] {
        let fixture = Fixture::new(tag, settings);
        fixture.prompt(REVIEWER, "reviewer", "tools: []\n", "Review files.");
        let output = fixture.build("dist").output().unwrap();
        if output.status.success() {
            let definition = fixture.read("dist", agent);
            for key in ["tools", "extensions", "subagentOnlyExtensions"] {
                assert!(
                    matches!(field(&definition, key), Some("\"\"" | "''")),
                    "missing explicit empty {key}: {definition}"
                );
            }
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains(host) && stderr.contains("reviewer"),
                "{stderr}"
            );
            assert!(!fixture.built_path("dist", agent).exists());
        }
    }
}

#[test]
fn collection_mode_drops_both_targets_even_with_pi_subagents_enabled() {
    let fixture = Fixture::new(
        "collection",
        "plugins_dir: plugins\ntargets: {supported: [antigravity, pi], pi: {subagents: pi-subagents-0.90.0}}\n",
    );
    fixture.prompt(
        "plugins/demo/skills/review.md",
        "review",
        "",
        "Review files.",
    );
    fixture.prompt(
        "plugins/demo/agents/reviewer.md",
        "reviewer",
        "",
        "Review files.",
    );
    fixture.prompt(
        "plugins/demo/instructions/rules.md",
        "rules",
        "",
        "Review rules.",
    );
    for host in ["antigravity", "pi"] {
        let build = fixture
            .build("dist")
            .args(["--target", host, "--sourcemap"])
            .assert()
            .success();
        let stderr = String::from_utf8_lossy(&build.get_output().stderr);
        assert!(stderr.contains("built 0 file(s)"), "{stderr}");
        assert!(
            !fixture
                .built_path("dist", &format!(".weaft/{host}.sourcemap.json"))
                .is_file()
        );
    }
}

#[test]
fn implicit_targets_include_both_hosts_while_init_defaults_exclude_them() {
    let fixture = Fixture::new("all-hosts", "");
    fixture.prompt(SKILL, "review", "", "Review files.");
    for (settings, out) in [("", "omitted"), ("targets: {supported: []}\n", "empty")] {
        fixture.manifest(settings);
        fixture.build(out).assert().success();
        assert!(fixture.built_path(out, PI_SKILL).is_file());
        assert!(
            fixture
                .built_path(out, "antigravity/.agents/skills/review/SKILL.md")
                .is_file()
        );
    }

    Command::cargo_bin("weaft")
        .unwrap()
        .current_dir(&fixture.0)
        .args(["init", "demo", "--path", "."])
        .assert()
        .success();
    let project = weaft_core::parse::load_project(&fixture.0.join("demo")).unwrap();
    assert_eq!(project.info.targets.supported, ["claude-code", "cursor"]);
}

#[test]
fn targets_exposes_the_base_pi_host_and_its_project_opt_in() {
    Command::cargo_bin("weaft")
        .unwrap()
        .arg("targets")
        .assert()
        .success()
        .stdout(predicate::str::contains("antigravity"))
        .stdout(predicate::str::contains("pi-subagents-0.90.0"));
}

#[test]
fn pi_rejects_permission_rules_it_cannot_preserve() {
    let fixture = Fixture::new("pi-native-permission", PI_EXT);
    for field in ["permission", "permissions"] {
        fixture.prompt(
            REVIEWER,
            "reviewer",
            &format!("tools: [Read]\n{field}: {{read: deny}}\n"),
            "Review files.",
        );
        fixture.build("dist").assert().failure().stderr(
            predicate::str::contains("pi")
                .and(predicate::str::contains("reviewer"))
                .and(predicate::str::contains(field)),
        );
        assert!(!fixture.built_path("dist", PI_AGENT).exists());
    }
}

#[test]
fn pi_rejects_an_ambiguous_profile_and_reserved_chain_names() {
    let fixture = Fixture::new(
        "pi-ambiguous",
        "targets:\n  supported: [pi]\n  pi: {}\n  pi: {subagents: pi-subagents-0.90.0}\n",
    );
    fixture.prompt(REVIEWER, "reviewer", "", "Review files.");
    fixture
        .build("dist")
        .assert()
        .failure()
        .stderr(predicate::str::contains("duplicate").and(predicate::str::contains("pi")));
    assert!(!fixture.built_path("dist", PI_AGENT).exists());

    fixture.manifest(PI_EXT);
    fixture.prompt(REVIEWER, "reviewer.chain", "", "Review files.");
    fixture
        .build("dist")
        .assert()
        .failure()
        .stderr(predicate::str::contains("reserved").and(predicate::str::contains(".chain")));
    assert!(
        !fixture
            .built_path("dist", "pi/.pi/agents/reviewer.chain.md")
            .exists()
    );
}

#[test]
fn pi_uses_literal_description_framing_supported_by_the_extension() {
    let fixture = Fixture::new("pi-description", PI_EXT);
    for (source, expected) in [
        (
            "'Review Alice''s files: read-only.'",
            "  Review Alice's files: read-only.",
        ),
        (
            "|+\n    First line.\n\n    Second line.\n",
            "  First line.\n\n  Second line.",
        ),
        (
            "|2-\n    First line.\n  Second line.",
            "  First line.\n  Second line.",
        ),
    ] {
        fixture.write(
            REVIEWER,
            format!("---\nname: reviewer\ndescription: {source}\n---\nReview files.\n"),
        );
        fixture.build("dist").assert().success();
        let agent = fixture.read("dist", PI_AGENT);
        assert!(
            agent.contains(&format!("description: |-\n{expected}\n")),
            "{agent}"
        );
    }
}

#[test]
fn pi_rejects_reserved_adapter_names_and_blank_descriptions() {
    let fixture = Fixture::new("pi-undiscoverable", PI_EXT);
    for name in ["claude-code", "codex-exec", "cursor-agent"] {
        fixture.prompt(REVIEWER, name, "", "Review files.");
        fixture
            .build("dist")
            .assert()
            .failure()
            .stderr(predicate::str::contains(name).and(predicate::str::contains("reserved")));
        assert!(
            !fixture
                .built_path("dist", &format!("pi/.pi/agents/{name}.md"))
                .exists()
        );
    }
    fixture.write(
        REVIEWER,
        "---\nname: reviewer\ndescription: '  '\n---\nReview files.\n",
    );
    fixture.build("dist").assert().failure().stderr(
        predicate::str::contains("reviewer").and(predicate::str::contains("nonempty description")),
    );
    assert!(!fixture.built_path("dist", PI_AGENT).exists());
}

//! Antigravity and Pi behavior through the public compiler commands.

#![allow(clippy::unwrap_used)]

use assert_cmd::Command;
use predicates::prelude::*;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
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

fn assert_malformed_host_override(tag: &str, block: &str) {
    let fixture = Fixture::new(tag, "targets: {supported: [claude-code, codex]}\n");
    fixture.prompt(
        REVIEWER,
        "reviewer",
        &format!("targets:\n  claude-code: {block}\n  codex: {{description: Codex reviewer.}}\n"),
        "Review files.",
    );

    let codex = fixture.run_build("codex-only", &["--target", "codex"]);
    assert!(
        codex.ok && !codex.stderr.contains("WLC016"),
        "{}",
        codex.all()
    );
    let codex_agent = "codex/.codex/agents/reviewer.toml";
    assert!(
        fixture
            .read("codex-only", codex_agent)
            .contains("Codex reviewer.")
    );

    let build = fixture.run_build("dist", &[]);
    let preview = fixture.run("preview", &["--target", "claude-code"]);
    let lint = fixture.run("lint", &[]);
    for (command, result) in [("build", build), ("preview", preview), ("lint", lint)] {
        let output = result.all().replace('\\', "/");
        assert!(!result.ok, "{command} {block}: {output}");
        let stderr = result.stderr.replace('\\', "/");
        let findings = error_lines(&stderr, "WLC016");
        assert_eq!(findings.len(), 1, "{command} {block}: {output}");
        for fragment in ["targets.claude-code", "reviewer → claude-code", REVIEWER] {
            assert!(findings[0].contains(fragment), "{command}: {output}");
        }
        if command == "preview" {
            assert!(result.stdout.is_empty(), "{command}: {output}");
        } else {
            assert!(
                !result.stdout.contains("Review files."),
                "{command}: {output}"
            );
        }
    }
    assert!(
        !fixture
            .built_path("dist", "claude-code/agents/reviewer.md")
            .exists()
    );
    assert_eq!(
        fixture.bytes("dist", codex_agent),
        fixture.bytes("codex-only", codex_agent)
    );
}

#[test]
fn a_scalar_host_override_block_is_rejected() {
    assert_malformed_host_override("scalar-host-block", "typo");
}

#[test]
fn a_sequence_host_override_block_is_rejected() {
    assert_malformed_host_override("list-host-block", "[typo]");
}

#[test]
fn an_explicit_null_host_override_block_is_rejected() {
    assert_malformed_host_override("null-host-block", "null");
}

#[test]
fn a_non_string_direct_host_override_key_is_rejected() {
    assert_malformed_host_override("boolean-host-key", "{true: typo}");
}

#[test]
fn absent_and_empty_host_override_blocks_emit_the_same_agent() {
    let fixture = Fixture::new(
        "optional-host-block",
        "targets: {supported: [claude-code]}\n",
    );
    for (out, fields) in [("absent", ""), ("empty", "targets: {claude-code: {}}\n")] {
        fixture.prompt(REVIEWER, "reviewer", fields, "Review files.");
        let build = fixture.run_build(out, &[]);
        assert!(
            build.ok && !build.stderr.contains("WLC016"),
            "{}",
            build.all()
        );
        let lint = fixture.run("lint", &[]);
        assert!(lint.ok && !lint.stderr.contains("WLC016"), "{}", lint.all());
    }
    let agent = "claude-code/agents/reviewer.md";
    assert_eq!(
        fixture.bytes("absent", agent),
        fixture.bytes("empty", agent)
    );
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
fn pi_dispatch_follows_the_subagent_extension() {
    for (tag, settings, expected) in [
        (
            "pi-dispatch-base",
            PI,
            "Subagent dispatch is unavailable on pi.",
        ),
        (
            "pi-dispatch-extension",
            PI_EXT,
            "Use `subagent` to delegate the task to the `reviewer` subagent.",
        ),
    ] {
        let fixture = Fixture::new(tag, settings);
        fixture.prompt(REVIEWER, "reviewer", "", "Review files.");
        fixture.prompt(SKILL, "review", "", "{{ dispatch(\"reviewer\") }}");
        fixture.build("dist").assert().success();
        let skill = fixture.read("dist", PI_SKILL);
        assert!(skill.contains(expected), "{tag}: {skill}");
    }
}

#[test]
fn unknown_manifest_keys_fail_in_each_command() {
    let fixture = Fixture::new("manifest-key", "parameter: {tone: {type: string}}\n");
    fixture.prompt(SKILL, "review", "", "Review files.");
    for command in ["build", "preview", "lint", "tokens"] {
        fixture.cmd(command).assert().failure().stderr(
            predicate::str::contains("unknown field `parameter`")
                .and(predicate::str::contains("`parameters`")),
        );
    }
    assert!(!fixture.0.join("dist").exists());
}

#[test]
fn unknown_manifest_key_is_reported_next_to_a_malformed_lint_block() {
    let fixture = Fixture::new("manifest-key-lint", "lint: {a: 1, a: 2}\nparameter: {}\n");
    fixture
        .cmd("lint")
        .assert()
        .failure()
        .stderr(predicate::str::contains("unknown field `parameter`"));
}

#[test]
fn unknown_artifact_targets_fail_before_output() {
    let typo = "targets: {supported: [claude-code, cursr]}\n";
    let flat = Fixture::new("artifact-target", "");
    flat.prompt(SKILL, "review", typo, "Review files.");
    let collection = Fixture::new("plugin-artifact-target", "plugins_dir: plugins\n");
    collection.prompt(
        "plugins/tools/skills/review/SKILL.md",
        "review",
        typo,
        "Review files.",
    );
    for fixture in [&flat, &collection] {
        for command in ["build", "preview", "tokens"] {
            for selection in [&[][..], &["--target", "claude-code"]] {
                fixture
                    .cmd(command)
                    .args(selection)
                    .assert()
                    .failure()
                    .stderr(
                        predicate::str::contains("unknown target: cursr")
                            .and(predicate::str::contains("skill `review`"))
                            .and(predicate::str::contains("known targets: claude-code")),
                    );
            }
        }
        fixture
            .cmd("lint")
            .assert()
            .failure()
            .stderr(predicate::str::contains("WLF002").and(predicate::str::contains("cursr")));
        assert!(!fixture.0.join("dist").exists());
    }
}

#[test]
fn antigravity_and_pi_reject_unrepresentable_readonly_tool_constraints() {
    for (tag, settings, host, agent, lint_rule) in [
        (
            "antigravity-restricted",
            ANTIGRAVITY,
            "antigravity",
            ANTIGRAVITY_AGENT,
            "WLC018",
        ),
        ("pi-restricted", PI_EXT, "pi", PI_AGENT, "WLC003"),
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
                let run = fixture.run(command, &[]);
                assert!(!run.ok, "{command}: {}", run.all());
                assert!(
                    run.stderr.contains(host) && run.stderr.contains("reviewer"),
                    "{command}: {}",
                    run.stderr
                );
                if command == "lint" {
                    assert_error(&run.stderr, lint_rule, &["reviewer"]);
                }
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
fn antigravity_and_pi_build_only_when_a_project_lists_them() {
    let fixture = Fixture::new("implicit-hosts", "");
    fixture.prompt(SKILL, "review", "", "Review files.");
    // Antigravity rejects this restriction, so an implicit build would fail.
    fixture.prompt(REVIEWER, "reviewer", "readonly: true\n", "Review files.");
    for (settings, out) in [("", "omitted"), ("targets: {supported: []}\n", "empty")] {
        fixture.manifest(settings);
        fixture.build(out).assert().success();
        let mut built: Vec<_> = fs::read_dir(fixture.built_path(out, ""))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        built.sort();
        assert_eq!(
            built,
            ["agents-md", "claude-code", "codex", "cursor", "opencode"]
        );
        fixture.cmd("lint").assert().success();
    }

    fs::remove_file(fixture.0.join(REVIEWER)).unwrap();
    fixture.manifest("targets: {supported: [claude-code, antigravity, pi]}\n");
    fixture.build("listed").assert().success();
    assert!(fixture.built_path("listed", PI_SKILL).is_file());
    assert!(
        fixture
            .built_path("listed", "antigravity/.agents/skills/review/SKILL.md")
            .is_file()
    );
}

#[test]
fn an_explicit_target_builds_a_host_the_project_does_not_list() {
    let fixture = Fixture::new("explicit-host", "");
    fixture.prompt(SKILL, "review", "", "Review files.");
    fixture
        .build("dist")
        .args(["--target", "pi"])
        .assert()
        .success();
    assert!(fixture.built_path("dist", PI_SKILL).is_file());
}

#[test]
fn init_defaults_exclude_antigravity_and_pi() {
    let fixture = Fixture::new("init-hosts", "");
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

const PARAMS: &str =
    "parameters:\n  fast: {type: bool, default: true}\n  slow: {type: bool, default: false}\n";
/// Reads both declared parameters, so no unused-parameter finding mixes into the output under test.
const PARAM_USE_BODY: &str = "{{ params.fast }} {{ params.slow }}";
const MALFORMED_MAIN_AGENT: [&str; 4] = ["null", "\"true\"", "1", "[true]"];
const ALPHA_BODY: &str = "Alpha body marker.";
const ANTIGRAVITY_SIDECAR: &str = ".weaft/antigravity.sourcemap.json";
const CLAUDE_SKILL: &str = "claude-code/skills/review/SKILL.md";
const CLAUDE_AND_ANTIGRAVITY: &str = "targets: {supported: [claude-code, antigravity]}\n";
const AGENT_HOSTS: &str = "targets: {supported: [claude-code, codex, opencode, antigravity]}\n";

/// Where a build writes the Antigravity subagent `name`.
fn antigravity_agent(name: &str) -> String {
    format!("antigravity/.agents/agents/{name}.md")
}

impl Fixture {
    fn agent(&self, name: &str, description: &str, fields: &str, body: &str) {
        self.write(
            &format!("agents/{name}.md"),
            format!("---\nname: {name}\ndescription: {description}\n{fields}---\n{body}\n"),
        );
    }

    fn run(&self, subcommand: &str, args: &[&str]) -> Run {
        let mut command = self.cmd(subcommand);
        command.args(args);
        let output = command.output().unwrap();
        Run {
            ok: output.status.success(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }

    fn run_build(&self, out: &str, args: &[&str]) -> Run {
        let mut all = vec!["--out", out];
        all.extend_from_slice(args);
        self.run("build", &all)
    }

    fn bytes(&self, out: &str, relative: &str) -> Vec<u8> {
        fs::read(self.built_path(out, relative)).unwrap()
    }
}

struct Run {
    ok: bool,
    stdout: String,
    stderr: String,
}

impl Run {
    fn all(&self) -> String {
        format!("{}\n{}", self.stdout, self.stderr)
    }
}

fn error_lines<'a>(text: &'a str, rule: &str) -> Vec<&'a str> {
    let prefix = format!("error[{rule} ");
    text.lines()
        .filter(|line| line.starts_with(&prefix))
        .collect()
}

fn assert_error(text: &str, rule: &str, fragments: &[&str]) {
    assert!(
        error_lines(text, rule)
            .iter()
            .any(|line| fragments.iter().all(|fragment| line.contains(fragment))),
        "expected error[{rule}] naming {fragments:?}:\n{text}"
    );
}

/// Exactly one WLS015 line for `agents/<name>.md`, naming the field, Boolean type, artifact and host.
fn assert_main_agent_error(text: &str, name: &str) {
    let source = Path::new("agents").join(format!("{name}.md"));
    let source = source.to_str().unwrap();
    let lines: Vec<_> = error_lines(text, "WLS015")
        .into_iter()
        .filter(|line| line.contains(source))
        .collect();
    assert_eq!(
        lines.len(),
        1,
        "expected one WLS015 error for {source}:\n{text}"
    );
    let line = lines[0];
    assert!(
        line.contains("main_agent")
            && line.to_lowercase().contains("boolean")
            && line.contains(name)
            && line.contains("antigravity"),
        "{line}"
    );
}

/// Lint names the failed template with WLT001; build reports the same render failure without a code.
fn assert_render_failure(command: &str, stderr: &str, name: &str) {
    if command == "lint" {
        assert_error(stderr, "WLT001", &[name]);
    } else {
        assert!(
            stderr
                .lines()
                .any(|line| line.contains("template render failed") && line.contains(name)),
            "{command}: {stderr}"
        );
    }
}

fn assert_no_antigravity_wlc003_error(text: &str) {
    let adapted: Vec<_> = error_lines(text, "WLC003")
        .into_iter()
        .filter(|line| line.contains("antigravity"))
        .collect();
    assert!(adapted.is_empty(), "{text}");
}

fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                let relative = path.strip_prefix(base).unwrap().to_string_lossy();
                out.insert(relative.replace('\\', "/"), fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

/// The rows `weaft tokens` prints under one host heading.
fn token_rows<'a>(stdout: &'a str, host: &str) -> &'a str {
    let heading = format!("({host}):\n");
    let start = stdout
        .find(&heading)
        .unwrap_or_else(|| panic!("no {host} section:\n{stdout}"))
        + heading.len();
    let rest = &stdout[start..];
    &rest[..rest.find("\n\n").unwrap_or(rest.len())]
}

/// Parse an emitted agent's frontmatter with the compiler's own YAML reader.
fn emitted_meta(name: &str, contents: &str) -> weaft_core::ir::ArtifactMeta {
    let scratch = tempfile::tempdir().unwrap();
    fs::write(scratch.path().join("weaft.yaml"), ROOT).unwrap();
    fs::create_dir(scratch.path().join("agents")).unwrap();
    fs::write(scratch.path().join(format!("agents/{name}.md")), contents).unwrap();
    let project = weaft_core::parse::load_project(scratch.path()).unwrap();
    project.artifacts.into_iter().next().unwrap().frontmatter
}

const MAIN_AGENT_CASES: [(&str, &str, &str, bool); 3] = [
    ("absent", "Invoked directly by users.", "", false),
    (
        "explicit-false",
        "Invoked directly by users.",
        "main_agent: false\n",
        false,
    ),
    (
        "explicit-true",
        "Pipeline-only. Do not dispatch standalone.",
        "main_agent: true\n",
        true,
    ),
];

#[test]
fn antigravity_main_agent_follows_the_boolean_source_flag_and_defaults_to_false() {
    let fixture = Fixture::new("main-agent-values", AGENT_HOSTS);
    for (name, description, flag, _) in MAIN_AGENT_CASES {
        fixture.agent(name, description, flag, "Review files.");
    }

    fixture.build("dist").assert().success();
    for (name, _, _, expected) in MAIN_AGENT_CASES {
        let agent = fixture.read("dist", &antigravity_agent(name));
        let meta = emitted_meta(name, &agent);
        let flag = |key: &str| {
            let value = meta.fields.get(key)?;
            value.as_bool()
        };
        assert_eq!(flag("mainAgent"), Some(expected), "{agent}");
        assert_eq!(flag("subagent"), Some(true), "{agent}");
        assert!(!meta.fields.contains_key("main_agent"), "{agent}");
    }
    let lint = fixture.run("lint", &[]);
    assert!(lint.ok, "{}", lint.all());
    assert!(
        !lint.all().contains("main_agent") && !lint.all().contains("mainAgent"),
        "{}",
        lint.all()
    );
}

#[test]
fn main_agent_leaves_claude_codex_and_opencode_output_unchanged() {
    let fixture = Fixture::new("main-agent-neighbors", AGENT_HOSTS);
    for (flagged, out) in [(true, "flagged"), (false, "plain")] {
        for (name, description, flag, _) in MAIN_AGENT_CASES {
            let flag = if flagged { flag } else { "" };
            fixture.agent(name, description, flag, "Review files.");
        }
        fixture.build(out).assert().success();
    }
    for host in ["claude-code", "codex", "opencode"] {
        let flagged = tree(&fixture.built_path("flagged", host));
        assert!(!flagged.is_empty(), "{host} emitted nothing");
        assert_eq!(flagged, tree(&fixture.built_path("plain", host)), "{host}");
        for (path, bytes) in &flagged {
            let text = String::from_utf8_lossy(bytes);
            assert!(
                !text.contains("mainAgent") && !text.contains("main_agent"),
                "{host}/{path}: {text}"
            );
        }
    }
}

#[test]
fn malformed_main_agent_is_a_typed_lint_error() {
    let fixture = Fixture::new("main-agent-malformed-lint", CLAUDE_AND_ANTIGRAVITY);
    for value in MALFORMED_MAIN_AGENT {
        fixture.agent("alpha", "A.", &format!("main_agent: {value}\n"), "A.");
        let lint = fixture.run("lint", &[]);
        assert!(!lint.ok, "{value}: {}", lint.all());
        assert_main_agent_error(&lint.stderr, "alpha");
        assert!(
            !lint
                .stderr
                .lines()
                .any(|line| line.contains("WLC005") && line.contains("main_agent")),
            "{value}: {}",
            lint.stderr
        );
    }
}

#[test]
fn every_malformed_main_agent_on_the_host_is_reported_around_a_render_error() {
    // Name order puts the render failure between the two malformed flags.
    let fixture = Fixture::new(
        "main-agent-every",
        "targets: {supported: [antigravity, pi], pi: {subagents: pi-subagents-0.90.0}}\n",
    );
    fixture.agent("alpha", "A.", "main_agent: null\n", ALPHA_BODY);
    fixture.agent(
        "broken",
        "Broken.",
        "",
        "{% if host.id == \"antigravity\" %}{{ host.nope }}{% endif %}Middle body.",
    );
    fixture.agent("omega", "O.", "main_agent: [true]\n", "Omega body.");
    fixture.agent("zeta", "Z.", "", "Zeta body.");
    for (command, args) in [
        ("lint", &[][..]),
        ("build", &[]),
        ("preview", &["--target", "antigravity"]),
        ("tokens", &[]),
    ] {
        let run = fixture.run(command, args);
        assert!(!run.ok, "{command}: {}", run.all());
        assert_eq!(
            error_lines(&run.stderr, "WLS015").len(),
            2,
            "{command}: {}",
            run.stderr
        );
        for name in ["alpha", "omega"] {
            assert_main_agent_error(&run.stderr, name);
        }
        assert!(
            !run.stdout.contains(ALPHA_BODY),
            "{command}: {}",
            run.stdout
        );
        if command == "tokens" {
            assert_render_failure(command, &run.stderr, "broken");
            let antigravity = token_rows(&run.stdout, "antigravity");
            assert!(antigravity.contains("zeta (subagent)"), "{}", run.stdout);
            let pi = token_rows(&run.stdout, "pi");
            for name in ["alpha", "broken", "omega"] {
                assert!(!antigravity.contains(name), "{}", run.stdout);
            }
            for name in ["alpha", "broken", "omega", "zeta"] {
                assert!(pi.contains(&format!("{name} (subagent)")), "{}", run.stdout);
            }
        }
    }
    assert!(!fixture.built_path("dist", "antigravity").exists());
}

#[test]
fn malformed_main_agent_is_reported_beside_an_earlier_render_error_in_either_order() {
    for (index, (broken, flagged)) in [("alpha", "omega"), ("omega", "alpha")]
        .into_iter()
        .enumerate()
    {
        let fixture = Fixture::new(&format!("main-agent-render-{index}"), ANTIGRAVITY);
        fixture.agent(broken, "Broken.", "", "{{ host.nope }}");
        fixture.agent(flagged, "Flagged.", "main_agent: \"true\"\n", "Flagged.");
        for command in ["lint", "build"] {
            let run = fixture.run(command, &[]);
            assert!(!run.ok, "{command}: {}", run.all());
            assert_main_agent_error(&run.stderr, flagged);
            assert_render_failure(command, &run.stderr, broken);
        }
    }
}

#[test]
fn malformed_main_agent_is_reported_beside_an_independent_restriction_in_either_order() {
    for (index, (restricted, flagged)) in [("alpha", "omega"), ("omega", "alpha")]
        .into_iter()
        .enumerate()
    {
        let fixture = Fixture::new(&format!("main-agent-restriction-{index}"), ANTIGRAVITY);
        fixture.agent(restricted, "Restricted.", "tools: [Read]\n", "Restricted.");
        fixture.agent(flagged, "Flagged.", "main_agent: [true]\n", "Flagged.");
        for command in ["lint", "build"] {
            let run = fixture.run(command, &[]);
            assert!(!run.ok, "{command}: {}", run.all());
            assert_main_agent_error(&run.stderr, flagged);
            assert_error(&run.stderr, "WLC018", &[restricted, "antigravity", "tools"]);
        }
    }
}

/// An invalid override withholds the agent but cannot hide the guards that need no selected
/// value: the flag type, the top-level restriction and an unadmitted key (ADR-0035 D2).
#[test]
fn independent_guards_survive_an_invalid_override_on_the_same_agent() {
    let fixture = Fixture::new("guard-after-override", ANTIGRAVITY);
    fixture.agent(
        "alpha",
        "A.",
        "main_agent: null\ntools: [Read]\ntargets:\n  antigravity: {description: \"\", inherit_mcp: false}\n",
        ALPHA_BODY,
    );
    for (command, args) in [
        ("lint", &[][..]),
        ("build", &[]),
        ("preview", &["--target", "antigravity"]),
        ("tokens", &[]),
        (
            "build",
            &["--out", "zip", "--target", "antigravity", "--zip"],
        ),
    ] {
        let run = fixture.run(command, args);
        assert!(!run.ok, "{command} {args:?}: {}", run.all());
        let source = Path::new("agents").join("alpha.md");
        let context = &["alpha", "antigravity", source.to_str().unwrap()];
        let error = |rule: &str, leaf: &str| {
            let mut fragments = context.to_vec();
            fragments.push(leaf);
            assert_error(&run.stderr, rule, &fragments);
        };
        error("WLC016", "targets.antigravity.description");
        error("WLC018", "authored `tools` restriction");
        error("WLC018", "targets.antigravity.inherit_mcp");
        assert_main_agent_error(&run.stderr, "alpha");
        assert!(
            !error_lines(&run.stderr, "WLC018")
                .iter()
                .any(|line| line.contains("targets.antigravity.description")),
            "{command}: {}",
            run.stderr
        );
        assert!(
            !run.stdout.contains(ALPHA_BODY),
            "{command}: {}",
            run.stdout
        );
        if command == "tokens" {
            assert!(
                !token_rows(&run.stdout, "antigravity").contains("alpha"),
                "{}",
                run.stdout
            );
        }
    }
    assert!(!fixture.built_path("dist", "antigravity").exists());
    assert!(!fixture.built_path("zip", "antigravity.zip").exists());
}

#[test]
fn malformed_main_agent_cannot_be_configured_away() {
    let hosts = "targets: {supported: [antigravity, pi]}\n";
    let fixture = Fixture::new("main-agent-config", hosts);
    fixture.agent("alpha", "A.", "", ALPHA_BODY);
    fixture.prompt(SKILL, "review", "", "Version 0.");
    assert!(fixture.run_build("dist", &["--sourcemap"]).ok);
    let before = tree(&fixture.built_path("dist", "antigravity"));
    let map = fixture.bytes("dist", ANTIGRAVITY_SIDECAR);

    fixture.agent("alpha", "A.", "main_agent: 1\n", ALPHA_BODY);
    for (index, lint) in [
        "lint: {rules: {WL: off}}\n",
        "lint: {rules: {WLS: off}}\n",
        "lint: {rules: {WLS: warn}}\n",
        "lint: {rules: {WLS015: warn}}\n",
        "lint: {rules: {WLC003: off, WLC005: off}}\n",
        "lint: {allow: {WL: [subagent:alpha]}}\n",
        "lint: {allow: {WLS: [subagent:alpha]}}\n",
    ]
    .into_iter()
    .enumerate()
    {
        fixture.manifest(&format!("{hosts}{lint}"));
        let run = fixture.run("lint", &[]);
        assert!(!run.ok, "{lint}: {}", run.all());
        assert_main_agent_error(&run.stderr, "alpha");

        let version = format!("Version {}.", index + 1);
        fixture.prompt(SKILL, "review", "", &version);
        let build = fixture.run_build("dist", &["--sourcemap"]);
        assert!(!build.ok, "{lint}: {}", build.all());
        assert_main_agent_error(&build.stderr, "alpha");
        assert_eq!(
            tree(&fixture.built_path("dist", "antigravity")),
            before,
            "{lint}"
        );
        assert_eq!(fixture.bytes("dist", ANTIGRAVITY_SIDECAR), map, "{lint}");
        assert!(fixture.read("dist", PI_SKILL).contains(&version), "{lint}");
    }
}

#[test]
fn malformed_main_agent_withholds_antigravity_output_and_still_builds_pi() {
    let fixture = Fixture::new(
        "main-agent-withhold",
        "targets: {supported: [antigravity, pi]}\n",
    );
    fixture.agent("alpha", "A.", "", ALPHA_BODY);
    fixture.prompt(SKILL, "review", "", "Version 0.");
    fixture.build("dist").arg("--sourcemap").assert().success();
    let before = tree(&fixture.built_path("dist", "antigravity"));
    let map = fixture.bytes("dist", ANTIGRAVITY_SIDECAR);

    for (index, value) in MALFORMED_MAIN_AGENT.into_iter().enumerate() {
        fixture.agent("alpha", "A.", &format!("main_agent: {value}\n"), ALPHA_BODY);
        let version = format!("Version {}.", index + 1);
        fixture.prompt(SKILL, "review", "", &version);
        let build = fixture.run_build("dist", &["--sourcemap"]);
        assert!(!build.ok, "{value}: {}", build.stderr);
        assert_main_agent_error(&build.stderr, "alpha");
        assert_eq!(
            tree(&fixture.built_path("dist", "antigravity")),
            before,
            "{value}"
        );
        assert_eq!(fixture.bytes("dist", ANTIGRAVITY_SIDECAR), map, "{value}");
        assert!(fixture.read("dist", PI_SKILL).contains(&version), "{value}");
    }
}

#[test]
fn malformed_main_agent_preview_prints_no_body_and_tokens_keep_valid_rows() {
    let fixture = Fixture::new("main-agent-preview-tokens", CLAUDE_AND_ANTIGRAVITY);
    fixture.agent("beta", "B.", "main_agent: true\n", "Beta body.");
    for value in MALFORMED_MAIN_AGENT {
        fixture.agent("alpha", "A.", &format!("main_agent: {value}\n"), ALPHA_BODY);

        let preview = fixture.run("preview", &["--target", "antigravity"]);
        assert!(!preview.ok, "{value}: {}", preview.all());
        assert_main_agent_error(&preview.stderr, "alpha");
        assert!(!preview.stdout.contains(ALPHA_BODY), "{}", preview.stdout);

        let tokens = fixture.run("tokens", &[]);
        assert!(!tokens.ok, "{value}: {}", tokens.all());
        assert_main_agent_error(&tokens.all(), "alpha");
        let antigravity = token_rows(&tokens.stdout, "antigravity");
        assert!(!antigravity.contains("  alpha (subagent)"), "{antigravity}");
        assert!(antigravity.contains("  beta (subagent)"), "{antigravity}");
        let claude = token_rows(&tokens.stdout, "claude-code");
        assert!(
            claude.contains("  alpha (subagent)") && claude.contains("  beta (subagent)"),
            "{claude}"
        );
    }
}

/// WLC003 or WLC005 lines of any severity that report `main_agent`.
fn main_agent_field_findings(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|line| {
            (line.contains("[WLC003 ") || line.contains("[WLC005 ")) && line.contains("main_agent")
        })
        .collect()
}

#[test]
fn main_agent_outside_every_antigravity_placement_reports_one_scoped_finding() {
    let source = Path::new("agents").join("alpha.md");
    for (index, (settings, artifact_targets)) in [
        ("targets: {supported: [claude-code, codex]}\n", ""),
        (
            "targets: {supported: [claude-code, codex, antigravity]}\n",
            "targets: {supported: [claude-code, codex]}\n",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        // Malformed values are not type errors where no Antigravity placement can read them.
        for (case, value) in ["true", "false", "\"true\"", "1"].into_iter().enumerate() {
            let fixture = Fixture::new(&format!("main-agent-scope-{index}-{case}"), settings);
            // Codex cannot emit `readonly`, but `false` is unset under the global is_set rule.
            fixture.agent(
                "alpha",
                "A.",
                &format!("main_agent: {value}\nreadonly: false\n{artifact_targets}"),
                "A.",
            );
            let lint = fixture.run("lint", &[]);
            assert!(lint.ok, "{value}: {}", lint.all());
            let findings = main_agent_field_findings(&lint.stderr);
            assert_eq!(findings.len(), 1, "{value}: {}", lint.stderr);
            assert!(
                findings[0].starts_with("warning[WLC003 ")
                    && findings[0].contains("alpha")
                    && findings[0].contains("antigravity")
                    && findings[0].contains(source.to_str().unwrap()),
                "{value}: {}",
                lint.stderr
            );
            assert!(
                !lint.stderr.contains("readonly"),
                "{value}: {}",
                lint.stderr
            );
            assert!(error_lines(&lint.all(), "WLS015").is_empty(), "{value}");

            let build = fixture.run_build("dist", &[]);
            assert!(build.ok, "{value}: {}", build.all());
            assert!(error_lines(&build.all(), "WLS015").is_empty(), "{value}");
        }
    }
}

#[test]
fn main_agent_with_an_eligible_antigravity_host_has_no_field_findings() {
    let fixture = Fixture::new("main-agent-eligible", CLAUDE_AND_ANTIGRAVITY);
    for value in ["true", "false"] {
        fixture.agent("alpha", "A.", &format!("main_agent: {value}\n"), "A.");
        let lint = fixture.run("lint", &[]);
        assert!(lint.ok, "{}", lint.all());
        assert!(
            main_agent_field_findings(&lint.stderr).is_empty(),
            "{}",
            lint.stderr
        );
        for command in ["preview", "build"] {
            let run = fixture.run(command, &["--target", "claude-code"]);
            assert!(run.ok, "{command}: {}", run.all());
            assert!(
                !run.stderr.contains("main_agent"),
                "{command}: {}",
                run.stderr
            );
        }
    }
}

/// Restrictions and the fragments their WLC018 line must name besides the artifact and source.
const RESTRICTIONS: &[(&str, &[&str])] = &[
    ("tools: [Read]\n", &["tools"]),
    ("tools: []\n", &["tools", "empty"]),
    ("tools: [1]\n", &["tools"]),
    ("readonly: true\n", &["readonly"]),
    (
        "readonly: true\ntools: [Read, Bash]\n",
        &["readonly", "`Bash`", "`tools[1]`"],
    ),
    (
        "readonly: true\ntools: [\"Bash(git *)\"]\n",
        &["readonly", "`Bash(git *)`", "`tools[0]`"],
    ),
    (
        "readonly: true\ntools: [Read, Grep, \"Bash(git *)\", Bash]\n",
        &["readonly", "`Bash(git *)`", "`tools[2]`"],
    ),
    ("inheritMcp: false\n", &["inheritMcp"]),
    (
        "targets:\n  antigravity:\n    when:\n      fast:\n        tools: Read\n",
        &["targets.antigravity.when.fast.tools"],
    ),
];

/// Unadmitted override keys at the direct, active and inactive positions, with their authored leaf.
fn override_restrictions() -> Vec<(String, String)> {
    let mut cases = Vec::new();
    for (key, value) in [
        ("tools", "[read_file]"),
        ("command_execution_policy", "sandbox"),
        ("inherit_customizations", "false"),
        ("inherit_mcp", "false"),
        ("commandExecutionPolicy", "sandbox"),
        ("mainAgent", "true"),
        ("frobnicate", "1"),
    ] {
        cases.push((
            format!("targets:\n  antigravity:\n    {key}: {value}\n"),
            format!("targets.antigravity.{key}"),
        ));
        for param in ["fast", "slow"] {
            cases.push((
                format!(
                    "targets:\n  antigravity:\n    when:\n      {param}:\n        {key}: {value}\n"
                ),
                format!("targets.antigravity.when.{param}.{key}"),
            ));
        }
    }
    cases
}

fn assert_restriction_error(fixture: &Fixture, fields: &str, leaves: &[&str]) {
    fixture.agent("alpha", "A.", fields, PARAM_USE_BODY);
    let lint = fixture.run("lint", &[]);
    assert!(!lint.ok, "{fields}: {}", lint.all());
    let source = Path::new("agents").join("alpha.md");
    let mut fragments = vec!["alpha", "antigravity", source.to_str().unwrap()];
    fragments.extend_from_slice(leaves);
    assert_error(&lint.stderr, "WLC018", &fragments);
    assert_no_antigravity_wlc003_error(&lint.stderr);
}

#[test]
fn antigravity_restrictions_are_a_mandatory_error_naming_the_authored_leaf() {
    let fixture = Fixture::new("restriction-leaves", &format!("{ANTIGRAVITY}{PARAMS}"));
    for (fields, leaves) in RESTRICTIONS {
        assert_restriction_error(&fixture, fields, leaves);
    }
    for (fields, leaf) in override_restrictions() {
        assert_restriction_error(&fixture, &fields, &[&leaf]);
    }
}

/// Wrong shapes the frontmatter loader rejects for every host: `(fields, key, expected type)`.
const LOADER_REJECTED_SHAPES: [(&str, &str, &str); 3] = [
    ("tools: Read\n", "tools", "expected a sequence"),
    ("readonly: \"yes\"\n", "readonly", "expected a boolean"),
    ("readonly: 1\n", "readonly", "expected a boolean"),
];

#[test]
fn wrong_shape_restrictions_the_loader_rejects_keep_their_source_load_error() {
    let source = Path::new("agents").join("alpha.md");
    let invalid = format!("invalid frontmatter in {}", source.display());
    let fixture = Fixture::new("restriction-shapes", CLAUDE_AND_ANTIGRAVITY);
    for (fields, key, expected) in LOADER_REJECTED_SHAPES {
        fixture.agent("alpha", "A.", fields, "A.");
        for command in ["lint", "build", "preview", "tokens"] {
            let run = fixture.run(command, &[]);
            assert!(!run.ok, "{command} {fields}: {}", run.all());
            assert!(
                run.stderr.contains(&invalid)
                    && run.stderr.contains(&format!("{key}: invalid type"))
                    && run.stderr.contains(expected),
                "{command} {fields}: {}",
                run.stderr
            );
            assert!(
                error_lines(&run.all(), "WLC018").is_empty(),
                "{}",
                run.all()
            );
        }
    }
}

#[test]
fn antigravity_restriction_stays_an_error_under_any_wlc003_setting() {
    let fixture = Fixture::new("restriction-config", ANTIGRAVITY);
    fixture.agent("alpha", "A.", "tools: [Read]\n", "A.");
    for lint in [
        "lint: {rules: {WLC003: off}}\n",
        "lint: {rules: {WLC003: warn}}\n",
        "lint: {allow: {WLC003: [subagent:alpha]}}\n",
        "lint: {rules: {WLC: off}}\n",
        "lint: {rules: {WL: off}}\n",
    ] {
        fixture.manifest(&format!("{ANTIGRAVITY}{lint}"));
        let run = fixture.run("lint", &[]);
        assert!(!run.ok, "{lint}: {}", run.all());
        assert_error(&run.stderr, "WLC018", &["alpha", "antigravity", "tools"]);
    }
}

#[test]
fn antigravity_restriction_withholds_the_host_while_other_hosts_and_valid_rows_continue() {
    for (index, lint) in [
        "",
        "lint: {rules: {WLC003: off}}\n",
        "lint: {rules: {WLC003: error}}\n",
    ]
    .into_iter()
    .enumerate()
    {
        let fixture = Fixture::new(
            &format!("restriction-commands-{index}"),
            &format!("targets: {{supported: [claude-code, antigravity, pi]}}\n{PARAMS}{lint}"),
        );
        assert_restriction_withholds_antigravity(&fixture, lint);
    }
}

/// Build keeps the prior Antigravity tree and sidecar while refreshing the other hosts.
fn assert_restriction_withholds_antigravity(fixture: &Fixture, lint: &str) {
    fixture.agent("alpha", "A.", "", ALPHA_BODY);
    fixture.agent("beta", "B.", "", "Beta body.");
    fixture.prompt(SKILL, "review", "", "Version 0.");
    fixture.build("dist").arg("--sourcemap").assert().success();
    let before = tree(&fixture.built_path("dist", "antigravity"));
    let map = fixture.bytes("dist", ANTIGRAVITY_SIDECAR);

    for (index, (fields, leaf)) in [
        ("tools: [Read]\n", "tools"),
        (
            "targets: {antigravity: {when: false}}\n",
            "targets.antigravity.when",
        ),
        (
            "targets:\n  antigravity:\n    when:\n      slow:\n        inherit_mcp: false\n",
            "targets.antigravity.when.slow.inherit_mcp",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        fixture.agent(
            "alpha",
            "A.",
            fields,
            &format!("{ALPHA_BODY} {PARAM_USE_BODY}"),
        );
        let version = format!("Version {}.", index + 1);
        fixture.prompt(SKILL, "review", "", &version);

        let build = fixture.run_build("dist", &["--sourcemap"]);
        assert!(!build.ok, "{lint}{fields}: {}", build.stderr);
        assert_error(&build.stderr, "WLC018", &["alpha", "antigravity", leaf]);
        assert_eq!(
            tree(&fixture.built_path("dist", "antigravity")),
            before,
            "{lint}"
        );
        assert_eq!(fixture.bytes("dist", ANTIGRAVITY_SIDECAR), map, "{lint}");
        assert!(
            fixture.read("dist", PI_SKILL).contains(&version),
            "{lint}{}",
            build.stderr
        );
        assert!(
            fixture.read("dist", CLAUDE_SKILL).contains(&version),
            "{lint}{}",
            build.stderr
        );

        assert_restricted_preview_and_tokens(fixture, leaf);
    }
}

/// Preview shows no rejected body; tokens skip only the rejected row and fail.
fn assert_restricted_preview_and_tokens(fixture: &Fixture, leaf: &str) {
    let preview = fixture.run("preview", &["--target", "antigravity"]);
    assert!(!preview.ok, "{}", preview.all());
    assert_error(&preview.stderr, "WLC018", &["alpha", leaf]);
    assert!(!preview.stdout.contains(ALPHA_BODY), "{}", preview.stdout);

    let tokens = fixture.run("tokens", &[]);
    assert!(!tokens.ok, "{}", tokens.all());
    assert_error(&tokens.all(), "WLC018", &["alpha", leaf]);
    let antigravity = token_rows(&tokens.stdout, "antigravity");
    assert!(!antigravity.contains("  alpha (subagent)"), "{antigravity}");
    assert!(antigravity.contains("  beta (subagent)"), "{antigravity}");
    assert!(
        token_rows(&tokens.stdout, "pi").contains("  review:"),
        "{}",
        tokens.stdout
    );
    assert!(
        token_rows(&tokens.stdout, "claude-code").contains("  alpha (subagent)"),
        "{}",
        tokens.stdout
    );
}

#[test]
fn unrestricted_antigravity_agents_with_description_and_model_metadata_compile() {
    let fixture = Fixture::new("restriction-metadata", &format!("{ANTIGRAVITY}{PARAMS}"));
    fixture.agent(
        "alpha",
        "A.",
        "model: sonnet\ntargets:\n  antigravity:\n    description: Native alpha.\n    when:\n      fast:\n        description: Fast alpha.\n      slow:\n        model: gemini-3-flash\n",
        PARAM_USE_BODY,
    );
    fixture.build("dist").assert().success();
    let agent = fixture.read("dist", &antigravity_agent("alpha"));
    assert_eq!(field(&agent, "description"), Some("Fast alpha."), "{agent}");
    // ANTIGRAVITY_MODEL_ALIASES maps the canonical `sonnet` to `inherit`.
    assert_eq!(field(&agent, "model"), Some("inherit"), "{agent}");
    for command in ["lint", "preview", "tokens"] {
        let run = fixture.run(command, &[]);
        assert!(run.ok, "{command}: {}", run.all());
        assert!(
            error_lines(&run.all(), "WLC018").is_empty(),
            "{}",
            run.all()
        );
    }

    // The selected non-native override drops `model` with its WLC017 value diagnostic.
    let slow = fixture.run_build("slow", &["--param", "slow=true"]);
    assert!(slow.ok, "{}", slow.all());
    let agent = fixture.read("slow", &antigravity_agent("alpha"));
    assert_eq!(field(&agent, "model"), None, "{agent}");
    assert!(
        slow.stderr
            .lines()
            .any(|line| line.starts_with("warning[WLC017 ")
                && line.contains("targets.antigravity.when.slow.model")
                && line.contains("alpha")),
        "{}",
        slow.stderr
    );
}

#[test]
fn pi_restriction_lint_keeps_its_configurable_adapter() {
    let fixture = Fixture::new("pi-adapter", &format!("{PI_EXT}{PARAMS}"));
    for (fields, fragment) in [
        ("readonly: true\ntools: [Read, Bash]\n", "Bash"),
        (
            "targets:\n  pi:\n    when:\n      slow:\n        description: Slow.\n",
            "targets.pi",
        ),
    ] {
        fixture.agent("reviewer", "Reviews files.", fields, PARAM_USE_BODY);
        let lint = fixture.run("lint", &[]);
        assert!(!lint.ok, "{fields}: {}", lint.all());
        assert_error(&lint.stderr, "WLC003", &["pi", "reviewer", fragment]);
        assert!(
            error_lines(&lint.stderr, "WLC018").is_empty(),
            "{}",
            lint.stderr
        );
    }

    fixture.manifest(&format!(
        "{PI_EXT}{PARAMS}lint: {{rules: {{WLC003: warn}}}}\n"
    ));
    fixture.agent(
        "reviewer",
        "Reviews files.",
        "readonly: true\ntools: [Read, Bash]\n",
        PARAM_USE_BODY,
    );
    let lint = fixture.run("lint", &[]);
    assert!(lint.ok, "{}", lint.all());
    assert!(
        lint.stderr
            .lines()
            .any(|line| line.starts_with("warning[WLC003 ") && line.contains("Bash")),
        "{}",
        lint.stderr
    );
}

/// The whitespace-separated cells of the first row in `text` that starts with `prefix`.
fn words<'a>(prefix: &str, text: &'a str) -> Vec<&'a str> {
    text.lines()
        .find(|line| line.starts_with(prefix))
        .unwrap_or_else(|| panic!("no {prefix:?} row:\n{text}"))
        .split_whitespace()
        .collect()
}

#[test]
fn targets_keeps_antigravity_agent_tools_unsupported_and_packaged_agents_dropped() {
    let output = Command::cargo_bin("weaft")
        .unwrap()
        .arg("targets")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stdout = stdout.as_ref();
    let header = words("ID ", stdout);
    let tools = header.iter().position(|cell| *cell == "TOOLS").unwrap();
    // Antigravity's SUBAGENTS cell "yes (invoke_subagent)" splits into two words.
    assert_eq!(words("antigravity ", stdout)[tools + 1], "no", "{stdout}");

    let (_, plugin_scope) = stdout.split_once("plugin-scope disposition").unwrap();
    let hosts = words("KIND ", plugin_scope);
    let antigravity = hosts
        .iter()
        .position(|cell| *cell == "antigravity")
        .unwrap();
    assert_eq!(
        words("subagent ", plugin_scope)[antigravity],
        "drop",
        "{stdout}"
    );
}

#[test]
fn fr4_guard_requires_matching_host_path_and_value_for_metadata() {
    use weaft_core::params;
    use weaft_core::pipeline::overrides;

    let fixture = Fixture::new(
        "metadata-view-identity",
        &format!("{CLAUDE_AND_ANTIGRAVITY}{PARAMS}"),
    );
    fixture.agent(
        "alpha",
        "A.",
        "targets:\n  antigravity: {model: gemini-3-flash, when: {fast: {description: Conditional.}}}\n  claude-code: {model: gemini-3-flash, when: {fast: {description: Conditional.}}}\n",
        "Alpha.",
    );
    fixture.agent("beta", "B.", "", "Beta.");
    fixture.agent(
        "gamma",
        "G.",
        "targets:\n  antigravity: {model: gemini-3-flash, when: {fast: {description: Stale.}, slow: {description: Conditional.}}}\n",
        "Gamma.",
    );
    let project = weaft_core::parse::load_project(&fixture.0).unwrap();
    let agent = &project.artifacts[0];
    let clean = &project.artifacts[1];
    assert_eq!(agent.frontmatter.name, "alpha");
    let target = weaft_targets::target_by_id("antigravity").unwrap();
    for selector in ["false", "true"] {
        let declared = &project.info.parameters;
        let params = params::resolve(declared, &[("fast".into(), selector.into())]).unwrap();
        let matching = overrides::select(agent, "antigravity", declared, &params).unwrap();
        assert!(target.preflight(agent, &matching).is_empty());
        assert!(target.validate_artifact(agent, &matching).is_ok());
        let foreign = overrides::select(agent, "claude-code", declared, &params).unwrap();
        assert!(target.preflight(clean, &foreign).is_empty());
        assert!(target.validate_artifact(clean, &foreign).is_ok());
        for view in [overrides::OverrideView::empty(), foreign] {
            assert_metadata_guard_paths(
                target,
                agent,
                &view,
                &[
                    "targets.antigravity.model",
                    "targets.antigravity.when.fast.description",
                ],
            );
        }
        let stale =
            overrides::select(&project.artifacts[2], "antigravity", declared, &params).unwrap();
        assert_metadata_guard_paths(
            target,
            agent,
            &stale,
            &["targets.antigravity.when.fast.description"],
        );
    }
}

fn assert_metadata_guard_paths(
    target: &dyn weaft_targets::Target,
    agent: &weaft_core::ir::Artifact,
    view: &weaft_core::pipeline::overrides::OverrideView,
    paths: &[&str],
) {
    let findings = target.preflight(agent, view);
    assert_eq!(findings.len(), paths.len(), "{findings:?}");
    for path in paths {
        assert_eq!(
            findings
                .iter()
                .filter(|finding| {
                    finding.rule().code() == "WLC018"
                        && finding.message.contains(&format!("`{path}`"))
                })
                .count(),
            1,
            "{findings:?}"
        );
    }
    assert!(target.validate_artifact(agent, view).is_err());
}

const MALFORMED_GUARD_PATHS: [&str; 6] = [
    "targets.antigravity",
    "targets.antigravity.when",
    "targets.antigravity.when.fast",
    "targets.antigravity.when.fast.when",
    "targets.antigravity.when.fast.tools",
    "targets.antigravity.when.slow",
];

#[test]
fn fr4_guard_coalesces_malformed_positions_across_commands() {
    let fixture = Fixture::new(
        "malformed-conditional-guard",
        &format!("{CLAUDE_AND_ANTIGRAVITY}{PARAMS}lint: {{rules: {{WLC018: off}}}}\n"),
    );
    let fields = "main_agent: 'false'\ntargets:\n  antigravity:\n    1: true\n    2: false\n    when:\n      1: {}\n      2: {}\n      fast: {1: true, 2: false, when: {}, tools: [Read]}\n      slow: false\n";
    fixture.agent("alpha", "A.", fields, ALPHA_BODY);
    fixture.agent(
        "beta",
        "B.",
        "targets: {antigravity: {model: unsupported-fixture-model}}\n",
        "Beta.",
    );
    assert_malformed_guard_hooks(&fixture);
    for command in ["build", "preview", "lint", "tokens"] {
        let args: &[&str] = if command == "preview" {
            &["--target", "antigravity"]
        } else {
            &[]
        };
        let run = fixture.run(command, args);
        let output = run.all();
        assert!(!run.ok, "{command}: {output}");
        let guards = error_lines(&output, "WLC018");
        assert_eq!(
            guards.len(),
            MALFORMED_GUARD_PATHS.len(),
            "{command}: {output}"
        );
        for path in MALFORMED_GUARD_PATHS {
            assert_eq!(
                guards
                    .iter()
                    .filter(|line| line.contains(&format!("`{path}`")))
                    .count(),
                1,
                "{command}: {output}"
            );
        }
        assert_eq!(error_lines(&output, "WLS015").len(), 1, "{output}");
        assert!(output.contains("WLC017"), "{output}");
        assert!(output.contains("WLC016"), "{output}");
        assert!(
            !output.lines().any(|line| line.contains("WLC003")
                && line.contains("targets.antigravity.when.fast.tools")),
            "{output}"
        );
    }
}

fn assert_malformed_guard_hooks(fixture: &Fixture) {
    let project = weaft_core::parse::load_project(&fixture.0).unwrap();
    let target = weaft_targets::target_by_id("antigravity").unwrap();
    let findings = target.preflight(
        &project.artifacts[0],
        &weaft_core::pipeline::overrides::OverrideView::empty(),
    );
    assert_eq!(
        findings.len(),
        MALFORMED_GUARD_PATHS.len() + 1,
        "{findings:?}"
    );
    assert!(
        target
            .validate_artifact(
                &project.artifacts[0],
                &weaft_core::pipeline::overrides::OverrideView::empty()
            )
            .is_err()
    );
}

#[test]
fn fr4_guard_leaves_readable_metadata_selector_errors_to_selection() {
    for (tag, selector, declaration) in [
        ("undeclared", "missing", ""),
        (
            "non-boolean",
            "text",
            "parameters: {text: {type: string, default: value}}\n",
        ),
    ] {
        let fixture = Fixture::new(tag, &format!("{ANTIGRAVITY}{declaration}"));
        fixture.agent("alpha", "A.", &format!("targets:\n  antigravity: {{description: Direct., when: {{{selector}: {{description: Conditional.}}}}}}\n"), "Alpha.");
        for command in ["build", "preview", "lint", "tokens"] {
            let args: &[&str] = if command == "preview" {
                &["--target", "antigravity"]
            } else {
                &[]
            };
            let run = fixture.run(command, args);
            let output = run.all();
            assert!(!run.ok, "{command}: {output}");
            assert_eq!(error_lines(&output, "WLC016").len(), 1, "{output}");
            assert!(error_lines(&output, "WLC018").is_empty(), "{output}");
        }
    }
}

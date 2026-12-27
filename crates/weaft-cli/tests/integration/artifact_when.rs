//! Artifact conditions through the public compiler commands.

use crate::support::weaft;
use std::fs;

use std::process::Output;

use crate::support::Scratch;
use crate::support::zip::files::write;

const CONDITION: &str = "params.enable_review and host.id == 'claude-code'";

fn manifest(default: bool) -> String {
    format!(
        "name: artifact-conditions\nversion: 0.1.0\ntargets: {{supported: [claude-code, codex]}}\nparameters:\n  enable_review: {{type: bool, default: {default}}}\n"
    )
}

fn put(root: &Scratch, path: &str, content: impl AsRef<[u8]>) {
    write(&root.join(path), content);
}

fn markdown(name: &str, condition: &str, body: &str) -> String {
    format!("---\nname: {name}\ndescription: Reviews the changes.\n{condition}---\n{body}\n")
}

fn run(root: &Scratch, args: &[&str]) -> Output {
    weaft()
        .current_dir(root)
        .args(args)
        .args(["--manifest-path", "weaft.yaml"])
        .output()
        .unwrap()
}

fn succeeded(output: &Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn read(root: &Scratch, path: &str) -> String {
    fs::read_to_string(root.join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

#[test]
fn commands_agree_on_artifact_conditions() {
    let root = Scratch::new();
    let when = format!("when: {CONDITION}\n");
    put(
        &root,
        "commands/opt.md",
        markdown("opt-command", &when, "Optional command."),
    );
    put(
        &root,
        "instructions/base.md",
        markdown("base", "", "Base instruction."),
    );
    for (path, name, body) in [
        (
            "instructions/opt.md",
            "opt-instruction",
            "Optional instruction.",
        ),
        ("skills/review/SKILL.md", "opt-skill", "Optional skill."),
        ("agents/reviewer.md", "opt-agent", "Optional agent."),
    ] {
        put(&root, path, markdown(name, &when, body));
    }
    put(
        &root,
        "skills/review/references/guide.md",
        "Companion guide.",
    );
    put(&root, "assets/example.txt", "Skill asset.");

    for (enabled, out) in [(false, "disabled"), (true, "enabled")] {
        put(&root, "weaft.yaml", manifest(enabled));
        succeeded(&run(&root, &["build", "--sourcemap", "--out", out]));
        let lint = run(&root, &["lint"]);
        succeeded(&lint);
        let diagnostics = String::from_utf8_lossy(&lint.stderr);
        assert!(!diagnostics.contains("unused-parameter"), "{diagnostics}");
        assert!(!diagnostics.contains("opt-command"), "{diagnostics}");

        check_host_outputs(&root, out, enabled);
        for path in [
            "commands/opt-command.md",
            "skills/opt-skill/SKILL.md",
            "skills/opt-skill/references/guide.md",
            "skills/opt-skill/example.txt",
            "agents/opt-agent.md",
        ] {
            assert_eq!(
                root.join(format!("{out}/claude-code/{path}")).exists(),
                enabled,
                "{path}"
            );
        }
    }
}

fn check_host_outputs(root: &Scratch, out: &str, enabled: bool) {
    for (host, merged, included) in [
        ("claude-code", "CLAUDE.md", enabled),
        ("codex", "AGENTS.md", false),
    ] {
        let tokens = succeeded(&run(root, &["tokens", "--target", host]));
        let preview = succeeded(&run(root, &["preview", "--target", host]));
        let merged = read(root, &format!("{out}/{host}/{merged}"));
        let map = read(root, &format!("{out}/.weaft/{host}.sourcemap.json"));
        assert!(merged.contains("Base instruction."), "{merged}");
        assert_eq!(
            merged.contains("Optional instruction."),
            included,
            "{merged}"
        );
        assert_eq!(
            tokens.contains("opt-instruction (instruction):"),
            included,
            "{tokens}"
        );
        assert_eq!(tokens.contains("opt-skill:"), included, "{tokens}");
        assert_eq!(
            tokens.contains("opt-agent (subagent):"),
            included,
            "{tokens}"
        );
        for body in [
            "Optional command.",
            "Optional instruction.",
            "Optional skill.",
            "Optional agent.",
        ] {
            assert_eq!(preview.contains(body), included, "{preview}");
        }
        for path in [
            "instructions/opt.md",
            "skills/review/SKILL.md",
            "agents/reviewer.md",
            "skills/review/references/guide.md",
        ] {
            assert_eq!(map.contains(path), included, "{map}");
        }
    }
}

fn assert_hook_without_when(json: &str) {
    let document: serde_json::Value = serde_json::from_str(json).unwrap();
    assert!(document.get("when").is_none(), "{document}");
    assert_eq!(
        document["hooks"]["SessionStart"][0]["hooks"][0]["command"],
        "echo review-hook"
    );
}

#[test]
fn hook_condition_gates_the_document_and_is_stripped_from_output() {
    let root = Scratch::new();
    put(
        &root,
        "weaft.yaml",
        format!(
            "{}plugins_dir: plugins\nmarketplace: {{name: fixture-market, owner: {{name: Fixture}}}}\n",
            manifest(false)
        ),
    );
    put(
        &root,
        "plugins/review/plugin.yaml",
        "version: 1.0.0\ndescription: Reviews changes.\nauthor: {name: Fixture}\n",
    );
    put(
        &root,
        "plugins/review/skills/review.md",
        markdown("review", "", "Review changes."),
    );
    let hook = "plugins/review/hooks/hooks.json";
    put(
        &root,
        hook,
        format!(
            r#"{{"when": "{CONDITION}", "hooks": {{"SessionStart": [{{"hooks": [{{"type": "command", "command": "echo review-hook"}}]}}]}}}}"#
        ),
    );
    for (enabled, out, flag) in [(false, "disabled", "false"), (true, "enabled", "true")] {
        let param = format!("enable_review={flag}");
        succeeded(&run(
            &root,
            &["build", "--sourcemap", "--out", out, "--param", &param],
        ));
        for (host, included) in [("claude-code", enabled), ("codex", false)] {
            let preview = succeeded(&run(
                &root,
                &["preview", "--target", host, "--param", &param],
            ));
            let emitted = format!("{out}/{host}/{hook}");
            let map = read(&root, &format!("{out}/.weaft/{host}.sourcemap.json"));
            assert_eq!(root.join(&emitted).exists(), included, "{emitted}");
            assert_eq!(preview.contains("echo review-hook"), included, "{preview}");
            assert_eq!(map.contains(hook), included, "{map}");
            if included {
                assert_hook_without_when(&read(&root, &emitted));
            }
        }
    }
    put(&root, hook, r#"{"when":true,"hooks":{}}"#);
    let invalid = run(&root, &["build"]);
    assert_eq!(invalid.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&invalid.stderr);
    assert!(
        stderr.contains("invalid hook declaration") && stderr.contains("`when` must be a string"),
        "{stderr}"
    );
}

#[test]
fn conditions_fail_strictly_and_short_circuit_before_render() {
    let root = Scratch::new();
    put(&root, "weaft.yaml", manifest(false));
    let skill = "skills/guarded.md";
    for (expression, reason) in [
        (
            "params.missing",
            "`when:` must return a Boolean, got undefined",
        ),
        ("'123'", "`when:` must return a Boolean, got number"),
        ("params.", "syntax error: unexpected end of input"),
        ("true", "invalid frontmatter"),
        ("null", "invalid frontmatter"),
    ] {
        put(
            &root,
            skill,
            markdown("guarded", &format!("when: {expression}\n"), "Body."),
        );
        for command in ["build", "preview", "tokens", "lint"] {
            let output = run(&root, &[command]);
            assert!(!output.status.success(), "{command} accepted {expression}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains("guarded") && stderr.contains(reason),
                "{command} {expression}: {stderr}"
            );
        }
    }
    put(
        &root,
        skill,
        markdown(
            "guarded",
            "targets: {supported: [claude-code]}\nwhen: 'host.id != \"claude-code\" and params.missing'\n",
            "{{ missing_body }}",
        ),
    );
    for command in ["build", "preview", "tokens", "lint"] {
        succeeded(&run(&root, &[command]));
    }
}

#[test]
fn unrelated_plugin_conditions_do_not_block_selection() {
    let root = Scratch::new();
    put(
        &root,
        "weaft.yaml",
        format!("{}plugins_dir: plugins\n", manifest(false)),
    );
    put(
        &root,
        "plugins/chosen/plugin.yaml",
        "version: 1.0.0\ndescription: Chosen.\nauthor: {name: Fixture}\n",
    );
    for (plugin, condition) in [("chosen", ""), ("other", "when: params.missing\n")] {
        put(
            &root,
            &format!("plugins/{plugin}/skills/test.md"),
            markdown("test", condition, "Hello."),
        );
    }
    for command in ["build", "preview", "tokens", "lint"] {
        succeeded(&run(&root, &[command, "--plugin", "chosen"]));
    }
}

#[test]
fn mutually_exclusive_skills_share_one_output() {
    let root = Scratch::new();
    put(
        &root,
        "weaft.yaml",
        format!(
            "{}plugins_dir: plugins\nmarketplace: {{name: fixture-market, owner: {{name: Fixture}}}}\n",
            manifest(false)
        ),
    );
    put(
        &root,
        "plugins/chosen/plugin.yaml",
        "version: 1.0.0\ndescription: Chosen.\nauthor: {name: Fixture}\n",
    );
    for (file, condition) in [
        ("first", "params.enable_review"),
        ("second", "not params.enable_review"),
    ] {
        put(
            &root,
            &format!("plugins/chosen/skills/{file}.md"),
            markdown("review", &format!("when: {condition}\n"), file),
        );
    }
    succeeded(&run(&root, &["lint"]));
    for (flag, body) in [("true", "first"), ("false", "second")] {
        let preview = succeeded(&run(
            &root,
            &[
                "preview",
                "--target",
                "claude-code",
                "--param",
                &format!("enable_review={flag}"),
            ],
        ));
        assert!(preview.contains(body), "{preview}");
    }
    put(
        &root,
        "plugins/chosen/skills/first.md",
        markdown("review", "when: 'true'\n", "Both active."),
    );
    for command in ["preview", "lint"] {
        let output = run(&root, &[command]);
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("WLP015"));
    }
}

#[test]
fn omitting_last_skill_preserves_parameter_errors() {
    let root = Scratch::new();
    put(
        &root,
        "weaft.yaml",
        format!("{}plugins_dir: plugins\n", manifest(false)),
    );
    put(
        &root,
        "plugins/chosen/skills/skip.md",
        markdown("skip", "when: 'false'\n", "Skipped."),
    );
    for command in ["preview", "tokens", "build"] {
        let output = run(
            &root,
            &[
                command,
                "--plugin",
                "chosen",
                "--param",
                "enable_review=invalid",
            ],
        );
        assert!(!output.status.success(), "{command}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("enable_review"),
            "{output:?}"
        );
    }
}

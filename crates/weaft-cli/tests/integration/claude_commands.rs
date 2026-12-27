//! Native Claude Code commands through build, preview, and lint.

use crate::support::template_imports::{Fixture, flat_stderr, stdout, weaft};
use std::fs;

const HEAD: &str = "name: commands-demo\nversion: 0.1.0\n";
const COMMAND: &str = "---
description: Review the example.
argument-hint: '[scope]'
arguments: [scope]
disable-model-invocation: true
user-invocable: false
allowed-tools: Read
disallowed-tools: Write
model: sonnet
context: fork
agent: Explore
hooks: {}
paths: ['src/**']
something-else: true
---
Review {{ host.kind.kind }} for $ARGUMENTS.
";

#[test]
fn claude_commands_preserve_native_fields_and_render_the_body() {
    let fx = Fixture::new();
    fx.write("weaft.yaml", HEAD);
    fx.write("commands/review.md", COMMAND);
    fx.write("commands/greet.md", "Greet {{ project.name }}.\n");

    let build = weaft(
        fx.root(),
        &["build", "--target", "claude-code", "--out", "dist"],
    );
    assert!(build.status.success(), "{}", flat_stderr(&build));
    let output = fx.root().join("dist/claude-code");
    assert_eq!(
        fs::read_to_string(output.join("commands/greet.md")).unwrap(),
        "Greet commands-demo.\n"
    );
    let command = fs::read_to_string(output.join("commands/review.md")).unwrap();
    let (header, body) = command
        .strip_prefix("---\n")
        .unwrap()
        .split_once("\n---\n")
        .unwrap();
    let expected = COMMAND
        .strip_prefix("---\n")
        .unwrap()
        .split_once("\npaths:")
        .unwrap()
        .0;
    let keys = |header: &str| {
        header
            .lines()
            .filter_map(|line| line.split_once(':').map(|(key, _)| key.to_owned()))
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(header), keys(expected));
    for line in expected
        .lines()
        .filter(|line| !line.starts_with("arguments:"))
    {
        assert!(
            header.lines().any(|actual| actual == line),
            "{line}: {header}"
        );
    }
    assert!(header.contains("arguments:\n- scope"), "{header}");
    assert_eq!(body.trim(), "Review command for $ARGUMENTS.");
    assert!(!output.join("skills/review/SKILL.md").exists());

    let preview = weaft(fx.root(), &["preview", "--target", "claude-code"]);
    assert!(preview.status.success(), "{}", flat_stderr(&preview));
    assert!(stdout(&preview).contains("commands/review.md"));

    let lint = weaft(fx.root(), &["lint"]);
    let log = flat_stderr(&lint);
    assert!(lint.status.success(), "{log}");
    for field in ["paths", "something-else"] {
        assert!(log.contains(&format!("unknown field `{field}`")), "{log}");
    }

    let codex = weaft(fx.root(), &["build", "--target", "codex", "--out", "dist"]);
    let log = flat_stderr(&codex);
    assert!(codex.status.success(), "{log}");
    assert!(log.contains("[WLC001 dropped]: command `review`"), "{log}");
    assert!(!fx.root().join("dist/codex/commands/review.md").exists());
}

#[test]
fn claude_commands_keep_both_files_and_lint_only_active_name_collisions() {
    let fx = Fixture::new();
    fx.write(
        "weaft.yaml",
        &format!("{HEAD}targets: {{supported: [claude-code]}}\nparameters:\n  skill_enabled: {{type: bool, default: true}}\n"),
    );
    fx.write("commands/review.md", "Review something.\n");
    fx.write("skills/review/SKILL.md", "---\nname: review\ndescription: Review a sample.\nwhen: params.skill_enabled\n---\nA different review.\n");

    let build = weaft(
        fx.root(),
        &["build", "--target", "claude-code", "--out", "dist"],
    );
    assert!(build.status.success(), "{}", flat_stderr(&build));
    for path in ["commands/review.md", "skills/review/SKILL.md"] {
        assert!(
            fx.root().join("dist/claude-code").join(path).is_file(),
            "{path}"
        );
    }
    for (args, collision) in [
        (&["lint", "--strict"][..], true),
        (
            &["lint", "--strict", "--param", "skill_enabled=false"][..],
            false,
        ),
    ] {
        let lint = weaft(fx.root(), args);
        let log = flat_stderr(&lint);
        assert!(lint.status.success(), "{log}");
        assert_eq!(log.contains("WLX008"), collision, "{log}");
    }
}

#[test]
fn claude_commands_ship_in_the_plugin_commands_directory() {
    let fx = Fixture::new();
    fx.write(
        "weaft.yaml",
        &format!(
            "{HEAD}targets: {{supported: [claude-code]}}\nplugins_dir: plugins\nmarketplace: {{name: demo, owner: {{name: Example}}}}\n"
        ),
    );
    fx.write(
        "plugins/example/plugin.yaml",
        "version: 1.0.0\ndescription: Command example.\nauthor: {name: Example}\n",
    );
    fx.write(
        "plugins/example/commands/review.md",
        "---\ndescription: Review the plugin.\n---\nReview the example.\n",
    );

    let build = weaft(
        fx.root(),
        &["build", "--target", "claude-code", "--out", "dist"],
    );
    assert!(build.status.success(), "{}", flat_stderr(&build));
    let text = fs::read_to_string(
        fx.root()
            .join("dist/claude-code/plugins/example/commands/review.md"),
    )
    .unwrap();
    let header = text
        .strip_prefix("---\n")
        .unwrap()
        .split_once("\n---\n")
        .unwrap()
        .0;
    assert_eq!(header, "description: Review the plugin.");

    fx.write(
        "plugins/other/plugin.yaml",
        "version: 1.0.0\ndescription: A separate plugin.\nauthor: {name: Example}\n",
    );
    let skill = "---\nname: review\ndescription: Review a sample.\n---\nReview the example.\n";
    fx.write("plugins/other/skills/review/SKILL.md", skill);
    let lint = weaft(fx.root(), &["lint"]);
    let log = flat_stderr(&lint);
    assert!(lint.status.success(), "{log}");
    assert!(!log.contains("WLX008"), "{log}");

    fx.write("plugins/example/skills/review/SKILL.md", skill);
    let lint = weaft(fx.root(), &["lint"]);
    let log = flat_stderr(&lint);
    assert!(lint.status.success(), "{log}");
    assert_eq!(log.matches("WLX008").count(), 1, "{log}");
}

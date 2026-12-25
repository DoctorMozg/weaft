use super::*;

#[test]
fn filtered_param_override_skips_excluded_coercion() {
    let fx = Fixture::new("filter-param", &["claude-code"])
        .skill("alpha", "a", "Mode {{ params.mode }}.\n")
        .plugin_yaml(
            "beta",
            "description: Plugin beta.\nversion: 1.0.0\nauthor:\n  name: t\n\
             parameters:\n  mode:\n    type: bool\n",
        )
        .skill("beta", "b", "B.\n");

    fx.cmd("build")
        .args(["--plugin", "alpha", "--param", "mode=fast"])
        .assert()
        .success();
    let files = tree(&fx.out().join("claude-code"));
    assert!(
        files
            .values()
            .any(|b| String::from_utf8_lossy(b).contains("Mode fast.")),
        "alpha must render with string override; got: {:?}",
        files.keys().collect::<Vec<_>>()
    );

    fx.cmd("preview")
        .args([
            "--plugin",
            "alpha",
            "--target",
            "claude-code",
            "--param",
            "mode=fast",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("Mode fast."));

    fx.cmd("build")
        .args(["--param", "mode=fast"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("weaft::param::type_mismatch"));
}

#[test]
fn narrowed_plugin_absent_everywhere() {
    let fx = Fixture::new("narrow-absent", &["claude-code", "cursor"])
        .skill("alpha", "a", "A.\n")
        .plugin_yaml(
            "beta",
            "description: Plugin beta.\nversion: 1.0.0\nauthor:\n  name: t\n\
             targets:\n  supported: [cursor]\n",
        )
        .skill("beta", "b", "BETA-BODY.\n")
        .asset("beta", "n.txt", "beta asset\n");

    fx.cmd("build").assert().success();
    let claude_files = tree(&fx.out().join("claude-code"));
    assert!(
        claude_files.contains_key("plugins/alpha/skills/a/SKILL.md"),
        "alpha must still build under claude-code; got: {:?}",
        claude_files.keys().collect::<Vec<_>>()
    );
    assert!(
        claude_files.iter().all(|(path, bytes)| {
            !path.contains("n.txt") && !String::from_utf8_lossy(bytes).contains("BETA-BODY.")
        }),
        "no build file or asset of beta may appear under claude-code/; got: {:?}",
        claude_files.keys().collect::<Vec<_>>()
    );

    fx.cmd("preview")
        .args(["--target", "claude-code"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "# preview: Claude Code (claude-code)",
        ))
        .stdout(predicate::str::contains("A."))
        .stdout(predicate::str::contains("BETA-BODY.").not())
        .stdout(predicate::str::contains("beta").not());

    let tokens_out = fx.cmd("tokens").output().unwrap();
    assert!(tokens_out.status.success());
    let stdout = String::from_utf8(tokens_out.stdout).unwrap();
    let claude_section = stdout
        .split("Claude Code (claude-code):")
        .nth(1)
        .expect("Claude Code section")
        .split("\n\n")
        .next()
        .unwrap();
    assert!(
        !claude_section.contains("beta"),
        "tokens claude section must lack narrowed beta; got:\n{claude_section}"
    );
    assert!(
        stdout.contains("  [beta] b:"),
        "tokens cursor section must still include beta; got:\n{stdout}"
    );

    let lint_out = fx.cmd("lint").output().unwrap();
    assert!(lint_out.status.success());
    let stderr = String::from_utf8(lint_out.stderr).unwrap();
    assert!(
        !stderr
            .lines()
            .any(|line| line.contains("[beta]") && line.contains("claude-code")),
        "lint must not emit a beta-tagged diagnostic naming claude-code; got:\n{stderr}"
    );
}

#[test]
fn plugin_param_default_applies_in_every_command() {
    let fx = Fixture::new("param-default", &["claude-code"])
        .manifest_extra("parameters:\n  tone:\n    type: string\n    default: friendly\n")
        .plugin_yaml(
            "alpha",
            "description: Plugin alpha.\nversion: 1.0.0\nauthor:\n  name: t\n\
             parameters:\n  tone:\n    type: string\n    default: formal\n",
        )
        .skill("alpha", "s", "Tone {{ params.tone }}.\n");

    fx.cmd("build").assert().success();
    let files = tree(&fx.out().join("claude-code"));
    assert!(
        files
            .values()
            .any(|b| String::from_utf8_lossy(b).contains("Tone formal.")),
        "build must use plugin default; got: {:?}",
        files.keys().collect::<Vec<_>>()
    );
    fx.cmd("preview")
        .assert()
        .success()
        .stdout(predicate::str::contains("Tone formal."));

    fx.cmd("build")
        .args(["--param", "tone=dry"])
        .assert()
        .success();
    let files = tree(&fx.out().join("claude-code"));
    assert!(
        files
            .values()
            .any(|b| String::from_utf8_lossy(b).contains("Tone dry.")),
        "build --param must override plugin default; got: {:?}",
        files.keys().collect::<Vec<_>>()
    );
    fx.cmd("preview")
        .args(["--param", "tone=dry"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Tone dry."));
}

#[test]
fn package_tree_paths() {
    let fx = Fixture::new("pkg-tree", &["claude-code", "codex", "cursor", "opencode"])
        .skill("alpha", "s", "Skill body.\n")
        .asset("alpha", "a.txt", "asset body\n")
        .agent("alpha", "r", "Agent body.\n");

    fx.cmd("build").assert().success();
    let files = tree(&fx.out());
    let paths: Vec<&str> = files.keys().map(String::as_str).collect();

    for expected in [
        "claude-code/plugins/alpha/skills/s/SKILL.md",
        "claude-code/plugins/alpha/skills/s/a.txt",
        "claude-code/plugins/alpha/agents/r.md",
        "codex/plugins/alpha/skills/s/SKILL.md",
        "codex/plugins/alpha/skills/s/a.txt",
        "codex/plugins/alpha/roles/r.md",
        "cursor/plugins/alpha/rules/s.mdc",
        "opencode/plugins/alpha/index.ts",
    ] {
        assert!(
            files.contains_key(expected),
            "expected `{expected}` in dist tree; got: {paths:?}"
        );
    }

    assert!(
        !paths
            .iter()
            .any(|p| p.starts_with("cursor/plugins/alpha/skills")),
        "cursor must not write under skills/; got: {paths:?}"
    );
}

#[test]
fn tokens_skips_unwritten() {
    let fx = Fixture::new("tokens-unwritten", &["claude-code", "opencode"])
        .skill("alpha", "s", "Skill body.\n")
        .agent("alpha", "r", "Agent body.\n");

    let out = fx.cmd("tokens").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(
        stdout.contains("  [alpha] s:"),
        "claude-code skill must appear in tokens; got:\n{stdout}"
    );
    let opencode_section = stdout
        .split("opencode (opencode):")
        .nth(1)
        .expect("opencode section")
        .split("\n\n")
        .next()
        .unwrap();
    assert!(
        !opencode_section.contains("[alpha]"),
        "pending opencode artifacts must not appear in tokens; got:\n{opencode_section}"
    );
}

#[test]
fn outside_package_and_pending_warnings_build_and_lint() {
    let fx = Fixture::new("placement-warns", &["claude-code", "codex", "opencode"])
        .manifest_extra("settings:\n  permissions:\n    defaultMode: acceptEdits\n")
        .instruction("alpha", "i", "Rules.\n")
        .skill("alpha", "s", "Skill.\n")
        .agent("alpha", "r", "Agent.\n");

    let expected_outside = [
        ("[alpha]", "instruction `i`", "`claude-code`"),
        (
            "settings `settings` from weaft.yaml",
            "`claude-code`",
            "`.claude/settings.json`",
        ),
        ("[alpha]", "instruction `i`", "`codex`"),
    ];
    for sub in ["build", "lint"] {
        let out = fx.cmd(sub).output().unwrap();
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(out.status.success(), "{sub} failed:\n{stderr}");

        let outside: Vec<&str> = stderr
            .lines()
            .filter(|l| l.starts_with("warning[WLP001 outside-package]:"))
            .collect();
        let pending: Vec<&str> = stderr
            .lines()
            .filter(|l| l.starts_with("warning[WLP004 opencode-pending]:"))
            .collect();
        assert_eq!(outside.len(), 3, "{sub}:\n{outside:#?}\nfull:\n{stderr}");
        for (a, b, c) in expected_outside {
            assert_eq!(
                outside
                    .iter()
                    .filter(|l| l.contains(a) && l.contains(b) && l.contains(c))
                    .count(),
                1,
                "{sub} missing ({a}, {b}, {c}):\n{outside:#?}"
            );
        }
        assert_eq!(pending.len(), 0, "{sub}:\n{pending:#?}\nfull:\n{stderr}");
    }
    assert!(
        fx.out().join("opencode/plugins/alpha/index.ts").is_file(),
        "opencode inline plugin must be emitted"
    );
}

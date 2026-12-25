use super::*;
use crate::support::weaft;

fn clash_fixture(tag: &str) -> Fixture {
    Fixture::new(tag, &["claude-code", "cursor", "codex"])
        .skill("alpha", "shared", "S.\n")
        .agent("alpha", "reviewer", "Alpha role.\n")
        .skill("beta", "shared", "S.\n")
        .agent("beta", "reviewer", "Beta role.\n")
}

#[test]
fn clash_on_cursor() {
    let fx = clash_fixture("clash-cursor");

    let build = fx
        .cmd("build")
        .args(["--target", "cursor"])
        .output()
        .unwrap();
    let build_stderr = String::from_utf8(build.stderr).unwrap();
    assert_eq!(build.status.code(), Some(1), "build:\n{build_stderr}");
    let clash_lines: Vec<&str> = build_stderr
        .lines()
        .filter(|l| l.starts_with("error[WLP002 clash]:"))
        .collect();
    assert!(
        clash_lines.iter().any(|l| {
            l.contains("skill `shared`")
                && l.contains("alpha")
                && l.contains("beta")
                && l.contains("cursor")
        }),
        "missing cursor skill clash:\n{build_stderr}"
    );
    assert!(
        clash_lines.iter().any(|l| {
            l.contains("subagent `reviewer`")
                && l.contains("alpha")
                && l.contains("beta")
                && l.contains("cursor")
        }),
        "missing cursor subagent clash:\n{build_stderr}"
    );
    assert!(
        !fx.out().join("cursor").exists(),
        "withheld cursor dir must not exist"
    );

    let lint = fx.cmd("lint").output().unwrap();
    let lint_stderr = String::from_utf8(lint.stderr).unwrap();
    assert_eq!(lint.status.code(), Some(1), "lint:\n{lint_stderr}");
    assert!(
        lint_stderr
            .lines()
            .any(|l| l.starts_with("error[WLP002 clash]:") && l.contains("cursor")),
        "lint missing cursor clash:\n{lint_stderr}"
    );

    let preview = fx
        .cmd("preview")
        .args(["--target", "cursor"])
        .output()
        .unwrap();
    let preview_stderr = String::from_utf8(preview.stderr).unwrap();
    assert_eq!(preview.status.code(), Some(1), "preview:\n{preview_stderr}");
    assert!(
        preview.stdout.is_empty(),
        "preview stdout must be empty on withheld host"
    );
}

#[test]
fn same_names_clean_in_separate_codex_packages() {
    let fx = clash_fixture("clash-codex");
    fx.cmd("build")
        .args(["--target", "codex"])
        .assert()
        .success();
    for (plugin, prompt) in [("alpha", "Alpha role.\n"), ("beta", "Beta role.\n")] {
        assert_eq!(
            fs::read_to_string(
                fx.out()
                    .join(format!("codex/plugins/{plugin}/roles/reviewer.md"))
            )
            .unwrap(),
            prompt
        );
    }
    assert!(!fx.out().join("codex/.codex/agents/reviewer.toml").exists());
}

#[test]
fn same_names_clean_on_claude() {
    let fx = clash_fixture("clash-claude");

    let build = fx
        .cmd("build")
        .args(["--target", "claude-code"])
        .output()
        .unwrap();
    let stderr = String::from_utf8(build.stderr).unwrap();
    assert!(build.status.success(), "claude build failed:\n{stderr}");
    assert!(
        fx.out()
            .join("claude-code/plugins/alpha/skills/shared/SKILL.md")
            .is_file()
    );
    assert!(
        fx.out()
            .join("claude-code/plugins/beta/skills/shared/SKILL.md")
            .is_file()
    );
}

#[test]
fn full_build_writes_only_clean_hosts() {
    let fx = clash_fixture("clash-full");
    let prior = fx.out().join("cursor/prior.txt");
    fs::create_dir_all(prior.parent().unwrap()).unwrap();
    fs::write(&prior, "prior cursor build").unwrap();

    fx.cmd("build").assert().code(1).stderr(
        predicate::str::contains("error[WLP002 clash]:").and(predicate::str::contains("`cursor`")),
    );
    assert!(fx.out().join("claude-code").is_dir());
    assert_eq!(
        tree(&fx.out().join("cursor")),
        BTreeMap::from([("prior.txt".to_owned(), b"prior cursor build".to_vec())])
    );
    assert!(
        fx.out()
            .join("codex/plugins/beta/roles/reviewer.md")
            .is_file()
    );
}

#[test]
fn filtered_commands_keep_full_clash_inventory() {
    let selected_role = "plugins/alpha/roles/local.md";
    let fx = Fixture::new("clash-filtered", &["codex"])
        .agent("alpha", "local", "Local role.\n")
        .skill("alpha", "entry", "Selected prompt.\n")
        .plugin_yaml(
            "excluded",
            "description: Excluded.\nversion: 1.0.0\ndependencies: [beta, gamma]\n",
        )
        .skill("excluded", "entry", "{{ must_not_render }}\n")
        .agent("beta", "reviewer", "{{ must_not_render }}\n")
        .agent("gamma", "reviewer", "{{ must_not_render }}\n");

    for sub in ["build", "preview", "lint"] {
        let run = fx.cmd(sub).args(["--plugin", "alpha"]).output().unwrap();
        let stderr = String::from_utf8(run.stderr).unwrap();
        assert!(!stderr.contains("WLP015"), "{sub}: {stderr}");
        assert!(!stderr.contains("must_not_render"), "{sub}: {stderr}");
        assert!(run.status.success(), "{sub}: {stderr}");
        if sub == "preview" {
            let preview = String::from_utf8(run.stdout).unwrap();
            assert!(preview.contains(selected_role), "{preview}");
            for path in [
                "plugins/excluded/",
                "plugins/beta/",
                "plugins/gamma/",
                "marketplace.json",
            ] {
                assert!(!preview.contains(path), "{preview}");
            }
        }
        if sub == "lint" {
            assert!(
                stderr.lines().any(|line| {
                    line.starts_with("warning[WLC003 field-not-represented]: [alpha] ")
                        && line.contains("authored `description` field for `codex` (local")
                }),
                "{stderr}"
            );
        }
    }

    let codex = fx.out().join("codex");
    assert_eq!(
        fs::read_to_string(codex.join(selected_role)).unwrap(),
        "Local role.\n"
    );
    for path in [
        "plugins/excluded",
        "plugins/beta",
        "plugins/gamma",
        ".agents/plugins/marketplace.json",
    ] {
        assert!(!codex.join(path).exists(), "unexpected {path}");
    }
}

#[test]
fn asset_shadowing_emitted_file_blocks_host() {
    let fx = Fixture::new("asset-shadow", &["claude-code", "agents-md"])
        .skill("alpha", "s", "S.\n")
        .asset("alpha", "SKILL.md", "shadow\n");

    let build = fx.cmd("build").output().unwrap();
    let stderr = String::from_utf8(build.stderr).unwrap();
    assert_eq!(build.status.code(), Some(1), "build:\n{stderr}");
    assert!(
        stderr.lines().any(|l| {
            l.starts_with("error[WLP015 duplicate]:")
                && l.contains("plugins/alpha/skills/s/SKILL.md")
                && l.contains("claude-code")
        }),
        "missing asset shadowing duplicate:\n{stderr}"
    );
    assert!(!fx.out().join("claude-code").exists());
    assert!(fx.out().join("agents-md/AGENTS.md").is_file());
}

#[test]
fn asset_under_emitted_file_blocks_host() {
    let fx = Fixture::new("asset-under", &["claude-code", "agents-md"])
        .skill("alpha", "s", "S.\n")
        .asset("alpha", "SKILL.md/note.txt", "nested\n");

    let build = fx.cmd("build").output().unwrap();
    let stderr = String::from_utf8(build.stderr).unwrap();
    assert_eq!(build.status.code(), Some(1), "build:\n{stderr}");
    assert!(
        stderr.lines().any(|l| {
            l.starts_with("error[WLP015 duplicate]:")
                && l.contains("plugins/alpha/skills/s/SKILL.md")
                && l.contains("claude-code")
        }),
        "missing file/dir duplicate:\n{stderr}"
    );
    assert!(!fx.out().join("claude-code").exists());
    assert!(fx.out().join("agents-md/AGENTS.md").is_file());
}

#[test]
fn help_shows_plugin_flag() {
    for sub in ["build", "preview", "tokens", "lint"] {
        weaft()
            .args([sub, "--help"])
            .assert()
            .success()
            .stdout(predicate::str::contains("--plugin <NAME>"));
    }
}

/// Parse-time warnings (`skipped_dir`) reach every command's stderr.
#[test]
fn parse_warnings_reach_every_command() {
    let root = Scratch::tagged("gate-warn");
    fs::create_dir_all(root.join("plugins/notes")).unwrap();
    fs::create_dir_all(root.join("plugins/a/skills")).unwrap();
    fs::write(
        root.join("weaft.yaml"),
        "name: gate\nversion: 0.1.0\nplugins_dir: plugins\ntargets:\n  supported: [claude-code]\n",
    )
    .unwrap();
    let out = root.with_extension("dist");
    for sub in ["build", "preview", "tokens", "lint"] {
        let mut cmd = weaft();
        cmd.args([sub, "--manifest-path"]).arg(&root);
        if sub == "build" {
            cmd.arg("--out").arg(&out);
        }
        cmd.assert().success().stderr(predicate::str::contains(
            "warning[WLP009 skipped-dir]: `plugins/notes` is not a plugin \
             (no kind folder or plugin.yaml); skipped",
        ));
    }
    drop(fs::remove_dir_all(&root));
    drop(fs::remove_dir_all(&out));
}

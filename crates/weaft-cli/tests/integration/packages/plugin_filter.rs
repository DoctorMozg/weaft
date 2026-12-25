use super::*;

fn quickstart() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/quickstart")
}

#[test]
fn one_plugin_collection_fences_merged_files() {
    let fx = Fixture::new("fence-solo", &["agents-md"]).instruction("solo", "rules", "Be kind.\n");
    fx.cmd("build").assert().success();
    let agents = fs::read_to_string(fx.out().join("agents-md/AGENTS.md")).unwrap();
    assert!(
        agents.starts_with("<!-- weaft:plugin solo -->\n# Plugin: solo\n\n"),
        "got: {agents:?}"
    );
    assert!(agents.contains("Be kind."), "got: {agents:?}");
    assert!(
        agents.ends_with("<!-- weaft:end plugin -->\n"),
        "got: {agents:?}"
    );
}

#[test]
fn unknown_plugin_lists_known() {
    let fx = Fixture::new("unknown-plugin", &["claude-code"])
        .skill("alpha", "a", "A.\n")
        .skill("beta", "b", "B.\n");
    for sub in ["build", "preview", "tokens", "lint"] {
        fx.cmd(sub)
            .args(["--plugin", "nope"])
            .assert()
            .code(1)
            .stderr(predicate::str::contains("weaft::plugin::unknown"))
            .stderr(predicate::str::contains("unknown plugin `nope`"))
            .stderr(predicate::str::contains("known plugins: alpha, beta"));
    }
    assert!(
        !fx.out().exists(),
        "an unknown plugin must fail before any compile"
    );
}

#[test]
fn flat_accepts_implicit_plugin_only() {
    let base = Scratch::tagged("pkg-flat-filter");
    let (plain, filtered) = (base.join("plain"), base.join("filtered"));
    for (out, extra) in [(&plain, None), (&filtered, Some("quickstart"))] {
        let mut cmd = weaft();
        cmd.arg("build")
            .arg("--manifest-path")
            .arg(quickstart())
            .arg("--out")
            .arg(out);
        if let Some(name) = extra {
            cmd.args(["--plugin", name]);
        }
        cmd.assert().success();
    }
    let plain_tree = tree(&plain);
    assert!(
        plain_tree.contains_key("claude-code/skills/safe-deleter/SKILL.md"),
        "the unfiltered build must write the quickstart output"
    );
    assert_eq!(plain_tree, tree(&filtered));

    weaft()
        .args(["preview", "--plugin", "other", "--manifest-path"])
        .arg(quickstart())
        .assert()
        .code(1)
        .stderr(predicate::str::contains("weaft::plugin::unknown"))
        .stderr(predicate::str::contains("known plugins: quickstart"));
    drop(fs::remove_dir_all(&base));
}

#[test]
fn tokens_plugin_filter_skips_excluded() {
    let fx = Fixture::new("tokens-filter", &["claude-code"])
        .skill("alpha", "alpha-s", "A.\n")
        .skill("beta", "beta-s", "B.\n");
    fx.cmd("tokens")
        .args(["--plugin", "alpha"])
        .assert()
        .success()
        .stdout(predicate::str::contains("alpha-s"))
        .stdout(predicate::str::contains("beta-s").not());
    fx.cmd("tokens")
        .assert()
        .success()
        .stdout(predicate::str::contains("alpha-s"))
        .stdout(predicate::str::contains("beta-s"));
}

/// ADR-0014: a filtered build would overwrite the map with a partial one.
#[test]
fn sourcemap_with_plugin_filter_is_an_error() {
    let fx = Fixture::new("sourcemap-filter", &["claude-code"]).skill("alpha", "a", "A.\n");
    fx.cmd("build")
        .args(["--sourcemap", "--plugin", "alpha"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains(
            "`--sourcemap` cannot be combined with `--plugin`",
        ));
    assert!(!fx.out().exists(), "the error must come before any write");
}

#[test]
fn plugin_filter_keeps_merged_files_full() {
    let fx = Fixture::new("filter-merged", &["agents-md", "claude-code"])
        .instruction("alpha", "a-rules", "ALPHA-INSTR.\n")
        .skill("alpha", "a-skill", "ALPHA-SKILL.\n")
        .instruction("beta", "b-rules", "BETA-ONLY instr.\n")
        .skill("beta", "b-skill", "BETA-ONLY skill.\n");

    fx.cmd("build").assert().success();
    let full_agents = fs::read(fx.out().join("agents-md/AGENTS.md")).unwrap();

    drop(fs::remove_dir_all(fx.out()));
    fx.cmd("build")
        .args(["--plugin", "alpha"])
        .assert()
        .success();

    let filtered = tree(&fx.out());
    assert_eq!(
        filtered.get("agents-md/AGENTS.md"),
        Some(&full_agents),
        "agents-md/AGENTS.md must stay byte-identical under --plugin"
    );
    let merged_paths = ["agents-md/AGENTS.md", "claude-code/CLAUDE.md"];
    for (path, bytes) in &filtered {
        let text = String::from_utf8_lossy(bytes);
        if !merged_paths.contains(&path.as_str()) {
            assert!(
                !text.contains("BETA-ONLY"),
                "excluded plugin leaked into non-merged file {path}: {text}"
            );
        }
    }
    assert!(
        filtered.iter().any(|(p, b)| {
            p.starts_with("claude-code/")
                && !merged_paths.contains(&p.as_str())
                && String::from_utf8_lossy(b).contains("ALPHA-SKILL.")
        }),
        "included plugin's non-merged skill must be written; got keys: {:?}",
        filtered.keys().collect::<Vec<_>>()
    );
}

#[test]
fn tokens_prefixes_plugin_lines() {
    let fx = Fixture::new("tokens-prefix", &["claude-code"]).skill("alpha", "greet", "Hello.\n");
    let out = fx.cmd("tokens").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(
        stdout
            .lines()
            .any(|line| line.starts_with("  [alpha] greet:")),
        "collection tokens lines must start with `  [alpha] `; got:\n{stdout}"
    );

    let flat_out = weaft()
        .args(["tokens", "--manifest-path"])
        .arg(quickstart())
        .output()
        .unwrap();
    assert!(flat_out.status.success());
    let flat_stdout = String::from_utf8(flat_out.stdout).unwrap();
    let item_lines: Vec<&str> = flat_stdout
        .lines()
        .filter(|line| line.starts_with("  "))
        .collect();
    assert!(!item_lines.is_empty(), "got:\n{flat_stdout}");
    assert!(
        item_lines.iter().all(|line| !line.starts_with("  [")),
        "quickstart tokens lines must stay unprefixed; got:\n{flat_stdout}"
    );
}

#[test]
fn explicit_target_outside_plugin_list_warns() {
    let fx = Fixture::new("explicit-narrow", &["claude-code", "cursor"])
        .skill("alpha", "a", "A.\n")
        .plugin_yaml(
            "beta",
            "description: Plugin beta.\nversion: 1.0.0\nauthor:\n  name: t\n\
             targets:\n  supported: [claude-code]\n",
        )
        .skill("beta", "b", "B.\n");

    let assert = fx
        .cmd("build")
        .args(["--target", "cursor"])
        .assert()
        .success();
    let stderr = String::from_utf8(assert.get_output().stderr.clone()).unwrap();
    assert!(
        stderr.contains(
            "warning[WLP012 target-skipped]: [beta] plugin `beta` does not target `cursor`; skipped"
        ),
        "expected WLP012 target-skipped for beta on cursor; got:\n{stderr}"
    );

    let files = tree(&fx.out().join("cursor"));
    assert!(
        files
            .values()
            .any(|b| String::from_utf8_lossy(b).contains("A.")),
        "alpha must compile under cursor; got: {:?}",
        files.keys().collect::<Vec<_>>()
    );
    assert!(
        files
            .values()
            .all(|b| !String::from_utf8_lossy(b).contains("B.")),
        "narrowed beta must not compile under cursor; got: {:?}",
        files.keys().collect::<Vec<_>>()
    );
}

#[test]
fn filtered_commands_skip_excluded_render_failure() {
    let fx = Fixture::new("filter-render", &["claude-code", "cursor"])
        .skill("alpha", "a", "A.\n")
        .skill("beta", "b", "{% include \"missing.md\" %}\n");

    fx.cmd("build")
        .args(["--plugin", "alpha"])
        .assert()
        .success()
        .stderr(predicate::str::contains("error[").not());
    fx.cmd("lint")
        .args(["--plugin", "alpha"])
        .assert()
        .success()
        .stderr(predicate::str::contains("error[").not());
    fx.cmd("preview")
        .args(["--plugin", "alpha", "--target", "claude-code"])
        .assert()
        .success()
        .stdout(predicate::str::contains("A."));

    fx.cmd("build")
        .assert()
        .code(1)
        .stderr(predicate::str::contains("template render failed"));
    let lint_out = fx.cmd("lint").output().unwrap();
    assert_eq!(lint_out.status.code(), Some(1));
    let stderr = String::from_utf8(lint_out.stderr).unwrap();
    assert!(
        stderr
            .lines()
            .any(|line| line.starts_with("error[WLT001 render]: [beta] ")),
        "expected render error tagged [beta]; got:\n{stderr}"
    );
}

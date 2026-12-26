use super::*;

const INSTALL_FIXTURE_PATHS: &[&str] = &[
    "agents-md/AGENTS.md",
    "claude-code/.claude-plugin/marketplace.json",
    "claude-code/.claude/settings.json",
    "claude-code/CLAUDE.md",
    "claude-code/plugins/greeter/.claude-plugin/plugin.json",
    "claude-code/plugins/greeter/.mcp.json",
    "claude-code/plugins/greeter/skills/greet/SKILL.md",
    "claude-code/plugins/greeter/skills/greet/greeting.txt",
    "claude-code/plugins/reviewer-kit/.claude-plugin/plugin.json",
    "claude-code/plugins/reviewer-kit/agents/code-reviewer.md",
    "claude-code/plugins/reviewer-kit/skills/review-checklist/SKILL.md",
    "codex/.agents/plugins/marketplace.json",
    "codex/AGENTS.md",
    "codex/plugins/greeter/.codex-plugin/plugin.json",
    "codex/plugins/greeter/skills/greet/SKILL.md",
    "codex/plugins/greeter/skills/greet/greeting.txt",
    "codex/plugins/reviewer-kit/.codex-plugin/plugin.json",
    "codex/plugins/reviewer-kit/roles/code-reviewer.md",
    "codex/plugins/reviewer-kit/skills/review-checklist/SKILL.md",
    "cursor/.cursor-plugin/marketplace.json",
    "cursor/plugins/greeter/.cursor-plugin/plugin.json",
    "cursor/plugins/greeter/rules/greet.mdc",
    "cursor/plugins/reviewer-kit/.cursor-plugin/plugin.json",
    "cursor/plugins/reviewer-kit/agents/code-reviewer.md",
    "cursor/plugins/reviewer-kit/rules/review-checklist.mdc",
    "opencode/plugins/greeter/index.ts",
    "opencode/plugins/reviewer-kit/index.ts",
];

const INSTALL_CLAUDE_MARKETPLACE_GOLDEN: &str = r#"{
  "name": "weaft-examples",
  "owner": {
    "name": "weaft"
  },
  "plugins": [
    {
      "description": "Greets the user in a configurable tone.",
      "name": "greeter",
      "source": "./plugins/greeter",
      "version": "1.0.0"
    },
    {
      "description": "Review helpers for pull requests.",
      "name": "reviewer-kit",
      "source": "./plugins/reviewer-kit",
      "version": "0.2.0"
    }
  ]
}"#;

const INSTALL_CURSOR_REVIEWER_GOLDEN: &str = r#"{
  "author": {
    "email": "weaft@example.com",
    "name": "weaft"
  },
  "description": "Review helpers for pull requests.",
  "homepage": "https://example.com/weaft/reviewer-kit",
  "license": "MIT",
  "name": "reviewer-kit",
  "repository": "https://example.com/weaft/reviewer-kit.git",
  "version": "0.2.0"
}"#;

#[test]
fn one_plugin_package_and_index() {
    let fx = Fixture::new("solo-pkg", &["claude-code", "cursor", "codex"])
        .skill("solo", "s", "Skill body.\n")
        .agent("solo", "r", "Agent body.\n");

    fx.cmd("build").assert().success();
    let files = tree(&fx.out());
    for expected in [
        "claude-code/plugins/solo/.claude-plugin/plugin.json",
        "claude-code/plugins/solo/skills/s/SKILL.md",
        "claude-code/plugins/solo/agents/r.md",
        "cursor/plugins/solo/.cursor-plugin/plugin.json",
        "cursor/plugins/solo/rules/s.mdc",
        "cursor/plugins/solo/agents/r.md",
        "codex/plugins/solo/.codex-plugin/plugin.json",
        "codex/plugins/solo/skills/s/SKILL.md",
    ] {
        assert!(
            files.contains_key(expected),
            "missing `{expected}`; got: {:?}",
            files.keys().collect::<Vec<_>>()
        );
    }

    let codex_market = fs::read_to_string(fx.out().join("codex/.agents/plugins/marketplace.json"))
        .expect("codex marketplace.json");
    let expected_codex = r#"{
  "name": "test-market",
  "owner": {
    "name": "t"
  },
  "plugins": [
    {
      "description": "Plugin solo.",
      "name": "solo",
      "source": {
        "path": "./plugins/solo",
        "source": "local"
      },
      "version": "1.0.0"
    }
  ]
}"#;
    assert_eq!(codex_market, expected_codex);

    let claude_market =
        fs::read_to_string(fx.out().join("claude-code/.claude-plugin/marketplace.json"))
            .expect("claude marketplace.json");
    let expected_claude = r#"{
  "name": "test-market",
  "owner": {
    "name": "t"
  },
  "plugins": [
    {
      "description": "Plugin solo.",
      "name": "solo",
      "source": "./plugins/solo",
      "version": "1.0.0"
    }
  ]
}"#;
    assert_eq!(claude_market, expected_claude);
}

#[test]
fn agent_only_plugin_has_no_codex_package() {
    let fx = Fixture::new("agent-only-codex", &["codex"])
        .without_marketplace()
        .plugin_yaml("solo", "license: MIT\n")
        .agent("solo", "r", "R.\n");

    let out = fx.cmd("build").output().unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap().replace('\\', "/");
    assert!(out.status.success(), "build failed:\n{stderr}");
    assert!(!stderr.contains("error["), "unexpected error:\n{stderr}");

    assert!(!stderr.contains("WLP001"), "{stderr}");
    assert!(!stderr.contains("WLP005"), "{stderr}");
    assert!(!stderr.contains("WLP007"), "{stderr}");

    let files = tree(&fx.out());
    assert!(!files.contains_key("codex/.codex/agents/r.toml"));
    assert!(
        !files.keys().any(|p| p.starts_with("codex/plugins/")),
        "agent-only plugin must have no codex package dir: {:?}",
        files.keys().collect::<Vec<_>>()
    );
    assert!(
        !files.contains_key("codex/.agents/plugins/marketplace.json"),
        "agent-only plugin must write no marketplace index"
    );
}

#[test]
fn plugin_filter_writes_no_index_and_warns() {
    let out_dir = temp_out("filter-index");
    let build = weaft()
        .args(["build", "--manifest-path"])
        .arg(install_fixture())
        .arg("--out")
        .arg(&out_dir)
        .args(["--plugin", "greeter"])
        .output()
        .unwrap();
    let build_stderr = String::from_utf8(build.stderr).unwrap();
    assert!(build.status.success(), "build failed:\n{build_stderr}");

    let files = tree(&out_dir);
    assert!(
        !files.keys().any(|p| p.ends_with("marketplace.json")),
        "filtered build must write no marketplace.json; got: {:?}",
        files.keys().collect::<Vec<_>>()
    );
    for expected in [
        "claude-code/plugins/greeter/.claude-plugin/plugin.json",
        "cursor/plugins/greeter/.cursor-plugin/plugin.json",
        "codex/plugins/greeter/.codex-plugin/plugin.json",
    ] {
        assert!(files.contains_key(expected), "missing `{expected}`");
    }
    for absent in [
        "claude-code/plugins/reviewer-kit/.claude-plugin/plugin.json",
        "cursor/plugins/reviewer-kit/.cursor-plugin/plugin.json",
        "codex/plugins/reviewer-kit/.codex-plugin/plugin.json",
    ] {
        assert!(!files.contains_key(absent), "unexpected `{absent}`");
    }

    let lint = weaft()
        .args(["lint", "--manifest-path"])
        .arg(install_fixture())
        .args(["--plugin", "greeter"])
        .output()
        .unwrap();
    let lint_stderr = String::from_utf8(lint.stderr).unwrap();
    assert!(lint.status.success(), "lint failed:\n{lint_stderr}");

    for (label, stderr) in [("build", &build_stderr), ("lint", &lint_stderr)] {
        let skipped: Vec<&str> = stderr
            .lines()
            .filter(|l| l.starts_with("warning[WLP013 index-skipped]:"))
            .collect();
        assert_eq!(skipped.len(), 3, "{label}:\n{skipped:#?}\nfull:\n{stderr}");
        for host in ["claude-code", "cursor", "codex"] {
            assert_eq!(
                skipped
                    .iter()
                    .filter(|l| l.contains(&format!("`{host}`")))
                    .count(),
                1,
                "{label} missing index-skipped for {host}:\n{skipped:#?}"
            );
        }
    }
    drop(fs::remove_dir_all(&out_dir));
}

#[test]
fn install_fixture_hand_goldens() {
    let out_dir = temp_out("install-hand");
    weaft()
        .args(["build", "--manifest-path"])
        .arg(install_fixture())
        .arg("--out")
        .arg(&out_dir)
        .assert()
        .success();

    let files = tree(&out_dir);
    let actual_paths: Vec<&str> = files.keys().map(String::as_str).collect();
    assert_eq!(actual_paths, INSTALL_FIXTURE_PATHS);
    assert_eq!(
        files["codex/plugins/reviewer-kit/roles/code-reviewer.md"],
        b"Review the diff with high strictness. Report each finding with its file and line.\n"
    );

    let claude_market =
        fs::read_to_string(out_dir.join("claude-code/.claude-plugin/marketplace.json")).unwrap();
    assert_eq!(claude_market, INSTALL_CLAUDE_MARKETPLACE_GOLDEN);

    let cursor_manifest =
        fs::read_to_string(out_dir.join("cursor/plugins/reviewer-kit/.cursor-plugin/plugin.json"))
            .unwrap();
    assert_eq!(cursor_manifest, INSTALL_CURSOR_REVIEWER_GOLDEN);

    for path in [
        "claude-code/CLAUDE.md",
        "codex/AGENTS.md",
        "agents-md/AGENTS.md",
    ] {
        let text = fs::read_to_string(out_dir.join(path)).unwrap();
        assert!(
            text.contains("<!-- weaft:plugin reviewer-kit -->"),
            "{path} missing reviewer-kit fence:\n{text}"
        );
    }
    let agents_md = fs::read_to_string(out_dir.join("agents-md/AGENTS.md")).unwrap();
    let greeter_pos = agents_md
        .find("<!-- weaft:plugin greeter -->")
        .expect("greeter fence");
    let reviewer_pos = agents_md
        .find("<!-- weaft:plugin reviewer-kit -->")
        .expect("reviewer-kit fence");
    assert!(
        greeter_pos < reviewer_pos,
        "greeter group must precede reviewer-kit in agents-md/AGENTS.md"
    );

    drop(fs::remove_dir_all(&out_dir));
}

#[test]
fn install_fixture_build_warnings() {
    let out_dir = temp_out("install-build-warns");
    let out = weaft()
        .args(["build", "--manifest-path"])
        .arg(install_fixture())
        .arg("--out")
        .arg(&out_dir)
        .output()
        .unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap().replace('\\', "/");
    assert!(out.status.success(), "build failed:\n{stderr}");
    assert!(!stderr.contains("error["), "unexpected error:\n{stderr}");

    let mut actual: Vec<&str> = stderr
        .lines()
        .filter(|l| l.starts_with("warning["))
        .collect();
    actual.sort_unstable();

    let mut expected = vec![
        "warning[WLP001 outside-package]: settings `settings` from weaft.yaml is written outside every `claude-code` package, at `.claude/settings.json` (settings)",
        "warning[WLP001 outside-package]: [reviewer-kit] instruction `review-rules` of plugin `reviewer-kit` is written outside its `claude-code` package, at `CLAUDE.md` (review-rules)",
        "warning[WLP001 outside-package]: [reviewer-kit] instruction `review-rules` of plugin `reviewer-kit` is written outside its `codex` package, at `AGENTS.md` (review-rules)",
        "warning[WLC001 dropped]: [reviewer-kit] instruction `review-rules` skipped: host `cursor` cannot represent its kind (review-rules)",
        "warning[WLC001 dropped]: [reviewer-kit] instruction `review-rules` skipped: host `opencode` cannot represent its kind (review-rules)",
        "warning[WLC001 dropped]: settings `settings` skipped: host `cursor` cannot represent its kind (settings)",
        "warning[WLC001 dropped]: settings `settings` skipped: host `codex` cannot represent its kind (settings)",
        "warning[WLC001 dropped]: settings `settings` skipped: host `agents-md` cannot represent its kind (settings)",
        "warning[WLC001 dropped]: settings `settings` skipped: host `opencode` cannot represent its kind (settings)",
        "warning[WLC001 dropped]: [greeter] mcp_server `mcp` skipped: host `cursor` cannot represent its kind (mcp)",
        "warning[WLC001 dropped]: [greeter] mcp_server `mcp` skipped: host `codex` cannot represent its kind (mcp)",
        "warning[WLC001 dropped]: [greeter] mcp_server `mcp` skipped: host `agents-md` cannot represent its kind (mcp)",
        "warning[WLC001 dropped]: [greeter] mcp_server `mcp` skipped: host `opencode` cannot represent its kind (mcp)",
        "warning[WLC001 dropped]: [reviewer-kit] subagent `code-reviewer` skipped: host `agents-md` cannot represent its kind (code-reviewer)",
        "warning[WLP014 inline-assets]: [greeter] skill `greet` of plugin `greeter` is inlined into the `opencode` code plugin, which carries no assets; its `assets/` files are not shipped (greet)",
        "warning[WLC019 guard-not-enforced]: [reviewer-kit] `codex` cannot enforce the authored tool allowlist `tools` (code-reviewer → codex, plugins/reviewer-kit/agents/code-reviewer.md)",
        "warning[WLC019 guard-not-enforced]: [reviewer-kit] `cursor` cannot enforce the authored tool allowlist `tools` (code-reviewer → cursor, plugins/reviewer-kit/agents/code-reviewer.md)",
        "warning[WLC019 guard-not-enforced]: [reviewer-kit] `opencode` cannot enforce the authored tool allowlist `tools` (code-reviewer → opencode, plugins/reviewer-kit/agents/code-reviewer.md)",
    ];
    expected.sort_unstable();
    assert_eq!(actual, expected);
    drop(fs::remove_dir_all(&out_dir));
}

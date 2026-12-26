use super::*;

struct ErrorChannelCase {
    tag: &'static str,
    plugin_yaml: Option<&'static str>,
    drop_marketplace: bool,
    rule_prefix: &'static str,
    error_hosts: &'static [&'static str],
    expect_alpha_named: bool,
    withheld: &'static [&'static str],
    written: &'static [&'static str],
    expect_claude_asset: bool,
}

const ERROR_CHANNEL_CASES: &[ErrorChannelCase] = &[
    ErrorChannelCase {
        tag: "err-bad-version",
        plugin_yaml: Some("description: Plugin alpha.\nversion: 1.0\nauthor:\n  name: t\n"),
        drop_marketplace: false,
        rule_prefix: "error[WLP006 manifest-value]:",
        error_hosts: &["claude-code", "codex"],
        expect_alpha_named: true,
        withheld: &["claude-code", "codex"],
        written: &["agents-md"],
        expect_claude_asset: false,
    },
    ErrorChannelCase {
        tag: "err-bad-url",
        plugin_yaml: Some(
            "description: Plugin alpha.\nversion: 1.0.0\nauthor:\n  name: t\n\
             homepage: example.com\n",
        ),
        drop_marketplace: false,
        rule_prefix: "error[WLP006 manifest-value]:",
        error_hosts: &["claude-code", "codex"],
        expect_alpha_named: true,
        withheld: &["claude-code", "codex"],
        written: &["agents-md"],
        expect_claude_asset: false,
    },
    ErrorChannelCase {
        tag: "err-missing-codex-field",
        plugin_yaml: Some("version: 1.0.0\nauthor:\n  name: t\n"),
        drop_marketplace: false,
        rule_prefix: "error[WLP005 manifest-field]:",
        error_hosts: &["codex"],
        expect_alpha_named: true,
        withheld: &["codex"],
        written: &["claude-code", "agents-md"],
        expect_claude_asset: true,
    },
    ErrorChannelCase {
        tag: "err-missing-marketplace",
        plugin_yaml: None,
        drop_marketplace: true,
        rule_prefix: "error[WLP007 marketplace]:",
        error_hosts: &["claude-code", "codex"],
        expect_alpha_named: false,
        withheld: &["claude-code", "codex"],
        written: &["agents-md"],
        expect_claude_asset: false,
    },
];

fn assert_error_channel_case(case: &ErrorChannelCase) {
    let mut fx = Fixture::new(case.tag, &["claude-code", "codex", "agents-md"])
        .skill("alpha", "s", "S.\n")
        .asset("alpha", "note.txt", "note\n");
    if case.drop_marketplace {
        fx = fx.without_marketplace();
    }
    if let Some(yaml) = case.plugin_yaml {
        fx = fx.plugin_yaml("alpha", yaml);
    }

    assert_error_channel_build(&fx, case);

    let lint = fx.cmd("lint").output().unwrap();
    let lint_stderr = String::from_utf8(lint.stderr).unwrap();
    assert_eq!(
        lint.status.code(),
        Some(1),
        "{}: lint:\n{lint_stderr}",
        case.tag
    );
    assert!(
        lint_stderr.lines().any(|l| l.starts_with(case.rule_prefix)),
        "{}: lint missing `{}`:\n{lint_stderr}",
        case.tag,
        case.rule_prefix
    );

    let preview = fx
        .cmd("preview")
        .args(["--target", "codex"])
        .output()
        .unwrap();
    let preview_stderr = String::from_utf8(preview.stderr).unwrap();
    let preview_stdout = String::from_utf8(preview.stdout).unwrap();
    assert_eq!(
        preview.status.code(),
        Some(1),
        "{}: preview:\n{preview_stderr}",
        case.tag
    );
    assert!(
        preview_stderr
            .lines()
            .any(|l| l.starts_with(case.rule_prefix)),
        "{}: preview missing `{}`:\n{preview_stderr}",
        case.tag,
        case.rule_prefix
    );
    assert!(
        preview_stdout.is_empty(),
        "{}: preview stdout must be empty on withheld host; got:\n{preview_stdout}",
        case.tag
    );
}

fn assert_error_channel_build(fx: &Fixture, case: &ErrorChannelCase) {
    let build = fx.cmd("build").output().unwrap();
    let build_stderr = String::from_utf8(build.stderr).unwrap();
    assert_eq!(
        build.status.code(),
        Some(1),
        "{}: build must exit 1:\n{build_stderr}",
        case.tag
    );
    let matching_lines: Vec<&str> = build_stderr
        .lines()
        .filter(|l| l.starts_with(case.rule_prefix))
        .collect();
    for host in case.error_hosts {
        assert_eq!(
            matching_lines
                .iter()
                .filter(|l| l.contains(host) && (!case.expect_alpha_named || l.contains("alpha")))
                .count(),
            1,
            "{}: expected one `{}` line for `{host}`; got:\n{build_stderr}",
            case.tag,
            case.rule_prefix
        );
    }
    for host in case.withheld {
        assert!(
            !fx.out().join(host).exists(),
            "{}: withheld host `{host}` must not exist",
            case.tag
        );
    }
    for host in case.written {
        assert!(
            fx.out().join(host).is_dir(),
            "{}: clean host `{host}` must still be written",
            case.tag
        );
    }
    if case.expect_claude_asset {
        assert!(
            fx.out()
                .join("claude-code/plugins/alpha/skills/s/note.txt")
                .is_file(),
            "{}: claude-code asset must be written",
            case.tag
        );
    }
}

#[test]
fn install_fixture_lint_warnings() {
    let out = weaft()
        .args(["lint", "--manifest-path"])
        .arg(install_fixture())
        .output()
        .unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap().replace('\\', "/");
    assert!(out.status.success(), "lint failed:\n{stderr}");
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
        "warning[WLC001 dropped]: [reviewer-kit] instruction `review-rules` targets `cursor`, which cannot represent its kind; it will be skipped (review-rules)",
        "warning[WLC001 dropped]: [reviewer-kit] instruction `review-rules` targets `opencode`, which cannot represent its kind; it will be skipped (review-rules)",
        "warning[WLC001 dropped]: settings `settings` targets `cursor`, which cannot represent its kind; it will be skipped (settings)",
        "warning[WLC001 dropped]: settings `settings` targets `codex`, which cannot represent its kind; it will be skipped (settings)",
        "warning[WLC001 dropped]: settings `settings` targets `agents-md`, which cannot represent its kind; it will be skipped (settings)",
        "warning[WLC001 dropped]: settings `settings` targets `opencode`, which cannot represent its kind; it will be skipped (settings)",
        "warning[WLC001 dropped]: [greeter] mcp_server `mcp` targets `cursor`, which cannot represent its kind; it will be skipped (mcp)",
        "warning[WLC001 dropped]: [greeter] mcp_server `mcp` targets `codex`, which cannot represent its kind; it will be skipped (mcp)",
        "warning[WLC001 dropped]: [greeter] mcp_server `mcp` targets `agents-md`, which cannot represent its kind; it will be skipped (mcp)",
        "warning[WLC001 dropped]: [greeter] mcp_server `mcp` targets `opencode`, which cannot represent its kind; it will be skipped (mcp)",
        "warning[WLC001 dropped]: [reviewer-kit] subagent `code-reviewer` targets `agents-md`, which cannot represent its kind; it will be skipped (code-reviewer)",
        "warning[WLP014 inline-assets]: [greeter] skill `greet` of plugin `greeter` is inlined into the `opencode` code plugin, which carries no assets; its `assets/` files are not shipped (greet)",
        "warning[WLC003 field-not-represented]: [reviewer-kit] weaft does not emit the authored `tools` field for `cursor` (code-reviewer)",
        "warning[WLC003 field-not-represented]: [reviewer-kit] weaft does not emit the authored `tools` field for `codex` (code-reviewer)",
        "warning[WLC003 field-not-represented]: [reviewer-kit] weaft does not emit the authored `model` field for `codex` (code-reviewer)",
        "warning[WLC003 field-not-represented]: [reviewer-kit] weaft does not emit the authored `description` field for `codex` (code-reviewer)",
        "warning[WLC003 field-not-represented]: [reviewer-kit] weaft does not emit the authored `tools` field for `opencode` (code-reviewer)",
        "warning[WLC019 guard-not-enforced]: [reviewer-kit] `codex` cannot enforce the authored tool allowlist `tools` (code-reviewer → codex, plugins/reviewer-kit/agents/code-reviewer.md)",
        "warning[WLC019 guard-not-enforced]: [reviewer-kit] `cursor` cannot enforce the authored tool allowlist `tools` (code-reviewer → cursor, plugins/reviewer-kit/agents/code-reviewer.md)",
        "warning[WLC019 guard-not-enforced]: [reviewer-kit] `opencode` cannot enforce the authored tool allowlist `tools` (code-reviewer → opencode, plugins/reviewer-kit/agents/code-reviewer.md)",
    ];
    expected.sort_unstable();
    assert_eq!(actual, expected);
}

#[test]
fn install_fixture_dist_golden() {
    use std::fmt::Write as _;

    let out_dir = temp_out("install-snap");
    weaft()
        .args(["build", "--manifest-path"])
        .arg(install_fixture())
        .arg("--out")
        .arg(&out_dir)
        .assert()
        .success();

    let files = tree(&out_dir);
    let mut rendered = String::new();
    rendered.push_str("# files\n");
    for path in files.keys() {
        let _ = writeln!(rendered, "{path}");
    }
    for (path, bytes) in &files {
        let _ = writeln!(rendered, "\n=== {path} ===");
        if Path::new(path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
        {
            let _ = writeln!(rendered, "<asset: {} bytes>", bytes.len());
        } else {
            let text = std::str::from_utf8(bytes).expect("text file");
            rendered.push_str(text);
            if !text.ends_with('\n') {
                rendered.push_str("\n<no trailing newline>\n");
            }
        }
    }
    insta::assert_snapshot!("install_fixture_dist", rendered);
    drop(fs::remove_dir_all(&out_dir));
}

#[test]
fn collection_build_sourcemap_maps_plugins_and_generated_files() {
    use weaft_hosts::sourcemap::{SourceMap, SourceMapFile, fnv1a64_hex, sidecar_path};
    fn find_entry<'a>(map: &'a SourceMap, path: &str) -> &'a SourceMapFile {
        map.files
            .iter()
            .find(|f| f.path == path)
            .unwrap_or_else(|| panic!("missing `{path}` in sourcemap"))
    }

    let out_dir = temp_out("install-sourcemap");
    weaft()
        .args(["build", "--sourcemap", "--manifest-path"])
        .arg(install_fixture())
        .arg("--out")
        .arg(&out_dir)
        .assert()
        .success();

    let claude_json = fs::read_to_string(sidecar_path(&out_dir, "claude-code")).unwrap();
    let claude_map = SourceMap::from_json(&claude_json).unwrap();

    for generated in [
        ".claude-plugin/marketplace.json",
        "plugins/greeter/.claude-plugin/plugin.json",
        "plugins/reviewer-kit/.claude-plugin/plugin.json",
    ] {
        let entry = claude_map
            .files
            .iter()
            .find(|f| f.path == generated)
            .unwrap_or_else(|| panic!("missing `{generated}` in claude sourcemap"));
        assert!(
            entry.sources.is_empty(),
            "generated `{generated}` must have sources: []; got: {:?}",
            entry.sources
        );
        let bytes = fs::read(out_dir.join("claude-code").join(generated)).unwrap();
        assert_eq!(entry.fnv1a64, fnv1a64_hex(&bytes));
    }

    let greet = find_entry(&claude_map, "plugins/greeter/skills/greet/SKILL.md");
    assert_eq!(greet.sources.len(), 1);
    assert_eq!(greet.sources[0].artifact, "greet");
    assert_eq!(
        greet.sources[0].source_path,
        "plugins/greeter/skills/greet/SKILL.md"
    );
    let reviewer = find_entry(&claude_map, "plugins/reviewer-kit/agents/code-reviewer.md");
    assert_eq!(reviewer.sources.len(), 1);
    assert_eq!(
        reviewer.sources[0].source_path,
        "plugins/reviewer-kit/agents/code-reviewer.md"
    );

    let opencode_map =
        SourceMap::from_json(&fs::read_to_string(sidecar_path(&out_dir, "opencode")).unwrap())
            .unwrap();
    for generated in ["plugins/greeter/index.ts", "plugins/reviewer-kit/index.ts"] {
        let entry = find_entry(&opencode_map, generated);
        let bytes = fs::read(out_dir.join("opencode").join(generated)).unwrap();
        assert_eq!(entry.fnv1a64, fnv1a64_hex(&bytes));
    }
    drop(fs::remove_dir_all(&out_dir));
}

#[test]
fn metadata_errors_block_host_in_every_command() {
    for case in ERROR_CHANNEL_CASES {
        assert_error_channel_case(case);
    }
}

#[test]
fn non_kebab_plugin_fails_every_command() {
    for (tag, name) in [
        ("bad-name-under", "my_tools"),
        ("bad-name-dot", "my.tools"),
        ("bad-name-claude", "claude-tools"),
    ] {
        let fx = Fixture::new(tag, &["claude-code"]).file(
            &format!("plugins/{name}/skills/s.md"),
            "---\nname: s\ndescription: Skill s.\n---\nBody.\n",
        );
        for sub in ["build", "lint", "preview"] {
            fx.cmd(sub)
                .assert()
                .code(1)
                .stderr(predicate::str::contains("weaft::plugin::name"));
        }
        assert!(!fx.out().exists(), "{name}: build must not create out dir");
    }
}

#[test]
fn same_stem_skill_forms_fail_collection_build() {
    let fx = Fixture::new("dup-stem", &["claude-code"])
        .file(
            "plugins/alpha/skills/x.md",
            "---\nname: x\ndescription: Flat skill x.\n---\nFlat.\n",
        )
        .skill("alpha", "x", "Dir.\n");

    let build = fx.cmd("build").output().unwrap();
    let build_stderr = String::from_utf8(build.stderr).unwrap();
    assert_eq!(build.status.code(), Some(1), "build:\n{build_stderr}");
    assert!(
        build_stderr.lines().any(|l| {
            l.starts_with("error[WLP015 duplicate]:")
                && l.contains("skills/x.md")
                && l.contains("skills/x/SKILL.md")
        }),
        "build missing WLP015 duplicate for skills/x.md and skills/x/SKILL.md:\n{build_stderr}"
    );
    assert!(!fx.out().exists(), "build must not create out dir");

    let lint = fx.cmd("lint").output().unwrap();
    let lint_stderr = String::from_utf8(lint.stderr).unwrap();
    assert_eq!(lint.status.code(), Some(1), "lint:\n{lint_stderr}");
    let dup_lines: Vec<&str> = lint_stderr
        .lines()
        .filter(|l| l.starts_with("error[WLP015 duplicate]:"))
        .collect();
    assert_eq!(dup_lines.len(), 1, "lint:\n{lint_stderr}");
    assert!(
        !lint_stderr.contains("WLX002") && !lint_stderr.contains("duplicate-skill"),
        "collection must not emit duplicate-skill:\n{lint_stderr}"
    );

    let preview = fx.cmd("preview").output().unwrap();
    let preview_stderr = String::from_utf8(preview.stderr).unwrap();
    assert_eq!(preview.status.code(), Some(1), "preview:\n{preview_stderr}");
    assert!(preview.stdout.is_empty(), "preview stdout must be empty");
}

#[test]
fn same_name_distinct_files_fail_collection_build() {
    let fx = Fixture::new("dup-name", &["claude-code"])
        .file(
            "plugins/alpha/skills/a.md",
            "---\nname: x\ndescription: Skill a.\n---\nA.\n",
        )
        .skill("alpha", "x", "X.\n");

    let build = fx.cmd("build").output().unwrap();
    let build_stderr = String::from_utf8(build.stderr).unwrap();
    assert_eq!(build.status.code(), Some(1), "build:\n{build_stderr}");
    assert!(
        build_stderr.lines().any(|l| {
            l.starts_with("error[WLP015 duplicate]:") && l.contains("declares skill `x` twice")
        }),
        "build missing WLP015 duplicate:\n{build_stderr}"
    );
    assert!(!fx.out().exists(), "build must not create out dir");

    for sub in ["preview", "lint"] {
        let res = fx.cmd(sub).output().unwrap();
        let stderr = String::from_utf8(res.stderr).unwrap();
        assert_eq!(res.status.code(), Some(1), "{sub}:\n{stderr}");
        assert!(
            stderr.lines().any(|l| {
                l.starts_with("error[WLP015 duplicate]:") && l.contains("declares skill `x` twice")
            }),
            "{sub} missing WLP015 duplicate:\n{stderr}"
        );
    }
}

#[test]
fn lint_config_applies_to_dry_run_index_skipped() {
    let fx = Fixture::new("lint-cfg-wlp013", &["claude-code"])
        .manifest_extra("lint:\n  rules:\n    WLP013: off\n")
        .skill("alpha", "a", "A.\n")
        .skill("beta", "b", "B.\n");

    let out = fx.cmd("lint").args(["--plugin", "alpha"]).output().unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap().replace('\\', "/");
    assert!(out.status.success(), "lint failed:\n{stderr}");
    assert!(
        !stderr.contains("WLP013"),
        "lint.rules WLP013: off must silence index-skipped:\n{stderr}"
    );

    let unmuted = Fixture::new("lint-cfg-wlp013-baseline", &["claude-code"])
        .skill("alpha", "a", "A.\n")
        .skill("beta", "b", "B.\n");
    let out = unmuted
        .cmd("lint")
        .args(["--plugin", "alpha"])
        .output()
        .unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap().replace('\\', "/");
    assert!(out.status.success(), "lint failed:\n{stderr}");
    assert!(
        stderr.contains("warning[WLP013 "),
        "without the config WLP013 must fire:\n{stderr}"
    );
}

//! Portable Agent Skills checks through the standalone linter.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support::Project;

use serde_json::Value;

const CONFIG: &str = "weaft-lint.toml";

const CLAUDE_SKILL: &str = ".claude/skills/review/SKILL.md";

const PORTABLE: &[&str] = &["--profile", "portable"];

const EXTRA_KEY: &str = "---\nname: review\ndescription: Reviews files\n'argument-hint': path\n---\nReview the files.\n";

/// Create a checkout so the tests exercise ordinary repository discovery.
fn repo() -> Project {
    let tree = Project::new();
    tree.git_dir(".");
    tree
}

/// Observe findings through the public JSON output.
fn lint(tree: &Project, args: &[&str], code: i32) -> Value {
    let result = tree
        .cmd()
        .args(["--format", "json"])
        .args(args)
        .assert()
        .code(code);
    serde_json::from_slice(&result.get_output().stdout).unwrap()
}

/// Require exactly one match for the given diagnostic.
fn finding<'a>(scan: &'a Value, rule: &str, path: &str) -> &'a Value {
    let matches: Vec<_> = scan["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["rule"] == rule && item["path"] == path)
        .collect();
    let [item] = matches.as_slice() else {
        panic!("expected one {rule} at {path}, got {scan}");
    };
    item
}

/// Isolate profile findings from findings that depend on host selection.
fn portable_findings(scan: &Value) -> Vec<&Value> {
    scan["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["rule"].as_str().unwrap().starts_with("WLA"))
        .collect()
}

/// Portable findings identify the authored key without attributing it to a host.
fn assert_location(item: &Value, severity: &str, line: u64) {
    assert_eq!(item["severity"], severity);
    assert_eq!(item["line"], line);
    assert!(item.get("column").is_none());
    assert!(item.get("host").is_none());
}

#[test]
fn portable_can_be_selected_in_config_or_with_repeatable_cli_flags() {
    let tree = repo();
    tree.file(CLAUDE_SKILL, EXTRA_KEY);
    tree.file(CONFIG, "version = 1\nhosts = [\"claude-code\"]\n");
    let native = lint(&tree, &[], 0);
    assert_eq!(native["findings"], serde_json::json!([]));
    assert_eq!(native["files_checked"][0]["path"], CLAUDE_SKILL);

    let cli = lint(&tree, PORTABLE, 1);
    let unknown = finding(&cli, "WLA001", CLAUDE_SKILL);
    assert_location(unknown, "error", 4);
    assert!(
        unknown["message"]
            .as_str()
            .unwrap()
            .contains("argument-hint")
    );

    let repeated = ["--profile", "portable", "--profile", "portable"];
    assert_eq!(lint(&tree, &repeated, 1), cli);
    tree.file(
        CONFIG,
        "version = 1\nhosts = [\"claude-code\"]\nprofiles = [\"portable\"]\n",
    );
    assert_eq!(lint(&tree, &[], 1), cli);
    assert_eq!(lint(&tree, &repeated, 1), cli);
}

#[test]
fn unknown_profiles_fail_even_alongside_valid_profiles() {
    let tree = repo();
    tree.file(CLAUDE_SKILL, EXTRA_KEY);
    for args in [
        &["--profile", "nope"][..],
        &["--profile", "portable", "--profile", "nope"][..],
    ] {
        tree.cmd()
            .args(args)
            .assert()
            .code(2)
            .stderr("weaft-lint: --profile: unknown profile `nope`\n");
    }
    for profiles in [r#"["nope"]"#, r#"["portable", "nope"]"#] {
        tree.file(CONFIG, format!("version = 1\nprofiles = {profiles}\n"));
        tree.cmd()
            .assert()
            .code(2)
            .stderr("weaft-lint: weaft-lint.toml: unknown profile `nope`\n");
    }
}

#[test]
fn directory_mismatch_is_a_portable_warning_and_escalates_in_strict_mode() {
    let tree = repo();
    tree.file(
        CLAUDE_SKILL,
        "---\nname: audit\ndescription: Reviews files\n---\nReview the files.\n",
    );
    assert_eq!(lint(&tree, &[], 0)["findings"], serde_json::json!([]));
    let portable = lint(&tree, PORTABLE, 0);
    assert_location(finding(&portable, "WLA004", CLAUDE_SKILL), "warning", 2);

    let strict = lint(&tree, &["--profile", "portable", "--strict"], 1);
    assert_location(finding(&strict, "WLA004", CLAUDE_SKILL), "error", 2);
}

#[test]
fn directory_matching_uses_the_installed_parent_above_scan_root() {
    let tree = repo();
    tree.file(
        CLAUDE_SKILL,
        "---\nname: review\ndescription: Reviews files\n---\nReview the files.\n",
    );
    tree.dir(".claude/skills/review/scripts");

    for input in ["../SKILL.md", ".."] {
        let result = tree
            .cmd()
            .current_dir(tree.path().join(".claude/skills/review/scripts"))
            .args(["--root", ".", "--format", "json", "--strict", input])
            .args(PORTABLE)
            .assert()
            .success();
        let scan: Value = serde_json::from_slice(&result.get_output().stdout).unwrap();
        assert_eq!(scan["files_checked"][0]["path"], "../SKILL.md");
        assert_eq!(scan["files_checked"][0]["kind"], "claude-skill");
        assert!(portable_findings(&scan).is_empty(), "{scan}");
    }
}

#[test]
fn schema_and_portable_rule_selectors_have_independent_scope() {
    let tree = repo();
    tree.file(CLAUDE_SKILL, EXTRA_KEY);
    tree.file(CONFIG, "version = 1\n[rules]\nWLS = \"off\"\n");
    let active = lint(&tree, PORTABLE, 1);
    assert_location(finding(&active, "WLA001", CLAUDE_SKILL), "error", 4);

    tree.file(CONFIG, "version = 1\n[rules]\nWLA = \"off\"\n");
    assert_eq!(lint(&tree, PORTABLE, 0)["findings"], serde_json::json!([]));
}

#[test]
fn portable_checks_all_discovered_skill_kinds_without_a_selected_host() {
    let tree = repo();
    tree.file(CONFIG, "version = 1\nhosts = []\n");
    let skills = [
        CLAUDE_SKILL,
        ".opencode/skills/review/SKILL.md",
        ".agents/skills/review/SKILL.md",
    ];
    let command = ".claude/commands/review.md";
    let malformed = ".claude/skills/malformed/SKILL.md";
    for path in skills.into_iter().chain([command]) {
        tree.file(path, EXTRA_KEY);
    }
    tree.file(
        malformed,
        "---\nunknown-key: @broken\n---\nReview the files.\n",
    );

    let scan = lint(&tree, PORTABLE, 1);
    for path in skills {
        assert_location(finding(&scan, "WLA001", path), "error", 4);
    }
    let parse = finding(&scan, "WLA007", malformed);
    assert_eq!(parse["line"], 2);
    assert_eq!(portable_findings(&scan).len(), skills.len() + 1, "{scan}");
    let files = scan["files_checked"].as_array().unwrap();
    assert!(files.iter().any(|file| file["path"] == command));
    assert!(files.iter().any(|file| file["path"] == malformed));

    tree.file(CONFIG, "version = 1\nhosts = [\"claude-code\"]\n");
    let with_claude = lint(&tree, PORTABLE, 1);
    assert_eq!(portable_findings(&with_claude), portable_findings(&scan));
}

#[test]
fn malformed_yaml_fails_portable_even_when_native_schema_is_disabled() {
    let tree = repo();
    tree.file(
        CLAUDE_SKILL,
        "---\nname: review\ndescription: @broken\n---\nReview the files.\n",
    );
    tree.file(CONFIG, "version = 1\nhosts = [\"claude-code\"]\n");
    let native = lint(&tree, &[], 0);
    let native_parse = finding(&native, "WLS004", CLAUDE_SKILL);
    assert_eq!(native_parse["severity"], "warning");
    assert!(portable_findings(&native).is_empty());

    tree.file(CONFIG, "version = 1\nhosts = []\n[rules]\nWLS = \"off\"\n");
    let portable = lint(&tree, PORTABLE, 1);
    let parse = finding(&portable, "WLA007", CLAUDE_SKILL);
    assert_eq!(portable["findings"].as_array().unwrap().len(), 1);
    assert_eq!(parse["severity"], "error");
    assert_eq!(parse["line"], 3);
    assert_eq!(parse["column"], 14);
    assert!(parse.get("host").is_none());

    tree.file(
        CONFIG,
        "version = 1\nhosts = [\"claude-code\"]\n[rules]\nWLA = \"off\"\n",
    );
    assert_eq!(lint(&tree, PORTABLE, 0), native);
}

#[test]
fn portable_accepts_all_six_spec_keys() {
    let tree = repo();
    let path = ".agents/skills/review-2/SKILL.md";
    tree.file(
        path,
        "---\nname: review-2\ndescription: Reviews files\nlicense: MIT\ncompatibility: Requires Git\nmetadata:\n  author: team\nallowed-tools: Read\n---\nReview files.\n",
    );
    let scan = lint(&tree, PORTABLE, 0);
    assert_eq!(scan["findings"], serde_json::json!([]));
    assert_eq!(scan["files_checked"][0]["path"], path);
}

#[test]
fn required_keys_are_checked_with_and_without_frontmatter() {
    let tree = repo();
    for (contents, missing) in [
        (
            "---\nname: review\n---\nReview files.\n",
            &["description"][..],
        ),
        (
            "---\ndescription: Reviews files\n---\nReview files.\n",
            &["name"][..],
        ),
        ("Review files.\n", &["name", "description"][..]),
    ] {
        tree.file(CLAUDE_SKILL, contents);
        let scan = lint(&tree, PORTABLE, 1);
        let items = scan["findings"].as_array().unwrap();
        assert!(
            items.iter().all(|item| {
                item["path"] == CLAUDE_SKILL
                    && item["rule"] == "WLA002"
                    && item["severity"] == "error"
            }),
            "{scan}"
        );
        let mut messages: Vec<_> = items
            .iter()
            .map(|item| item["message"].as_str().unwrap())
            .collect();
        messages.sort_unstable();
        let mut expected: Vec<_> = missing
            .iter()
            .map(|key| format!("Portable skills require a `{key}` frontmatter key."))
            .collect();
        expected.sort_unstable();
        assert_eq!(messages, expected, "{scan}");
    }
}

#[test]
fn name_format_covers_ascii_length_and_hyphens_with_an_nfkc_caveat() {
    let tree = repo();
    let limit = "a".repeat(64);
    let path = format!(".agents/skills/{limit}/SKILL.md");
    tree.file(
        &path,
        format!("---\nname: {limit}\ndescription: Reviews files\n---\nReview files.\n"),
    );
    assert_eq!(lint(&tree, PORTABLE, 0)["findings"], serde_json::json!([]));
    let too_long = "a".repeat(65);
    for name in [
        too_long.as_str(),
        "",
        "-review",
        "review-",
        "re--view",
        "Review",
        "ｒeview",
    ] {
        tree.file(
            &path,
            format!("---\nname: '{name}'\ndescription: Reviews files\n---\nReview files.\n"),
        );
        let scan = lint(&tree, PORTABLE, 0);
        let format = finding(&scan, "WLA003", &path);
        assert_location(format, "warning", 2);
        if name == "ｒeview" {
            assert!(format["help"].as_str().unwrap().contains("NFKC"));
        }
    }
}

#[test]
fn portable_description_warns_for_undocumented_value_cases() {
    let tree = repo();
    for value in ["'   '", "null", "123", "true", "[review]", "{task: review}"] {
        tree.file(
            CLAUDE_SKILL,
            format!("---\nname: review\ndescription: {value}\n---\nReview the files.\n"),
        );
        let scan = lint(&tree, PORTABLE, 0);
        let description = finding(&scan, "WLA005", CLAUDE_SKILL);
        assert_location(description, "warning", 3);
        assert!(
            description["help"]
                .as_str()
                .unwrap()
                .starts_with("Recommendation.")
        );
        assert_eq!(portable_findings(&scan).len(), 1, "{value}: {scan}");
    }
}

#[test]
fn description_and_compatibility_limits_count_characters() {
    let tree = repo();
    for (description_len, compatibility_len) in
        [(1, 0), (1, 501), (1024, 500), (0, 500), (1025, 501)]
    {
        let description = "é".repeat(description_len);
        let compatibility = "é".repeat(compatibility_len);
        tree.file(
            CLAUDE_SKILL,
            format!(
                "---\nname: review\n'description': '{description}'\ncompatibility: '{compatibility}'\n---\nReview files.\n"
            ),
        );
        let description_invalid = !(1..=1024).contains(&description_len);
        let scan = lint(&tree, PORTABLE, i32::from(description_invalid));
        if description_invalid {
            assert_location(finding(&scan, "WLA005", CLAUDE_SKILL), "error", 3);
        }
        if compatibility_len > 500 {
            assert_location(finding(&scan, "WLA006", CLAUDE_SKILL), "warning", 4);
        }
        assert_eq!(
            scan["findings"].as_array().unwrap().len(),
            usize::from(description_invalid) + usize::from(compatibility_len > 500),
            "{scan}"
        );
    }
}

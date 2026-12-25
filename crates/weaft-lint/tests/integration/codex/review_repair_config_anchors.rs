use super::*;

#[test]
fn review_repair_targeted_config_only_directory_returns_normal_overflow_json() {
    let tree = codex_repo();
    tree.file("AGENTS.md", "Too large");
    tree.file("sub/.codex/config.toml", "project_doc_max_bytes = 4\n");

    let scan = lint(&tree, &["sub"], 1);

    let error = finding(&scan, CHAIN, "sub/.codex/config.toml", "error");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("truncated `AGENTS.md`")
    );
    assert!(scan["files_checked"].is_array());
    assert!(scan.get("error").is_none());

    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[ignore]\n\"sub/.codex/config.toml\" = [\"WLB004\"]\n"),
    );
    let suppressed = lint(&tree, &["sub"], 0);
    assert!(findings(&suppressed, CHAIN).is_empty());
}

#[test]
fn review_repair_strict_does_not_escalate_pre_fatal_empty_scan_notices() {
    let tree = codex_repo();
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_max_bytes = 0\n"),
    );
    tree.file(".codex/config.toml", "project_doc_max_bytes = [\n");

    tree.cmd()
        .arg("--strict")
        .assert()
        .code(2)
        .stdout(predicate::str::contains(
            "warning[WLS005 codex-config-invalid]",
        ))
        .stderr(predicate::str::contains("no files found"));

    let fatal = lint(&tree, &["--strict"], 2);
    assert!(fatal.get("error").is_some());
    assert!(fatal.get("findings").is_none());

    let allowed = lint(&tree, &["--strict", "--allow-empty"], 1);
    finding(&allowed, INVALID_CONFIG, ".codex/config.toml", "error");
    assert!(paths(&allowed).is_empty());
}

#[test]
fn review_repair_regular_dot_codex_does_not_create_a_config_endpoint() {
    let tree = codex_repo();
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_max_bytes = 4\n"),
    );
    tree.file("AGENTS.md", "Too large");
    tree.file("sub/.codex", "A regular file");

    let scan = lint(&tree, &[], 1);
    assert!(findings(&scan, INVALID_CONFIG).is_empty());
    finding(&scan, CHAIN, "AGENTS.md", "error");
}

#[cfg(unix)]
#[test]
fn review_repair_config_metadata_failure_warns_without_adding_an_overflow_anchor() {
    let tree = codex_repo();
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_max_bytes = 4\n"),
    );
    tree.file("AGENTS.md", "Too large");

    let missing = lint(&tree, &[], 1);
    assert!(findings(&missing, INVALID_CONFIG).is_empty());
    finding(&missing, CHAIN, "AGENTS.md", "error");

    let config = "sub/.codex/config.toml";
    tree.symlink(config, config);
    let metadata_error = fs::metadata(tree.path().join(config)).unwrap_err();
    let unreadable = lint(&tree, &[], 1);

    let warning = finding(&unreadable, INVALID_CONFIG, config, "warning");
    assert!(
        warning["message"]
            .as_str()
            .unwrap()
            .contains(&metadata_error.to_string())
    );
    finding(&unreadable, CHAIN, "AGENTS.md", "error");
}

#[cfg(target_os = "linux")]
#[test]
fn review_repair_config_read_failure_warns_and_uses_next_layer() {
    let tree = codex_repo();
    tree.file(
        "weaft-lint.toml",
        format!("{CODEX}[codex]\nproject_doc_max_bytes = 4\n"),
    );
    tree.file("AGENTS.md", "Too large");
    // Linux exposes this as a regular file, but reading it at offset zero fails.
    tree.symlink(".codex/config.toml", "/proc/self/mem");
    let config = tree.path().join(".codex/config.toml");
    assert!(fs::metadata(&config).unwrap().is_file());
    let read_error = fs::read(&config).unwrap_err();

    let scan = lint(&tree, &[], 1);

    let warning = finding(&scan, INVALID_CONFIG, ".codex/config.toml", "warning");
    assert!(
        warning["message"]
            .as_str()
            .unwrap()
            .contains(&read_error.to_string())
    );
    finding(&scan, CHAIN, "AGENTS.md", "error");
}

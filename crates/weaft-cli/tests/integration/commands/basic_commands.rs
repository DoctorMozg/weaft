use super::*;

/// Assert an emitted config-singleton JSON file is a well-formed, non-empty object that carries
/// every `must_contain` substring. The structural checks (object braces, balanced + non-empty)
/// guard well-formedness without pulling a JSON parser into dev-deps; the substring checks pin
/// that the declared singleton content actually reached the file rather than being dropped to `{}`.
fn assert_json_singleton(path: &std::path::Path, must_contain: &[&str]) {
    let text =
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
    let trimmed = text.trim();
    assert!(
        trimmed.starts_with('{') && trimmed.ends_with('}'),
        "{} must be a JSON object document; got:\n{text}",
        path.display(),
    );
    assert_eq!(
        trimmed.matches('{').count(),
        trimmed.matches('}').count(),
        "{} must have balanced JSON braces; got:\n{text}",
        path.display(),
    );
    assert_ne!(
        trimmed,
        "{}",
        "{} must carry the declared singleton content, not an empty object",
        path.display(),
    );
    for needle in must_contain {
        assert!(
            text.contains(needle),
            "{} must contain {needle:?}; got:\n{text}",
            path.display(),
        );
    }
}

fn assert_quickstart_embedded_warnings(stderr: &str) {
    let broad_grants: Vec<_> = stderr
        .lines()
        .filter(|line| line.starts_with("warning[WLC014 unscoped-bash-grant]:"))
        .collect();
    assert_eq!(broad_grants.len(), 2, "{stderr}");
    for artifact in ["code-reviewer", "safe-deleter"] {
        assert!(
            broad_grants.iter().any(|line| line.contains(artifact)),
            "{stderr}"
        );
    }
    assert!(
        stderr.lines().any(|line| {
            line.starts_with("warning[WLS008 invalid-enum-value]:") && line.contains("safe-deleter")
        }),
        "{stderr}"
    );
}

/// The quickstart's MCP entries aggregate into one artifact, and Claude Code drops none.
fn assert_quickstart_drops(stderr: &str) {
    let dropped: Vec<_> = stderr
        .lines()
        .filter(|line| line.starts_with("warning[WLC001 dropped]:"))
        .collect();
    assert_eq!(
        dropped.len(),
        6,
        "expected exactly six drop warnings:\n{stderr}"
    );
    for (artifact, host) in [
        ("overview", "cursor"),
        ("mcp", "cursor"),
        ("settings", "cursor"),
        ("code-reviewer", "agents-md"),
        ("mcp", "agents-md"),
        ("settings", "agents-md"),
    ] {
        assert!(
            dropped
                .iter()
                .any(|line| line.contains(artifact) && line.contains(host)),
            "expected a drop warning naming `{artifact}` and `{host}`:\n{stderr}",
        );
    }
}

fn count_files(dir: &std::path::Path) -> usize {
    fn walk(dir: &std::path::Path, count: &mut usize) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, count);
            } else {
                *count += 1;
            }
        }
    }
    let mut count = 0;
    walk(dir, &mut count);
    count
}

#[test]
fn targets_lists_hosts() {
    weaft()
        .arg("targets")
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "ID           NAME                 SUBAGENTS   ASSETS   TOOLS    ASK           BUDGET\n",
        ))
        .stdout(predicate::str::contains("\nclaude-code  Claude Code          yes (Task)  yes      yes      structured    8000\n"))
        .stdout(predicate::str::contains("\ncursor       Cursor               yes (Agent) no       no       non-blocking  6000\n"))
        .stdout(predicate::str::contains("\nagents-md    AGENTS.md (generic)"))
        .stdout(predicate::str::contains("\nopencode     opencode"))
        .stdout(predicate::str::contains("\ncodex        OpenAI Codex"))
        .stdout(predicate::str::contains("\nantigravity  Antigravity"))
        .stdout(predicate::str::contains("\npi           Pi"));
}

#[test]
fn build_writes_files() {
    let out = tmp_dir("build");
    weaft()
        .args(["build", "--manifest-path"])
        .arg(quickstart())
        .arg("--out")
        .arg(&out)
        .assert()
        .success();

    assert!(
        out.join("claude-code/skills/safe-deleter/SKILL.md")
            .is_file()
    );
    assert!(out.join("cursor/rules/safe-deleter.mdc").is_file());
    assert!(out.join("claude-code/agents/code-reviewer.md").is_file());
    assert!(out.join("agents-md/AGENTS.md").is_file());

    // claude-code natively emits the instruction (CLAUDE.md) and the two declared config
    // singletons (settings and the single mcp_server) as real files.
    assert!(
        out.join("claude-code/CLAUDE.md").is_file(),
        "claude-code must emit the instruction artifact as CLAUDE.md",
    );
    assert!(
        out.join("claude-code/.claude/settings.json").is_file(),
        "claude-code must emit the declared settings singleton as .claude/settings.json",
    );
    // Claude Code's `.mcp.json` lives at the repo ROOT, not under `.claude/`, where it is invalid.
    assert!(
        out.join("claude-code/.mcp.json").is_file(),
        "claude-code must emit the mcp_servers singleton as repo-root .mcp.json",
    );
    assert!(
        !out.join("claude-code/.claude/.mcp.json").exists(),
        "the host-invalid .claude/.mcp.json path must not be emitted",
    );
    // Both config singletons must be well-formed JSON objects AND carry their declared content
    // (not a silently-dropped `{}`). The quickstart declares `permissions.defaultMode: acceptEdits`
    // for settings; `.mcp.json` must use the host `mcpServers` envelope nesting the `fs` server
    // (with its `command: npx`) under its name key.
    assert_json_singleton(
        &out.join("claude-code/.claude/settings.json"),
        &["permissions", "acceptEdits"],
    );
    assert_json_singleton(
        &out.join("claude-code/.mcp.json"),
        &["mcpServers", "fs", "command", "npx"],
    );

    // The cursor/agents-md hosts do NOT get the config singletons (their cells Drop) — guard that
    // the drop is honored and nothing leaks a settings file onto a host that cannot represent it.
    assert!(
        !out.join("cursor/.claude/settings.json").exists(),
        "cursor cannot represent settings — no settings file may be emitted for it",
    );
    drop(std::fs::remove_dir_all(&out));
}

#[test]
fn preview_prints_without_writing() {
    let cwd = tmp_dir("preview-no-write");
    weaft()
        .current_dir(&cwd)
        .args(["preview", "--target", "cursor", "--manifest-path"])
        .arg(quickstart())
        .assert()
        .success()
        .stdout(predicate::str::starts_with("# preview: Cursor (cursor)\n"))
        .stdout(predicate::str::contains("# === rules/safe-deleter.mdc ==="));
    assert_eq!(count_files(&cwd), 0, "preview must not write any file");
}

#[test]
fn preview_shows_merged_files_like_build() {
    // agents-md concatenates every artifact into one AGENTS.md; preview must show that one file.
    let out = weaft()
        .args(["preview", "--target", "agents-md", "--manifest-path"])
        .arg(quickstart())
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let stdout = String::from_utf8(out).unwrap();
    assert_eq!(stdout.matches("# === AGENTS.md ===").count(), 1, "{stdout}");
}

#[test]
fn tokens_reports_budget() {
    weaft()
        .args(["tokens", "--manifest-path"])
        .arg(quickstart())
        .assert()
        .success()
        .stdout(predicate::str::contains("/8000"))
        .stdout(predicate::str::contains("approximations"));
}

#[test]
fn unknown_target_errors() {
    weaft()
        .args(["build", "--target", "gemini", "--manifest-path"])
        .arg(quickstart())
        .assert()
        .code(1)
        .stderr(predicate::str::contains("unknown target: gemini"))
        .stderr(predicate::str::contains(
            "known targets: claude-code, cursor, agents-md, opencode, codex,",
        ));
}

#[test]
fn init_then_build_roundtrips() {
    let parent = tmp_dir("init");
    std::fs::create_dir_all(&parent).unwrap();

    weaft()
        .args(["init", "demo", "--path"])
        .arg(&parent)
        .assert()
        .success();

    let project = parent.join("demo");
    assert!(project.join("weaft.yaml").is_file());
    assert!(project.join("skills/hello.md").is_file());
    assert!(project.join("agents/reviewer.md").is_file());

    let out = parent.join("dist");
    weaft()
        .args(["build", "--manifest-path"])
        .arg(&project)
        .arg("--out")
        .arg(&out)
        .assert()
        .success();
    assert!(out.join("claude-code/skills/hello/SKILL.md").is_file());

    drop(std::fs::remove_dir_all(&parent));
}

#[test]
fn lint_fails_on_codex_instruction_over_32kib() {
    // 40_000 bytes is comfortably over the 32_768-byte codex cap, so lint must exit non-zero.
    let root = project_with_big_instruction("lint-codex-over", "codex", 40_000);

    weaft()
        .args(["lint", "--manifest-path"])
        .arg(&root)
        .assert()
        .code(1)
        .stderr(predicate::str::contains(
            "error[WLB003 hard-bytes]: AGENTS.md is 40001 bytes",
        ));

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn build_lint_and_preview_agree_on_an_over_cap_codex_project() {
    // All three commands must fail on the same project, pinning that none reimplements the byte check.
    let root = project_with_big_instruction("lint-build-parity", "codex", 40_000);

    weaft()
        .args(["build", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(root.join("dist"))
        .assert()
        .code(1)
        .stderr(predicate::str::contains(
            "error[WLB003 hard-bytes]: AGENTS.md is 40001 bytes",
        ));

    weaft()
        .args(["lint", "--manifest-path"])
        .arg(&root)
        .assert()
        .code(1)
        .stderr(predicate::str::contains(
            "error[WLB003 hard-bytes]: AGENTS.md is 40001 bytes",
        ));

    weaft()
        .args(["preview", "--manifest-path"])
        .arg(&root)
        .assert()
        .code(1)
        .stderr(predicate::str::contains(
            "error[WLB003 hard-bytes]: AGENTS.md is 40001 bytes",
        ));

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn over_cap_codex_flat_still_writes() {
    let root = project_with_big_instruction("over-cap-still-writes", "codex", 40_000);
    let out = root.join("dist");

    weaft()
        .args(["build", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("WLB003 hard-bytes"));

    assert!(
        out.join("codex/AGENTS.md").is_file(),
        "flat over-cap codex build must keep write-then-exit-1 behavior"
    );

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn lint_passes_on_a_codex_instruction_under_the_cap() {
    // Guards against an over-eager byte check that fails every codex instruction.
    let root = project_with_big_instruction("lint-codex-under", "codex", 1_024);

    weaft()
        .args(["lint", "--manifest-path"])
        .arg(&root)
        .assert()
        .success()
        .stderr(predicate::str::contains("WLB003").not());

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn lint_quickstart_warns_only() {
    let output = weaft()
        .args(["lint", "--manifest-path"])
        .arg(quickstart())
        .assert()
        .success()
        .get_output()
        .clone();
    let stderr = String::from_utf8(output.stderr).expect("lint stderr is utf-8");

    assert!(
        !stderr.contains("error["),
        "lint on the quickstart must produce no error-level diagnostics; got stderr:\n{stderr}",
    );
    assert_quickstart_drops(&stderr);

    for (id, terms) in [
        (
            "WLC003 field-not-represented",
            ["tools", "cursor", "code-reviewer"],
        ),
        (
            "WLC004 field-partly-represented",
            ["Bash", "claude-code", "code-reviewer"],
        ),
    ] {
        let prefix = format!("warning[{id}]:");
        let mut matching = stderr.lines().filter(|line| line.starts_with(&prefix));
        let line = matching
            .next()
            .unwrap_or_else(|| panic!("missing {id} warning:\n{stderr}"));
        assert!(terms.iter().all(|term| line.contains(term)), "{line}");
        assert!(
            matching.next().is_none(),
            "duplicate {id} warnings:\n{stderr}"
        );
    }
    assert_quickstart_embedded_warnings(&stderr);
    assert_quickstart_guard_losses(&stderr);
    assert_eq!(
        stderr
            .lines()
            .filter(|line| line.starts_with("warning["))
            .count(),
        13,
        "{stderr}"
    );
    assert!(!stderr.contains("WLC005"), "{stderr}");
    assert!(!stderr.contains("is_background"), "{stderr}");
    assert!(!stderr.contains(concat!("weaft::", "lint::")));

    // Undeclared config kinds must not appear: no synthetic artifact, no warning.
    for kind in ["plugin", "hook", "ignore", "command"] {
        assert!(
            !stderr
                .lines()
                .filter_map(|line| line.strip_prefix("warning[WLC001 dropped]: "))
                .any(|message| message.split_whitespace().next() == Some(kind)),
            "no warning may mention the undeclared `{kind}` kind; got stderr:\n{stderr}",
        );
    }
}

fn assert_quickstart_guard_losses(stderr: &str) {
    let guard_losses: Vec<_> = stderr
        .lines()
        .filter(|line| line.starts_with("warning[WLC019 guard-not-enforced]:"))
        .collect();
    assert_eq!(guard_losses.len(), 2, "{stderr}");
    assert!(
        guard_losses
            .iter()
            .any(|line| line.contains("code-reviewer → claude-code") && line.contains("`readonly`"))
            && guard_losses
                .iter()
                .any(|line| line.contains("code-reviewer → cursor") && line.contains("`tools`")),
        "{stderr}"
    );
}

#[test]
fn lint_init_starter_warns_only_for_cursor_tools() {
    let parent = tmp_dir("init-starter-lint");
    std::fs::create_dir_all(&parent).unwrap();
    weaft()
        .args(["init", "demo", "--path"])
        .arg(&parent)
        .assert()
        .success();

    let output = weaft()
        .args(["lint", "--strict", "--manifest-path"])
        .arg(parent.join("demo"))
        .output()
        .expect("run strict lint on starter");
    std::fs::remove_dir_all(&parent).expect("clean up starter");

    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).expect("lint stderr is utf-8");
    let diagnostics: Vec<_> = stderr
        .lines()
        .filter(|line| line.starts_with("warning[") || line.starts_with("error["))
        .collect();
    assert_eq!(diagnostics.len(), 2, "{stderr}");
    assert!(
        diagnostics.iter().any(|line| {
            line.starts_with("warning[WLC003 field-not-represented]:")
                && line.contains("tools")
                && line.contains("cursor")
                && line.contains("reviewer")
        }),
        "{stderr}",
    );
    assert!(
        diagnostics.iter().any(|line| {
            line.starts_with("warning[WLC019 guard-not-enforced]:")
                && line.contains("`tools`")
                && line.contains("reviewer → cursor")
        }),
        "{stderr}",
    );
}

#[test]
fn build_antigravity_with_only_unsupported_kinds_emits_zero_files() {
    let root = project_with_antigravity_drops("antigravity-zero-files");
    let out = root.join("dist");

    weaft()
        .args(["build", "--target", "antigravity", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .success();

    assert_eq!(
        count_files(&out),
        0,
        "a project containing only dropped kinds must emit zero files",
    );

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn init_rejects_an_unknown_target_before_writing() {
    let parent = tmp_dir("init-unknown");
    std::fs::create_dir_all(&parent).unwrap();

    weaft()
        .args([
            "init",
            "demo",
            "--target",
            "claude-code",
            "--target",
            "nope",
            "--path",
        ])
        .arg(&parent)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("unknown target: nope"));
    assert!(!parent.join("demo").exists());

    drop(std::fs::remove_dir_all(&parent));
}

/// A stream whose reader is already gone, as after `| head` exits.
#[cfg(unix)]
fn closed_pipe() -> std::process::Stdio {
    let (writer, reader) = std::os::unix::net::UnixStream::pair().unwrap();
    drop(reader);
    std::os::fd::OwnedFd::from(writer).into()
}

#[cfg(unix)]
#[test]
fn commands_keep_their_exit_code_when_the_reader_is_gone() {
    let weaft = env!("CARGO_BIN_EXE_weaft");
    let commands: [&[&str]; 4] = [
        &["targets"],
        &["tokens"],
        &["preview", "--target", "cursor"],
        &["lint"],
    ];
    for args in commands {
        let status = std::process::Command::new(weaft)
            .args(args)
            .arg("--manifest-path")
            .arg(quickstart())
            .stdout(closed_pipe())
            .stderr(closed_pipe())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(0), "{args:?}");
    }
    let status = std::process::Command::new(weaft)
        .args(["preview", "--target", "nope", "--manifest-path"])
        .arg(quickstart())
        .stderr(closed_pipe())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(1));
}

#[cfg(unix)]
#[test]
fn an_unreadable_asset_leaves_the_host_folder_unwritten() {
    use std::os::unix::fs::PermissionsExt;
    let root = tmp_dir("unreadable-asset");
    std::fs::create_dir_all(root.join("skills")).unwrap();
    std::fs::create_dir_all(root.join("assets")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: w\nversion: 0.1.0\ndescription: d\ntargets: {supported: [claude-code]}\n",
    )
    .unwrap();
    std::fs::write(
        root.join("skills/a.md"),
        "---\nname: a\ndescription: d.\n---\nBody\n",
    )
    .unwrap();
    let asset = root.join("assets/z.txt");
    std::fs::write(&asset, "z").unwrap();
    std::fs::set_permissions(&asset, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&asset).is_ok() {
        // Root reads any file, so the failure cannot be provoked.
        return;
    }

    let out = root.join("dist");
    weaft()
        .args(["build", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("failed to read"));
    assert!(!out.exists());

    drop(std::fs::remove_dir_all(&root));
}

#[cfg(unix)]
#[test]
fn a_skill_folder_that_cannot_be_searched_fails_the_build() {
    use std::os::unix::fs::PermissionsExt;
    let root = tmp_dir("unsearchable-skill");
    let skill = root.join("skills/locked");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: w\nversion: 0.1.0\ndescription: d\ntargets: {supported: [claude-code]}\n",
    )
    .unwrap();
    std::fs::write(
        skill.join("SKILL.md"),
        "---\nname: locked\ndescription: d.\n---\nBody\n",
    )
    .unwrap();
    std::fs::set_permissions(&skill, std::fs::Permissions::from_mode(0o600)).unwrap();
    let searchable = std::fs::metadata(skill.join("SKILL.md")).is_ok();

    let build = weaft()
        .args(["build", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(root.join("dist"))
        .assert();
    std::fs::set_permissions(&skill, std::fs::Permissions::from_mode(0o700)).unwrap();
    // Root searches any folder, so the failure cannot be provoked.
    if !searchable {
        build
            .code(1)
            .stderr(predicate::str::contains("failed to read"));
    }

    drop(std::fs::remove_dir_all(&root));
}

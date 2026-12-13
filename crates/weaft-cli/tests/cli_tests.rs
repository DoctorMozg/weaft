//! End-to-end CLI tests driving the `weaft` binary.

use assert_cmd::Command;
use predicates::prelude::*;
use std::path::PathBuf;

fn weaft() -> Command {
    Command::cargo_bin("weaft").unwrap()
}

fn quickstart() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/quickstart")
}

fn tmp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("weaft-it-{}-{}", tag, std::process::id()));
    drop(std::fs::remove_dir_all(&dir));
    dir
}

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

#[test]
fn targets_lists_hosts() {
    weaft()
        .arg("targets")
        .assert()
        .success()
        .stdout(predicate::str::contains("claude-code"))
        .stdout(predicate::str::contains("cursor"));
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

    // v2 quickstart additions: claude-code natively emits the instruction (CLAUDE.md) and the
    // two declared config singletons (settings + the single mcp_server) as real files.
    assert!(
        out.join("claude-code/CLAUDE.md").is_file(),
        "claude-code must emit the instruction artifact as CLAUDE.md",
    );
    assert!(
        out.join("claude-code/.claude/settings.json").is_file(),
        "claude-code must emit the declared settings singleton as .claude/settings.json",
    );
    // Claude Code's `.mcp.json` lives at the repo ROOT, not under `.claude/`. The legacy
    // `.claude/.mcp.json` path was host-invalid and must no longer be emitted.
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
fn lint_clean_project_succeeds() {
    weaft()
        .args(["lint", "--manifest-path"])
        .arg(quickstart())
        .assert()
        .success();
}

#[test]
fn preview_prints_without_writing() {
    weaft()
        .args(["preview", "--target", "cursor", "--manifest-path"])
        .arg(quickstart())
        .assert()
        .success()
        .stdout(predicate::str::contains("Cursor"))
        .stdout(predicate::str::contains("# === rules/safe-deleter.mdc ==="));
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
        .failure();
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

    drop(std::fs::remove_dir_all(&parent));
}

// --- Hard-byte cap: build, lint and preview share `merge_and_check` ---
//
// codex's merged `AGENTS.md` has a 32_768-byte Hard budget (ADR-0005); every command must enforce it.

/// Build a temp project dir targeting one host with a single oversized instruction file, returning
/// the project root. `instruction_bytes` is the size of the instruction *body* (the merged
/// `AGENTS.md` ends up at least this large), so callers can straddle the 32_768-byte codex cap.
fn project_with_big_instruction(tag: &str, host: &str, instruction_bytes: usize) -> PathBuf {
    let root = tmp_dir(tag);
    std::fs::create_dir_all(root.join("instructions")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        format!("name: {tag}\nversion: 0.1.0\ntargets:\n  supported:\n    - {host}\n"),
    )
    .unwrap();
    let body = "x".repeat(instruction_bytes);
    std::fs::write(
        root.join("instructions/big.md"),
        format!("---\nname: big\ndescription: oversized instruction.\n---\n{body}\n"),
    )
    .unwrap();
    root
}

#[test]
fn lint_fails_on_codex_instruction_over_32kib() {
    // 40_000 bytes is comfortably over the 32_768-byte codex cap, so lint must exit non-zero.
    let root = project_with_big_instruction("lint-codex-over", "codex", 40_000);

    weaft()
        .args(["lint", "--manifest-path"])
        .arg(&root)
        .assert()
        .failure();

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
        .failure();

    weaft()
        .args(["lint", "--manifest-path"])
        .arg(&root)
        .assert()
        .failure();

    weaft()
        .args(["preview", "--manifest-path"])
        .arg(&root)
        .assert()
        .failure()
        .stderr(predicate::str::contains("WLB003 hard-bytes"));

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
        .success();

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn lint_quickstart_exits_zero() {
    // Drop warnings (e.g. agents-md subagents) are allowed; errors are not.
    weaft()
        .args(["lint", "--manifest-path"])
        .arg(quickstart())
        .assert()
        .success();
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
    assert_eq!(
        stderr
            .lines()
            .filter(|line| line.starts_with("warning["))
            .count(),
        8,
        "{stderr}"
    );
    assert!(!stderr.contains("WLC005"), "{stderr}");
    assert!(!stderr.contains("is_background"), "{stderr}");
    assert!(!stderr.contains(concat!("weaft::", "lint::")));

    // Undeclared config kinds must not appear: no synthetic artifact, no warning.
    for kind in ["plugin", "hook", "ignore", "command"] {
        assert!(
            !stderr.contains(kind),
            "no warning may mention the undeclared `{kind}` kind; got stderr:\n{stderr}",
        );
    }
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
    assert_eq!(diagnostics.len(), 1, "{stderr}");
    let line = diagnostics[0];
    assert!(
        line.starts_with("warning[WLC003 field-not-represented]:")
            && line.contains("tools")
            && line.contains("cursor")
            && line.contains("reviewer"),
        "{line}",
    );
}

// --- A build targeting only antigravity emits nothing but drop-warnings ---
//
// antigravity is the conservative sixth host: every kind cell is `Drop` (RFD-0001
// §C-OPEN-QUESTIONS), so a build targeting only antigravity writes ZERO files and raises exactly
// one drop-warning per *declared* artifact (not per kind), with no errors: a Drop is honest
// under-claiming, not a failure, so the build exits 0.

/// Build a temp project declaring exactly one skill and one subagent, both supported by `host`.
/// Returns the project root. The two declared artifacts are what the antigravity build must turn
/// into exactly two drop-warnings (one per artifact) — a self-contained fixture independent of the
/// quickstart's evolving artifact set.
fn project_with_skill_and_subagent(tag: &str, host: &str) -> PathBuf {
    let root = tmp_dir(tag);
    std::fs::create_dir_all(root.join("skills")).unwrap();
    std::fs::create_dir_all(root.join("agents")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        format!("name: {tag}\nversion: 0.1.0\ntargets:\n  supported:\n    - {host}\n"),
    )
    .unwrap();
    std::fs::write(
        root.join("skills/cleaner.md"),
        "---\nname: cleaner\ndescription: a demo skill.\n---\nClean things up.\n",
    )
    .unwrap();
    std::fs::write(
        root.join("agents/reviewer.md"),
        "---\nname: reviewer\ndescription: a demo subagent.\n---\nReview the diff.\n",
    )
    .unwrap();
    root
}

/// Count the files written under an output directory tree (recursively). A antigravity build must
/// leave this at zero — every artifact drops, so no file is emitted.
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
fn build_antigravity_only_emits_zero_files() {
    // A build targeting only antigravity (all kind cells Drop) must succeed (warnings, no errors)
    // and write NO files — honest under-claiming, not a broken emit.
    let root = project_with_skill_and_subagent("antigravity-zero-files", "antigravity");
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
        "a antigravity build must emit zero files (every kind cell is Drop)",
    );

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn build_antigravity_only_warns_once_per_declared_artifact() {
    // The drop-warnings are scoped per *declared* artifact, not per kind: this project
    // declares exactly two artifacts (the `cleaner` skill + the `reviewer` subagent), so the build
    // must emit exactly one drop-warning naming each — two `WLC001 dropped` warnings total,
    // each naming the artifact, and zero error-level diagnostics.
    let root = project_with_skill_and_subagent("antigravity-warns-per-artifact", "antigravity");
    let out = root.join("dist");

    weaft()
        .args(["build", "--target", "antigravity", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .success()
        // One drop-warning per declared artifact, each naming the artifact by name.
        .stderr(predicate::str::contains("WLC001 dropped"))
        .stderr(predicate::str::contains("cleaner"))
        .stderr(predicate::str::contains("reviewer"))
        // Drops are warnings, never errors — antigravity under-claims honestly, it does not fail.
        .stderr(predicate::str::contains("error[").not());

    drop(std::fs::remove_dir_all(&root));
}

// --- CLI registry-derived help + honesty surfaces + kind-aware iteration ---
//
// The CLI has no hardcoded host lists; budget/kind reporting derives from the registry and the
// disposition resolver:
//   - `init` defaults come from `capability::init_default_ids()` (not a hardcoded
//     `["claude-code","cursor"]` literal).
//   - the `UnknownTarget` help lists `capability::known_ids()`.
//   - `targets` surfaces per-kind disposition / budget unit alongside the (preserved) honesty
//     footer (C-BUDGET-HONESTY).
//   - `tokens` gates per-artifact reporting on `resolve(...).disposition != Drop` and keeps the
//     "approximations" honesty note.

/// Write a minimal project declaring exactly one skill, supported only by `host`, returning the
/// project root. One artifact keeps the `tokens` reporting assertions unambiguous: whether the
/// skill line appears is governed solely by `host`'s Skill-cell disposition.
fn project_with_one_skill(tag: &str, host: &str) -> PathBuf {
    let root = tmp_dir(tag);
    std::fs::create_dir_all(root.join("skills")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        format!("name: {tag}\nversion: 0.1.0\ntargets:\n  supported:\n    - {host}\n"),
    )
    .unwrap();
    std::fs::write(
        root.join("skills/cleaner.md"),
        "---\nname: cleaner\ndescription: a demo skill.\n---\nClean things up.\n",
    )
    .unwrap();
    root
}

#[test]
fn init_default_targets_are_registry_derived() {
    // `weaft init` with NO `--target` must prefill `targets.supported` from the registry's
    // init-default set (`capability::init_default_ids()` == [claude-code, cursor]), not a hardcoded
    // literal. Asserting against the registry helper (not a `["claude-code","cursor"]` constant in
    // the test) keeps this a single-source guard: if the init-default flags change, the expectation
    // tracks them. `init_then_build_roundtrips` independently pins that hello.md/reviewer.md still
    // scaffold and build, so this case focuses on the manifest's supported set.
    let parent = tmp_dir("init-registry-default");
    std::fs::create_dir_all(&parent).unwrap();

    weaft()
        .args(["init", "demo", "--path"])
        .arg(&parent)
        .assert()
        .success();

    let manifest = std::fs::read_to_string(parent.join("demo/weaft.yaml"))
        .expect("init must write demo/weaft.yaml");

    // Every init-default host id (from the registry) must appear as a supported target...
    let defaults = weaft_hosts::capability::init_default_ids();
    assert!(
        !defaults.is_empty(),
        "the registry must declare at least one init-default host",
    );
    for id in &defaults {
        assert!(
            manifest.contains(&format!("- {id}")),
            "init weaft.yaml must list the registry init-default `{id}` as a supported target; \
             got:\n{manifest}",
        );
    }

    // ...and no NON-default known host id may leak into the scaffolded supported set (proves the
    // default set is exactly the registry init-default set, not an over-broad literal).
    for host in weaft_hosts::capability::all() {
        if !host.init_default {
            assert!(
                !manifest.contains(&format!("- {}", host.id)),
                "init must not scaffold the non-default host `{}` into targets.supported; got:\n{manifest}",
                host.id,
            );
        }
    }

    drop(std::fs::remove_dir_all(&parent));
}

#[test]
fn targets_lists_all_six_hosts_with_honesty_footer() {
    // The `targets` table must list every registered host id and keep the honesty footer verbatim
    // (C-BUDGET-HONESTY: budgets are weaft heuristics; token counts are approximate).
    let mut cmd = weaft();
    let assert = cmd.arg("targets").assert().success();
    let assert = [
        "claude-code",
        "cursor",
        "agents-md",
        "opencode",
        "codex",
        "antigravity",
    ]
    .into_iter()
    .fold(assert, |a, id| a.stdout(predicate::str::contains(id)));
    // Match the load-bearing word stems
    // ("heuristic"/"approximat") rather than the exact sentence, so a reworded-but-honest footer
    // still passes while a removed disclaimer fails.
    assert
        .stdout(predicate::str::contains("heuristic"))
        .stdout(predicate::str::contains("approximat"));
}

#[test]
fn targets_surfaces_per_kind_disposition() {
    // Several kind cells are `Drop` (agents-md subagents, all of antigravity, cursor config kinds),
    // so a disposition-aware table must surface "drop" somewhere.
    weaft()
        .arg("targets")
        .assert()
        .success()
        .stdout(predicate::str::contains("drop").or(predicate::str::contains("Drop")));
}

#[test]
fn tokens_preserves_honesty_and_reports_a_supported_skill_budget() {
    // The claude-code Skill cell is non-Drop, so its 8000-token budget is reported alongside the
    // "approximations" honesty note (C-BUDGET-HONESTY).
    weaft()
        .args(["tokens", "--manifest-path"])
        .arg(quickstart())
        .assert()
        .success()
        .stdout(predicate::str::contains("/8000"))
        .stdout(predicate::str::contains("approximat"));
}

#[test]
fn tokens_omits_a_skill_whose_host_skill_cell_drops() {
    // A skill targeting only antigravity (Skill cell `Drop`) is never emitted, so reporting a budget
    // for it would be dishonest.
    let root = project_with_one_skill("tokens-antigravity-drop", "antigravity");

    weaft()
        .args(["tokens", "--manifest-path"])
        .arg(&root)
        .assert()
        .success()
        // The skill is never emitted (Skill cell drops on antigravity) → no budget line for it.
        .stdout(predicate::str::contains("cleaner").not())
        // Honesty disclaimer is preserved regardless of which artifacts report.
        .stdout(predicate::str::contains("approximat"));

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn unknown_target_help_is_registry_derived_listing_antigravity() {
    // The help lists `capability::known_ids()`; seeing the newest host (antigravity) proves it is
    // registry-derived. The miette diagnostic renders to stderr.
    let root = project_with_one_skill("unknown-target-help", "claude-code");

    weaft()
        .args(["build", "--target", "bogus", "--manifest-path"])
        .arg(&root)
        .assert()
        .failure()
        // The diagnostic still names the offending id...
        .stderr(predicate::str::contains("bogus"))
        // ...and the registry-derived help must list antigravity (absent from the old literal).
        .stderr(predicate::str::contains("antigravity"));

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn build_refuses_an_unknown_declared_target_id() {
    // A typo in weaft.yaml `targets.supported` (no `--target` given) must FAIL the build with the
    // unknown-target error — not silently select zero targets and exit 0 (a success-reporting
    // no-op). `lint` reports the same typo via the `targets` lint, but `build` must refuse outright.
    let root = project_with_one_skill("build-bad-declared-target", "claud-code");

    weaft()
        .args(["build", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(root.join("dist"))
        .assert()
        .failure()
        .stderr(predicate::str::contains("unknown target"))
        .stderr(predicate::str::contains("claud-code"));

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn lint_reports_findings_even_when_a_render_fails() {
    assert_lint_render_count("lint-render-no-abort", "agents/rev.md");
}

#[test]
fn lint_deduplicates_a_render_failure_seen_by_the_budget_pass() {
    assert_lint_render_count("lint-render-dedup", "skills/rev.md");
}

/// A dry-run render failure should appear once alongside findings already collected by lint.
fn assert_lint_render_count(tag: &str, path: &str) {
    let root = tmp_dir(tag);
    let artifact = root.join(path);
    std::fs::create_dir_all(artifact.parent().unwrap()).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: render-abort\nversion: 0.1.0\ntargets:\n  supported:\n    - claude-code\n",
    )
    .unwrap();
    // An undefined host field fails rendering, and an unknown target adds a separate finding.
    std::fs::write(
        artifact,
        "---\nname: rev\ndescription: render fixture.\ntargets:\n  supported:\n    - claude-code\n    - nonexistent-host\n---\nUses {{ host.does_not_exist }}.\n",
    )
    .unwrap();

    weaft()
        .args(["lint", "--manifest-path"])
        .arg(&root)
        .assert()
        .failure()
        // The non-render finding survives (proves the report was not aborted)...
        .stderr(predicate::str::contains("nonexistent-host"))
        // ...and the render failure is itself surfaced as a collected diagnostic.
        .stderr(predicate::str::contains("error[WLT001 render]:").count(1));

    drop(std::fs::remove_dir_all(&root));
}

// --- ADR-0007: directory-based skill layout, end-to-end through the CLI ---
//
// These integration tests exercise the full directory-layout pipeline (parse → per-skill loader →
// render → emit → lint) against temp-dir projects, so the committed quickstart and its snapshots
// stay untouched (the snapshot oracle remains flat-only, ADR §11).

/// Write a directory-layout project targeting `host` with one `skills/greeter/SKILL.md` whose body
/// includes a sibling phase file, returning the project root. Mirrors the temp-dir convention used
/// by the other CLI fixtures (`tmp_dir(tag)` + per-test tag).
fn directory_skill_project(tag: &str, host: &str) -> PathBuf {
    let root = tmp_dir(tag);
    std::fs::create_dir_all(root.join("skills/greeter/phases")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        format!("name: {tag}\nversion: 0.1.0\ntargets:\n  supported:\n    - {host}\n"),
    )
    .unwrap();
    std::fs::write(
        root.join("skills/greeter/SKILL.md"),
        "---\nname: greeter\ndescription: a directory-layout skill.\n---\n{% include \"phases/intro.md\" %}\n",
    )
    .unwrap();
    std::fs::write(
        root.join("skills/greeter/phases/intro.md"),
        "Greet the user warmly.\n",
    )
    .unwrap();
    root
}

#[test]
fn build_directory_layout_skill_emits_file() {
    // End-to-end (ADR §1, §2, §14): a directory skill must parse, resolve its phase include from
    // its own dir, render, and emit to claude-code's `skills/<name>/SKILL.md` layout — with the
    // rendered phase text in the emitted file.
    let root = directory_skill_project("dir-build", "claude-code");
    let out = root.join("dist");

    weaft()
        .args(["build", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .success();

    let emitted = out.join("claude-code/skills/greeter/SKILL.md");
    assert!(
        emitted.is_file(),
        "a directory-layout skill must emit claude-code/skills/greeter/SKILL.md",
    );
    let text = std::fs::read_to_string(&emitted).expect("read emitted SKILL.md");
    assert!(
        text.contains("Greet the user warmly."),
        "the emitted file must carry the rendered phase include content; got:\n{text}",
    );

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn build_mixed_flat_and_directory_skills() {
    // A project may mix forms (ADR §2): a flat `skills/flat.md` and a directory `skills/dir/SKILL.md`
    // must both build and emit for claude-code.
    let root = tmp_dir("mixed-build");
    std::fs::create_dir_all(root.join("skills/dir")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: mixed-build\nversion: 0.1.0\ntargets:\n  supported:\n    - claude-code\n",
    )
    .unwrap();
    std::fs::write(
        root.join("skills/flat.md"),
        "---\nname: flat\ndescription: a flat skill.\n---\nFlat body.\n",
    )
    .unwrap();
    std::fs::write(
        root.join("skills/dir/SKILL.md"),
        "---\nname: dir\ndescription: a directory skill.\n---\nDir body.\n",
    )
    .unwrap();
    let out = root.join("dist");

    weaft()
        .args(["build", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .success();

    assert!(
        out.join("claude-code/skills/flat/SKILL.md").is_file(),
        "the flat skill must emit claude-code/skills/flat/SKILL.md",
    );
    assert!(
        out.join("claude-code/skills/dir/SKILL.md").is_file(),
        "the directory skill must emit claude-code/skills/dir/SKILL.md",
    );

    drop(std::fs::remove_dir_all(&root));
}

/// Build a Claude project with one finding in each budget band and one duplicate skill.
fn strict_lint_project_at(tag: &str) -> PathBuf {
    let root = tmp_dir(tag);
    std::fs::create_dir_all(root.join("skills/dup")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: strict-lint-rules\nversion: 0.1.0\ntargets:\n  supported: [claude-code]\n",
    )
    .unwrap();
    // Each repeated word is one cl100k_base token, well away from the band boundaries.
    for (path, name, words) in [
        ("over.md", "over", 9_000),
        ("near.md", "near", 7_200),
        ("dup.md", "dup", 1),
        ("dup/SKILL.md", "dup", 1),
    ] {
        std::fs::write(
            root.join("skills").join(path),
            format!(
                "---\nname: {name}\ndescription: test skill.\n---\n{}\n",
                " word".repeat(words)
            ),
        )
        .unwrap();
    }
    root
}

/// Check every emitted finding against the registry and return the IDs for coverage assertions.
fn strict_fixture_rule_ids(root: &std::path::Path, strict: bool) -> Vec<&'static str> {
    let mut command = weaft();
    command.arg("lint");
    if strict {
        command.arg("--strict");
    }
    let assertion = command.arg("--manifest-path").arg(root).assert();
    let assertion = if strict {
        assertion.failure()
    } else {
        assertion.success()
    };
    let stderr = std::str::from_utf8(&assertion.get_output().stderr).unwrap();
    stderr
        .lines()
        .filter(|line| line.starts_with("warning[") || line.starts_with("error["))
        .map(|line| {
            let (severity, rest) = line.split_once('[').unwrap();
            let (label, _) = rest.split_once("]: ").unwrap();
            let (code, name) = label
                .split_once(' ')
                .unwrap_or_else(|| panic!("missing rule name in {line}"));
            let rule = weaft_hosts::rules::by_code(code).unwrap();
            assert_eq!(name, rule.name());
            assert_eq!(
                severity,
                if strict && rule.escalates() {
                    "error"
                } else {
                    "warning"
                }
            );
            rule.code()
        })
        .collect()
}

#[test]
fn lint_strict_escalates_only_registered_rules() {
    // ADR-0016's strict test lives here because weaft-hosts cannot run weaft's passes without a cycle.
    let root = strict_lint_project_at("strict-lint-rules");
    for strict in [false, true] {
        let mut ids = strict_fixture_rule_ids(&root, strict);
        ids.sort_unstable();
        assert_eq!(ids, ["WLB001", "WLB002", "WLX002"]);
    }
    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn lint_corpus_uses_live_weaft_rules() {
    use weaft_hosts::rules::Owner;

    let strict_fixture = strict_lint_project_at("lint-rule-corpus");
    for root in [&quickstart(), &strict_fixture] {
        let project = weaft_core::parse::load_project(root).unwrap();
        let findings = weaft_core::lint::run(&project, false, &|_| true);
        assert!(!findings.is_empty(), "expected lint findings in {root:?}");
        for finding in findings {
            let rule = finding.rule();
            assert_eq!(rule.owner(), Owner::Weaft, "{rule}");
            assert!(rule.is_live(), "{rule}");
        }
    }
    drop(std::fs::remove_dir_all(strict_fixture));
}

#[test]
fn lint_warns_on_duplicate_skill_forms() {
    // ADR §6: both `skills/dup.md` and `skills/dup/SKILL.md` present → `weaft lint` exits 0 with a
    // `duplicate_skill` warning, and `weaft lint --strict` exits non-zero (the warning escalates).
    let root = tmp_dir("dup-lint");
    std::fs::create_dir_all(root.join("skills/dup")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: dup-lint\nversion: 0.1.0\ntargets:\n  supported:\n    - claude-code\n",
    )
    .unwrap();
    std::fs::write(
        root.join("skills/dup.md"),
        "---\nname: dup\ndescription: flat form.\n---\nFlat body.\n",
    )
    .unwrap();
    std::fs::write(
        root.join("skills/dup/SKILL.md"),
        "---\nname: dup\ndescription: directory form.\n---\nDir body.\n",
    )
    .unwrap();

    weaft()
        .args(["lint", "--manifest-path"])
        .arg(&root)
        .assert()
        .success()
        .stderr(predicate::str::contains("WLX002 duplicate-skill"));

    weaft()
        .args(["lint", "--strict", "--manifest-path"])
        .arg(&root)
        .assert()
        .failure()
        .stderr(predicate::str::contains("WLX002 duplicate-skill"));

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn lint_warns_on_directory_without_skill_md() {
    // ADR §7: a `skills/x/` with `.md` files but no SKILL.md → `weaft lint` exits 0 with a
    // `missing_skill_md` warning naming the ignored directory.
    let root = tmp_dir("missing-skillmd-lint");
    std::fs::create_dir_all(root.join("skills/x")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: missing-skillmd-lint\nversion: 0.1.0\ntargets:\n  supported:\n    - claude-code\n",
    )
    .unwrap();
    std::fs::write(
        root.join("skills/x/notes.md"),
        "loose notes, not a SKILL.md\n",
    )
    .unwrap();

    weaft()
        .args(["lint", "--manifest-path"])
        .arg(&root)
        .assert()
        .success()
        .stderr(predicate::str::contains("WLS003 missing-skill-md"));

    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn build_fails_on_missing_phase_include() {
    // ADR §5: a directory skill including a non-existent `phases/missing.md` (no such file) must
    // make `weaft build` exit non-zero — a hard render error, never silent fallback.
    let root = tmp_dir("missing-include-build");
    std::fs::create_dir_all(root.join("skills/greeter")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: missing-include-build\nversion: 0.1.0\ntargets:\n  supported:\n    - claude-code\n",
    )
    .unwrap();
    std::fs::write(
        root.join("skills/greeter/SKILL.md"),
        "---\nname: greeter\ndescription: includes a missing phase.\n---\n{% include \"phases/missing.md\" %}\n",
    )
    .unwrap();
    let out = root.join("dist");

    weaft()
        .args(["build", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .failure();

    drop(std::fs::remove_dir_all(&root));
}

/// Append one lint block to a fixture manifest.
fn add_lint_config(root: &std::path::Path, config: &str) {
    let manifest = root.join("weaft.yaml");
    let source = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(manifest, format!("{source}\nlint: {config}\n")).unwrap();
}

/// Collect findings alongside the exit status so cases can check both.
fn lint_with_config(root: &std::path::Path, strict: bool, success: bool) -> String {
    let mut command = weaft();
    command.arg("lint");
    if strict {
        command.arg("--strict");
    }
    let output = command.arg("--manifest-path").arg(root).output().unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.success(), success, "{stderr}");
    stderr
}

#[test]
fn lint_config_filters_quickstart_fields() {
    for (config, kept, removed) in [
        ("{rules: {WLC003: off}}", "WLC004", "WLC003"),
        ("{rules: {WLC004: off}}", "WLC003", "WLC004"),
        (
            "{allow: {WLC003: [subagent:code-reviewer]}}",
            "WLC004",
            "WLC003",
        ),
    ] {
        let root = tmp_dir("lint-config-fields");
        std::fs::create_dir_all(root.join("agents")).unwrap();
        std::fs::copy(quickstart().join("weaft.yaml"), root.join("weaft.yaml")).unwrap();
        for name in ["code-reviewer", "other-reviewer"] {
            let source =
                std::fs::read_to_string(quickstart().join("agents/code-reviewer.md")).unwrap();
            let source = source.replace("name: code-reviewer", &format!("name: {name}"));
            std::fs::write(root.join(format!("agents/{name}.md")), source).unwrap();
        }
        add_lint_config(&root, config);
        let stderr = lint_with_config(&root, false, true);
        assert!(stderr.contains(kept), "{config}: {stderr}");
        let findings: Vec<_> = stderr
            .lines()
            .filter(|line| line.contains(removed))
            .collect();
        if config.contains("allow") {
            assert_eq!(findings.len(), 1, "{stderr}");
            assert!(findings[0].contains("other-reviewer"), "{stderr}");
        } else {
            assert!(findings.is_empty(), "{config}: {stderr}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn lint_config_validates_rule_selectors() {
    for (config, code, terms) in [
        (
            "{rules: {tools_not_enforced: off}}",
            "WLF004",
            "tools_not_enforced",
        ),
        ("{rules: {no_such_rule: off}}", "WLF004", "no_such_rule"),
        (
            "{rules: {asset_unsupported_by_target: off}}",
            "WLF004",
            "asset_unsupported_by_target",
        ),
        ("{rules: {WLB004: off}}", "WLF004", "weaft-lint"),
        ("{rules: {WLB003: off}}", "WLF001", "WLB003"),
        ("{rules: {duplicate_name: off}}", "WLF001", "WLX001"),
        (
            "{rules: {WLC003: warn, field_not_represented: off}}",
            "WLF001",
            "WLC003",
        ),
        (
            "{allow: {WLC003: [], field_not_represented: []}}",
            "WLF001",
            "WLC003",
        ),
        ("{rules: {WLC003: quiet}}", "WLF001", "quiet"),
        ("false", "WLF001", "lint"),
        ("null", "WLF001", "lint"),
    ] {
        let root = project_with_big_instruction("lint-config-selectors", "codex", 100);
        add_lint_config(&root, config);
        let notice = code == "WLF004";
        let stderr = lint_with_config(&root, true, notice);
        let prefix = format!("{}[{code} ", if notice { "warning" } else { "error" });
        let matching: Vec<_> = stderr
            .lines()
            .filter(|line| line.starts_with(&prefix))
            .collect();
        assert_eq!(matching.len(), 1, "{config}: {stderr}");
        assert!(matching[0].contains(terms), "{config}: {stderr}");
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn lint_config_budget_levels_and_non_configurable_conflicts() {
    for (config, strict, success, expected, absent) in [
        (
            "{rules: {token_budget: off}}",
            false,
            true,
            "warning[WLX002",
            "warning[WLB00",
        ),
        (
            "{rules: {token_budget: warn}}",
            true,
            false,
            "warning[WLB001",
            "error[WLB001",
        ),
        (
            "{rules: {token_budget: off, WLB002: warn}}",
            false,
            false,
            "error[WLF001",
            "",
        ),
        (
            "{rules: {WLX: off}}",
            false,
            false,
            "warning[WLF004",
            "error[WLX002",
        ),
    ] {
        let root = strict_lint_project_at("lint-config-budgets");
        if config.contains("WLX:") {
            let source = std::fs::read_to_string(root.join("skills/dup.md")).unwrap();
            std::fs::write(root.join("skills/another.md"), source).unwrap();
        }
        add_lint_config(&root, config);
        let stderr = lint_with_config(&root, strict, success);
        assert!(stderr.contains(expected), "{config}: {stderr}");
        assert!(
            absent.is_empty() || !stderr.contains(absent),
            "{config}: {stderr}"
        );
        if config.contains("token_budget: warn") {
            assert!(stderr.contains("warning[WLB002"), "{stderr}");
        }
        if config.contains("WLX:") {
            assert!(stderr.contains("error[WLX001"), "{stderr}");
            assert!(stderr.contains("warning[WLX002"), "{stderr}");
            assert_eq!(stderr.matches("warning[WLF004").count(), 1, "{stderr}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

/// A host that drops every kind makes suppression observable for each kind independently.
fn lint_config_drop_fixture(tag: &str) -> PathBuf {
    let root = tmp_dir(tag);
    std::fs::create_dir_all(root.join("skills")).unwrap();
    std::fs::create_dir_all(root.join("agents")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: drops\nversion: 0.1.0\ntargets: {supported: [antigravity]}\nsettings: {}\nparameters: {unused: {type: string, default: value}}\n",
    )
    .unwrap();
    for path in ["skills/x.md", "agents/x.md"] {
        std::fs::write(
            root.join(path),
            "---\nname: x\ndescription: Example.\n---\nBody.\n",
        )
        .unwrap();
    }
    root
}

#[test]
fn lint_config_allow_uses_artifact_kind() {
    for (config, success, expected, absent) in [
        (
            "{allow: {WLC001: [x]}}",
            false,
            &["error[WLF001", "skill:x", "subagent:x"][..],
            &[][..],
        ),
        (
            "{allow: {WLC001: [subagent:x]}}",
            true,
            &["skill `x` targets", "settings `settings` targets"],
            &["subagent `x` targets"],
        ),
        (
            "{allow: {WLC001: [manifest:settings]}}",
            true,
            &["skill `x` targets", "subagent `x` targets"],
            &["settings `settings` targets"],
        ),
        (
            "{allow: {WLC001: [skill:missing], WLT002: [skill:x]}}",
            true,
            &[
                "warning[WLF004",
                "skill:missing",
                "warning[WLT002",
                "skill `x` targets",
            ],
            &[],
        ),
    ] {
        let root = lint_config_drop_fixture("lint-config-allow");
        add_lint_config(&root, config);
        let stderr = lint_with_config(&root, false, success);
        for term in expected {
            assert!(
                stderr.contains(term),
                "{config}: missing {term} in {stderr}"
            );
        }
        for term in absent {
            assert!(
                !stderr.contains(term),
                "{config}: unexpected {term} in {stderr}"
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn lint_config_applies_specific_levels_before_artifact_allowances() {
    for (config, success, expected, absent) in [
        (
            "{rules: {dropped: error}}",
            false,
            &["error[WLC001", "warning[WLF004"][..],
            &[][..],
        ),
        (
            "{rules: {WL: error, WLC: warn, WLC001: error, WLT002: off}, allow: {WLC: [skill:x, subagent:x, manifest:settings]}}",
            true,
            &[],
            &["WLC001", "WLT002"],
        ),
        (
            "{rules: {WLC001: error, WLC: warn, WL: off}}",
            false,
            &["error[WLC001"],
            &["WLT002"],
        ),
    ] {
        let root = lint_config_drop_fixture("lint-config-precedence");
        add_lint_config(&root, config);
        let stderr = lint_with_config(&root, false, success);
        for term in expected {
            assert!(
                stderr.contains(term),
                "{config}: missing {term} in {stderr}"
            );
        }
        for term in absent {
            assert!(
                !stderr.contains(term),
                "{config}: unexpected {term} in {stderr}"
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn lint_config_cannot_hide_hard_byte_or_render_errors() {
    let root = project_with_big_instruction("lint-config-hard-bytes", "codex", 40_000);
    for config in ["{rules: {WL: off}}", "{rules: {WLB003: off}}", "false"] {
        let manifest = root.join("weaft.yaml");
        let source = std::fs::read_to_string(&manifest).unwrap();
        add_lint_config(&root, config);
        let stderr = lint_with_config(&root, false, false);
        assert!(stderr.contains("error[WLB003"), "{config}: {stderr}");
        std::fs::write(manifest, source).unwrap();
    }
    std::fs::remove_dir_all(root).unwrap();

    let root = project_with_big_instruction("lint-config-render", "codex", 100);
    add_lint_config(&root, "{rules: {render: off}}");
    std::fs::write(
        root.join("instructions/big.md"),
        "---\nname: big\ndescription: Example.\n---\n{{ host.unknown_field }}",
    )
    .unwrap();
    let stderr = lint_with_config(&root, false, false);
    assert_eq!(stderr.matches("error[WLT001").count(), 1, "{stderr}");
    assert!(stderr.contains("error[WLF001"), "{stderr}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_config_is_ignored_by_other_commands_and_hidden_from_templates() {
    for config in ["false", "{allow: {WLC003: no-list}, rules: []}"] {
        let root = project_with_big_instruction("lint-config-ignore", "codex", 100);
        add_lint_config(&root, config);
        for args in [
            &["build", "--out", "dist", "--manifest-path"][..],
            &["preview", "--target", "codex", "--manifest-path"],
            &["tokens", "--manifest-path"],
        ] {
            weaft()
                .current_dir(&root)
                .args(args)
                .arg(&root)
                .assert()
                .success();
        }
        std::fs::write(
            root.join("instructions/big.md"),
            "---\nname: big\ndescription: Example.\n---\n{{ project.lint }}",
        )
        .unwrap();
        weaft()
            .args(["preview", "--target", "codex", "--manifest-path"])
            .arg(&root)
            .assert()
            .failure()
            .stderr(predicate::str::contains("undefined"));
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn lint_config_duplicate_yaml_keys_are_only_an_error_for_lint() {
    let root = project_with_big_instruction("lint-config-duplicate-key", "codex", 100);
    add_lint_config(&root, "{rules: {WLC003: off, WLC003: warn}}");

    weaft()
        .args(["lint", "--manifest-path"])
        .arg(&root)
        .assert()
        .failure()
        .stderr(predicate::str::contains("error[WLF001 lint-config]"))
        .stderr(predicate::str::contains("duplicate entry"))
        .stderr(predicate::str::contains("WLC003"));
    for args in [
        &["build", "--out", "dist", "--manifest-path"][..],
        &["preview", "--target", "codex", "--manifest-path"],
        &["tokens", "--manifest-path"],
    ] {
        weaft()
            .current_dir(&root)
            .args(args)
            .arg(&root)
            .assert()
            .success();
    }
    let manifest = root.join("weaft.yaml");
    let source = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(
        manifest,
        format!("{source}settings: {{example: one, example: two}}\n"),
    )
    .unwrap();
    weaft()
        .args(["preview", "--target", "codex", "--manifest-path"])
        .arg(&root)
        .assert()
        .failure()
        .stderr(predicate::str::contains("settings: duplicate entry"))
        .stderr(predicate::str::contains("lint.rules: duplicate entry").not());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_config_bare_allowance_requires_one_declaration() {
    let root = lint_config_drop_fixture("lint-config-duplicate-artifact");
    let source = root.join("agents/x.md");
    std::fs::copy(source, root.join("agents/second.md")).unwrap();
    std::fs::remove_dir_all(root.join("skills")).unwrap();
    add_lint_config(&root, "{allow: {WLC001: [x]}}");

    let stderr = lint_with_config(&root, false, false);
    assert!(
        stderr.contains("error[WLF001") && stderr.contains("subagent:x"),
        "{stderr}"
    );
    assert!(stderr.contains("error[WLX001"), "{stderr}");
    assert_eq!(
        stderr.matches("warning[WLC001 dropped]: subagent").count(),
        2,
        "{stderr}"
    );
    std::fs::remove_dir_all(root).unwrap();
}

/// An explicit `--target` compiles a flat project for a known host even when `supported` omits it
/// (`select_targets`). Plugin narrowing must not change this rule for flat projects.
#[test]
fn flat_explicit_target_outside_supported_still_compiles() {
    let root = project_with_one_skill("flat-explicit-target", "claude-code");
    let out = root.with_extension("dist");
    drop(std::fs::remove_dir_all(&out));

    weaft()
        .args(["build", "--target", "cursor", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .success();
    assert!(
        out.join("cursor/rules/cleaner.mdc").is_file(),
        "cursor rule must be written"
    );

    for sub in ["preview", "tokens"] {
        weaft()
            .args([sub, "--target", "cursor", "--manifest-path"])
            .arg(&root)
            .assert()
            .success()
            .stdout(predicate::str::contains("cleaner"));
    }

    drop(std::fs::remove_dir_all(&root));
    drop(std::fs::remove_dir_all(&out));
}

#[test]
fn flat_param_error_precedes_target_selection() {
    let root = tmp_dir("flat-param-first");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: p\nversion: 0.1.0\nparameters:\n  strict:\n    type: bool\n",
    )
    .unwrap();
    for sub in ["build", "preview", "tokens"] {
        let mut cmd = weaft();
        cmd.args([
            sub,
            "--target",
            "nope",
            "--param",
            "strict=maybe",
            "--manifest-path",
        ])
        .arg(&root);
        if sub == "build" {
            cmd.arg("--out").arg(root.join("dist"));
        }
        let assert = cmd.assert().failure();
        let stderr = String::from_utf8_lossy(&assert.get_output().stderr).into_owned();
        assert!(
            stderr.contains("weaft::param::type_mismatch"),
            "{sub}: the bad --param must fail first; got: {stderr}"
        );
        assert!(
            !stderr.contains("weaft::target::unknown"),
            "{sub}: target selection must not run before parameter validation; got: {stderr}"
        );
    }
    drop(std::fs::remove_dir_all(&root));
}

// --- Plugin collection regressions: bare manifest & project-root containment ---

/// Create a minimal plugin collection fixture targeting `claude-code` with one plugin (`alpha`)
/// containing one directory skill (`greeter`) whose body is `skill_body`.
fn collection_fixture(tag: &str, skill_body: &str) -> PathBuf {
    let root = tmp_dir(tag);
    std::fs::create_dir_all(root.join("plugins/alpha/skills/greeter")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        format!(
            "name: {tag}\nversion: 0.1.0\ndescription: Test collection.\n\
             plugins_dir: plugins\ntargets:\n  supported:\n    - claude-code\n\
             marketplace:\n  name: test-market\n  owner:\n    name: test-owner\n"
        ),
    )
    .unwrap();
    std::fs::write(
        root.join("plugins/alpha/plugin.yaml"),
        "description: Plugin alpha.\nversion: 1.0.0\nauthor:\n  name: test-owner\n",
    )
    .unwrap();
    std::fs::write(
        root.join("plugins/alpha/skills/greeter/SKILL.md"),
        format!("---\nname: greeter\ndescription: a collection skill.\n---\n{skill_body}"),
    )
    .unwrap();
    root
}

/// Assert that no file anywhere under `dir` contains `sentinel` (and handle a missing `dir`
/// cleanly, since a rejected build may emit nothing).
#[cfg(unix)]
fn assert_no_file_contains(dir: &std::path::Path, sentinel: &str) {
    fn walk(dir: &std::path::Path, sentinel: &str) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, sentinel);
            } else if let Ok(bytes) = std::fs::read(&path) {
                let text = String::from_utf8_lossy(&bytes);
                assert!(
                    !text.contains(sentinel),
                    "emitted file {} must not contain external sentinel {sentinel:?}",
                    path.display(),
                );
            }
        }
    }
    walk(dir, sentinel);
}

/// Regression test: bare `weaft.yaml` (without `--manifest-path`) works from a collection root
/// across `build`, `lint`, `preview`, and `tokens`.
#[test]
fn collection_bare_manifest_works_from_collection_root() {
    let root = collection_fixture("bare-manifest", "Hello from bare manifest.\n");
    let out = tmp_dir("bare-manifest-out");

    weaft()
        .current_dir(&root)
        .args(["build", "--target", "claude-code", "--out"])
        .arg(&out)
        .assert()
        .success();

    let emitted = out.join("claude-code/plugins/alpha/skills/greeter/SKILL.md");
    assert!(
        emitted.is_file(),
        "build from collection root must emit {}",
        emitted.display(),
    );
    let emitted_text = std::fs::read_to_string(&emitted).expect("read emitted SKILL.md");
    assert!(
        emitted_text.contains("Hello from bare manifest."),
        "emitted SKILL.md must contain rendered body; got:\n{emitted_text}",
    );

    weaft()
        .current_dir(&root)
        .arg("lint")
        .assert()
        .success()
        .stderr(predicate::str::contains("no issues found"));

    weaft()
        .current_dir(&root)
        .args(["preview", "--target", "claude-code"])
        .assert()
        .success()
        .stdout(predicate::str::contains("greeter"))
        .stdout(predicate::str::contains("Hello from bare manifest."));

    weaft()
        .current_dir(&root)
        .args(["tokens", "--target", "claude-code"])
        .assert()
        .success()
        .stdout(predicate::str::contains("claude-code"))
        .stdout(predicate::str::contains("[alpha] greeter:"));

    drop(std::fs::remove_dir_all(&root));
    drop(std::fs::remove_dir_all(&out));
}

/// Regression test: collection build rejects a nested skill `SKILL.md` symlink resolving outside
/// the project root without emitting external content.
#[cfg(unix)]
#[test]
fn collection_rejects_out_of_project_nested_source_symlink() {
    const SENTINEL: &str = "OUTSIDE_SOURCE_SECRET";
    let root = collection_fixture("nested-source-symlink", "placeholder\n");
    let outside = tmp_dir("nested-source-outside");
    let out = tmp_dir("nested-source-out");
    std::fs::create_dir_all(&outside).unwrap();

    let outside_skill = outside.join("SKILL.md");
    std::fs::write(
        &outside_skill,
        format!("---\nname: greeter\ndescription: leaked skill.\n---\n{SENTINEL}\n"),
    )
    .unwrap();
    let skill_md = root.join("plugins/alpha/skills/greeter/SKILL.md");
    std::fs::remove_file(&skill_md).unwrap();
    std::os::unix::fs::symlink(&outside_skill, &skill_md).unwrap();

    weaft()
        .args(["build", "--target", "claude-code", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .failure()
        .stderr(predicate::str::contains("skills/greeter/SKILL.md"))
        .stderr(predicate::str::contains("resolves outside the project"));

    assert_no_file_contains(&out, SENTINEL);

    drop(std::fs::remove_dir_all(&root));
    drop(std::fs::remove_dir_all(&outside));
    drop(std::fs::remove_dir_all(&out));
}

/// Regression test: collection build rejects a nested template symlink inside a skill directory
/// resolving outside the project root.
#[cfg(unix)]
#[test]
fn collection_rejects_out_of_project_nested_include_symlink() {
    const SENTINEL: &str = "OUTSIDE_NESTED_INCLUDE_SECRET";
    let root = collection_fixture(
        "nested-include-symlink",
        "{% include \"phases/leak.md\" %}\n",
    );
    let outside = tmp_dir("nested-include-outside");
    let out = tmp_dir("nested-include-out");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::create_dir_all(root.join("plugins/alpha/skills/greeter/phases")).unwrap();

    let outside_phase = outside.join("leak.md");
    std::fs::write(&outside_phase, format!("{SENTINEL}\n")).unwrap();
    std::os::unix::fs::symlink(
        &outside_phase,
        root.join("plugins/alpha/skills/greeter/phases/leak.md"),
    )
    .unwrap();

    weaft()
        .args(["build", "--target", "claude-code", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .failure()
        .stderr(predicate::str::contains("phases/leak.md"))
        .stderr(predicate::str::contains("resolves outside the project"));

    assert_no_file_contains(&out, SENTINEL);

    drop(std::fs::remove_dir_all(&root));
    drop(std::fs::remove_dir_all(&outside));
    drop(std::fs::remove_dir_all(&out));
}

/// Regression test: collection build rejects an out-of-project template reached through an
/// in-project symlinked subdirectory, exercising the template loader containment check directly.
#[cfg(unix)]
#[test]
fn collection_rejects_out_of_project_include_via_in_project_dir_symlink() {
    const SENTINEL: &str = "OUTSIDE_LOADER_INCLUDE_SECRET";
    let root = collection_fixture(
        "nested-include-via-dir",
        "{% include \"phases/leak.md\" %}\n",
    );
    let outside = tmp_dir("nested-include-via-dir-outside");
    let out = tmp_dir("nested-include-via-dir-out");
    std::fs::create_dir_all(&outside).unwrap();
    let shared_phases = root.join("shared-phases");
    std::fs::create_dir_all(&shared_phases).unwrap();

    let outside_phase = outside.join("leak.md");
    std::fs::write(&outside_phase, format!("{SENTINEL}\n")).unwrap();
    std::os::unix::fs::symlink(&outside_phase, shared_phases.join("leak.md")).unwrap();
    std::os::unix::fs::symlink(
        &shared_phases,
        root.join("plugins/alpha/skills/greeter/phases"),
    )
    .unwrap();

    weaft()
        .args(["build", "--target", "claude-code", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .failure()
        .stderr(predicate::str::contains("phases/leak.md"))
        .stderr(predicate::str::contains("resolves outside the project"));

    assert_no_file_contains(&out, SENTINEL);

    drop(std::fs::remove_dir_all(&root));
    drop(std::fs::remove_dir_all(&outside));
    drop(std::fs::remove_dir_all(&out));
}

/// Regression test: collection build rejects a shared `fragments/` directory symlink resolving
/// outside the project root.
#[cfg(unix)]
#[test]
fn collection_rejects_shared_fragments_dir_outside_project() {
    const SENTINEL: &str = "OUTSIDE_FRAGMENT_SECRET";
    let root = collection_fixture(
        "external-fragments-dir",
        "{% include \"fragments/leak.md\" %}\n",
    );
    let outside = tmp_dir("external-fragments-outside");
    let out = tmp_dir("external-fragments-out");
    let outside_fragments = outside.join("fragments");
    std::fs::create_dir_all(&outside_fragments).unwrap();
    std::fs::write(outside_fragments.join("leak.md"), format!("{SENTINEL}\n")).unwrap();

    std::os::unix::fs::symlink(&outside_fragments, root.join("fragments")).unwrap();

    weaft()
        .args(["build", "--target", "claude-code", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .failure()
        .stderr(predicate::str::contains("fragments"))
        .stderr(predicate::str::contains("resolves outside the project"));

    assert_no_file_contains(&out, SENTINEL);

    drop(std::fs::remove_dir_all(&root));
    drop(std::fs::remove_dir_all(&outside));
    drop(std::fs::remove_dir_all(&out));
}

/// Regression test: collection build allows legitimate in-project `fragments/` and nested phase
/// includes and emits their rendered content.
#[test]
fn collection_allows_in_project_fragment_and_nested_phase_includes() {
    let root = collection_fixture(
        "in-project-includes",
        "{% include \"fragments/shared.md\" %}\n{% include \"phases/intro.md\" %}\n",
    );
    let out = tmp_dir("in-project-includes-out");

    std::fs::create_dir_all(root.join("fragments")).unwrap();
    std::fs::write(
        root.join("fragments/shared.md"),
        "SHARED_IN_PROJECT_FRAGMENT\n",
    )
    .unwrap();
    std::fs::create_dir_all(root.join("plugins/alpha/skills/greeter/phases")).unwrap();
    std::fs::write(
        root.join("plugins/alpha/skills/greeter/phases/intro.md"),
        "NESTED_IN_PROJECT_PHASE\n",
    )
    .unwrap();

    weaft()
        .args(["build", "--target", "claude-code", "--manifest-path"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .assert()
        .success();

    let emitted = out.join("claude-code/plugins/alpha/skills/greeter/SKILL.md");
    assert!(emitted.is_file(), "expected emitted {}", emitted.display());
    let text = std::fs::read_to_string(&emitted).expect("read emitted SKILL.md");
    assert!(
        text.contains("SHARED_IN_PROJECT_FRAGMENT"),
        "emitted SKILL.md must include the shared fragment; got:\n{text}",
    );
    assert!(
        text.contains("NESTED_IN_PROJECT_PHASE"),
        "emitted SKILL.md must include the nested phase; got:\n{text}",
    );

    drop(std::fs::remove_dir_all(&root));
    drop(std::fs::remove_dir_all(&out));
}

#[cfg(unix)]
#[test]
fn collection_ignores_unrelated_optional_docs_link() {
    let root = collection_fixture("unused-docs-link", "Hello from the collection.\n");
    let docs = root.join("plugins/alpha/docs");
    std::fs::create_dir(&docs).unwrap();
    std::os::unix::fs::symlink("optional-notes.md", docs.join("notes.md")).unwrap();

    weaft()
        .current_dir(&root)
        .args(["preview", "--target", "claude-code"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Hello from the collection."));

    drop(std::fs::remove_dir_all(&root));
}

#[cfg(unix)]
#[test]
fn collection_keeps_local_template_precedence_over_shared_fragment_links() {
    let root = collection_fixture(
        "shared-fragment-link",
        "{% include \"fragments/note.md\" %}\n",
    );
    let shared = root.join("fragments");
    let local = root.join("plugins/alpha/skills/greeter/fragments");
    std::fs::create_dir(&shared).unwrap();
    std::fs::create_dir(&local).unwrap();
    std::fs::write(shared.join("shared.md"), "A shared note.").unwrap();
    std::fs::write(local.join("note.md"), "A local note.").unwrap();
    std::os::unix::fs::symlink("shared.md", shared.join("note.md")).unwrap();

    weaft()
        .current_dir(&root)
        .args(["preview", "--target", "claude-code"])
        .assert()
        .success()
        .stdout(predicate::str::contains("A local note."));

    drop(std::fs::remove_dir_all(&root));
}

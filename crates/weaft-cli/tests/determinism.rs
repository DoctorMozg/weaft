//! Determinism guarantees (C-DETERMINISM).
//!
//! These end-to-end tests drive the `weaft` binary against `examples/quickstart` and assert the
//! reproducibility properties the spec requires of emitted output:
//!
//! - **Byte-identical across runs** — two independent builds of the same source produce the same
//!   set of relative paths *and* byte-identical contents for every file. This is the load-bearing
//!   guarantee; it transitively proves run-invariance (no wall-clock, no `HashMap` iteration order,
//!   no `read_dir` order leaking into output).
//! - **No host-path leakage** — emitted *contents* embed no absolute filesystem path, no Windows
//!   drive letter, and no backslash path separator, so an artifact built on one machine is
//!   byte-identical to one built on another (C-DETERMINISM "no absolute filesystem paths").
//! - **No wall-clock timestamps** — emitted contents embed no `YYYY-MM-DD` date that would vary
//!   run-to-run. A light guard; the two-build-identical test is the stronger proof.
//!
//! Determinism was designed into the pipeline throughout (array-indexed capability table, ordered
//! field-maps, parser sort, `BTreeMap` merge, EOL/separator normalization in `merge_and_check`), so
//! these are expected to pass now — they are **regression guards** that fail the build if a future
//! change reintroduces non-determinism. The contents guards may pass vacuously on today's clean
//! quickstart; that is intended.

use assert_cmd::Command;
use predicates::prelude::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

fn weaft() -> Command {
    Command::cargo_bin("weaft").unwrap()
}

/// The quickstart project that every determinism check builds (the `cli_tests.rs` /
/// `compile_tests.rs` convention: `CARGO_MANIFEST_DIR` + `../../examples/quickstart`).
fn example_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/quickstart")
}

/// A unique, collision-free temp directory for one build output. The tag plus the process id plus a
/// monotonic counter keeps two builds in the *same* test (and across parallel tests) from sharing a
/// directory — the byte-identity test depends on the two output trees being entirely independent.
fn unique_out(tag: &str) -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "weaft-determinism-{}-{}-{}",
        tag,
        std::process::id(),
        n
    ));
    drop(std::fs::remove_dir_all(&dir));
    dir
}

/// Build the quickstart into `out` via the `weaft` binary, asserting success. Exercising the real
/// binary (not the in-process pipeline) is deliberate: it covers `run()`'s file-writing path, which
/// is where any separator/EOL normalization must finally hold.
fn build_quickstart_into(out: &Path) {
    weaft()
        .args(["build", "--manifest-path"])
        .arg(example_root())
        .arg("--out")
        .arg(out)
        .assert()
        .success();
}

/// Recursively collect every regular file under `root` as `relative_path -> bytes`, keyed on a
/// normalized forward-slash relative path so two trees are comparable regardless of host separator.
/// A `BTreeMap` gives a deterministic, order-independent comparison (the test asserts on the whole
/// map, so insertion/`read_dir` order is irrelevant).
fn collect_tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(dir: &Path, root: &Path, acc: &mut BTreeMap<String, Vec<u8>>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, root, acc);
            } else if path.is_file() {
                let rel = path
                    .strip_prefix(root)
                    .expect("entry is under root")
                    .to_string_lossy()
                    .replace('\\', "/");
                let bytes = std::fs::read(&path).expect("read emitted file");
                acc.insert(rel, bytes);
            }
        }
    }
    let mut acc = BTreeMap::new();
    walk(root, root, &mut acc);
    acc
}

#[test]
fn two_builds_produce_byte_identical_trees() {
    // The keystone C-DETERMINISM guarantee: building the same source twice, into two independent
    // output directories, yields the same set of relative paths AND byte-identical contents for
    // every file. Comparing the two whole `(relpath -> bytes)` maps proves both the file SET and
    // each file's BYTES match — and transitively rules out any run-varying input (timestamps,
    // hash-map iteration order, directory read order) reaching the emitted output.
    let out_a = unique_out("identity-a");
    let out_b = unique_out("identity-b");

    build_quickstart_into(&out_a);
    build_quickstart_into(&out_b);

    let tree_a = collect_tree(&out_a);
    let tree_b = collect_tree(&out_b);

    // A non-empty build is a precondition: an empty tree would let this test pass vacuously.
    assert!(
        !tree_a.is_empty(),
        "the quickstart build must emit at least one file (else the identity check is vacuous)",
    );

    // Compare the path SETS first so a divergence surfaces as a readable path diff rather than an
    // opaque "byte maps differ".
    let paths_a: Vec<&String> = tree_a.keys().collect();
    let paths_b: Vec<&String> = tree_b.keys().collect();
    assert_eq!(
        paths_a, paths_b,
        "two builds must emit the identical set of relative file paths",
    );

    // Then assert byte-for-byte equality of the full maps (paths + contents together).
    assert!(
        tree_a == tree_b,
        "two builds of the same source must be byte-identical; the following paths differ: {:?}",
        tree_a
            .iter()
            .filter(|(k, v)| tree_b.get(*k) != Some(*v))
            .map(|(k, _)| k)
            .collect::<Vec<_>>(),
    );

    drop(std::fs::remove_dir_all(&out_a));
    drop(std::fs::remove_dir_all(&out_b));
}

#[test]
fn emitted_contents_contain_no_absolute_paths_or_windows_separators() {
    // C-DETERMINISM "no absolute filesystem paths": emitted CONTENTS must not embed a build-machine
    // path, a Windows drive letter, or a backslash path separator — any of those would make output
    // vary by host or OS. This is a regression guard: today's quickstart is clean, so it may pass
    // vacuously; it bites if a future change interpolates an absolute path into emitted bytes.
    let out = unique_out("no-abs-paths");
    build_quickstart_into(&out);

    let tree = collect_tree(&out);
    assert!(
        !tree.is_empty(),
        "the build must emit files for the no-absolute-path guard to be meaningful",
    );

    for (rel, bytes) in &tree {
        let text = String::from_utf8(bytes.clone())
            .unwrap_or_else(|_| panic!("emitted file `{rel}` must be valid utf-8 text"));

        assert!(
            !text.contains("/home/"),
            "emitted `{rel}` must not embed an absolute `/home/...` path (host-path leak)",
        );
        // A literal temp-dir leak (e.g. the `--out` path interpolated into a file) would also be a
        // host-specific path; assert the output directory's own path never appears in contents.
        assert!(
            !text.contains(&out.to_string_lossy().to_string()),
            "emitted `{rel}` must not embed the build output directory path (host-path leak)",
        );
        assert!(
            !contains_windows_drive_letter(&text),
            "emitted `{rel}` must not embed a `C:\\`-style Windows drive letter (host-path leak)",
        );
        // The merge stage normalizes path separators to `/`; emitted contents likewise carry no
        // backslash path separators (the quickstart authors none). Guards against a Windows path
        // (or an unnormalized separator) leaking into a file body.
        assert!(
            !text.contains('\\'),
            "emitted `{rel}` must not embed a backslash path separator (separators normalize to /)",
        );
    }

    drop(std::fs::remove_dir_all(&out));
}

#[test]
fn emitted_contents_contain_no_wall_clock_dates() {
    // Light run-invariance guard: emitted contents must not embed an obvious `YYYY-MM-DD` calendar
    // date, which would vary run-to-run and break reproducibility. The two-build-identical test is
    // the stronger proof of run-invariance; this catches a date string directly so a regression is
    // diagnosed at its source rather than as a mysterious byte diff.
    let out = unique_out("no-timestamps");
    build_quickstart_into(&out);

    let tree = collect_tree(&out);
    assert!(
        !tree.is_empty(),
        "the build must emit files for the no-timestamp guard to be meaningful",
    );

    for (rel, bytes) in &tree {
        let text = String::from_utf8(bytes.clone())
            .unwrap_or_else(|_| panic!("emitted file `{rel}` must be valid utf-8 text"));
        if let Some(found) = first_iso_date(&text) {
            panic!(
                "emitted `{rel}` embeds a wall-clock date `{found}` that would vary run-to-run; \
                 builds must be timestamp-free",
            );
        }
    }

    drop(std::fs::remove_dir_all(&out));
}

/// True if `text` contains a `C:\`-style Windows drive-letter prefix: a single ASCII letter
/// (not part of a multi-letter URI scheme like `https://`) followed by `:\` or `:/`.
fn contains_windows_drive_letter(text: &str) -> bool {
    let bytes = text.as_bytes();
    (0..bytes.len().saturating_sub(2)).any(|i| {
        let preceded_by_ident = i > 0 && bytes[i - 1].is_ascii_alphanumeric();
        !preceded_by_ident
            && bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && (bytes[i + 2] == b'\\' || bytes[i + 2] == b'/')
    })
}

/// Return the first `YYYY-MM-DD` substring in `text`, if any. A deliberately narrow shape (four
/// digits, dash, two digits, dash, two digits) so version-like tokens such as `claude-sonnet-4-5`
/// never match — only a full ISO calendar date does.
fn first_iso_date(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    bytes.windows(10).find_map(|w| {
        let is_iso = w[0].is_ascii_digit()
            && w[1].is_ascii_digit()
            && w[2].is_ascii_digit()
            && w[3].is_ascii_digit()
            && w[4] == b'-'
            && w[5].is_ascii_digit()
            && w[6].is_ascii_digit()
            && w[7] == b'-'
            && w[8].is_ascii_digit()
            && w[9].is_ascii_digit();
        is_iso.then(|| String::from_utf8_lossy(w).into_owned())
    })
}

#[test]
fn sourcemaps_are_byte_identical_for_different_output_directories() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sourcemap");
    let out_a = unique_out("sourcemap-a");
    let out_b = unique_out("sourcemap-b");
    for out in [&out_a, &out_b] {
        weaft()
            .args(["build", "--sourcemap", "--manifest-path"])
            .arg(&fixture)
            .arg("--out")
            .arg(out)
            .assert()
            .success();
    }

    for host in ["codex", "claude-code"] {
        let relative = format!(".weaft/{host}.sourcemap.json");
        let first = std::fs::read_to_string(out_a.join(&relative)).unwrap();
        let second = std::fs::read_to_string(out_b.join(&relative)).unwrap();
        assert_eq!(first, second, "{host} sidecar changed with --out");
        for out in [&out_a, &out_b] {
            assert!(!first.contains(out.file_name().unwrap().to_str().unwrap()));
        }
    }

    drop(std::fs::remove_dir_all(&out_a));
    drop(std::fs::remove_dir_all(&out_b));
}

#[test]
fn two_plugin_build_is_deterministic() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugin-collection");
    let out_a = unique_out("plugin-collection-a");
    let out_b = unique_out("plugin-collection-b");

    for out in [&out_a, &out_b] {
        weaft()
            .args(["build", "--manifest-path"])
            .arg(&fixture)
            .arg("--out")
            .arg(out)
            .assert()
            .success();
    }

    let tree_a = collect_tree(&out_a);
    let tree_b = collect_tree(&out_b);
    assert!(!tree_a.is_empty());
    assert_eq!(tree_a, tree_b, "two builds must be byte-identical");

    for (rel, bytes) in &tree_a {
        let text = String::from_utf8(bytes.clone())
            .unwrap_or_else(|_| panic!("emitted `{rel}` must be valid UTF-8"));
        assert!(!text.contains("/home/"), "`{rel}` embeds /home/");
        assert!(
            !text.contains(&out_a.to_string_lossy().to_string()),
            "`{rel}` embeds --out dir"
        );
        assert!(
            !contains_windows_drive_letter(&text),
            "`{rel}` embeds Windows drive letter"
        );
        if Path::new(rel)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ts"))
        {
            if let Err(reason) = check_ts_backslashes(&text) {
                panic!("`{rel}` failed TS backslash check: {reason}");
            }
        } else {
            assert!(!text.contains('\\'), "`{rel}` embeds backslash");
        }
        assert!(
            first_iso_date(&text).is_none(),
            "`{rel}` embeds ISO date: {:?}",
            first_iso_date(&text)
        );
    }

    drop(std::fs::remove_dir_all(&out_a));
    drop(std::fs::remove_dir_all(&out_b));
}

/// Verify a generated `.ts` file embeds no raw backslashes outside JSON string literals,
/// no invalid JSON escapes, and no decoded backslashes (e.g. escaped Windows paths) inside
/// double-quoted JSON string literals.
fn check_ts_backslashes(text: &str) -> Result<(), String> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                if bytes[i] == b'\\' {
                    return Err(format!("raw backslash in TS line comment at byte {i}"));
                }
                i += 1;
            }
        } else if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i < bytes.len() {
                if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                    i += 2;
                    break;
                }
                if bytes[i] == b'\\' {
                    return Err(format!("raw backslash in TS block comment at byte {i}"));
                }
                i += 1;
            }
        } else if bytes[i] == b'"' {
            i = scan_ts_json_string(text, i)?;
        } else if bytes[i] == b'\\' {
            return Err(format!(
                "raw backslash outside TS string literal at byte {i}"
            ));
        } else {
            i += 1;
        }
    }
    Ok(())
}

/// Scan a double-quoted JSON string literal starting at `start`, validate its JSON escapes,
/// reject any decoded backslash, and return the byte index immediately after the closing quote.
fn scan_ts_json_string(text: &str, start: usize) -> Result<usize, String> {
    let bytes = text.as_bytes();
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                if i + 1 >= bytes.len() {
                    return Err(format!(
                        "unterminated escape in TS string literal at byte {start}"
                    ));
                }
                i += 2;
            },
            b'"' => {
                let slice = &text[start..=i];
                let decoded: String = serde_json::from_str(slice).map_err(|err| {
                    format!("invalid JSON string literal `{slice}` at byte {start}: {err}")
                })?;
                if decoded.contains('\\') {
                    return Err(format!(
                        "TS string literal `{slice}` decodes to contain a backslash"
                    ));
                }
                return Ok(i + 1);
            },
            b'\n' | b'\r' => {
                return Err(format!("unterminated TS string literal at byte {start}"));
            },
            _ => i += 1,
        }
    }
    Err(format!("unterminated TS string literal at byte {start}"))
}

#[test]
fn ts_backslash_check_rejects_raw_windows_path_in_comment() {
    let ts = "// generated\\new\\reports\nexport default {};\n";
    assert!(
        check_ts_backslashes(ts).is_err(),
        "raw Windows path in TS comment must be rejected"
    );

    let block = "/* generated\\new\\reports */\nexport default {};\n";
    assert!(
        check_ts_backslashes(block).is_err(),
        "raw Windows path in TS block comment must be rejected"
    );
}

#[test]
fn ts_backslash_check_accepts_valid_json_escapes() {
    let ts = "// Generated by weaft.\nconst msg = \"line1\\n\\\"quoted\\\"\\r\\t\\u0001\";\n";
    assert_eq!(check_ts_backslashes(ts), Ok(()));
}

#[test]
fn ts_backslash_check_rejects_escaped_windows_path_in_string() {
    let ts = "const path = \"foo\\\\bar\";\n";
    assert!(
        check_ts_backslashes(ts).is_err(),
        "escaped Windows path in TS string literal must be rejected"
    );

    let invalid_escape = "const bad = \"foo\\qbar\";\n";
    assert!(
        check_ts_backslashes(invalid_escape).is_err(),
        "invalid JSON escape in TS string literal must be rejected"
    );
}

fn build_newline_fixture(root: &Path, host: &str) -> Command {
    let mut cmd = weaft();
    cmd.args(["build", "--target", host, "--manifest-path"])
        .arg(root)
        .arg("--out")
        .arg(root.join("dist"));
    cmd
}

const REVIEW_AGENT_PHASE_FIXTURE: &str = concat!(
    "---\nname: review\ndescription: Review changes.\n---\n",
    "Review changes.\n",
    "{% set phase %}{% include 'phases/check.md' %}{% endset %}",
    "Captured: {{ phase | length }}",
);

fn write_agent_newline_fixture(root: &Path) {
    use std::fs;

    let plugin = root.join("plugins/reviewer");
    fs::create_dir_all(plugin.join("agents")).unwrap();
    fs::create_dir_all(plugin.join("phases")).unwrap();
    fs::create_dir_all(plugin.join("skills")).unwrap();
    fs::write(
        plugin.join("skills/check.md"),
        "---\nname: check\ndescription: Check changes.\n---\nCheck changes.\n",
    )
    .unwrap();
    fs::write(
        root.join("weaft.yaml"),
        "name: newline-fixture\nversion: 0.1.0\nplugins_dir: plugins\ntargets:\n  supported: [codex, opencode]\nmarketplace: {name: newline-test, owner: {name: Tester}}\n",
    )
    .unwrap();
    fs::write(
        plugin.join("plugin.yaml"),
        "description: Reviewer plugin.\nversion: 1.0.0\nauthor:\n  name: Reviewer\n",
    )
    .unwrap();
}

#[test]
fn encoded_agent_prompts_and_sourcemap_match_across_line_endings() {
    use std::fs;
    use weaft_hosts::sourcemap::{SourceMap, fnv1a64_hex, sidecar_path};

    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    write_agent_newline_fixture(root);
    let plugin = root.join("plugins/reviewer");
    let build = |ending: &str, output_name: &str| {
        fs::write(plugin.join("phases/check.md"), format!("Phase{ending}")).unwrap();
        fs::write(
            plugin.join("agents/review.md"),
            format!("{REVIEW_AGENT_PHASE_FIXTURE}{ending}"),
        )
        .unwrap();
        let out = root.join(output_name);
        weaft()
            .args(["build", "--sourcemap", "--manifest-path"])
            .arg(root)
            .arg("--out")
            .arg(&out)
            .assert()
            .success();
        out
    };
    let lf = build("\n", "lf");
    let crlf = build("\r\n", "crlf");

    let codex_path = "codex/plugins/reviewer/roles/review.md";
    let codex_lf = fs::read_to_string(lf.join(codex_path)).unwrap();
    let codex_crlf = fs::read_to_string(crlf.join(codex_path)).unwrap();
    assert_eq!(codex_lf, "Review changes.\nCaptured: 6\n");
    assert_eq!(codex_crlf, codex_lf);

    let opencode_path = "opencode/plugins/reviewer/index.ts";
    let opencode_lf = fs::read_to_string(lf.join(opencode_path)).unwrap();
    let opencode_crlf = fs::read_to_string(crlf.join(opencode_path)).unwrap();
    assert!(opencode_lf.contains(r#"system: "Review changes.\nCaptured: 6\n""#));
    assert_eq!(opencode_crlf, opencode_lf);

    let read_map = |out| {
        SourceMap::from_json(&fs::read_to_string(sidecar_path(out, "codex")).unwrap()).unwrap()
    };
    let map = read_map(&lf);
    let agent = map
        .files
        .iter()
        .find(|file| file.path == "plugins/reviewer/roles/review.md")
        .unwrap();
    assert_eq!(agent.fnv1a64, fnv1a64_hex(codex_lf.as_bytes()));
    assert_eq!(read_map(&crlf), map);
}

fn write_instruction(root: &Path, name: &str, body: &str) {
    std::fs::write(
        root.join("instructions").join(format!("{name}.md")),
        format!("---\nname: {name}\ndescription: Boundary section.\n---\n{body}\n"),
    )
    .unwrap();
}

fn assert_newline_boundary(root: &Path, host: &str, path: &str, expected: &str, limit: usize) {
    let size = expected.len();
    std::fs::write(
        root.join("weaft.yaml"),
        format!("name: newline-boundary\nversion: 0.1.0\ntargets:\n  supported: [{host}]\n"),
    )
    .unwrap();
    let result = build_newline_fixture(root, host).assert();
    if size <= limit {
        result.success();
    } else {
        result.code(1).stderr(
            predicate::str::contains("WLB003 hard-bytes")
                .and(predicate::str::contains(format!("{path} is {size} bytes")))
                .and(predicate::str::contains(format!("{limit}-byte limit"))),
        );
    }
    let bytes = std::fs::read(root.join("dist").join(host).join(path)).unwrap();
    assert_eq!(bytes.len(), size, "{host}/{path} has the wrong byte count");
    assert!(
        bytes == expected.as_bytes(),
        "{host}/{path} has unexpected bytes"
    );
}

fn assert_codex_newline_boundary(size: usize) {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    std::fs::create_dir(root.join("instructions")).unwrap();
    let padding = "x".repeat(size - b"First\n\n\n".len());
    write_instruction(root, "b", &padding);
    write_instruction(root, "a", "First");

    let expected = format!("First\n\n{padding}\n");
    assert_eq!(expected.len(), size);
    assert_newline_boundary(root, "codex", "AGENTS.md", &expected, 32_768);
}

#[test]
fn codex_merged_sections_with_newlines_pass_one_byte_below_cap() {
    assert_codex_newline_boundary(32_767);
}

#[test]
fn codex_merged_sections_with_newlines_pass_at_cap() {
    assert_codex_newline_boundary(32_768);
}

#[test]
fn codex_frontmatter_blank_line_keeps_lf_and_crlf_at_cap() {
    let body = "x".repeat(32_767);
    let expected = format!("{body}\n");
    for ending in ["\n", "\r\n"] {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path();
        std::fs::create_dir(root.join("instructions")).unwrap();
        let source = [
            "---",
            "name: boundary",
            "description: Boundary section.",
            "---",
            "",
            &body,
            "",
        ]
        .join(ending);
        std::fs::write(root.join("instructions/boundary.md"), source).unwrap();
        assert_newline_boundary(root, "codex", "AGENTS.md", &expected, 32_768);
    }
}

#[test]
fn codex_merged_sections_with_newlines_fail_one_byte_over_cap() {
    assert_codex_newline_boundary(32_769);
}

fn assert_antigravity_newline_boundary(size: usize) {
    const FRAME: &str = "---\ntrigger: always_on\n---\n\n";
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    std::fs::create_dir(root.join("instructions")).unwrap();
    let padding = "x".repeat(size - FRAME.len() - "é\n".len());
    let body = format!("é{padding}");
    write_instruction(root, "boundary", &body);

    let expected = format!("{FRAME}{body}\n");
    assert_eq!(expected.len(), size);
    assert_newline_boundary(
        root,
        "antigravity",
        ".agents/rules/boundary.md",
        &expected,
        24_000,
    );
}

#[test]
fn antigravity_framed_rule_with_newline_passes_one_byte_below_cap() {
    assert_antigravity_newline_boundary(23_999);
}

#[test]
fn antigravity_framed_rule_with_newline_passes_at_cap() {
    assert_antigravity_newline_boundary(24_000);
}

#[test]
fn antigravity_framed_rule_with_newline_fails_one_byte_over_cap() {
    assert_antigravity_newline_boundary(24_001);
}

#[test]
fn build_preserves_json_singleton_and_raw_asset_bytes() {
    use std::fs;

    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    fs::write(
        root.join("weaft.yaml"),
        "name: untouched-bytes\nversion: 0.1.0\ntargets:\n  supported: [claude-code]\nsettings:\n  permissions:\n    defaultMode: acceptEdits\n",
    )
    .unwrap();
    fs::create_dir(root.join("skills")).unwrap();
    fs::write(
        root.join("skills/demo.md"),
        "---\nname: demo\ndescription: Byte fixture.\n---\nHello {{ project.name }}\n",
    )
    .unwrap();
    let asset = b"Raw {{ project.name }}\r\n\0\xff";
    fs::create_dir(root.join("assets")).unwrap();
    fs::write(root.join("assets/raw.md"), asset).unwrap();

    build_newline_fixture(root, "claude-code")
        .assert()
        .success();

    let output = root.join("dist/claude-code");
    assert_eq!(
        fs::read(output.join(".claude/settings.json")).unwrap(),
        b"{\n  \"permissions\": {\n    \"defaultMode\": \"acceptEdits\"\n  }\n}"
    );
    assert_eq!(fs::read(output.join("skills/demo/raw.md")).unwrap(), asset);
}

#[test]
fn companion_selection_and_sorted_omissions_are_repeatable() {
    let project = tempfile::tempdir().unwrap();
    let source = project.path();
    write_companion_project(source);

    for flag in ["flag=false", "flag=true"] {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        for out in [first.path(), second.path()] {
            build_companion_project(source, out, flag);
        }
        let tree = collect_tree(first.path());
        assert_eq!(tree, collect_tree(second.path()), "{flag}");
        assert_companion_selection(source, flag, &tree);
    }
}

fn write_companion_project(source: &Path) {
    std::fs::write(source.join("weaft.yaml"), "name: fixture\nversion: 0.1.0\ntargets: {supported: [claude-code]}\nparameters:\n  flag: {type: bool, default: false}\n").unwrap();
    let skill = source.join("skills/review");
    std::fs::create_dir_all(skill.join("references")).unwrap();
    std::fs::create_dir_all(skill.join("scripts")).unwrap();
    std::fs::write(
        skill.join("SKILL.md"),
        "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n",
    )
    .unwrap();
    for (member, body) in [
        (
            "references/z-absent.md",
            "---\nwhen: params.flag\n---\nLast.\n",
        ),
        (
            "references/a-absent.md",
            "---\nwhen: params.flag\n---\nFirst.\n",
        ),
        (
            "references/present.md",
            "---\nwhen: not params.flag\n---\nFor {{ host.id }}.\n",
        ),
        ("scripts/check", "#!/bin/sh\r\nexit 0\r\n"),
    ] {
        std::fs::write(skill.join(member), body).unwrap();
    }
}

fn build_companion_project(source: &Path, out: &Path, flag: &str) {
    weaft()
        .args(["build", "--manifest-path"])
        .arg(source)
        .arg("--out")
        .arg(out)
        .args(["--sourcemap", "--param", flag])
        .assert()
        .success();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for (member, expected) in [("SKILL.md", 0o644), ("scripts/check", 0o755)] {
            let mode = out
                .join("claude-code/skills/review")
                .join(member)
                .metadata()
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, expected);
        }
    }
}

fn assert_companion_selection(source: &Path, flag: &str, tree: &BTreeMap<String, Vec<u8>>) {
    let map_key = ".weaft/claude-code.sourcemap.json";
    let map_bytes = &tree[map_key];
    let map: serde_json::Value = serde_json::from_slice(map_bytes).unwrap();
    assert!(
        !String::from_utf8_lossy(map_bytes).contains(&source.to_string_lossy().replace('\\', "/"))
    );
    assert_eq!(
        tree["claude-code/skills/review/scripts/check"],
        b"#!/bin/sh\r\nexit 0\r\n"
    );
    let (present, omitted): (&[&str], &[&str]) = if flag == "flag=true" {
        (&["a-absent.md", "z-absent.md"], &["present.md"])
    } else {
        (&["present.md"], &["a-absent.md", "z-absent.md"])
    };
    for name in present {
        assert!(
            tree.contains_key(&format!("claude-code/skills/review/references/{name}")),
            "{flag}: missing {name}"
        );
    }
    let expected: Vec<_> = omitted
        .iter()
        .map(|name| {
            let path = format!("skills/review/references/{name}");
            assert!(
                !tree.contains_key(&format!("claude-code/{path}")),
                "{flag}: unexpected {name}"
            );
            serde_json::json!({
                "path": path,
                "source_path": path,
                "when": if flag == "flag=true" { "not params.flag" } else { "params.flag" },
            })
        })
        .collect();
    assert_eq!(map["omitted"], serde_json::json!(expected), "{flag}");
    if flag == "flag=false" {
        assert_eq!(
            tree["claude-code/skills/review/references/present.md"],
            b"For claude-code.\n"
        );
    }
}

#[path = "fixtures/port_inventory/support.rs"]
mod port_inventory;
#[path = "fixtures/port_inventory/metadata.rs"]
mod port_metadata;

#[test]
fn two_plugin_port_inventory_matches_the_cross_platform_baseline() {
    const HOSTS: [&str; 7] = [
        "claude-code",
        "codex",
        "cursor",
        "opencode",
        "agents-md",
        "antigravity",
        "pi",
    ];

    let baseline = port_inventory::fixture_root().join("expected/public");
    for reverse_copy_order in [false, true] {
        let fixture = port_inventory::Fixture::new(reverse_copy_order);
        let build = || {
            let mut command = weaft();
            command
                .args(["build", "--manifest-path"])
                .arg(&fixture.project)
                .arg("--out")
                .arg(&fixture.out);
            command
        };
        let directory = build().arg("--sourcemap").assert().success();
        let stderr = String::from_utf8_lossy(&directory.get_output().stderr);
        for host in HOSTS {
            build().args(["--target", host, "--zip"]).assert().success();
            let map = fixture.assert_inventory(host, &baseline.join(host));
            match host {
                "claude-code" | "codex" => {
                    assert_port_package_content(&fixture, host, &map.unwrap());
                },
                _ => {
                    for plugin in ["alpha", "beta"] {
                        assert!(
                            stderr.lines().any(|line| {
                                line.contains(&format!("[{plugin}] hook"))
                                    && line.contains(&format!("host `{host}`"))
                                    && line.contains("WLC001 dropped")
                            }),
                            "{host} must report dropping the hook from {plugin}"
                        );
                    }
                },
            }
        }
        port_metadata::assert_native_metadata(&fixture);
    }
}

fn assert_port_package_content(
    fixture: &port_inventory::Fixture,
    host: &str,
    map: &weaft_hosts::sourcemap::SourceMap,
) {
    use std::fs::read;

    let output = fixture.out.join(host);
    let selected_script = if host == "codex" {
        "plugins/alpha/scripts/session##codex.sh"
    } else {
        "plugins/alpha/scripts/session.sh"
    };
    for (emitted, authored) in [
        ("plugins/alpha/scripts/session.sh", selected_script),
        ("plugins/alpha/README.md", "plugins/alpha/README.md"),
        (
            "plugins/alpha/skills/check/tools/literal.bin",
            "plugins/alpha/skills/check/tools/literal.bin",
        ),
    ] {
        assert_eq!(
            read(output.join(emitted)).unwrap(),
            read(fixture.project.join(authored)).unwrap()
        );
    }

    assert_port_omissions(&output, map);
    assert_port_hooks(&output);
    assert_port_sources(
        map,
        &[
            (
                "plugins/alpha/scripts/session.sh",
                "alpha",
                "plugin-file",
                selected_script,
            ),
            (
                "plugins/alpha/shared/guide.md",
                "alpha",
                "plugin-file",
                "plugins/alpha/shared/guide.md",
            ),
            (
                "plugins/alpha/skills/check/references/guide.md",
                "check",
                "companion",
                "plugins/alpha/skills/check/references/guide.md",
            ),
            (
                "plugins/alpha/hooks/hooks.json",
                "hooks",
                "hook",
                "plugins/alpha/hooks/hooks.json",
            ),
        ],
    );
    if host == "codex" {
        assert_codex_port_roles(&output, map);
    }
}

fn assert_port_omissions(output: &Path, map: &weaft_hosts::sourcemap::SourceMap) {
    use weaft_hosts::sourcemap::SourceMapOmitted;

    let omitted = [
        "plugins/alpha/references/hidden.md",
        "plugins/alpha/skills/check/references/hidden.md",
    ];
    assert_eq!(
        map.omitted,
        omitted.map(|path| SourceMapOmitted {
            path: path.to_owned(),
            source_path: path.to_owned(),
            when: "false".to_owned(),
        })
    );
    for path in omitted {
        assert!(
            !output.join(path).exists(),
            "{} emitted {path}",
            output.display()
        );
    }
}

fn assert_codex_port_roles(output: &Path, map: &weaft_hosts::sourcemap::SourceMap) {
    assert_port_sources(
        map,
        &[
            (
                "plugins/alpha/roles/auditor.md",
                "auditor",
                "subagent",
                "plugins/alpha/agents/auditor.md",
            ),
            (
                "plugins/alpha/roles/reviewer.md",
                "reviewer",
                "subagent",
                "plugins/beta/agents/reviewer.md",
            ),
            (
                "plugins/beta/roles/reviewer.md",
                "reviewer",
                "subagent",
                "plugins/beta/agents/reviewer.md",
            ),
        ],
    );
    assert_eq!(
        std::fs::read(output.join("plugins/alpha/roles/reviewer.md")).unwrap(),
        b"Prepare releases for beta.\n",
    );
}

fn assert_port_sources(
    map: &weaft_hosts::sourcemap::SourceMap,
    expected: &[(&str, &str, &str, &str)],
) {
    for &(path, artifact, kind, source_path) in expected {
        let entry = map.files.iter().find(|entry| entry.path == path).unwrap();
        assert_eq!(
            entry.sources,
            [weaft_hosts::sourcemap::SourceEntry {
                artifact: artifact.to_owned(),
                kind: kind.to_owned(),
                source_path: source_path.to_owned(),
            }],
            "{path}"
        );
    }
}

fn assert_port_hooks(output: &Path) {
    use serde_json::{Value, json};

    let handler = |script, timeout| {
        json!({
            "command": format!(r#""${{CLAUDE_PLUGIN_ROOT}}"/scripts/{script}.sh"#),
            "type": "command",
            "timeout": timeout,
        })
    };
    let session = handler("session", 5);
    for (plugin, handlers) in [
        (
            "alpha",
            vec![session.clone(), handler("record", 7), session.clone()],
        ),
        ("beta", vec![session]),
    ] {
        let path = output.join(format!("plugins/{plugin}/hooks/hooks.json"));
        let native: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            native,
            json!({"hooks": {"SessionStart": [{"hooks": handlers}]}}),
            "{}",
            path.display()
        );
    }
}

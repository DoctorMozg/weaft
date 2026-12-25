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

mod antigravity_newlines_and_inventory;
mod build_reproducibility;
mod ts_paths_and_codex_newlines;

use crate::support::weaft;
use assert_cmd::Command;

use predicates::prelude::*;

use std::collections::BTreeMap;

use std::path::{Path, PathBuf};

/// A unique, collision-free temp directory for one build output. The tag plus the process id plus a
/// monotonic counter keeps two builds in the *same* test (and across parallel tests) from sharing a
/// directory — the byte-identity test depends on the two output trees being entirely independent.
fn unique_out(tag: &str) -> crate::support::Scratch {
    crate::support::Scratch::tagged(&format!("determinism-{tag}"))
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

fn build_newline_fixture(root: &Path, host: &str) -> Command {
    let mut cmd = weaft();
    cmd.args(["build", "--target", host, "--manifest-path"])
        .arg(root)
        .arg("--out")
        .arg(root.join("dist"));
    cmd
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

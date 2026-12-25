//! Whole-output goldens: every file two examples compile to, and the printed capability matrix.
//!
//! Files are pinned by hash. When one changes on purpose, bless the snapshot and review the
//! file itself with `weaft build`.

use assert_cmd::Command;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn weaft(args: &[&str]) -> (String, String) {
    let output = Command::cargo_bin("weaft")
        .expect("weaft binary builds")
        .current_dir(repo())
        .args(args)
        .assert()
        .success()
        .get_output()
        .clone();
    (
        String::from_utf8(output.stdout).expect("stdout is UTF-8"),
        String::from_utf8(output.stderr).expect("stderr is UTF-8"),
    )
}

/// List every file under `root` with its size and hash, one per line in path order.
fn inventory(root: &Path) -> String {
    let mut lines = String::new();
    for entry in WalkDir::new(root).sort_by_file_name() {
        let entry = entry.expect("output is readable");
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry
            .path()
            .strip_prefix(root)
            .expect("walked under root")
            .components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let bytes = fs::read(entry.path()).expect("output is readable");
        let hash = format!("{:x}", Sha256::digest(&bytes));
        writeln!(lines, "{path} {} {}", bytes.len(), &hash[..16]).expect("write to a string");
    }
    lines
}

fn build_report(example: &str) -> String {
    let scratch = tempfile::tempdir().expect("create a temp dir");
    let out = scratch.path().join("out");
    let out_arg = out.to_str().expect("temp paths are UTF-8");
    let manifest = format!("examples/{example}");
    let (stdout, stderr) = weaft(&[
        "build",
        "--sourcemap",
        "--manifest-path",
        &manifest,
        "--out",
        out_arg,
    ]);
    format!(
        "== stdout\n{}== stderr\n{}== files\n{}",
        stdout.replace(out_arg, "<out>"),
        stderr.replace(out_arg, "<out>"),
        inventory(&out),
    )
}

#[test]
fn quickstart_build_matches_the_golden() {
    insta::assert_snapshot!(build_report("quickstart"));
}

#[test]
fn support_toolkit_build_matches_the_golden_on_every_host() {
    let report = build_report("support-toolkit");
    for host in weaft_hosts::capability::all() {
        assert!(
            report.contains(&format!("\n{}/", host.id)),
            "no output for {}:\n{report}",
            host.id
        );
    }
    insta::assert_snapshot!(report);
}

#[test]
fn targets_table_matches_the_golden() {
    let (stdout, stderr) = weaft(&["targets", "--operations"]);
    assert_eq!(stderr, "");
    insta::assert_snapshot!(stdout);
}

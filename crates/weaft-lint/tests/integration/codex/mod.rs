//! Codex instruction selection, byte charging and configuration through the CLI.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod fallback_config_and_regressions;
mod instruction_budget;
mod review_repair_config_anchors;

use crate::support::Project;

use predicates::prelude::*;

use serde_json::Value;

use std::fs;

use std::io::ErrorKind;

const CODEX: &str = "version = 1\nhosts = [\"codex\"]\n";

const CHAIN: &str = "WLB004";

const INVALID_CONFIG: &str = "WLS005";

const KIB: usize = 1024;

/// Supply only the selected host; repo and linter layers are set by each test.
fn codex_repo() -> Project {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file("weaft-lint.toml", CODEX);
    tree
}

/// Keep the markerless case independent of a TMPDIR inside a checkout.
fn markerless_tree() -> Project {
    let bases = [
        std::env::temp_dir(),
        #[cfg(unix)]
        std::path::PathBuf::from("/tmp"),
    ];

    bases
        .iter()
        .find_map(|base| {
            let base = base.canonicalize().ok()?;
            let markerless = base.ancestors().all(|ancestor| {
                fs::symlink_metadata(ancestor.join(".git"))
                    .is_err_and(|error| error.kind() == ErrorKind::NotFound)
            });
            if markerless {
                Project::new_in(&base).ok()
            } else {
                None
            }
        })
        .unwrap_or_else(|| panic!("no writable fixture base without a .git ancestor: {bases:?}"))
}

/// Assert the exit code and read the published JSON document.
fn lint(tree: &Project, args: &[&str], code: i32) -> Value {
    let output = tree
        .cmd()
        .args(["--format", "json"])
        .args(args)
        .assert()
        .code(code);
    serde_json::from_slice(&output.get_output().stdout).unwrap()
}

/// Read the findings for one rule without depending on incidental rules.
fn findings<'a>(scan: &'a Value, rule: &str) -> Vec<&'a Value> {
    scan["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|finding| finding["rule"] == rule)
        .collect()
}

/// Require one finding and verify its published path, severity and host.
fn finding<'a>(scan: &'a Value, rule: &str, path: &str, severity: &str) -> &'a Value {
    let matches = findings(scan, rule);
    let [finding] = matches.as_slice() else {
        panic!("expected one {rule} finding, got {scan}");
    };
    assert_eq!(finding["path"], path);
    assert_eq!(finding["severity"], severity);
    assert_eq!(finding["host"], "codex");
    finding
}

/// Preserve inventory order and duplicates so the assertions can detect either regression.
fn paths(scan: &Value) -> Vec<&str> {
    scan["files_checked"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap())
        .collect()
}

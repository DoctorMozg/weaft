//! Host-independent prompt rules through the CLI.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[expect(
    dead_code,
    reason = "this suite only uses a subset of the shared fixture"
)]
mod common;

use common::Tree;
use serde_json::{Value, json};

const PROMPT: &str = "prompts/x.md";
const INVALID: &str = "---\nbad: @\n---\nReview the changes.\n";

/// An isolated repository with no host files.
fn repo() -> Tree {
    let tree = Tree::new();
    tree.git_dir(".");
    tree
}

/// Read the CLI findings and verify the process exit code.
fn lint(tree: &Tree, args: &[&str], code: i32) -> Value {
    let result = tree
        .cmd()
        .args(["--format", "json"])
        .args(args)
        .assert()
        .code(code);
    serde_json::from_slice(&result.get_output().stdout).unwrap()
}

#[test]
fn malformed_prompt_warns_without_a_host_and_strict_escalates() {
    let tree = repo();
    tree.file(PROMPT, INVALID);

    for (args, code, severity) in [
        (&[PROMPT][..], 0, "warning"),
        (&["--strict", PROMPT][..], 1, "error"),
    ] {
        let scan = lint(&tree, args, code);
        let [finding] = scan["findings"].as_array().unwrap().as_slice() else {
            panic!("expected exactly one prompt finding, got {scan}");
        };
        assert_eq!(finding["rule"], "WLM001");
        assert_eq!(finding["severity"], severity);
        assert_eq!(finding["path"], PROMPT);
        assert_eq!(finding["line"], 2);
        assert_eq!(finding["column"], 6);
        assert!(finding.get("host").is_none());
    }
}

#[test]
fn clean_explicit_prompt_has_no_findings() {
    let tree = repo();
    tree.file(PROMPT, "Review the changes.\n");

    let scan = lint(&tree, &[PROMPT], 0);
    assert_eq!(scan["findings"], json!([]));
    assert_eq!(scan["files_checked"][0]["kind"], "prompt");
    assert_eq!(scan["files_checked"][0]["path"], PROMPT);
}

#[test]
fn size_warning_counts_only_body_tokens_above_the_threshold() {
    let tree = repo();

    // Each repetition of " a" is one cl100k_base token.
    let metadata = " a".repeat(5_001);
    let body_at_limit = " a".repeat(5_000);
    tree.file(
        PROMPT,
        format!("---\nnote: \"{metadata}\"\n---\n{body_at_limit}"),
    );
    assert_eq!(lint(&tree, &[PROMPT], 0)["findings"], json!([]));

    tree.file(
        PROMPT,
        format!("---\nnote: \"{metadata}\"\n---\n{body_at_limit} a"),
    );
    let scan = lint(&tree, &[PROMPT], 0);
    let [finding] = scan["findings"].as_array().unwrap().as_slice() else {
        panic!("expected exactly one size finding, got {scan}");
    };
    assert_eq!(finding["rule"], "WLM002");
    assert_eq!(finding["severity"], "warning");
    assert_eq!(finding["path"], PROMPT);
    assert!(finding.get("host").is_none());
    let help = finding["help"].as_str().unwrap();
    assert!(help.contains("cl100k_base") && help.contains("approximation"));
}

#[test]
fn configured_hosts_do_not_gate_token_counting_for_prompts() {
    let tree = repo();
    tree.file("weaft-lint.toml", "version = 1\nhosts = [\"cursor\"]\n");

    // Each " a!" is two cl100k_base tokens but one whitespace-separated word.
    tree.file(PROMPT, " a!".repeat(3_000));
    let scan = lint(&tree, &[PROMPT], 0);
    let [finding] = scan["findings"].as_array().unwrap().as_slice() else {
        panic!("expected exactly one size finding, got {scan}");
    };
    assert_eq!(finding["rule"], "WLM002");
    assert!(finding.get("host").is_none());
}

#[test]
fn walking_does_not_discover_prompt_files() {
    let tree = repo();
    tree.file(PROMPT, INVALID);

    let scan = lint(&tree, &["--allow-empty"], 0);
    assert_eq!(scan["findings"], json!([]));
    assert_eq!(scan["files_checked"], json!([]));
}

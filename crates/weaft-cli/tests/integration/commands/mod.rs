//! End-to-end CLI tests driving the `weaft` binary.

mod basic_commands;
mod flat_and_collection_projects;
mod lint_config;
mod targets_and_lint_diagnostics;

use crate::support::weaft;

use predicates::prelude::*;

use std::path::PathBuf;

fn quickstart() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/quickstart")
}

fn tmp_dir(tag: &str) -> crate::support::Scratch {
    crate::support::Scratch::tagged(tag)
}

// --- Hard-byte cap: build, lint and preview share `merge_and_check` ---
//
// codex's merged `AGENTS.md` has a 32_768-byte Hard budget (ADR-0005); every command must enforce it.

/// Build a temp project dir targeting one host with a single oversized instruction file, returning
/// the project root. `instruction_bytes` is the size of the instruction *body* (the merged
/// `AGENTS.md` ends up at least this large), so callers can straddle the 32_768-byte codex cap.
fn project_with_big_instruction(
    tag: &str,
    host: &str,
    instruction_bytes: usize,
) -> crate::support::Scratch {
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

/// Declare two kinds outside the Antigravity target's project support.
fn project_with_antigravity_drops(tag: &str) -> crate::support::Scratch {
    let root = tmp_dir(tag);
    std::fs::create_dir_all(root.join("commands")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: drops\nversion: 0.1.0\ntargets: {supported: [antigravity]}\nsettings: {}\n",
    )
    .unwrap();
    std::fs::write(
        root.join("commands/cleanup.md"),
        "---\nname: cleanup\ndescription: Cleans things up.\n---\nClean up.\n",
    )
    .unwrap();
    root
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
fn project_with_one_skill(tag: &str, host: &str) -> crate::support::Scratch {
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

/// Build a Claude project with one finding in each budget band and one duplicate skill.
fn strict_lint_project_at(tag: &str) -> crate::support::Scratch {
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

/// Collection-scope drops make suppression observable for each declared kind.
fn lint_config_drop_fixture(tag: &str) -> crate::support::Scratch {
    let root = tmp_dir(tag);
    std::fs::create_dir_all(root.join("plugins/demo/skills")).unwrap();
    std::fs::create_dir_all(root.join("plugins/demo/agents")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: drops\nversion: 0.1.0\ntargets: {supported: [antigravity]}\nplugins_dir: plugins\nsettings: {}\nparameters: {unused: {type: string, default: value}}\n",
    )
    .unwrap();
    for path in ["plugins/demo/skills/x.md", "plugins/demo/agents/x.md"] {
        std::fs::write(
            root.join(path),
            "---\nname: x\ndescription: Example.\n---\nBody.\n",
        )
        .unwrap();
    }
    root
}

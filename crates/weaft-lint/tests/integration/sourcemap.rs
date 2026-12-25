//! Source attribution for real compiler output through the standalone CLI.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support::Project;

use predicates::prelude::*;

use serde::Deserialize;

use serde_json::{Value, json};

use weaft_hosts::sourcemap::{SourceMap, fnv1a64_hex};

/// Relative sidecar argument passed from the invocation directory.
const CODEX_MAP_PATH: &str = "out/.weaft/codex.sourcemap.json";

/// Original compiler sidecar for Codex.
const CODEX_MAP: &str = include_str!("../fixtures/emitted-sourcemap/.weaft/codex.sourcemap.json");

/// Original compiler sidecar for Claude Code.
const CLAUDE_MAP: &str =
    include_str!("../fixtures/emitted-sourcemap/.weaft/claude-code.sourcemap.json");

/// The copied fixture keeps the bytes from the writer, including line endings.
const CODEX_DOC: &[u8] = include_bytes!("../fixtures/emitted-sourcemap/codex/AGENTS.md");

/// Codex's emitted skill has no findings and still participates in the stale count.
const CODEX_SKILL: &[u8] =
    include_bytes!("../fixtures/emitted-sourcemap/codex/.agents/skills/s/SKILL.md");

/// Reproduce the emitted directory and its sibling sidecar.
fn codex_tree() -> Project {
    let tree = Project::new();
    tree.git_dir(".");
    tree.file(
        "weaft-lint.toml",
        "version = 1\n[codex]\nproject_doc_max_bytes = 4096\n",
    );
    tree.file("out/codex/AGENTS.md", CODEX_DOC);
    tree.file("out/codex/.agents/skills/s/SKILL.md", CODEX_SKILL);
    tree.file(CODEX_MAP_PATH, CODEX_MAP);
    tree
}

/// The compiler lists sources in merged section order.
fn codex_sources() -> Value {
    json!([
        {"artifact": "a", "source_path": "instructions/a.md"},
        {"artifact": "b", "source_path": "instructions/b.md"}
    ])
}

/// Assert the result's status and count even when zero stale files were detected.
fn assert_summary(scan: &Value, status: &str, stale: usize) {
    assert_eq!(scan["summary"]["sourcemap"], status);
    assert_eq!(scan["summary"]["sourcemap_stale"], stale);
}

/// Run a scan using paths relative to the working directory, as users do.
fn scan(tree: &Project, host: &str, sidecar: Option<&str>, code: i32) -> Value {
    let mut cmd = tree.cmd();
    cmd.args([
        "--format",
        "json",
        "--emitted",
        host,
        &format!("out/{host}"),
    ]);
    if let Some(sidecar) = sidecar {
        cmd.args(["--sourcemap", sidecar]);
    }
    let output = cmd.assert().code(code);
    serde_json::from_slice(&output.get_output().stdout).unwrap()
}

#[test]
fn merged_codex_finding_lists_every_source_in_order() {
    let tree = codex_tree();

    let result = scan(&tree, "codex", Some(CODEX_MAP_PATH), 1);

    let [finding] = result["findings"].as_array().unwrap().as_slice() else {
        panic!("expected one Codex chain error: {result}");
    };
    assert_eq!(finding["rule"], "WLB004");
    assert_eq!(finding["path"], "AGENTS.md");
    assert_eq!(finding["sources"], codex_sources());
    assert_summary(&result, "used", 0);

    tree.cmd()
        .args([
            "--emitted",
            "codex",
            "out/codex",
            "--sourcemap",
            CODEX_MAP_PATH,
        ])
        .assert()
        .code(1)
        .stdout(predicate::str::contains(concat!(
            "  --> AGENTS.md from instructions/a.md, instructions/b.md",
            " (relative to the weaft project root)\n",
        )));
}

#[test]
fn only_the_mapped_claude_skill_finding_lists_its_source() {
    let tree = Project::new();
    tree.git_dir(".");
    let path = "skills/s/SKILL.md";
    let mut skill = include_str!("../fixtures/emitted-sourcemap/claude-code/skills/s/SKILL.md")
        .replace("name: s", "name: @");
    skill = skill.replace('\n', "\r\n");
    tree.file("out/claude-code/skills/s/SKILL.md", &skill);
    tree.file("out/claude-code/skills/unmapped/SKILL.md", &skill);
    tree.file(
        "out/claude-code/CLAUDE.md",
        include_bytes!("../fixtures/emitted-sourcemap/claude-code/CLAUDE.md"),
    );
    // Retain compiler provenance and refresh the one digest for the intentionally invalid file.
    let mut sidecar: Value = serde_json::from_str(CLAUDE_MAP).unwrap();
    let entry = sidecar["files"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|file| file["path"] == path)
        .unwrap();
    entry["fnv1a64"] = json!(fnv1a64_hex(skill.as_bytes()));
    entry["future_file_metadata"] = json!(true);
    entry["sources"][0]["future_source_metadata"] = json!(true);
    entry["sources"][0]["kind"] = json!("future-artifact-kind");
    sidecar["future_metadata"] = json!(true);
    let sidecar_path = "out/.weaft/claude-code.sourcemap.json";
    tree.file(sidecar_path, sidecar.to_string());

    let result = scan(&tree, "claude-code", Some(sidecar_path), 0);

    let [finding, unmapped] = result["findings"].as_array().unwrap().as_slice() else {
        panic!("expected two Claude Code frontmatter warnings: {result}");
    };
    assert_eq!(finding["rule"], "WLS004");
    assert_eq!(finding["path"], path);
    assert_eq!(
        finding["sources"],
        json!([{"artifact": "s", "source_path": "skills/s.md"}])
    );
    assert_eq!(unmapped["rule"], "WLS004");
    assert_eq!(unmapped["path"], "skills/unmapped/SKILL.md");
    assert!(unmapped.get("sources").is_none());
    assert_summary(&result, "used", 0);
}

#[test]
fn same_length_edit_drops_only_that_files_provenance() {
    let tree = codex_tree();
    let baseline = scan(&tree, "codex", None, 1);
    let mut changed = CODEX_DOC.to_vec();
    changed[0] ^= 1;
    tree.file("out/codex/AGENTS.md", changed);

    let stale = scan(&tree, "codex", Some(CODEX_MAP_PATH), 1);
    assert_eq!(stale["findings"], baseline["findings"]);
    assert!(stale["findings"][0].get("sources").is_none());
    assert_summary(&stale, "used", 1);
    tree.cmd()
        .args([
            "--emitted",
            "codex",
            "out/codex",
            "--sourcemap",
            CODEX_MAP_PATH,
        ])
        .assert()
        .code(1)
        .stdout(predicate::str::contains("  --> AGENTS.md\n"));

    let mut changed = CODEX_SKILL.to_vec();
    *changed.last_mut().unwrap() ^= 1;
    tree.file("out/codex/.agents/skills/s/SKILL.md", changed);
    let stale = scan(&tree, "codex", Some(CODEX_MAP_PATH), 1);
    assert_eq!(stale["findings"], baseline["findings"]);
    assert_summary(&stale, "used", 2);

    tree.file("out/codex/AGENTS.md", CODEX_DOC);
    let stale = scan(&tree, "codex", Some(CODEX_MAP_PATH), 1);
    assert_eq!(stale["findings"][0]["sources"], codex_sources());
    assert_summary(&stale, "used", 1);
}

#[test]
fn conflicting_duplicate_rows_leave_one_stale_file_and_no_sources() {
    let tree = codex_tree();
    let mut sidecar = SourceMap::from_json(CODEX_MAP).unwrap();
    let matching = sidecar.files.pop().unwrap();
    assert_eq!(matching.path, "AGENTS.md");
    let mut stale = matching.clone();
    stale.fnv1a64 = fnv1a64_hex(b"different bytes");

    for rows in [
        vec![stale.clone(), matching.clone()],
        vec![matching.clone(), stale.clone()],
        vec![stale.clone(), matching, stale],
    ] {
        let original = sidecar.files.len();
        sidecar.files.extend(rows);
        tree.file(CODEX_MAP_PATH, sidecar.to_json());
        sidecar.files.truncate(original);

        let result = scan(&tree, "codex", Some(CODEX_MAP_PATH), 1);
        let [finding] = result["findings"].as_array().unwrap().as_slice() else {
            panic!("expected one Codex chain error: {result}");
        };
        assert_eq!(finding["rule"], "WLB004");
        assert_eq!(finding["path"], "AGENTS.md");
        assert_eq!(
            (
                result["summary"]["sourcemap"].as_str(),
                result["summary"]["sourcemap_stale"].as_u64(),
                finding.get("sources"),
            ),
            (Some("used"), Some(1), None),
        );
    }
}

#[test]
fn absent_unreadable_and_unsupported_sidecars_keep_the_same_lint_result() {
    let tree = codex_tree();
    tree.file("out/.weaft/truncated.json", br#"{"version":1,"files":["#);
    tree.file(
        "out/.weaft/unsupported.json",
        br#"{"version":99,"new_shape":true}"#,
    );

    let baseline = scan(&tree, "codex", None, 1);
    assert_eq!(baseline["findings"][0]["rule"], "WLB004");
    assert!(baseline["findings"][0].get("sources").is_none());
    assert_summary(&baseline, "none", 0);
    for (argument, status) in [
        ("out/.weaft/missing.json", "unreadable"),
        ("out/.weaft/truncated.json", "unreadable"),
        ("out/.weaft/unsupported.json", "unsupported"),
    ] {
        let result = scan(&tree, "codex", Some(argument), 1);
        assert_eq!(result["findings"], baseline["findings"]);
        assert_eq!(result["files_checked"], baseline["files_checked"]);
        assert_eq!(result["skipped"], baseline["skipped"]);
        assert_summary(&result, status, 0);
    }
}

#[test]
fn sourcemap_requires_emitted_mode() {
    let tree = codex_tree();

    tree.cmd()
        .args(["--sourcemap", CODEX_MAP_PATH])
        .assert()
        .code(2)
        .stderr(predicate::str::starts_with(
            "error: the following required arguments were not provided:\n  --emitted <HOST> <DIR>\n",
        ));
}

#[test]
fn unsafe_paths_do_not_count_stale_or_hide_valid_mappings() {
    let tree = codex_tree();
    tree.file("out/external.md", b"unrelated bytes");
    #[cfg(unix)]
    tree.symlink("out/codex/linked.md", "out/external.md");
    let mut sidecar = SourceMap::from_json(CODEX_MAP).unwrap();
    let mut outside = sidecar.files[0].clone();
    outside.path = "../external.md".into();
    sidecar.files.push(outside.clone());
    #[cfg(unix)]
    {
        outside.path = "linked.md".into();
        sidecar.files.push(outside);
    }
    tree.file(CODEX_MAP_PATH, sidecar.to_json());

    let result = scan(&tree, "codex", Some(CODEX_MAP_PATH), 1);
    assert_eq!(result["findings"][0]["sources"], codex_sources());
    assert_summary(&result, "used", 0);
}

#[test]
fn unreadable_sidecar_keeps_success_and_tool_failure_exit_codes() {
    let tree = codex_tree();
    tree.file("weaft-lint.toml", "version = 1\n");
    let missing = "out/.weaft/missing.json";

    let baseline = scan(&tree, "codex", None, 0);
    let success = scan(&tree, "codex", Some(missing), 0);
    assert_eq!(success["findings"], baseline["findings"]);
    assert_summary(&success, "unreadable", 0);

    let empty = Project::new();
    empty.git_dir(".");
    empty.dir("out/codex");
    let baseline = scan(&empty, "codex", None, 2);
    let failure = scan(&empty, "codex", Some(missing), 2);
    assert!(
        baseline["error"]["message"]
            .as_str()
            .unwrap()
            .contains("no files found")
    );
    assert_eq!(failure, baseline);
}

#[test]
fn weaft_config_notice_keeps_its_own_origin() {
    let tree = codex_tree();
    std::fs::remove_file(tree.path().join("weaft-lint.toml")).unwrap();
    let emitted = "unrelated compiler output";
    tree.file(".weaft-lint.toml", "ignored configuration");
    tree.file("out/codex/weaft-lint.toml", emitted);
    let mut sidecar: Value = serde_json::from_str(CODEX_MAP).unwrap();
    sidecar["files"].as_array_mut().unwrap().push(json!({
        "path": "weaft-lint.toml",
        "fnv1a64": fnv1a64_hex(emitted.as_bytes()),
        "sources": [{
            "artifact": "settings",
            "kind": "settings",
            "source_path": "weaft.yaml"
        }]
    }));
    tree.file(CODEX_MAP_PATH, sidecar.to_string());

    let baseline = scan(&tree, "codex", None, 0);
    let [notice] = baseline["findings"].as_array().unwrap().as_slice() else {
        panic!("expected one config notice: {baseline}");
    };
    assert_eq!(notice["rule"], "WLF003");
    assert_eq!(notice["path"], "weaft-lint.toml");

    let result = scan(&tree, "codex", Some(CODEX_MAP_PATH), 0);
    assert_eq!(result["findings"], baseline["findings"]);
    assert!(result["findings"][0].get("sources").is_none());
    assert_summary(&result, "used", 0);
}

/// Fixture schema is checked independently of the shared production types.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sidecar {
    version: u32,
    files: Vec<MappedFile>,
    omitted: Option<Vec<OmissionV1>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OmissionV1 {
    path: String,
    source_path: String,
    when: String,
}

/// Each writer output carries its own exact-byte digest.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MappedFile {
    path: String,
    fnv1a64: String,
    sources: Vec<ArtifactOrigin>,
}

/// Version 1 stores only artifact identity, kind and a project-relative path.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArtifactOrigin {
    artifact: String,
    kind: String,
    source_path: String,
}

#[test]
fn compiler_sidecars_match_the_strict_v1_shape_and_fixture_bytes() {
    let fixture =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/emitted-sourcemap");
    for (host, json) in [("codex", CODEX_MAP), ("claude-code", CLAUDE_MAP)] {
        let strict: Sidecar = serde_json::from_str(json).unwrap();
        let shared = SourceMap::from_json(json).unwrap();
        assert_eq!(strict.version, 1);
        assert_eq!(strict.version, shared.version);
        assert_eq!(strict.files.len(), 2);
        assert!(strict.omitted.is_none());
        assert_eq!(strict.files.len(), shared.files.len());
        for file in strict.files {
            let bytes = std::fs::read(fixture.join(host).join(&file.path)).unwrap();
            assert_eq!(file.fnv1a64, fnv1a64_hex(&bytes), "{}", file.path);
            let sources: Vec<_> = file
                .sources
                .iter()
                .map(|source| {
                    (
                        source.artifact.as_str(),
                        source.kind.as_str(),
                        source.source_path.as_str(),
                    )
                })
                .collect();
            if file.path.ends_with("/SKILL.md") {
                assert_eq!(sources, [("s", "skill", "skills/s.md")]);
            } else {
                assert_eq!(
                    sources,
                    [
                        ("a", "instruction", "instructions/a.md"),
                        ("b", "instruction", "instructions/b.md"),
                    ]
                );
            }
        }
    }
}

#[test]
fn strict_reader_accepts_optional_omission_evidence_without_changing_mappings() {
    let mut sidecar: Value = serde_json::from_str(CODEX_MAP).unwrap();
    sidecar["omitted"] = json!([{
        "path": ".agents/skills/s/guide.md",
        "source_path": "skills/s/guide.md",
        "when": "params.flag",
    }]);
    let strict: Sidecar = serde_json::from_value(sidecar.clone()).unwrap();
    let omissions = strict.omitted.unwrap();
    let [omission] = omissions.as_slice() else {
        panic!("expected one omission")
    };
    assert_eq!(omission.path, ".agents/skills/s/guide.md");
    assert_eq!(omission.source_path, "skills/s/guide.md");
    assert_eq!(omission.when, "params.flag");

    let tree = codex_tree();
    tree.file(CODEX_MAP_PATH, sidecar.to_string());
    let result = scan(&tree, "codex", Some(CODEX_MAP_PATH), 1);
    assert_eq!(result["findings"][0]["sources"], codex_sources());
    assert_summary(&result, "used", 0);
}

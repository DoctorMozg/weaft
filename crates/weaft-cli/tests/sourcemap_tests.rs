//! Build sidecars exercise provenance through the public CLI.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use assert_cmd::Command;
use predicates::prelude::*;
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use weaft_hosts::sourcemap::fnv1a64_hex;

/// An independent v1 example for the CLI fixture, including hashes of the baseline files.
const EXPECTED_CODEX_V1: &str = r#"{
  "version": 1,
  "files": [
    {
      "path": ".agents/skills/s/SKILL.md",
      "fnv1a64": "a2362df5543a7842",
      "sources": [
        {
          "artifact": "s",
          "kind": "skill",
          "source_path": "skills/s.md"
        }
      ]
    },
    {
      "path": "AGENTS.md",
      "fnv1a64": "f06900d38d683343",
      "sources": [
        {
          "artifact": "a",
          "kind": "instruction",
          "source_path": "instructions/a.md"
        },
        {
          "artifact": "b",
          "kind": "instruction",
          "source_path": "instructions/b.md"
        }
      ]
    }
  ]
}
"#;

/// The frozen v1 contract, checked independently of the permissive production reader.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceMap {
    version: u32,
    files: Vec<SourceMapFile>,
    omitted: Option<Vec<OmissionV1>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OmissionV1 {
    path: String,
    source_path: String,
    when: String,
}

/// A v1 file entry.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceMapFile {
    path: String,
    fnv1a64: String,
    sources: Vec<SourceEntry>,
}

/// A v1 source entry.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceEntry {
    artifact: String,
    kind: String,
    source_path: String,
}

/// A private directory per test, including on failure.
struct TestDir(PathBuf);

impl TestDir {
    /// Allocate a scratch directory for a project or an output tree.
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let index = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("weaft-sourcemap-{}-{index}", std::process::id()));
        drop(fs::remove_dir_all(&dir));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    /// Copy the reusable fixture before adding scenario-specific sources.
    fn project() -> Self {
        let dir = Self::new();
        for relative in [
            "weaft.yaml",
            "instructions/a.md",
            "instructions/b.md",
            "skills/s.md",
        ] {
            let dest = dir.0.join(relative);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            fs::copy(fixture().join(relative), dest).unwrap();
        }
        dir
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.0));
    }
}

/// The shared reader fixture contains two merged instructions and one standalone skill.
fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sourcemap")
}

/// Invoke build with isolated output and a manifest file or its containing directory.
fn build(project: &Path, out: &Path) -> Command {
    let mut command = Command::cargo_bin("weaft").unwrap();
    command
        .args(["build", "--manifest-path"])
        .arg(project)
        .arg("--out")
        .arg(out);
    command
}

/// Construct the public sidecar path independently from the writer.
fn sidecar(out: &Path, host: &str) -> PathBuf {
    out.join(".weaft").join(format!("{host}.sourcemap.json"))
}

/// Read the sidecar the CLI actually wrote.
fn read_map(out: &Path, host: &str) -> SourceMap {
    let path = sidecar(out, host);
    let json = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
    serde_json::from_str(&json)
        .unwrap_or_else(|error| panic!("decoding {} as a v1 sidecar: {error}", path.display()))
}

/// Compare full file sets in platform-independent relative path order.
fn paths_under(root: &Path) -> Vec<String> {
    fn collect(root: &Path, dir: &Path, paths: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect(root, &path, paths);
            } else {
                paths.push(
                    path.strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }

    let mut paths = Vec::new();
    if root.exists() {
        collect(root, root, &mut paths);
    }
    paths.sort();
    paths
}

/// A missing expected file should fail near its provenance assertions.
fn entry<'map>(map: &'map SourceMap, path: &str) -> &'map SourceMapFile {
    map.files
        .iter()
        .find(|file| file.path == path)
        .unwrap_or_else(|| panic!("no source map entry for {path}"))
}

/// Hash the bytes that reached disk for this map entry.
fn assert_hash(host_dir: &Path, entry: &SourceMapFile) {
    let path = host_dir.join(&entry.path);
    let bytes = fs::read(&path).unwrap();
    assert_eq!(
        entry.fnv1a64,
        fnv1a64_hex(&bytes),
        "digest of {}",
        path.display()
    );
}

/// Assert the artifact names, canonical kinds and literal relative paths together.
fn assert_sources(entry: &SourceMapFile, expected: &[(&str, &str, &str)]) {
    let sources: Vec<_> = entry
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
    assert_eq!(sources, expected, "provenance for {}", entry.path);
}

#[test]
fn v1_example_matches_the_strict_schema() {
    let example: SourceMap = serde_json::from_str(EXPECTED_CODEX_V1).unwrap();
    assert_eq!(example.version, 1);
    assert_eq!(example.files.len(), 2);
    assert!(example.omitted.is_none());

    let example: serde_json::Value = serde_json::from_str(EXPECTED_CODEX_V1).unwrap();
    for pointer in ["", "/files/0", "/files/0/sources/0"] {
        let mut modified = example.clone();
        modified.pointer_mut(pointer).unwrap()["future_field"] = serde_json::Value::Null;
        let result = serde_json::from_value::<SourceMap>(modified);
        assert!(
            result.is_err_and(|error| error.to_string().contains("unknown field `future_field`")),
            "unknown field accepted at {pointer:?}"
        );
    }
}

#[test]
fn build_maps_each_emitted_file_including_merged_instructions() {
    let out = TestDir::new();
    build(Path::new("tests/fixtures/sourcemap/weaft.yaml"), &out.0)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .arg("--sourcemap")
        .assert()
        .success()
        .stderr(predicate::str::contains("built 4 file(s) for 2 target(s)"));

    let agents_size = fs::metadata(out.0.join("codex/AGENTS.md")).unwrap().len();
    // The downstream linter fixture warns at 4 KiB without failing the compiler's hard cap.
    assert!(
        (4 * 1024 + 1..=32 * 1024).contains(&agents_size),
        "expected Codex AGENTS.md between the configured linter limit and compiler cap, got {agents_size} bytes"
    );

    let other_out = TestDir::new();
    build(&fixture(), &other_out.0)
        .arg("--sourcemap")
        .assert()
        .success();

    assert_eq!(
        fs::read_to_string(sidecar(&out.0, "codex")).unwrap(),
        EXPECTED_CODEX_V1
    );
    assert_eq!(
        paths_under(&out.0.join(".weaft")),
        ["claude-code.sourcemap.json", "codex.sourcemap.json"]
    );
    for (host, instructions, skill) in [
        ("codex", "AGENTS.md", ".agents/skills/s/SKILL.md"),
        ("claude-code", "CLAUDE.md", "skills/s/SKILL.md"),
    ] {
        assert_eq!(
            fs::read(sidecar(&out.0, host)).unwrap(),
            fs::read(sidecar(&other_out.0, host)).unwrap(),
            "sidecar changed for {host} with different --out and --manifest-path"
        );
        let map = read_map(&out.0, host);
        assert_eq!(map.version, 1);
        let host_dir = out.0.join(host);
        let mut mapped_paths: Vec<_> = map.files.iter().map(|file| file.path.as_str()).collect();
        mapped_paths.sort_unstable();
        assert_eq!(
            mapped_paths,
            paths_under(&host_dir),
            "mapped files for {host}"
        );
        for file in &map.files {
            assert_hash(&host_dir, file);
        }
        assert_sources(
            entry(&map, instructions),
            &[
                ("a", "instruction", "instructions/a.md"),
                ("b", "instruction", "instructions/b.md"),
            ],
        );
        assert_sources(entry(&map, skill), &[("s", "skill", "skills/s.md")]);
    }
}

#[test]
fn manifest_singletons_and_overwritten_asset_paths_have_correct_provenance() {
    let project = TestDir::project();
    fs::write(project.0.join("weaft.yaml"), "name: asset-sourcemap\nversion: 0.1.0\nsettings:\n  permissions:\n    defaultMode: acceptEdits\nmcp_servers:\n  demo:\n    command: demo\n").unwrap();
    fs::create_dir(project.0.join("assets")).unwrap();
    fs::write(project.0.join("assets/SKILL.md"), b"asset replacement").unwrap();
    fs::write(project.0.join("assets/reference.txt"), b"copied reference").unwrap();

    let out = TestDir::new();
    build(&project.0, &out.0)
        .args(["--target", "claude-code", "--sourcemap"])
        .assert()
        .success();
    let host_dir = out.0.join("claude-code");
    assert_eq!(
        fs::read(host_dir.join("skills/s/SKILL.md")).unwrap(),
        b"asset replacement"
    );
    assert_eq!(
        fs::read(host_dir.join("skills/s/reference.txt")).unwrap(),
        b"copied reference"
    );

    let map = read_map(&out.0, "claude-code");
    assert_eq!(map.files.len(), 3);
    for file in &map.files {
        assert_hash(&host_dir, file);
    }
    assert_sources(
        entry(&map, ".claude/settings.json"),
        &[("settings", "settings", "weaft.yaml")],
    );
    assert_sources(
        entry(&map, ".mcp.json"),
        &[("mcp", "mcp_server", "weaft.yaml")],
    );
    assert_sources(
        entry(&map, "CLAUDE.md"),
        &[
            ("a", "instruction", "instructions/a.md"),
            ("b", "instruction", "instructions/b.md"),
        ],
    );
}

#[test]
fn a_replaced_file_maps_only_to_its_last_writer() {
    let project = TestDir::project();
    fs::write(
        project.0.join("skills/z.md"),
        "---\nname: s\ndescription: Report verification.\n---\n\nReplacement skill body.\n",
    )
    .unwrap();

    let out = TestDir::new();
    build(&project.0, &out.0)
        .args(["--target", "codex", "--sourcemap"])
        .assert()
        .success();
    let path = ".agents/skills/s/SKILL.md";
    let host_dir = out.0.join("codex");
    assert_eq!(
        fs::read_to_string(host_dir.join(path)).unwrap(),
        "---\nname: s\ndescription: Report verification.\n---\n\nReplacement skill body.\n"
    );
    let map = read_map(&out.0, "codex");
    let skill = entry(&map, path);
    assert_sources(skill, &[("s", "skill", "skills/z.md")]);
    assert_hash(&host_dir, skill);
}

#[test]
fn a_target_with_only_dropped_artifacts_has_no_sourcemap() {
    let project = TestDir::new();
    fs::write(
        project.0.join("weaft.yaml"),
        "name: empty\nversion: 0.1.0\nsettings: {}\n",
    )
    .unwrap();
    let out = TestDir::new();
    build(&project.0, &out.0)
        .args(["--target", "antigravity", "--sourcemap"])
        .assert()
        .success()
        .stderr(predicate::str::contains("built 0 file(s) for 1 target(s)"));
    assert!(paths_under(&out.0).is_empty());
}

#[test]
fn plain_build_cleans_only_the_selected_hosts_sidecar() {
    let out = TestDir::new();
    build(&fixture(), &out.0)
        .arg("--sourcemap")
        .assert()
        .success();
    let claude_map = sidecar(&out.0, "claude-code");
    let codex_map = sidecar(&out.0, "codex");
    assert!(claude_map.is_file());
    let codex_before = fs::read(&codex_map).unwrap();

    build(&fixture(), &out.0)
        .args(["--target", "claude-code"])
        .assert()
        .success();

    assert!(!claude_map.exists());
    assert_eq!(fs::read(codex_map).unwrap(), codex_before);
}

#[test]
fn plain_build_matches_the_existing_output_tree() {
    let out = TestDir::new();
    build(&fixture(), &out.0)
        .assert()
        .success()
        .stderr(predicate::str::contains("built 4 file(s) for 2 target(s)"));

    let [first, second] = [
        include_str!("fixtures/sourcemap/instructions/a.md"),
        include_str!("fixtures/sourcemap/instructions/b.md"),
    ]
    .map(|source| source.split_once("\n---\n").unwrap().1);
    let instructions = format!("{first}\n{second}");
    let skill = "---\nname: s\ndescription: Summarize verification results.\n---\n\nList the checks and their results.\n";
    let expected = [
        ("claude-code/CLAUDE.md", instructions.as_str()),
        ("claude-code/skills/s/SKILL.md", skill),
        ("codex/.agents/skills/s/SKILL.md", skill),
        ("codex/AGENTS.md", instructions.as_str()),
    ];
    assert!(!out.0.join(".weaft").exists());
    assert_eq!(paths_under(&out.0), expected.map(|(path, _)| path));
    for (path, contents) in expected {
        assert_eq!(
            fs::read_to_string(out.0.join(path)).unwrap(),
            contents,
            "{path}"
        );
    }
}

#[test]
fn preview_and_lint_leave_output_untouched() {
    let project = TestDir::project();
    let before = paths_under(&project.0);
    for args in [&["preview", "--target", "codex"][..], &["lint"][..]] {
        Command::cargo_bin("weaft")
            .unwrap()
            .current_dir(&project.0)
            .args(args)
            .args(["--manifest-path", "."])
            .assert()
            .success();
    }
    assert_eq!(paths_under(&project.0), before);
}

#[test]
fn build_help_documents_sourcemap_without_unstable_label() {
    let result = Command::cargo_bin("weaft")
        .unwrap()
        .args(["build", "--help"])
        .assert()
        .success();
    let help = std::str::from_utf8(&result.get_output().stdout).unwrap();
    let mut lines = help.lines().map(str::trim_start);
    let flag_line = lines
        .find(|line| line.split_whitespace().next() == Some("--sourcemap"))
        .expect("build help must list --sourcemap");
    let continuation = lines.take_while(|line| !line.is_empty() && !line.starts_with('-'));
    assert!(
        !std::iter::once(flag_line)
            .chain(continuation)
            .any(|line| line.to_ascii_lowercase().contains("unstable")),
        "the --sourcemap help entry must not mark the flag unstable:\n{help}"
    );
}

#[test]
fn omission_entry_uses_the_strict_v1_contract() {
    let example: SourceMap = serde_json::from_value(serde_json::json!({
        "version": 1,
        "files": [],
        "omitted": [{"path": "skills/s/guide.md", "source_path": "skills/authored/guide.md", "when": "params.flag"}],
    })).unwrap();
    let omitted = example.omitted.unwrap();
    let [entry] = omitted.as_slice() else {
        panic!("expected one omission")
    };
    assert_eq!(entry.path, "skills/s/guide.md");
    assert_eq!(entry.source_path, "skills/authored/guide.md");
    assert_eq!(entry.when, "params.flag");
}

#[test]
fn codex_role_copy_maps_destination_to_its_authored_source() {
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/port_codex_roles/inventory");
    let out = tempfile::tempdir().unwrap();
    build(&fixture, out.path())
        .args(["--target", "codex", "--sourcemap"])
        .assert()
        .success();
    let map = read_map(out.path(), "codex");
    for beneficiary in ["alpha", "delta"] {
        let copied = entry(&map, &format!("plugins/{beneficiary}/roles/reviewer.md"));
        assert_sources(
            copied,
            &[("reviewer", "subagent", "plugins/beta/agents/reviewer.md")],
        );
        assert_hash(&out.path().join("codex"), copied);
    }
    let own = entry(&map, "plugins/alpha/roles/local.md");
    assert_sources(
        own,
        &[("local", "subagent", "plugins/alpha/agents/local.md")],
    );
    assert!(
        !map.files
            .iter()
            .any(|file| file.path.starts_with(".codex/agents/"))
    );
}

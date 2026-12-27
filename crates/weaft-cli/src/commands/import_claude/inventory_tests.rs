use super::{ReferenceStatus, inventory, references};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn bounds_inventory_and_reports_control_data() {
    let root = tempfile::tempdir().unwrap();
    for path in [".git/objects", ".claude", "skills/z", "node_modules/pkg"] {
        fs::create_dir_all(root.path().join(path)).unwrap();
    }
    for path in [
        "skills/z/SKILL.md",
        ".claude/settings.local.json",
        "node_modules/pkg/index.js",
        ".git/objects/data",
        ".env.secret",
        ".env.example",
        "a",
    ] {
        fs::write(root.path().join(path), b"payload").unwrap();
    }

    let result = inventory(root.path()).unwrap();
    let paths: Vec<_> = result
        .files
        .iter()
        .map(|input| input.path.as_path())
        .collect();
    assert_eq!(
        paths,
        [
            Path::new(".env.example"),
            Path::new("a"),
            Path::new("skills/z/SKILL.md")
        ]
    );
    assert!(result.files.iter().all(|input| !input.executable));
    assert!(
        result
            .files
            .iter()
            .all(|input| !input.mode_evidence.to_string().is_empty())
    );
    let omitted: Vec<_> = result
        .omissions
        .iter()
        .map(|item| item.path.as_path())
        .collect();
    assert_eq!(
        omitted,
        [
            Path::new(".claude/settings.local.json"),
            Path::new(".env.secret"),
            Path::new(".git"),
            Path::new("node_modules"),
        ],
    );
    assert!(result.omissions.iter().all(|item| !item.reason.is_empty()));
}

#[test]
#[cfg(unix)]
fn never_inventories_link_targets_or_special_files() {
    use std::{os::unix::fs::symlink, os::unix::net::UnixListener};

    let root = tempfile::tempdir().unwrap();
    let external = tempfile::tempdir().unwrap();
    fs::write(external.path().join("manifest"), b"foreign").unwrap();
    symlink(external.path(), root.path().join("dir-link")).unwrap();
    symlink(
        external.path().join("manifest"),
        root.path().join("file-link"),
    )
    .unwrap();
    symlink("absent", root.path().join("broken-link")).unwrap();
    let _listener = UnixListener::bind(root.path().join("socket")).unwrap();
    let result = inventory(root.path()).unwrap();
    assert!(result.files.is_empty());
    assert_eq!(result.omissions.len(), 4);
    assert!(
        result
            .omissions
            .iter()
            .take(3)
            .all(|item| item.reason == "symbolic link")
    );
    assert_eq!(result.omissions[3].reason, "non-regular input");
    assert!(inventory(&root.path().join("dir-link/.")).is_err());
}

#[test]
#[cfg(unix)]
fn prefers_stage_zero_mode_for_matching_tracked_paths() {
    use std::{os::unix::fs::PermissionsExt, process::Command};

    let repo = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(repo.path())
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    git(&["init", "--quiet"]);
    let root = repo.path().join("plugin");
    fs::create_dir(&root).unwrap();
    for path in ["tracked.sh", "local"] {
        fs::write(root.join(path), b"fixture").unwrap();
    }
    git(&["add", "plugin/tracked.sh"]);
    git(&["update-index", "--chmod=+x", "plugin/tracked.sh"]);
    fs::set_permissions(root.join("tracked.sh"), fs::Permissions::from_mode(0o644)).unwrap();
    fs::set_permissions(root.join("local"), fs::Permissions::from_mode(0o755)).unwrap();
    let result = inventory(&root).unwrap();
    assert_eq!(result.files.len(), 2);
    assert_eq!(result.files[0].path, Path::new("local"));
    assert!(result.files[0].executable);
    assert!(
        result.files[0]
            .mode_evidence
            .to_string()
            .contains("no matching Git index")
    );
    assert_eq!(result.files[1].path, Path::new("tracked.sh"));
    assert!(result.files[1].executable);
    assert!(
        result.files[1]
            .mode_evidence
            .to_string()
            .contains("100755 conflicts with checkout")
    );
}

fn destinations(pairs: &[(&str, &str)]) -> BTreeMap<PathBuf, PathBuf> {
    pairs
        .iter()
        .map(|(source, path)| (PathBuf::from(source), PathBuf::from(path)))
        .collect()
}

#[test]
fn checks_literal_paths_before_and_after_skill_relocation() {
    let source = Path::new("skills/group/nested/SKILL.md");
    let destination = Path::new("skills/nested/SKILL.md");
    let plan = destinations(&[
        (
            "skills/group/nested/guide title.md",
            "skills/nested/guide title.md",
        ),
        ("skills/group/shared.md", "skills/group/shared.md"),
        ("helper.sh", "helper.sh"),
        (
            "skills/group/nested/references/a.md",
            "skills/nested/references/a.md",
        ),
    ]);
    let results = references(
        source,
        destination,
        "[Guide](guide%20title.md#intro)
[Shared](../shared.md)
[Escape](../../../../external.md)
[Missing](missing.md)
[External](https://example.com/path)
See `${CLAUDE_PLUGIN_ROOT}/helper.sh` and `${CLAUDE_SKILL_DIR}/references`.
See `${CLAUDE_SKILL_DIR}/references/${NAME}.md`.",
        &plan,
    );
    assert_eq!(
        results
            .iter()
            .map(|reference| reference.status)
            .collect::<Vec<_>>(),
        [
            ReferenceStatus::Verified,
            ReferenceStatus::Relocated,
            ReferenceStatus::Escapes,
            ReferenceStatus::Missing,
            ReferenceStatus::Verified,
            ReferenceStatus::Verified,
            ReferenceStatus::Dynamic,
        ],
    );
    let moved = &results[1];
    assert_eq!(moved.source, source);
    assert_eq!(moved.destination, destination);
    assert_eq!(moved.literal, "../shared.md");
    assert_eq!(
        moved.source_target.as_deref(),
        Some(Path::new("skills/group/shared.md"))
    );
    assert_eq!(
        moved.expected_output.as_deref(),
        Some(Path::new("skills/shared.md"))
    );
    assert_eq!(
        moved.actual_output.as_deref(),
        Some(Path::new("skills/group/shared.md"))
    );
}

#[test]
fn extracts_hook_root_paths_and_reports_runtime_resolution() {
    let hook = Path::new("hooks/hooks.json");
    let results = references(
        hook,
        hook,
        r#"{"command":"base=$(dirname \"$0\"); \"${CLAUDE_PLUGIN_ROOT}\"/scripts/run.sh \"$base/helper.sh\" ./local.sh"}"#,
        &destinations(&[("scripts/run.sh", "scripts/run.sh")]),
    );
    assert_eq!(
        results
            .iter()
            .map(|entry| (entry.literal.as_str(), entry.status))
            .collect::<Vec<_>>(),
        [
            (r#"$(dirname "$0")"#, ReferenceStatus::Dynamic),
            (
                "${CLAUDE_PLUGIN_ROOT}/scripts/run.sh",
                ReferenceStatus::Verified
            ),
            ("$base/helper.sh", ReferenceStatus::Dynamic),
            ("./local.sh", ReferenceStatus::Dynamic),
        ],
    );
}

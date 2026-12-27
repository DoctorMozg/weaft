use super::*;
use crate::support::zip::files::materialize;
use crate::support::zip::{read_stored_zip, zip_external_modes};

fn project(yaml: &str) -> Fixture {
    Fixture::new("declared-files", &["claude-code", "codex", "cursor"])
        .plugin_yaml(
            "sample",
            &format!(
                "description: Sample package.\nversion: 1.0.0\nauthor:\n  name: Example\n{yaml}"
            ),
        )
        .skill("sample", "guide", "A skill.\n")
}

#[test]
fn declared_bytes_keep_their_paths_and_skip_legacy_discovery() {
    let fx = project(
        "package_files:\n  - path: assets/data.txt\n    targets: [claude-code, cursor]\n  - path: shared/literal.md\n    targets: [claude-code]\n    executable: true\n",
    )
    .file("plugins/sample/assets/data.txt", "data\r\n")
    .file("plugins/sample/shared/literal.md", "{{ untouched }}\r\n");
    fx.cmd("build").assert().success().stderr(
        predicate::str::contains("cursor").and(predicate::str::contains("assets/data.txt")),
    );
    let claude = fx.out().join("claude-code/plugins/sample");
    assert_eq!(
        fs::read(claude.join("assets/data.txt")).unwrap(),
        b"data\r\n"
    );
    let literal = claude.join("shared/literal.md");
    assert_eq!(fs::read(&literal).unwrap(), b"{{ untouched }}\r\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(literal).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }
    assert!(!claude.join("skills/guide/data.txt").exists());
    let codex = fx.out().join("codex/plugins/sample");
    assert!(!codex.join("assets/data.txt").exists());
    assert!(!codex.join("skills/guide/data.txt").exists());
    assert!(!codex.join("shared/literal.md").exists());
    fx.cmd("build")
        .args(["--zip", "--target", "claude-code"])
        .assert()
        .success();
    let zip = read_stored_zip(&fx.out().join("claude-code.zip"));
    assert_eq!(
        zip["plugins/sample/assets/data.txt"].as_deref(),
        Some(b"data\r\n".as_slice())
    );
    assert_eq!(
        zip["plugins/sample/shared/literal.md"].as_deref(),
        Some(b"{{ untouched }}\r\n".as_slice())
    );
    assert!(!zip.contains_key("plugins/sample/skills/guide/data.txt"));
}

#[test]
fn source_zip_round_trip_keeps_mode_intent() {
    let fx = project(
        "package_files:\n  - path: payload/do-work\n    targets: [claude-code]\n    executable: true\n  - path: scripts/text.sh\n    targets: [claude-code]\n",
    )
    .file("plugins/sample/payload/do-work", "executable")
    .file("plugins/sample/scripts/text.sh", "literal");
    let source_zip = fx.dist.join("source.zip");
    weaft()
        .arg("bundle-source")
        .arg(&fx.root)
        .arg("--out")
        .arg(&source_zip)
        .assert()
        .success();
    let extracted = Scratch::new();
    materialize(&extracted, &read_stored_zip(&source_zip));
    let out = fx.dist.join("rebuilt");
    crate::support::zip::build(&extracted, &out, "claude-code")
        .arg("--zip")
        .assert()
        .success();
    let expected = [
        ("payload/do-work", 0o100_755),
        ("scripts/text.sh", 0o100_644),
    ];
    for zip in [source_zip, out.join("claude-code.zip")] {
        let modes = zip_external_modes(&fs::read(zip).unwrap());
        for (file, mode) in expected {
            assert_eq!(modes[&format!("plugins/sample/{file}")], mode);
        }
    }
}

#[test]
fn declarations_cannot_alias_each_other_across_targets() {
    let fx = project(
        "package_files:\n  - path: Payload/value\n    targets: [claude-code]\n  - path: payload/value\n    targets: [codex]\n",
    )
    .file("plugins/sample/Payload/value", "first")
    .file("plugins/sample/payload/value", "second");
    fx.cmd("build")
        .assert()
        .failure()
        .stderr(predicate::str::contains("package_files").and(predicate::str::contains("Payload")));
    assert!(!fx.out().exists());
}

#[test]
fn reserved_paths_fail_even_without_a_discovered_component() {
    for path in [
        "HOOKS/custom.json",
        "skill.md",
        ".MCP.json",
        ".claude-plugin/marketplace.json",
        "bin/tool",
    ] {
        let fx = project(&format!(
            "package_files:\n  - path: {path}\n    targets: [claude-code]\n"
        ))
        .file(&format!("plugins/sample/{path}"), "placeholder");
        fx.cmd("build")
            .assert()
            .failure()
            .stderr(predicate::str::contains("reserved").and(predicate::str::contains(path)));
        assert!(!fx.out().exists());
    }
}

#[cfg(unix)]
#[test]
fn linked_input_and_output_are_rejected() {
    use std::os::unix::fs::symlink;

    let fx = project("package_files:\n  - path: payload/value\n    targets: [claude-code]\n")
        .file("plugins/sample/other/value", "input");
    let plugin = fx.root.join("plugins/sample");
    symlink(plugin.join("other"), plugin.join("payload")).unwrap();
    fx.cmd("build")
        .assert()
        .failure()
        .stderr(predicate::str::contains("link"));
    fs::remove_file(plugin.join("payload")).unwrap();
    let fx = fx.file("plugins/sample/payload/value", "intended output");
    let destination = fx.out().join("claude-code/plugins/sample");
    fs::create_dir_all(&destination).unwrap();
    symlink(plugin.join("other"), destination.join("payload")).unwrap();
    fx.cmd("build")
        .args(["--target", "claude-code"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("linked"));
    assert_eq!(fs::read(plugin.join("other/value")).unwrap(), b"input");
    assert!(!destination.join(".claude-plugin").exists());
}

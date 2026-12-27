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
        "package_files:\n  - path: payload/do-work\n    targets: [claude-code]\n    executable: true\n  - path: scripts/text.sh\n    targets: [claude-code]\n  - path: skills/guide/bin/do-work\n    targets: [claude-code]\n    executable: true\n  - path: skills/guide/scripts/text.md\n    targets: [claude-code]\n",
    )
    .file("plugins/sample/payload/do-work", "executable")
    .file("plugins/sample/scripts/text.sh", "literal")
    .file("plugins/sample/skills/guide/bin/do-work", "executable")
    .file("plugins/sample/skills/guide/bin/default", "inert")
    .file("plugins/sample/skills/guide/scripts/run", "executable")
    .file("plugins/sample/skills/guide/scripts/text.md", "{{ untouched }}\r\n");
    fx.cmd("build").assert().success();
    let claude = fx.out().join("claude-code/plugins/sample/skills/guide");
    assert_eq!(
        fs::read(claude.join("scripts/text.md")).unwrap(),
        b"{{ untouched }}\r\n"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for (path, mode) in [("bin/do-work", 0o755), ("scripts/text.md", 0o644)] {
            let permissions = fs::metadata(claude.join(path)).unwrap().permissions();
            assert_eq!(permissions.mode() & 0o777, mode, "{path}");
        }
    }
    let codex = fx.out().join("codex/plugins/sample/skills/guide");
    assert!(codex.join("SKILL.md").is_file());
    assert!(codex.join("scripts/run").is_file());
    assert!(!codex.join("bin/do-work").exists());
    assert!(!codex.join("scripts/text.md").exists());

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
        ("skills/guide/bin/do-work", 0o100_755),
        ("skills/guide/bin/default", 0o100_644),
        ("skills/guide/scripts/run", 0o100_755),
        ("skills/guide/scripts/text.md", 0o100_644),
    ];
    for zip in [source_zip, out.join("claude-code.zip")] {
        let modes = zip_external_modes(&fs::read(zip).unwrap());
        for (file, mode) in expected {
            assert_eq!(modes[&format!("plugins/sample/{file}")], mode);
        }
    }
}

#[test]
fn declared_companions_require_their_compiled_owner() {
    let fx = project(
        "package_files:\n  - path: skills/guide/bin/do-work\n    targets: [claude-code, codex]\n    executable: true\n",
    )
    .file(
        "plugins/sample/skills/guide/SKILL.md",
        "---\nname: guide\ndescription: A guide.\nwhen: 'host.id == \"claude-code\"'\n---\nA skill.\n",
    )
    .file("plugins/sample/skills/guide/bin/do-work", "executable")
    .skill("sample", "other", "Another skill.\n");
    fx.cmd("build")
        .assert()
        .success()
        .stderr(predicate::str::contains("codex").and(predicate::str::contains("bin/do-work")));
    let claude = fx.out().join("claude-code/plugins/sample");
    assert!(claude.join("skills/guide/bin/do-work").is_file());
    let codex = fx.out().join("codex/plugins/sample");
    assert!(codex.join("skills/other/SKILL.md").is_file());
    assert!(!codex.join("skills/guide").exists());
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
        "HOOKS/HOOKS.json",
        "skill.md",
        "skills/flat.md",
        "skills/guide/SKILL.md",
        "skills/guide/nested/skill.md",
        "skills/guide/nested/ſkill.md",
        "skills/guide/agents/openai.yaml",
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

#[test]
fn declaration_requires_a_canonical_directory_skill() {
    let fx = project(
        "package_files:\n  - path: skills/orphan/bin/do-work\n    targets: [claude-code]\n",
    )
    .file("plugins/sample/skills/orphan.md", "A flat skill")
    .file("plugins/sample/skills/orphan/bin/do-work", "executable");
    fx.cmd("build").assert().failure().stderr(
        predicate::str::contains("reserved")
            .and(predicate::str::contains("skills/orphan/SKILL.md")),
    );
    assert!(!fx.out().exists());
}

#[cfg(unix)]
#[test]
fn declaration_rejects_linked_skill_inputs() {
    use std::os::unix::fs::symlink;

    let fx = project(
        "package_files:\n  - path: skills/sample/bin/do-work\n    targets: [claude-code]\n",
    )
    .file("plugins/sample/skills/sample/bin/do-work", "executable");
    let skills = fx.root.join("plugins/sample/skills");
    let owner = skills.join("sample/SKILL.md");
    let companion = skills.join("sample/bin/do-work");
    symlink(skills.join("guide/SKILL.md"), &owner).unwrap();
    fx.cmd("build")
        .assert()
        .failure()
        .stderr(predicate::str::contains("link").and(predicate::str::contains("sample/SKILL.md")));
    fs::remove_file(&owner).unwrap();
    fs::copy(skills.join("guide/SKILL.md"), owner).unwrap();
    fs::remove_file(&companion).unwrap();
    symlink(skills.join("guide/SKILL.md"), companion).unwrap();
    fx.cmd("build")
        .assert()
        .failure()
        .stderr(predicate::str::contains("link").and(predicate::str::contains("bin/do-work")));
    assert!(!fx.out().exists());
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

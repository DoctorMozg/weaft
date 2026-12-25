use super::*;

#[cfg(target_os = "linux")]
fn restricted_asset_build(fixture: &BuildFixture) -> std::process::Output {
    use std::os::unix::fs::PermissionsExt;

    let root = fixture.project.parent().unwrap();
    let executable = root.join("weaft");
    fs::copy(env!("CARGO_BIN_EXE_weaft"), &executable).unwrap();
    for path in [root, &fixture.project, &executable] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::set_permissions(&fixture.out, fs::Permissions::from_mode(0o777)).unwrap();
    std::process::Command::new("runuser")
        .args(["-u", "nobody", "--"])
        .arg(executable)
        .args([
            "build",
            "--target",
            fixture.host,
            "--zip",
            "--manifest-path",
        ])
        .arg(&fixture.project)
        .arg("--out")
        .arg(&fixture.out)
        .output()
        .unwrap()
}

#[cfg(all(unix, not(target_os = "linux")))]
fn restricted_asset_build(_fixture: &BuildFixture) -> std::process::Output {
    panic!("run the unreadable-asset test as an unprivileged user");
}

const COMPANION_MEMBERS: &[CompanionMember] = &[
    CompanionMember {
        relative: "scripts/check",
        authored: b"#!/bin/sh\r\nexit 0\r\n",
        emitted: b"#!/bin/sh\r\nexit 0\r\n",
        mode: 0o755,
    },
    CompanionMember {
        relative: "helpers/check.sh",
        authored: b"#!/bin/sh\nexit 0\n",
        emitted: b"#!/bin/sh\nexit 0\n",
        mode: 0o755,
    },
    CompanionMember {
        relative: "scripts-backup/check",
        authored: b"#!/bin/sh\nexit 0\n",
        emitted: b"#!/bin/sh\nexit 0\n",
        mode: 0o644,
    },
    CompanionMember {
        relative: "references/guide.md",
        authored: b"Guide for {{ host.id }}.\n",
        emitted: b"Guide for claude-code.\n",
        mode: 0o644,
    },
    CompanionMember {
        relative: "data/blob.bin",
        authored: b"\0\xff\r\n",
        emitted: b"\0\xff\r\n",
        mode: 0o644,
    },
];

#[test]
fn archive_matches_mapped_directory_with_binary_asset_and_flat_overwrite() {
    let scratch = Scratch::new();
    let project = scratch.join("project");
    let output = scratch.join("out");
    materialize(&project, &inventory(&example("quickstart")));
    let binary = project.join("assets/café.bin");
    write(&binary, [0, 255]);
    write(&project.join("assets/SKILL.md"), b"asset replacement");
    let compile = || {
        let mut command = build(&project, &output, "claude-code");
        command.args(["--param", "reviewer_focus=security"]);
        command
    };

    compile().arg("--sourcemap").assert().success();
    let host_dir = output.join("claude-code");
    let sidecar = output.join(".weaft/claude-code.sourcemap.json");
    let before = inventory(&host_dir);
    let mapped = fs::read(&sidecar).unwrap();

    compile().arg("--zip").assert().success();
    let archive = output.join("claude-code.zip");
    let members = read_stored_zip(&archive);
    assert_eq!(members, regular_files(&host_dir));
    assert!(members[".claude/settings.json"].is_some());
    let agent = members["agents/code-reviewer.md"].as_ref().unwrap();
    assert!(
        std::str::from_utf8(agent)
            .unwrap()
            .contains("focused on security.")
    );
    assert_eq!(
        members["skills/hello/SKILL.md"].as_deref(),
        Some(b"asset replacement".as_slice())
    );
    assert_eq!(
        members["skills/hello/café.bin"].as_deref(),
        Some([0, 255].as_slice())
    );

    let zip_bytes = fs::read(&archive).unwrap();
    for (name, contents) in inventory(&project) {
        if contents.is_some() {
            fs::File::options()
                .write(true)
                .open(project.join(name))
                .unwrap()
                .set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000_000))
                .unwrap();
        }
    }
    compile().arg("--zip").assert().success();
    assert_eq!(fs::read(archive).unwrap(), zip_bytes);
    assert_eq!(inventory(&host_dir), before);
    assert_eq!(fs::read(sidecar).unwrap(), mapped);
}

#[test]
fn all_dropped_target_leaves_an_empty_zip_at_the_default_output_path() {
    let scratch = Scratch::new();
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/zip/antigravity");
    weaft()
        .current_dir(&scratch)
        .args([
            "build",
            "--target",
            "antigravity",
            "--zip",
            "--manifest-path",
        ])
        .arg(project)
        .assert()
        .success();
    assert!(read_stored_zip(&scratch.join("dist/antigravity.zip")).is_empty());
}

#[test]
fn antigravity_public_zip_keeps_eligible_collection_members_held() {
    let output = Scratch::new();
    let project =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/antigravity_candidate");
    build(&project, &output, "antigravity")
        .arg("--zip")
        .assert()
        .success();
    assert!(read_stored_zip(&output.join("antigravity.zip")).is_empty());
}

#[test]
fn zip_requires_an_explicit_target() {
    weaft()
        .args(["build", "--zip", "--manifest-path"])
        .arg(example("quickstart"))
        .assert()
        .code(2)
        .stderr(predicate::str::contains("--target"))
        .stderr(predicate::str::contains("required"));
}

#[test]
fn zip_rejects_sourcemap() {
    weaft()
        .args([
            "build",
            "--zip",
            "--sourcemap",
            "--target",
            "claude-code",
            "--manifest-path",
        ])
        .arg(example("quickstart"))
        .assert()
        .code(2)
        .stderr(predicate::str::contains("--sourcemap"))
        .stderr(predicate::str::contains("--zip"));
}

#[test]
fn zip_rejects_collection_plugin_filter() {
    weaft()
        .args([
            "build",
            "--zip",
            "--plugin",
            "greeter",
            "--target",
            "claude-code",
            "--manifest-path",
        ])
        .arg(example("plugin-collection"))
        .assert()
        .code(2)
        .stderr(predicate::str::contains("--plugin"))
        .stderr(predicate::str::contains("--zip"));
}

#[test]
fn archive_matches_collection_directory_including_marketplace() {
    let scratch = Scratch::new();
    let project = example("plugin-collection");
    for zip in [false, true] {
        let mut command = build(&project, &scratch, "claude-code");
        command.args(["--param", "tone=formal"]);
        if zip {
            command.arg("--zip");
        }
        command.assert().success();
    }
    let members = read_stored_zip(&scratch.join("claude-code.zip"));
    assert!(members[".claude-plugin/marketplace.json"].is_some());
    assert_eq!(members, regular_files(&scratch.join("claude-code")));
}

#[test]
fn successful_rebuild_replaces_the_previous_host_archive() {
    let fixture = BuildFixture::new("claude-code", &example("quickstart"));
    fixture.write("assets/SKILL.md", b"updated skill asset");
    fixture.command().assert().success();
    assert_ne!(fs::read(&fixture.archive).unwrap(), fixture.before);
    assert_eq!(
        read_stored_zip(&fixture.archive)["skills/hello/SKILL.md"].as_deref(),
        Some(b"updated skill asset".as_slice())
    );
}

#[test]
fn unsafe_layout_component_preserves_existing_archive() {
    let fixture = BuildFixture::new("claude-code", &example("quickstart"));
    fixture.write(
        "skills/bad.md",
        "---\nname: 'bad\\skill'\ndescription: Bad skill.\n---\nBad.\n",
    );
    let assertion = fixture.command().assert().code(1);
    assert!(
        String::from_utf8_lossy(&assertion.get_output().stderr)
            .replace("\\\\", "\\")
            .contains("bad\\skill")
    );
    fixture.assert_preserved();
}

#[test]
fn canonical_caseless_layout_aliases_preserve_existing_archive() {
    let fixture = BuildFixture::new("claude-code", &example("quickstart"));
    fixture.write(
        "skills/one.md",
        "---\nname: Straße\ndescription: Skill one.\n---\nOne.\n",
    );
    fixture.write(
        "skills/two.md",
        "---\nname: STRASSE\ndescription: Skill two.\n---\nTwo.\n",
    );
    fixture
        .command()
        .assert()
        .code(1)
        .stderr(predicate::str::contains("Straße"))
        .stderr(predicate::str::contains("STRASSE"));
    fixture.assert_preserved();
}

#[cfg(unix)]
#[test]
fn literal_backslash_in_asset_path_preserves_existing_archive() {
    let fixture = BuildFixture::new("claude-code", &example("quickstart"));
    fixture.write("assets/bad\\name.bin", [0, 255]);
    let assertion = fixture.command().assert().code(1);
    assert!(
        String::from_utf8_lossy(&assertion.get_output().stderr)
            .replace("\\\\", "\\")
            .contains("bad\\name.bin")
    );
    fixture.assert_preserved();
}

#[test]
fn codex_budget_error_preserves_existing_archive() {
    let source = Scratch::new();
    write(
        &source.join("weaft.yaml"),
        "name: codex-test\nversion: 0.1.0\ntargets: {supported: [codex]}\n",
    );
    write(
        &source.join("instructions/rules.md"),
        "---\nname: rules\ndescription: Test rules.\n---\nKeep it small.\n",
    );
    let fixture = BuildFixture::new("codex", &source);
    fixture.write(
        "instructions/rules.md",
        format!(
            "---\nname: rules\ndescription: Test rules.\n---\n{}\n",
            "x".repeat(40_000)
        ),
    );
    fixture
        .command()
        .assert()
        .code(1)
        .stderr(predicate::str::contains("WLB003"));
    fixture.assert_preserved();
}

#[test]
fn zip_render_failure_still_reports_project_load_warnings() {
    let scratch = Scratch::new();
    let project = scratch.join("project");
    write(
        &project.join("weaft.yaml"),
        "name: zip-warnings\nversion: 0.1.0\ntargets: {supported: [claude-code]}\nplugins_dir: plugins\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n",
    );
    write(
        &project.join("plugins/review/plugin.yaml"),
        "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\n",
    );
    write(
        &project.join("plugins/review/skills/review/SKILL.md"),
        "---\nname: review\ndescription: Reviews files.\n---\n{{ host.nope }}\n",
    );
    // An unknown visible entry at the plugin root yields WLP021 at project load.
    write(
        &project.join("plugins/review/bin/run"),
        "#!/bin/bash\nexit 0\n",
    );
    build(&project, &scratch.join("out"), "claude-code")
        .arg("--zip")
        .assert()
        .failure()
        .stderr(predicate::str::contains("template render failed"))
        .stderr(predicate::str::contains("plugin-entry-skipped"));
}

#[test]
fn collection_asset_collision_preserves_existing_archive() {
    let fixture = BuildFixture::new("claude-code", &example("plugin-collection"));
    fixture.write(
        "plugins/greeter/assets/SKILL.md",
        b"collection asset shadows emitted skill",
    );
    fixture
        .command()
        .assert()
        .code(1)
        .stderr(predicate::str::contains("WLP015"));
    fixture.assert_preserved();
}

#[cfg(unix)]
#[test]
fn unreadable_asset_subtree_preserves_existing_archive() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = BuildFixture::new("claude-code", &example("quickstart"));
    fixture.write("assets/blocked/note.txt", b"unreadable asset");
    let blocked = fixture.project.join("assets/blocked");
    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000)).unwrap();
    let outcome = if fs::read_dir(&blocked).is_err() {
        fixture.command().output().unwrap()
    } else {
        restricted_asset_build(&fixture)
    };
    fs::set_permissions(blocked, fs::Permissions::from_mode(0o755)).unwrap();
    assert_cmd::assert::Assert::new(outcome)
        .code(1)
        .stderr(predicate::str::contains("blocked"));
    fixture.assert_preserved();
}

#[test]
fn companion_zip_payloads_and_modes_match_the_selected_directory_files() {
    let scratch = Scratch::new();
    let project = scratch.join("project");
    let output = scratch.join("out");
    write(
        &project.join("weaft.yaml"),
        "name: fixture\nversion: 0.1.0\ntargets: {supported: [claude-code]}\n",
    );
    write(
        &project.join("skills/scripts/SKILL.md"),
        "---\nname: scripts\ndescription: Reviews files.\n---\nReview files.\n",
    );

    let host_dir = output.join("claude-code");
    for member in COMPANION_MEMBERS {
        write(
            &project.join("skills/scripts").join(member.relative),
            member.authored,
        );
    }
    build(&project, &output, "claude-code").assert().success();
    #[cfg(unix)]
    assert_directory_modes_after_overwrite(&project, &output, &host_dir, COMPANION_MEMBERS);

    build(&project, &output, "claude-code")
        .arg("--zip")
        .assert()
        .success();
    let archive = output.join("claude-code.zip");
    let payloads = read_stored_zip(&archive);
    assert_eq!(payloads, regular_files(&host_dir));
    let modes = zip_external_modes(&fs::read(&archive).unwrap());
    for member in COMPANION_MEMBERS {
        let name = format!("skills/scripts/{}", member.relative);
        assert_eq!(payloads[&name].as_deref(), Some(member.emitted), "{name}");
        assert_eq!(modes[&name], 0o100_000 | member.mode, "{name}");
    }
}

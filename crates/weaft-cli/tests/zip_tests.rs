//! End-to-end checks for host archives.

mod zip_support;

use predicates::prelude::*;
use std::fs;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};
use zip_support::files::{Scratch, inventory, materialize, write};
use zip_support::{build, example, read_stored_zip, weaft};

#[test]
fn archive_matches_mapped_directory_with_binary_asset_and_flat_overwrite() {
    let scratch = Scratch::new();
    let project = scratch.0.join("project");
    let output = scratch.0.join("out");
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
        .current_dir(&scratch.0)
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
    assert!(read_stored_zip(&scratch.0.join("dist/antigravity.zip")).is_empty());
}

#[test]
fn antigravity_public_zip_keeps_eligible_collection_members_held() {
    let output = Scratch::new();
    let project =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/antigravity_candidate");
    build(&project, &output.0, "antigravity")
        .arg("--zip")
        .assert()
        .success();
    assert!(read_stored_zip(&output.0.join("antigravity.zip")).is_empty());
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
        let mut command = build(&project, &scratch.0, "claude-code");
        command.args(["--param", "tone=formal"]);
        if zip {
            command.arg("--zip");
        }
        command.assert().success();
    }
    let members = read_stored_zip(&scratch.0.join("claude-code.zip"));
    assert!(members[".claude-plugin/marketplace.json"].is_some());
    assert_eq!(members, regular_files(&scratch.0.join("claude-code")));
}

fn regular_files(path: &Path) -> zip_support::files::Inventory {
    let mut entries = inventory(path);
    entries.retain(|_, contents| contents.is_some());
    entries
}

struct BuildFixture {
    _scratch: Scratch,
    project: std::path::PathBuf,
    out: std::path::PathBuf,
    archive: std::path::PathBuf,
    before: Vec<u8>,
    host: &'static str,
}

impl BuildFixture {
    fn new(host: &'static str, source: &Path) -> Self {
        let scratch = Scratch::new();
        let project = scratch.0.join("project");
        let out = scratch.0.join("out");
        materialize(&project, &inventory(source));
        build(&project, &out, host).arg("--zip").assert().success();
        let archive = out.join(format!("{host}.zip"));
        let before = fs::read(&archive).unwrap();
        Self {
            _scratch: scratch,
            project,
            out,
            archive,
            before,
            host,
        }
    }

    fn command(&self) -> assert_cmd::Command {
        let mut command = build(&self.project, &self.out, self.host);
        command.arg("--zip");
        command
    }

    fn assert_preserved(&self) {
        assert_eq!(fs::read(&self.archive).unwrap(), self.before);
    }

    fn write(&self, name: &str, contents: impl AsRef<[u8]>) {
        write(&self.project.join(name), contents);
    }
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
        &source.0.join("weaft.yaml"),
        "name: codex-test\nversion: 0.1.0\ntargets: {supported: [codex]}\n",
    );
    write(
        &source.0.join("instructions/rules.md"),
        "---\nname: rules\ndescription: Test rules.\n---\nKeep it small.\n",
    );
    let fixture = BuildFixture::new("codex", &source.0);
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
    let project = scratch.0.join("project");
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
    build(&project, &scratch.0.join("out"), "claude-code")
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

struct CompanionMember {
    relative: &'static str,
    authored: &'static [u8],
    emitted: &'static [u8],
    mode: u32,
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
fn companion_zip_payloads_and_modes_match_the_selected_directory_files() {
    let scratch = Scratch::new();
    let project = scratch.0.join("project");
    let output = scratch.0.join("out");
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

#[test]
fn legacy_assets_obey_the_path_mode_in_directory_and_zip() {
    const ASSETS: &[CompanionMember] = &[
        CompanionMember {
            relative: "scripts/legacy-check",
            authored: b"#!/bin/sh\nexit 0\n",
            emitted: b"#!/bin/sh\nexit 0\n",
            mode: 0o755,
        },
        CompanionMember {
            relative: "helpers/legacy-note",
            authored: b"Legacy bytes.\r\n",
            emitted: b"Legacy bytes.\r\n",
            mode: 0o644,
        },
    ];
    let scratch = Scratch::new();
    let project = scratch.0.join("project");
    let output = scratch.0.join("out");
    write(
        &project.join("weaft.yaml"),
        "name: fixture\nversion: 0.1.0\ntargets: {supported: [claude-code]}\n",
    );
    write(
        &project.join("skills/scripts/SKILL.md"),
        "---\nname: scripts\ndescription: Reviews files.\n---\nReview files.\n",
    );
    for member in ASSETS {
        write(
            &project.join("assets").join(member.relative),
            member.authored,
        );
    }

    let host_dir = output.join("claude-code");
    build(&project, &output, "claude-code").assert().success();
    #[cfg(unix)]
    assert_directory_modes_after_overwrite(&project, &output, &host_dir, ASSETS);
    build(&project, &output, "claude-code")
        .arg("--zip")
        .assert()
        .success();
    let archive = output.join("claude-code.zip");
    let payloads = read_stored_zip(&archive);
    assert_eq!(payloads, regular_files(&host_dir));
    let modes = zip_external_modes(&fs::read(&archive).unwrap());
    for member in ASSETS {
        let name = format!("skills/scripts/{}", member.relative);
        assert_eq!(payloads[&name].as_deref(), Some(member.emitted), "{name}");
        assert_eq!(modes[&name], 0o100_000 | member.mode, "{name}");
    }
}

#[cfg(unix)]
fn assert_directory_modes_after_overwrite(
    project: &Path,
    output: &Path,
    host_dir: &Path,
    members: &[CompanionMember],
) {
    use std::os::unix::fs::PermissionsExt;

    let assert_mode = |path: &Path, expected| {
        let metadata =
            fs::metadata(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        assert_eq!(
            metadata.permissions().mode() & 0o777,
            expected,
            "{}",
            path.display()
        );
    };
    for member in members {
        let path = host_dir.join("skills/scripts").join(member.relative);
        assert_mode(&path, member.mode);
        fs::set_permissions(path, fs::Permissions::from_mode(member.mode ^ 0o111)).unwrap();
    }
    build(project, output, "claude-code").assert().success();
    for member in members {
        let path = host_dir.join("skills/scripts").join(member.relative);
        assert_mode(&path, member.mode);
    }
}

fn zip_external_modes(bytes: &[u8]) -> std::collections::BTreeMap<String, u32> {
    let u16_at =
        |offset| u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap()) as usize;
    let u32_at = |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
    let end = bytes.len() - 22;
    let mut header = u32_at(end + 16) as usize;
    let mut modes = std::collections::BTreeMap::new();
    for _ in 0..u16_at(end + 10) {
        assert_eq!(&bytes[header..header + 4], b"PK\x01\x02");
        assert_eq!(bytes[header + 5], 3, "Unix creator");
        let name_len = u16_at(header + 28);
        let name = std::str::from_utf8(&bytes[header + 46..header + 46 + name_len]).unwrap();
        assert!(
            modes
                .insert(name.to_owned(), u32_at(header + 38) >> 16)
                .is_none()
        );
        header += 46 + name_len + u16_at(header + 30) + u16_at(header + 32);
    }
    assert_eq!(header, end);
    modes
}

#[test]
fn companion_collision_preserves_the_existing_archive() {
    let fixture = BuildFixture::new("claude-code", &example("plugin-collection"));
    let companion = "plugins/greeter/skills/authored-companion/references/guide.md";
    let asset = "plugins/greeter/assets/references/guide.md";
    fixture.write(
        "plugins/greeter/skills/authored-companion/SKILL.md",
        "---\nname: companion\ndescription: Reviews files.\n---\nReview files.\n",
    );
    fixture.write(companion, "Companion author.\n");
    fixture.write(asset, "Asset author.\n");

    let result = fixture.command().assert().code(1);
    let stderr = String::from_utf8_lossy(&result.get_output().stderr).replace('\\', "/");
    assert!(
        stderr.lines().any(|line| line.contains(companion)
            && line.contains(asset)
            && line.contains("claude-code")),
        "{stderr}"
    );
    fixture.assert_preserved();
}

#[test]
fn flat_companion_collision_preserves_the_existing_archive() {
    let fixture = BuildFixture::new("claude-code", &example("quickstart"));
    let companion = "skills/authored-companion/references/guide.md";
    let asset = "assets/references/guide.md";
    fixture.write(
        "skills/authored-companion/SKILL.md",
        "---\nname: companion\ndescription: Reviews files.\n---\nReview files.\n",
    );
    fixture.write(companion, "Companion author.\n");
    fixture.write(asset, "Asset author.\n");

    let result = fixture.command().assert().code(1);
    let stderr = String::from_utf8_lossy(&result.get_output().stderr).replace('\\', "/");
    assert!(
        stderr.lines().any(|line| line.contains(companion)
            && line.contains(asset)
            && line.contains("claude-code")),
        "{stderr}"
    );
    fixture.assert_preserved();
}

#[test]
fn collection_keeps_skill_manifest_and_marketplace_when_only_companion_is_false() {
    let scratch = Scratch::new();
    let project = scratch.0.join("project");
    let output = scratch.0.join("out");
    write(
        &project.join("weaft.yaml"),
        "name: fixture\nversion: 0.1.0\ntargets: {supported: [claude-code]}\nplugins_dir: plugins\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n",
    );
    write(
        &project.join("plugins/reviewer/plugin.yaml"),
        "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\n",
    );
    let skill = "plugins/reviewer/skills/review/SKILL.md";
    let companion = "plugins/reviewer/skills/review/references/conditional.md";
    write(
        &project.join(skill),
        "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n",
    );
    write(
        &project.join(companion),
        "---\nwhen: 'host_is(\"codex\")'\n---\nNever publish me for Claude.\n",
    );

    build(&project, &output, "claude-code")
        .arg("--sourcemap")
        .assert()
        .success();
    build(&project, &output, "claude-code")
        .arg("--zip")
        .assert()
        .success();
    let members = read_stored_zip(&output.join("claude-code.zip"));
    assert_eq!(members, regular_files(&output.join("claude-code")));
    assert!(!members.contains_key(companion), "{members:?}");
    let skill_bytes = members[skill].as_deref().unwrap();
    assert!(
        std::str::from_utf8(skill_bytes)
            .unwrap()
            .contains("Review files.")
    );
    assert_reviewer_package_metadata(&members);
    let sidecar: serde_json::Value = serde_json::from_slice(
        &fs::read(output.join(".weaft/claude-code.sourcemap.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        sidecar["omitted"],
        serde_json::json!([{
            "path": companion,
            "source_path": companion,
            "when": "host_is(\"codex\")",
        }])
    );
}

fn assert_reviewer_package_metadata(members: &zip_support::files::Inventory) {
    let manifest: serde_json::Value = serde_json::from_slice(
        members["plugins/reviewer/.claude-plugin/plugin.json"]
            .as_deref()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(manifest["name"], "reviewer");
    let marketplace: serde_json::Value = serde_json::from_slice(
        members[".claude-plugin/marketplace.json"]
            .as_deref()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(marketplace["plugins"][0]["name"], "reviewer");
    assert_eq!(marketplace["plugins"][0]["source"], "./plugins/reviewer");
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "keeps the authored and emitted archive member matrix with its assertions"
)]
fn package_root_zip_modes_follow_selected_logical_paths() {
    let scratch = Scratch::new();
    let project = scratch.0.join("project");
    let output = scratch.0.join("out");
    materialize(&project, &inventory(&example("plugin-collection")));
    let package = project.join("plugins/greeter");
    let members = [
        (
            "scripts/run.sh",
            "scripts/run.sh",
            b"#!/bin/sh\n".as_slice(),
            0o755,
        ),
        (
            "scripts/run##codex.sh",
            "scripts/run.sh",
            b"#!/bin/bash\r\n",
            0o755,
        ),
        (
            "shared/scripts/check##codex",
            "shared/scripts/check",
            b"check\n",
            0o755,
        ),
        (
            "shared/guide.md",
            "shared/guide.md",
            b"Plain guide.\n",
            0o644,
        ),
        (
            "shared/scripts/guide.md",
            "shared/scripts/guide.md",
            b"Executable guide.\n",
            0o755,
        ),
        (
            "shared/journal-artifact.sh",
            "shared/journal-artifact.sh",
            b"#!/bin/sh\r\n",
            0o755,
        ),
        ("icon.SvG", ".claude-plugin/icon.svg", b"<svg/>\n", 0o644),
    ];
    for (authored, _, data, _) in members {
        write(&package.join(authored), data);
    }
    for host in ["claude-code", "codex"] {
        build(&project, &output, host).assert().success();
        build(&project, &output, host)
            .arg("--zip")
            .assert()
            .success();
        let archive = output.join(format!("{host}.zip"));
        let payloads = read_stored_zip(&archive);
        let modes = zip_external_modes(&fs::read(&archive).unwrap());
        assert_eq!(payloads, regular_files(&output.join(host)));
        assert!(!payloads.keys().any(|path| path.contains("##codex")));
        for (index, (_, emitted, data, mode)) in members.into_iter().enumerate() {
            if (host == "claude-code" && matches!(index, 1 | 2))
                || (host == "codex" && matches!(index, 0 | 6))
            {
                continue;
            }
            let key = format!("plugins/greeter/{emitted}");
            assert_eq!(payloads[&key].as_deref(), Some(data), "{host}/{key}");
            assert_eq!(modes[&key], 0o100_000 | mode, "{host}/{key}");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let path = output.join(host).join(&key);
                assert_eq!(
                    fs::metadata(path).unwrap().permissions().mode() & 0o777,
                    mode,
                    "{host}/{key}"
                );
            }
        }
    }
}

#[test]
fn flat_variant_collision_cannot_replace_an_existing_zip_or_directory() {
    let fixture = BuildFixture::new("claude-code", &example("quickstart"));
    let directory = fixture.out.join("claude-code");
    let sidecar = fixture.out.join(".weaft/claude-code.sourcemap.json");
    build(&fixture.project, &fixture.out, "claude-code")
        .arg("--sourcemap")
        .assert()
        .success();
    let previous = inventory(&directory);
    let previous_map = fs::read(&sidecar).unwrap();
    let variant = "skills/variant-fixture/scripts/check##claude-code";
    let asset = "assets/scripts/check";
    fixture.write(
        "skills/variant-fixture/SKILL.md",
        "---\nname: variant-fixture\ndescription: Reviews files.\n---\nReview files.\n",
    );
    fixture.write(variant, "#!/bin/sh\n");
    fixture.write(asset, "#!/bin/sh\nexit 1\n");
    for zip in [false, true] {
        let mut command = build(&fixture.project, &fixture.out, "claude-code");
        command.arg(if zip { "--zip" } else { "--sourcemap" });
        let run = command.assert().code(1);
        let log = String::from_utf8_lossy(&run.get_output().stderr).replace('\\', "/");
        assert!(
            log.lines().any(|line| line.contains("WLP015")
                && line.contains(variant)
                && line.contains(asset)),
            "{log}"
        );
    }
    fixture.assert_preserved();
    assert_eq!(inventory(&directory), previous);
    assert_eq!(fs::read(sidecar).unwrap(), previous_map);
}

/// Non-Boolean `main_agent` values: null, a quoted Boolean, a number and a list.
const MALFORMED_MAIN_AGENT: [&str; 4] = ["null", "\"true\"", "1", "[true]"];

/// An Antigravity project whose unrestricted `alpha` agent carries only metadata.
fn antigravity_source() -> Scratch {
    let source = Scratch::new();
    write(
        &source.0.join("weaft.yaml"),
        "name: antigravity-zip\nversion: 0.1.0\ntargets: {supported: [antigravity]}\n",
    );
    write(
        &source.0.join("agents/alpha.md"),
        antigravity_agent("model: sonnet\nmain_agent: true\n"),
    );
    source
}

fn antigravity_agent(fields: &str) -> String {
    format!("---\nname: alpha\ndescription: Reviews files.\n{fields}---\nReview files.\n")
}

/// Stderr has one `error[<rule> ` line naming `alpha`, its source and `subject`.
fn alpha_error(rule: &'static str, subject: &'static str) -> impl Predicate<str> {
    let prefix = format!("error[{rule} ");
    let source = Path::new("agents").join("alpha.md");
    predicate::function(move |stderr: &str| {
        stderr.lines().any(|line| {
            line.starts_with(&prefix)
                && line.contains("alpha")
                && line.contains(source.to_str().unwrap())
                && line.contains("antigravity")
                && line.contains(subject)
        })
    })
}

#[test]
fn malformed_main_agent_preserves_the_existing_antigravity_archive() {
    let source = antigravity_source();
    let fixture = BuildFixture::new("antigravity", &source.0);
    assert!(read_stored_zip(&fixture.archive).contains_key(".agents/agents/alpha.md"));
    for value in MALFORMED_MAIN_AGENT {
        fixture.write(
            "agents/alpha.md",
            antigravity_agent(&format!("main_agent: {value}\n")),
        );
        fixture
            .command()
            .assert()
            .code(1)
            .stderr(alpha_error("WLS015", "main_agent"));
        fixture.assert_preserved();
    }
}

#[test]
fn fr4_guard_preserves_the_existing_antigravity_archive() {
    let source = antigravity_source();
    let fixture = BuildFixture::new("antigravity", &source.0);
    for (fields, leaf) in [
        ("tools: [Read]\n", "tools"),
        (
            "targets: {antigravity: {when: false}}\n",
            "targets.antigravity.when",
        ),
        (
            "targets:\n  antigravity:\n    inherit_mcp: false\n",
            "targets.antigravity.inherit_mcp",
        ),
    ] {
        fixture.write("agents/alpha.md", antigravity_agent(fields));
        fixture
            .command()
            .assert()
            .code(1)
            .stderr(alpha_error("WLC018", leaf));
        fixture.assert_preserved();
    }
}

fn assert_codex_role_archive(archive: &Path, host_dir: &Path) {
    let members = read_stored_zip(archive);
    assert_eq!(members, regular_files(host_dir));
    let index: serde_json::Value = serde_json::from_slice(
        members[".agents/plugins/marketplace.json"]
            .as_ref()
            .unwrap(),
    )
    .unwrap();
    let names: Vec<_> = index["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|plugin| plugin["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["alpha", "delta"]);
    for beneficiary in ["alpha", "delta"] {
        let member = &members[&format!("plugins/{beneficiary}/roles/leaf.md")];
        assert_eq!(member.as_deref(), Some(b"Leaf prompt.\n".as_slice()));
    }
}

#[test]
fn codex_roles_zip_matches_full_host_and_preserves_prior_archive_on_role_failure() {
    let scratch = Scratch::new();
    let project = scratch.0.join("project");
    let output = scratch.0.join("out");
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/port_codex_roles/inventory");
    materialize(&project, &inventory(&source));

    build(&project, &output, "codex").assert().success();
    build(&project, &output, "codex")
        .arg("--zip")
        .assert()
        .success();
    let archive = output.join("codex.zip");
    assert_codex_role_archive(&archive, &output.join("codex"));

    let role = project.join("plugins/beta/agents/reviewer.md");
    let body = fs::read_to_string(&role)
        .unwrap()
        .replace("model: default-model", "model: ' rejected-model '");
    write(&role, body.as_bytes());
    let mapped = build(&project, &output, "codex")
        .arg("--zip")
        .output()
        .unwrap();
    let diagnostics = String::from_utf8_lossy(&mapped.stderr).replace('\\', "/");
    assert!(mapped.status.success(), "{diagnostics}");
    for beneficiary in ["alpha", "delta"] {
        assert!(
            diagnostics.lines().any(|line| line.contains("WLC017")
                && line.contains("plugins/beta/agents/reviewer.md")
                && line.contains(beneficiary)),
            "{diagnostics}"
        );
    }

    let prior = fs::read(&archive).unwrap();
    let entry = project.join("plugins/alpha/skills/entry/SKILL.md");
    let body = fs::read_to_string(&entry)
        .unwrap()
        .replace("dispatch('local')", "dispatch('missing-role')");
    write(&entry, body.as_bytes());
    build(&project, &output, "codex")
        .arg("--zip")
        .assert()
        .code(1)
        .stderr(predicate::str::contains("missing-role"));
    assert_eq!(fs::read(archive).unwrap(), prior);
}

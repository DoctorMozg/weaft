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

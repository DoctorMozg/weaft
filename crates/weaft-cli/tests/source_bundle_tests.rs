//! End-to-end checks for curated source archives.

mod zip_support;

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};
use zip_support::files::{Scratch, inventory, materialize, write};
use zip_support::{build, example, read_stored_zip, weaft};

fn bundle(source: &Path, out: &Path) -> Command {
    let mut command = weaft();
    command
        .arg("bundle-source")
        .arg(source)
        .arg("--out")
        .arg(out);
    command
}

#[test]
fn source_bundle_preserves_every_path_and_rebuilds_for_two_hosts() {
    let scratch = Scratch::new();
    let project = scratch.0.join("project");
    let unpacked = scratch.0.join("unpacked");
    let archive = scratch.0.join("source.zip");
    materialize(&project, &inventory(&example("quickstart")));
    write(&project.join("assets/raw.bin"), [0, 255]);
    write(&project.join("templates/local.j2"), b"app-owned template\n");
    fs::create_dir(project.join("empty")).unwrap();

    bundle(&project, &archive).assert().success();

    let members = read_stored_zip(&archive);
    assert_eq!(members, inventory(&project));
    assert_eq!(members["empty/"], None);
    assert_eq!(
        members["assets/raw.bin"].as_deref(),
        Some([0, 255].as_slice())
    );
    assert!(members["templates/local.j2"].is_some());
    assert!(members["fragments/footer.md.j2"].is_some());
    assert!(members["weaft.yaml"].is_some());

    materialize(&unpacked, &members);
    for (host, param) in [
        ("claude-code", "reviewer_focus=security"),
        ("cursor", "reviewer_focus=performance"),
    ] {
        let direct = scratch.0.join("direct");
        let rebuilt = scratch.0.join("rebuilt");
        build(&project, &direct, host)
            .args(["--param", param])
            .assert()
            .success();
        build(&unpacked, &rebuilt, host)
            .args(["--param", param])
            .assert()
            .success();
        assert_eq!(
            inventory(&direct.join(host)),
            inventory(&rebuilt.join(host))
        );
    }
}

#[test]
fn bundle_source_requires_a_source_directory_argument() {
    let scratch = Scratch::new();
    weaft()
        .args(["bundle-source", "--out"])
        .arg(scratch.0.join("source.zip"))
        .assert()
        .code(2)
        .stderr(predicate::str::contains("required"))
        .stderr(predicate::str::contains("SOURCE"));
    assert!(!scratch.0.join("source.zip").exists());
}

#[test]
fn bundle_source_requires_an_explicit_output() {
    weaft()
        .arg("bundle-source")
        .arg(example("quickstart"))
        .assert()
        .code(2)
        .stderr(predicate::str::contains("required"))
        .stderr(predicate::str::contains("--out"));
}

struct SourceFixture {
    scratch: Scratch,
    project: PathBuf,
    archive: PathBuf,
    previous: Vec<u8>,
}

impl SourceFixture {
    fn new() -> Self {
        let scratch = Scratch::new();
        let project = scratch.0.join("project");
        let archive = scratch.0.join("source.zip");
        materialize(&project, &inventory(&example("quickstart")));
        bundle(&project, &archive).assert().success();
        let previous = fs::read(&archive).unwrap();
        Self {
            scratch,
            project,
            archive,
            previous,
        }
    }

    fn assert_preserved(&self) {
        assert_eq!(fs::read(&self.archive).unwrap(), self.previous);
    }
}

#[test]
fn successful_repack_replaces_the_previous_source_archive() {
    let fixture = SourceFixture::new();
    write(&fixture.project.join("assets/added.bin"), [1, 255]);
    bundle(&fixture.project, &fixture.archive)
        .assert()
        .success();
    assert_ne!(fs::read(&fixture.archive).unwrap(), fixture.previous);
    assert_eq!(
        read_stored_zip(&fixture.archive)["assets/added.bin"].as_deref(),
        Some([1, 255].as_slice())
    );
}

#[test]
fn manifest_file_cannot_stand_in_for_a_source_directory() {
    let fixture = SourceFixture::new();
    bundle(&fixture.project.join("weaft.yaml"), &fixture.archive)
        .assert()
        .code(1);
    fixture.assert_preserved();
}

#[test]
fn invalid_manifest_preserves_existing_source_archive() {
    let fixture = SourceFixture::new();
    write(&fixture.project.join("weaft.yaml"), b"name: [\n");
    bundle(&fixture.project, &fixture.archive).assert().code(1);
    fixture.assert_preserved();
}

#[test]
fn manifest_spelling_is_exact_on_every_filesystem() {
    let fixture = SourceFixture::new();
    let wrong_case = fixture.scratch.0.join("wrong-case");
    write(
        &wrong_case.join("WEAFT.yaml"),
        fs::read(fixture.project.join("weaft.yaml")).unwrap(),
    );
    bundle(&wrong_case, &fixture.archive)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("weaft.yaml"));
    fixture.assert_preserved();
}

#[test]
fn aliased_loader_ignored_files_preserve_existing_archive() {
    let fixture = SourceFixture::new();
    write(&fixture.project.join("Straße.txt"), b"one");
    write(&fixture.project.join("STRASSE.txt"), b"two");
    // A case-insensitive filesystem (default APFS) stores both writes as one file.
    let names: Vec<_> = fs::read_dir(&fixture.project)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    if !(names.iter().any(|n| n == "Straße.txt") && names.iter().any(|n| n == "STRASSE.txt")) {
        eprintln!("skipped: this filesystem cannot hold both Straße.txt and STRASSE.txt");
        return;
    }
    bundle(&fixture.project, &fixture.archive)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("Straße.txt"))
        .stderr(predicate::str::contains("STRASSE.txt"));
    fixture.assert_preserved();
}

#[test]
fn destination_inside_source_is_rejected_before_creating_any_directory() {
    let fixture = SourceFixture::new();
    let missing = fixture.project.join("missing");
    bundle(&fixture.project, &missing.join("out.zip"))
        .assert()
        .code(1);
    assert!(!missing.exists());
}

#[cfg(unix)]
#[test]
fn a_symlink_to_the_source_root_is_rejected() {
    let fixture = SourceFixture::new();
    let alias = fixture.scratch.0.join("alias");
    std::os::unix::fs::symlink(&fixture.project, &alias).unwrap();
    bundle(&alias, &fixture.archive).assert().code(1);
    fixture.assert_preserved();
}

#[cfg(unix)]
#[test]
fn a_symlink_inside_source_is_rejected_even_if_the_loader_ignores_it() {
    let fixture = SourceFixture::new();
    std::os::unix::fs::symlink("weaft.yaml", fixture.project.join("linked.yaml")).unwrap();
    bundle(&fixture.project, &fixture.archive).assert().code(1);
    fixture.assert_preserved();
}

#[cfg(unix)]
#[test]
fn a_socket_inside_source_is_rejected_even_if_the_loader_ignores_it() {
    let fixture = SourceFixture::new();
    let socket = fixture.project.join("runtime.sock");
    let _listener = std::os::unix::net::UnixListener::bind(socket).unwrap();
    bundle(&fixture.project, &fixture.archive).assert().code(1);
    fixture.assert_preserved();
}

#[cfg(unix)]
#[test]
fn destination_alias_inside_source_is_rejected_before_creating_any_directory() {
    let fixture = SourceFixture::new();
    let alias = fixture.scratch.0.join("alias");
    std::os::unix::fs::symlink(&fixture.project, &alias).unwrap();
    bundle(&fixture.project, &alias.join("missing/out.zip"))
        .assert()
        .code(1);
    assert!(!fixture.project.join("missing").exists());
}

#[test]
fn source_bundle_keeps_plugin_manifests() {
    let scratch = Scratch::new();
    let project = example("plugin-collection");
    let archive = scratch.0.join("collection.zip");
    bundle(&project, &archive).assert().success();
    let members = read_stored_zip(&archive);
    assert_eq!(members, inventory(&project));
    for plugin in ["greeter", "reviewer-kit"] {
        assert!(members[&format!("plugins/{plugin}/plugin.yaml")].is_some());
    }
}

//! The approved hook-only command is separate from normal Antigravity builds.

use assert_cmd::{Command, cargo::cargo_bin_cmd};
use predicates::prelude::*;

fn weaft() -> Command {
    cargo_bin_cmd!("weaft")
}

#[test]
fn hook_only_packaging_requires_an_explicit_output_directory() {
    weaft()
        .args(["package-antigravity-hooks", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("--out <OUT>"));

    weaft()
        .arg("package-antigravity-hooks")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("--out <OUT>"));
}

#[test]
fn a_project_without_the_approved_hook_sources_cannot_create_a_package() {
    let fixture = tempfile::tempdir().unwrap();
    std::fs::write(
        fixture.path().join("weaft.yaml"),
        "name: unapproved\nversion: 1.0.0\n",
    )
    .unwrap();
    let output = fixture.path().join("hooks");
    weaft()
        .current_dir(fixture.path())
        .args(["package-antigravity-hooks", "--out", "hooks"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("requires a plugin collection"));
    assert!(!output.exists());
}

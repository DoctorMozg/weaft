#![allow(clippy::unwrap_used)]

use assert_cmd::Command;
use predicates::prelude::*;

#[test]
fn targets_shows_portable_operations_only_on_request() {
    Command::cargo_bin("weaft")
        .unwrap()
        .arg("targets")
        .assert()
        .success()
        .stdout(predicate::str::contains("portable operations").not());

    Command::cargo_bin("weaft")
        .unwrap()
        .args(["targets", "--operations"])
        .assert()
        .success()
        .stdout(predicate::str::contains("portable operations"))
        .stdout(predicate::str::contains("subagent context"))
        .stdout(predicate::str::contains("after_file_change"))
        .stdout(predicate::str::contains("unverified"));
}

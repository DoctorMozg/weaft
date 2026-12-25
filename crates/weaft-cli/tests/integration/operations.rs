#![allow(clippy::unwrap_used)]

use crate::support::weaft;

use predicates::prelude::*;

#[test]
fn targets_shows_portable_operations_only_on_request() {
    weaft()
        .arg("targets")
        .assert()
        .success()
        .stdout(predicate::str::contains("claude-code"))
        .stdout(predicate::str::contains("portable operations").not());

    weaft()
        .args(["targets", "--operations"])
        .assert()
        .success()
        .stdout(predicate::str::contains("portable operations"))
        .stdout(predicate::str::contains("subagent context"))
        .stdout(predicate::str::contains("after_file_change"))
        .stdout(predicate::str::contains("unverified"));
}

//! `lint --strict-migration`.

use super::lint_severity::{SILENCED, error_rules, over_budget, reader};
use super::*;

const LOSS: [Loss<'_>; 1] = [Loss("reader", "cursor", "tools")];

#[test]
fn configuration_cannot_silence_a_strict_finding() {
    for config in SILENCED {
        let lint = reader(config).run("lint", &[STRICT]).exits(1);
        lint.has_losses("error", &LOSS);
    }
}

#[test]
fn strict_and_strict_migration_escalate_their_own_rules() {
    let fixture = over_budget();
    let migration = fixture.run("lint", &[STRICT]).exits(1);
    assert_eq!(error_rules(&migration), ["WLC019"], "{}", migration.stderr);
    assert!(
        !migration.lines("warning", "WLB001").is_empty(),
        "{}",
        migration.stderr
    );
    let both = fixture.run("lint", &["--strict", STRICT]).exits(1);
    assert_eq!(error_rules(&both), ["WLB001", "WLC019"], "{}", both.stderr);
}

#[test]
fn a_project_without_losses_passes() {
    let fixture = Fixture::flat("claude-code, cursor", "");
    fixture.skill("", "open", "");
    fixture.run("lint", &[STRICT]).exits(0).has_no_losses();
}

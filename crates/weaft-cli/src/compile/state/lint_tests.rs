use super::LintState;
use crate::compile::plugin_filter::PluginFilter;
use std::collections::BTreeSet;
use std::path::Path;

#[test]
fn each_beneficiary_and_role_pair_is_checked_once() {
    let mut lint = LintState::new(&PluginFilter::All);

    assert!(lint.first_check("alpha", Path::new("/r/agents/a.md")));
    assert!(!lint.first_check("alpha", Path::new("/r/agents/a.md")));
    assert!(lint.first_check("beta", Path::new("/r/agents/a.md")));
    assert!(lint.first_check("alpha", Path::new("/r/agents/b.md")));
}

#[test]
fn only_plugins_outside_the_filter_are_unselected() {
    let only = PluginFilter::Only(BTreeSet::from(["alpha".to_owned()]));
    let lint = LintState::new(&only);

    assert!(!lint.is_unselected(Some("alpha")));
    assert!(lint.is_unselected(Some("beta")));
    assert!(!lint.is_unselected(None));
}

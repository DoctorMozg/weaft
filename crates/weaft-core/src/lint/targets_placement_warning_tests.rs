use super::placement_warnings;
use crate::test_support::Tree;
use weaft_hosts::capability;
use weaft_hosts::rules;

#[test]
fn lint_inline_assets_forced_on() {
    let with_assets = Tree::collection("inline-assets-yes", "");
    with_assets
        .prose("plugins/alpha/skills/s/SKILL.md")
        .file("plugins/alpha/assets/n.txt", "note\n");
    let project = with_assets.load().unwrap();
    let unit = project.units()[1];
    let skill = &unit.artifacts()[0];

    let diags = placement_warnings(unit, skill, &capability::OPENCODE);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0].rule(), &rules::WLP014);
    assert_eq!(diags[0].plugin.as_deref(), Some("alpha"));
    assert!(diags[0].message.contains("skill `s`"), "{diags:?}");
    assert!(diags[0].message.contains("opencode"), "{diags:?}");

    let without_assets = Tree::collection("inline-assets-no", "");
    without_assets.prose("plugins/alpha/skills/s/SKILL.md");
    let project = without_assets.load().unwrap();
    let unit = project.units()[1];
    let skill = &unit.artifacts()[0];

    let diags = placement_warnings(unit, skill, &capability::OPENCODE);
    assert!(diags.is_empty(), "{diags:?}");
}

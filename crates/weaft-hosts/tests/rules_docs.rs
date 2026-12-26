//! The rule reference pages name each rule as the registry does.

use std::fs;
use std::path::Path;
use weaft_hosts::rules::{Category, Owner, WLC016, WLC017, by_code};

#[test]
fn conditional_override_and_mapped_value_rules_are_registered_and_documented() {
    for (code, name, rule) in [
        ("WLC016", "conditional-override", &WLC016),
        ("WLC017", "model-value-unmapped", &WLC017),
    ] {
        let found = by_code(code).unwrap_or_else(|| panic!("{code} is registered"));
        assert_eq!(found, rule);
        assert_eq!(found.name(), name);
        assert_eq!(found.category(), Category::Capability);
        assert_eq!(found.owner(), Owner::Weaft);
        assert!(found.is_live());
        let doc = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/src/rules")
            .join(format!("{}.md", code.to_lowercase()));
        let text = fs::read_to_string(&doc)
            .unwrap_or_else(|error| panic!("reading {}: {error}", doc.display()));
        assert!(text.contains(name), "{code} doc lacks its name");
    }
    let conditional = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/src/rules/wlc016.md"),
    )
    .unwrap();
    assert!(
        conditional.contains("targets.<host>.when.<param>.<field>"),
        "wlc016.md must show the full authored path form"
    );
}

#[test]
fn antigravity_restriction_and_main_agent_type_rules_are_mandatory() {
    for (code, name, category) in [
        ("WLC018", "antigravity-restriction", Category::Capability),
        ("WLS015", "main-agent-type", Category::Schema),
    ] {
        let rule = by_code(code).unwrap_or_else(|| panic!("{code} is registered"));
        assert_eq!(rule.name(), name);
        assert_eq!(rule.category(), category);
        assert_eq!(rule.owner(), Owner::Weaft);
        assert!(rule.is_live(), "{code}");
        assert!(!rule.configurable(), "{code}");
        assert!(!rule.escalates(), "{code}");
        let doc = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/src/rules")
            .join(format!("{}.md", code.to_lowercase()));
        let text = fs::read_to_string(&doc)
            .unwrap_or_else(|error| panic!("reading {}: {error}", doc.display()));
        assert!(text.contains(name), "{code} doc lacks its name");
    }
}

#[test]
fn guard_not_enforced_rule_is_registered_and_documented() {
    let rule = by_code("WLC019").expect("WLC019 is registered");
    assert_eq!(rule.name(), "guard-not-enforced");
    assert_eq!(rule.category(), Category::Capability);
    assert_eq!(rule.owner(), Owner::Weaft);
    assert!(rule.is_live());
    assert!(rule.configurable());
    assert!(!rule.escalates());
    let doc = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/src/rules/wlc019.md");
    let text = fs::read_to_string(&doc)
        .unwrap_or_else(|error| panic!("reading {}: {error}", doc.display()));
    assert!(
        text.contains("guard-not-enforced"),
        "wlc019.md lacks its name"
    );
    assert!(
        text.contains("--strict-migration"),
        "wlc019.md must document --strict-migration"
    );
}

#[test]
fn override_rule_pages_document_direct_and_conditional_override_paths() {
    for page in ["wlc003.md", "wlc005.md"] {
        let doc = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/src/rules")
            .join(page);
        let text = fs::read_to_string(&doc).unwrap();
        for form in ["targets.<host>.<key>", "targets.<host>.when.<param>.<key>"] {
            assert!(text.contains(form), "{page} lacks `{form}`");
        }
    }
}

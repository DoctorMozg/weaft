use std::collections::BTreeSet;

use super::*;
use Level::{Error, Off, Warn};
use Owner::{Weaft, WeaftLint};

declare_rules! {
    fixture;
    WLB101, "current-budget", Budget, Weaft, Status::Live, true, false;
    WLB102, "old-budget", Budget, Weaft, Status::Retired, true, false;
    WLC101, "moved-budget", Capability, Weaft, Status::Redirect("WLB101"), true, false;
}

const ALIASES: &[Alias] = &[Alias {
    name: "token_budget",
    codes: &["WLB001", "WLB002"],
}];

declare_rules! {
    retired_embedded;
    WLX999, "retired-embedded-conflict", Conflict, WeaftLint, Status::Retired, true, false, embedded;
}

#[test]
fn retired_embedded_selectors_are_recognized_by_both_invocations() {
    for scope in [Scope::EmbeddedCompiler, Scope::Owner(WeaftLint)] {
        let configured = resolve_levels(
            &retired_embedded()
                .iter()
                .copied()
                .chain([&WLX006])
                .collect::<Vec<_>>(),
            scope,
            &[],
            &[("WLX999".into(), Off), ("WLX".into(), Error)],
        );
        assert!(matches!(
            configured.issues(),
            [ConfigIssue::Retired { key }] if key == "WLX999"
        ));
        assert_eq!(configured.level_for(&WLX999), None);
        assert_eq!(configured.level_for(&WLX006), Some(Error));
    }
}

const EXTENDED_RULES: &[&str] = &[
    "WLC010", "WLC011", "WLC012", "WLC013", "WLC014", "WLS010", "WLS011", "WLS012", "WLS014",
    "WLX006", "WLX007", "WLX008", "WLP016", "WLP017", "WLP018", "WLH001", "WLH002", "WLH003",
    "WLH004", "WLG001", "WLG002", "WLG003", "WLG004", "WLG005", "WLG006", "WLG007",
];

fn configure(scope: impl Into<Scope>, entries: &[(&str, Level)]) -> LevelResolution {
    let entries: Vec<_> = entries
        .iter()
        .map(|(key, level)| ((*key).into(), *level))
        .collect();
    resolve_levels(all(), scope, ALIASES, &entries)
}

#[test]
fn registry_codes_and_names_are_unique_and_well_formed() {
    let mut codes = BTreeSet::new();
    let mut names = BTreeSet::new();
    for rule in all() {
        let code = rule.code().as_bytes();
        assert_eq!(code.len(), 6);
        assert!(code.starts_with(b"WL"));
        assert!(b"BCSXTFPAMHG".contains(&code[2]));
        assert!(code[3..].iter().all(u8::is_ascii_digit));
        assert!(rule.code().starts_with(rule.category().prefix()));
        assert_eq!(
            Category::from_prefix(rule.category().prefix()),
            Some(rule.category())
        );
        assert!(codes.insert(rule.code()), "duplicate code {}", rule.code());
        assert!(names.insert(rule.name()), "duplicate name {}", rule.name());
        assert!(rule.name().split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        }));
        assert_eq!(by_code(rule.code()), Some(*rule));
        assert!(rule.is_live());
    }
    assert_eq!(all().len(), 104);
    assert_eq!(WLC003.to_string(), "WLC003 field-not-represented");
    assert!(!names.contains("asset-unsupported-by-target"));
    assert!(!names.contains("subagent-unsupported-by-target"));
}

#[test]
fn plugin_write_errors_and_strict_flags_match_the_adr() {
    for rule in [&WLP002, &WLP005, &WLP006, &WLP007, &WLP015] {
        assert_eq!(rule.category(), Category::Plugin);
        assert!(!rule.configurable());
    }
    assert_eq!(WLP015.name(), "duplicate");
    for rule in all() {
        let escalates = match rule.owner() {
            Weaft => matches!(rule.code(), "WLB001" | "WLX002"),
            WeaftLint => rule.code() != "WLF003" && !EXTENDED_RULES.contains(&rule.code()),
        };
        assert_eq!(rule.escalates(), escalates, "{rule}");
    }
}

#[test]
fn compiler_scope_matches_the_signed_embedded_rules() {
    let prior_embedded = [
        "WLC008", "WLC009", "WLS007", "WLS008", "WLS009", "WLA001", "WLA002", "WLA003", "WLA004",
        "WLA005", "WLA006", "WLA007",
    ];
    for code in EXTENDED_RULES {
        let rule = by_code(code).unwrap();
        assert_eq!(rule.owner(), WeaftLint, "{rule}");
        assert!(rule.configurable(), "{rule}");
    }
    for rule in all() {
        assert_eq!(
            rule.runs_in_compiler(),
            rule.owner() == Weaft
                || EXTENDED_RULES.contains(&rule.code())
                || prior_embedded.contains(&rule.code()),
            "{rule}"
        );
    }
}

#[test]
fn embedded_configuration_respects_scope_and_selector_specificity() {
    let resolution = configure(
        Scope::EmbeddedCompiler,
        &[
            ("WL", Off),
            ("WLX", Warn),
            ("WLX006", Error),
            ("WLM001", Error),
        ],
    );
    assert_eq!(resolution.level_for(&WLC001), Some(Off));
    assert_eq!(resolution.level_for(&WLX006), Some(Error));
    assert_eq!(resolution.level_for(&WLX007), Some(Warn));
    assert_eq!(resolution.level_for(&WLX003), None);
    assert_eq!(resolution.level_for(&WLM001), None);
    assert!(matches!(
        resolution.issues(),
        [ConfigIssue::OtherOwner { key, owner: WeaftLint }] if key == "WLM001"
    ));

    let set = resolve_set(
        all(),
        Scope::EmbeddedCompiler,
        ALIASES,
        &[
            "WLH".into(),
            "WLG".into(),
            "token_budget".into(),
            "WLM".into(),
        ],
    );
    assert!(set.contains(&WLH001) && set.contains(&WLG007));
    assert!(set.contains(&WLB001) && set.contains(&WLB002));
    assert!(!set.contains(&WLM001));
    assert!(matches!(
        set.issues(),
        [ConfigIssue::Alias { .. }, ConfigIssue::NoOpSelector { key, .. }] if key == "WLM"
    ));
}

/// Redirects without a live target of the same owner.
fn broken_redirects(rules: &[&'static Rule]) -> Vec<&'static str> {
    rules
        .iter()
        .filter(|rule| match rule.status() {
            Status::Redirect(target) => !rules.iter().any(|other| {
                other.code() == target && other.is_live() && other.owner() == rule.owner()
            }),
            _ => false,
        })
        .map(|rule| rule.code())
        .collect()
}

#[test]
fn redirects_point_at_live_rules_of_the_same_owner() {
    assert_eq!(broken_redirects(all()), Vec::<&str>::new());
    assert_eq!(broken_redirects(fixture()), Vec::<&str>::new());
    let without_target: Vec<_> = fixture()
        .iter()
        .copied()
        .filter(|rule| rule.code() != "WLB101")
        .collect();
    assert_eq!(broken_redirects(&without_target), ["WLC101"]);
}

#[test]
fn level_specificity_is_independent_of_order() {
    let entries = [("WL", Off), ("WLB", Warn), ("WLB001", Error)];
    let mut reversed = entries;
    reversed.reverse();
    for entries in [entries, reversed] {
        let resolution = configure(Weaft, &entries);
        assert!(resolution.issues().is_empty());
        assert_eq!(resolution.level_for(&WLB001), Some(Error));
        assert_eq!(resolution.level_for(&WLB002), Some(Warn));
        assert_eq!(resolution.level_for(&WLC003), Some(Off));
        assert_eq!(resolution.level_for(&WLB003), None);
        assert_eq!(resolution.level_for(&WLB004), None);
    }
}

#[test]
fn unsupported_selectors_report_the_reason() {
    for (owner, key) in [(Weaft, "WLX"), (WeaftLint, "WLT")] {
        assert!(matches!(
            configure(owner, &[(key, Off)]).issues(),
            [ConfigIssue::NoOpSelector { key: actual, .. }] if actual == key
        ));
    }
    assert!(matches!(
        configure(WeaftLint, &[("WLC001", Off)]).issues(),
        [ConfigIssue::OtherOwner { key, owner: Weaft }] if key == "WLC001"
    ));
    for invalid in ["WLZ", "wlb", "WLB01", "WL-B001"] {
        assert!(matches!(
            configure(Weaft, &[(invalid, Off)]).issues(),
            [ConfigIssue::Unknown { key }] if key == invalid
        ));
    }
    assert!(matches!(
        configure(Weaft, &[("WLB003", Off)]).issues(),
        [ConfigIssue::NotConfigurable { key, code: "WLB003" }] if key == "WLB003"
    ));
}

#[test]
fn alias_expands_at_exact_specificity_and_conflicts_with_an_exact_id() {
    let resolution = configure(Weaft, &[("token_budget", Off), ("WL", Error)]);
    assert_eq!(resolution.level_for(&WLB001), Some(Off));
    assert_eq!(resolution.level_for(&WLB002), Some(Off));
    assert!(matches!(
        resolution.issues(),
        [ConfigIssue::Alias { key, codes }] if key == "token_budget" && codes == &["WLB001", "WLB002"]
    ));
    let resolution = configure(Weaft, &[("token_budget", Off), ("WLB002", Error)]);
    assert!(matches!(
        resolution.issues(),
        [ConfigIssue::Alias { .. }, ConfigIssue::Conflict { first, second, code: "WLB002" }]
            if first == "token_budget" && second == "WLB002"
    ));
    assert!(matches!(
        configure(WeaftLint, &[("token_budget", Off)]).issues(),
        [ConfigIssue::Unknown { .. }]
    ));
}

#[test]
fn retirement_and_redirection_resolve_through_the_passed_table() {
    let entries = [
        ("WLB".into(), Warn),
        ("WLB102".into(), Error),
        ("WLC101".into(), Off),
    ];
    for scope in [Weaft.into(), Scope::EmbeddedCompiler] {
        let resolution = resolve_levels(fixture(), scope, &[], &entries);
        assert_eq!(resolution.level_for(&WLB101), Some(Off));
        assert_eq!(resolution.level_for(&WLB102), None);
        assert_eq!(resolution.level_for(&WLC101), None);
        assert!(matches!(
            resolution.issues(),
            [ConfigIssue::Retired { key: retired }, ConfigIssue::Redirected { key: redirected, to: "WLB101" }]
                if retired == "WLB102" && redirected == "WLC101"
        ));
    }

    let entries = [("WLB101".into(), Warn), ("WLC101".into(), Error)];
    assert!(matches!(
        resolve_levels(fixture(), Weaft, &[], &entries).issues(),
        [
            ConfigIssue::Redirected { .. },
            ConfigIssue::Conflict { code: "WLB101", .. }
        ]
    ));
}

#[test]
fn sets_include_only_eligible_rules_and_union_overlaps() {
    let result = resolve_set(all(), Weaft, &[], &["WLB".into(), "WLB001".into()]);
    assert!(result.issues().is_empty());
    for rule in all() {
        assert_eq!(
            result.contains(rule),
            matches!(rule.code(), "WLB001" | "WLB002")
        );
    }
    let result = resolve_set(fixture(), Weaft, &[], &["WLB".into()]);
    assert!(result.issues().is_empty());
    assert!(result.contains(&WLB101));
    assert!(!result.contains(&WLB102));
    assert!(!result.contains(&WLC101));
}

#[test]
fn level_parser_accepts_only_documented_spellings() {
    for (key, level) in [("off", Off), ("warn", Warn), ("error", Error)] {
        assert_eq!(Level::parse(key), Some(level));
    }
    for invalid in ["Off", "warning", "", " error"] {
        assert_eq!(Level::parse(invalid), None);
    }
}

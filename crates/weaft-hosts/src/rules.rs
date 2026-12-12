//! Lint rule IDs and configuration selectors shared by both tools.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Tool that emits a rule and accepts its configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    Weaft,
    WeaftLint,
}

impl Owner {
    /// Returns the tool's command name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Weaft => "weaft",
            Self::WeaftLint => "weaft-lint",
        }
    }
}

/// Group of related rules, selected by an uppercase prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Budget,
    Capability,
    Schema,
    Conflict,
    Template,
    Config,
    Plugin,
    AgentSkills,
    Prompt,
}

impl Category {
    /// Returns the category's selector.
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Budget => "WLB",
            Self::Capability => "WLC",
            Self::Schema => "WLS",
            Self::Conflict => "WLX",
            Self::Template => "WLT",
            Self::Config => "WLF",
            Self::Plugin => "WLP",
            Self::AgentSkills => "WLA",
            Self::Prompt => "WLM",
        }
    }

    /// Parses an exact, case-sensitive category selector.
    pub fn from_prefix(prefix: &str) -> Option<Self> {
        [
            Self::Budget,
            Self::Capability,
            Self::Schema,
            Self::Conflict,
            Self::Template,
            Self::Config,
            Self::Plugin,
            Self::AgentSkills,
            Self::Prompt,
        ]
        .into_iter()
        .find(|category| category.prefix() == prefix)
    }
}

/// Lifecycle of a permanent rule ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Live,
    Retired,
    /// The ID moved to another rule belonging to the same tool.
    Redirect(&'static str),
}

/// A registered diagnostic rule.
///
/// A downstream crate cannot construct a rule outside the registry.
///
/// ```compile_fail,E0639
/// use weaft_hosts::rules::{Category, Owner, Rule, Status};
///
/// let _rule = Rule {
///     code: "WLB999",
///     name: "unregistered",
///     category: Category::Budget,
///     owner: Owner::Weaft,
///     status: Status::Live,
///     configurable: true,
///     escalates: false,
/// };
/// ```
#[derive(Debug)]
#[non_exhaustive]
pub struct Rule {
    code: &'static str,
    name: &'static str,
    category: Category,
    owner: Owner,
    status: Status,
    configurable: bool,
    escalates: bool,
}

impl Rule {
    /// Returns the permanent diagnostic ID.
    pub const fn code(&self) -> &'static str {
        self.code
    }

    /// Returns the human-readable kebab-case name.
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// Returns the selector category.
    pub const fn category(&self) -> Category {
        self.category
    }

    /// Returns the tool that owns this ID.
    pub const fn owner(&self) -> Owner {
        self.owner
    }

    /// Returns the lifecycle of this ID.
    pub const fn status(&self) -> Status {
        self.status
    }

    /// Returns whether the tool can emit this rule.
    pub const fn is_live(&self) -> bool {
        matches!(self.status, Status::Live)
    }

    /// Returns whether configuration can change this rule.
    pub const fn configurable(&self) -> bool {
        self.configurable
    }

    /// Returns whether this rule's warning becomes an error in strict mode.
    pub const fn escalates(&self) -> bool {
        self.escalates
    }
}

impl PartialEq for Rule {
    fn eq(&self, other: &Self) -> bool {
        self.code == other.code
    }
}

impl Eq for Rule {}

impl fmt::Display for Rule {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} {}", self.code, self.name)
    }
}

/// Emits typed handles and their table from the same rows.
macro_rules! declare_rules {
    (
        $table:ident;
        $($code:ident, $name:literal, $category:ident, $owner:ident, $status:expr,
            $configurable:literal, $escalates:literal;)+
    ) => {
        $(
            #[doc = $name]
            pub static $code: Rule = Rule {
                code: stringify!($code),
                name: $name,
                category: Category::$category,
                owner: Owner::$owner,
                status: $status,
                configurable: $configurable,
                escalates: $escalates,
            };
        )+

        /// Returns the rules in declaration order.
        pub fn $table() -> &'static [&'static Rule] {
            static RULES: &[&Rule] = &[$(&$code),+];
            RULES
        }
    };
}

declare_rules! {
    all;
    WLB001, "token-budget", Budget, Weaft, Status::Live, true, true;
    WLB002, "token-budget-near", Budget, Weaft, Status::Live, true, false;
    WLB003, "hard-bytes", Budget, Weaft, Status::Live, false, false;
    WLB004, "codex-chain-size", Budget, WeaftLint, Status::Live, true, true;
    WLB005, "host-token-budget", Budget, WeaftLint, Status::Live, true, true;
    WLC001, "dropped", Capability, Weaft, Status::Live, true, false;
    WLC002, "empty-intersection", Capability, Weaft, Status::Live, true, false;
    WLC003, "field-not-represented", Capability, Weaft, Status::Live, true, false;
    WLC004, "field-partly-represented", Capability, Weaft, Status::Live, true, false;
    WLC005, "field-unknown", Capability, Weaft, Status::Live, true, false;
    WLC006, "ask-user-unsupported", Capability, Weaft, Status::Live, true, false;
    WLC007, "ask-user-in-subagent", Capability, Weaft, Status::Live, true, false;
    WLC008, "key-ignored-by-host", Capability, WeaftLint, Status::Live, true, true;
    WLC009, "key-rejected-by-host", Capability, WeaftLint, Status::Live, true, true;
    WLS001, "required-field", Schema, Weaft, Status::Live, false, false;
    WLS002, "invalid-name", Schema, Weaft, Status::Live, false, false;
    WLS003, "missing-skill-md", Schema, Weaft, Status::Live, false, false;
    WLS004, "yaml-parse", Schema, WeaftLint, Status::Live, true, true;
    WLS005, "codex-config-invalid", Schema, WeaftLint, Status::Live, true, true;
    WLS006, "required-frontmatter", Schema, WeaftLint, Status::Live, true, true;
    WLS007, "agent-name-format", Schema, WeaftLint, Status::Live, true, true;
    WLS008, "invalid-enum-value", Schema, WeaftLint, Status::Live, true, true;
    WLS009, "description-listing-cap", Schema, WeaftLint, Status::Live, true, true;
    WLX001, "duplicate-name", Conflict, Weaft, Status::Live, false, false;
    WLX002, "duplicate-skill", Conflict, Weaft, Status::Live, false, true;
    WLX003, "same-name-subagent", Conflict, WeaftLint, Status::Live, true, true;
    WLX004, "instruction-shadowed", Conflict, WeaftLint, Status::Live, true, true;
    WLX005, "codex-doc-unreadable", Conflict, WeaftLint, Status::Live, true, true;
    WLT001, "render", Template, Weaft, Status::Live, false, false;
    WLT002, "unused-parameter", Template, Weaft, Status::Live, true, false;
    WLF001, "lint-config", Config, Weaft, Status::Live, false, false;
    WLF002, "invalid-target-id", Config, Weaft, Status::Live, false, false;
    WLF003, "config-notice", Config, WeaftLint, Status::Live, false, false;
    WLF004, "lint-config-notice", Config, Weaft, Status::Live, false, false;
    WLP001, "outside-package", Plugin, Weaft, Status::Live, true, false;
    WLP002, "clash", Plugin, Weaft, Status::Live, false, false;
    WLP003, "bare-reference", Plugin, Weaft, Status::Live, true, false;
    WLP004, "opencode-pending", Plugin, Weaft, Status::Live, true, false;
    WLP005, "manifest-field", Plugin, Weaft, Status::Live, false, false;
    WLP006, "manifest-value", Plugin, Weaft, Status::Live, false, false;
    WLP007, "marketplace", Plugin, Weaft, Status::Live, false, false;
    WLP008, "shape-changed", Plugin, Weaft, Status::Live, true, false;
    WLP009, "skipped-dir", Plugin, Weaft, Status::Live, true, false;
    WLP010, "unused-identity", Plugin, Weaft, Status::Live, true, false;
    WLP011, "missing-plugins-dir", Plugin, Weaft, Status::Live, true, false;
    WLP012, "target-skipped", Plugin, Weaft, Status::Live, true, false;
    WLP013, "index-skipped", Plugin, Weaft, Status::Live, true, false;
    WLP014, "inline-assets", Plugin, Weaft, Status::Live, true, false;
    WLP015, "duplicate", Plugin, Weaft, Status::Live, false, false;
    WLA001, "portable-unknown-key", AgentSkills, WeaftLint, Status::Live, true, true;
    WLA002, "portable-required", AgentSkills, WeaftLint, Status::Live, true, true;
    WLA003, "portable-name-format", AgentSkills, WeaftLint, Status::Live, true, true;
    WLA004, "portable-name-dir-mismatch", AgentSkills, WeaftLint, Status::Live, true, true;
    WLA005, "portable-description-length", AgentSkills, WeaftLint, Status::Live, true, true;
    WLA006, "portable-compatibility-length", AgentSkills, WeaftLint, Status::Live, true, true;
    WLA007, "portable-yaml-parse", AgentSkills, WeaftLint, Status::Live, true, true;
    WLM001, "prompt-frontmatter-parse", Prompt, WeaftLint, Status::Live, true, true;
    WLM002, "prompt-size", Prompt, WeaftLint, Status::Live, true, true;
}

/// Looks up an exact ID, including retired IDs and redirects.
pub fn by_code(code: &str) -> Option<&'static Rule> {
    find_rule(all(), code)
}

/// Looks up a code within the caller's table.
fn find_rule(table: &[&'static Rule], code: &str) -> Option<&'static Rule> {
    table.iter().copied().find(|rule| rule.code() == code)
}

/// Configured severity override for a lint rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Off,
    Warn,
    Error,
}

impl Level {
    /// Parses a severity exactly as it appears in configuration.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "off" => Some(Self::Off),
            "warn" => Some(Self::Warn),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

/// A legacy weaft selector that expands to exact IDs.
#[derive(Debug)]
pub struct Alias {
    pub name: &'static str,
    pub codes: &'static [&'static str],
}

/// An issue encountered while resolving a configuration selector.
#[derive(Debug, PartialEq, Eq)]
pub enum ConfigIssue {
    Unknown {
        key: String,
    },
    OtherOwner {
        key: String,
        owner: Owner,
    },
    NotConfigurable {
        key: String,
        code: &'static str,
    },
    Retired {
        key: String,
    },
    Redirected {
        key: String,
        to: &'static str,
    },
    Alias {
        key: String,
        codes: Vec<&'static str>,
    },
    NoOpSelector {
        key: String,
        reason: &'static str,
    },
    Conflict {
        first: String,
        second: String,
        code: &'static str,
    },
}

impl ConfigIssue {
    /// Formats the issue for the tool reporting it.
    pub fn message(&self) -> String {
        match self {
            Self::Unknown { key } => format!("Unknown lint selector `{key}`"),
            Self::OtherOwner { key, owner } => {
                format!("Lint rule `{key}` belongs to `{}`", owner.as_str())
            },
            Self::NotConfigurable { key, code } => {
                format!("Lint selector `{key}` targets non-configurable rule `{code}`")
            },
            Self::Retired { key } => format!("Lint rule `{key}` is retired"),
            Self::Redirected { key, to } => format!("Lint rule `{key}` has moved to `{to}`"),
            Self::Alias { key, codes } => {
                format!("Lint alias `{key}` is deprecated. Use {}", codes.join(", "))
            },
            Self::NoOpSelector { key, reason } => {
                format!("Lint selector `{key}` has no effect. {reason}")
            },
            Self::Conflict {
                first,
                second,
                code,
            } => {
                format!("Lint selectors `{first}` and `{second}` both set the level for `{code}`")
            },
        }
    }
}

/// Selector precedence within a level map.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Specificity {
    All,
    Category,
    Exact,
}

/// Selector lookup shared by level maps and ignore sets.
struct Resolver<'a> {
    table: &'a [&'static Rule],
    owner: Owner,
    aliases: &'a [Alias],
    issues: Vec<ConfigIssue>,
}

impl Resolver<'_> {
    /// Expands a selector and records its notices and errors.
    fn expand(&mut self, key: &str) -> (Specificity, Vec<&'static Rule>) {
        if key == "WL" {
            return (Specificity::All, self.select_group(key, None));
        }
        if let Some(category) = Category::from_prefix(key) {
            return (
                Specificity::Category,
                self.select_group(key, Some(category)),
            );
        }
        let matches = if let Some(rule) = find_rule(self.table, key) {
            self.select_id(key, Some(rule)).into_iter().collect()
        } else if let Some(alias) = self
            .aliases
            .iter()
            .find(|alias| self.owner == Owner::Weaft && alias.name == key)
        {
            self.issues.push(ConfigIssue::Alias {
                key: key.into(),
                codes: alias.codes.to_vec(),
            });
            let mut seen = BTreeSet::new();
            alias
                .codes
                .iter()
                .filter_map(|code| self.select_id(key, find_rule(self.table, code)))
                .filter(|rule| seen.insert(rule.code()))
                .collect()
        } else {
            self.select_id(key, None).into_iter().collect()
        };
        (Specificity::Exact, matches)
    }

    /// Broad selectors only apply to configurable live rules of this tool.
    fn select_group(&mut self, key: &str, category: Option<Category>) -> Vec<&'static Rule> {
        let matches: Vec<_> = self
            .table
            .iter()
            .copied()
            .filter(|rule| {
                rule.owner() == self.owner
                    && rule.is_live()
                    && rule.configurable()
                    && category.is_none_or(|category| rule.category() == category)
            })
            .collect();
        if matches.is_empty() {
            self.issues.push(ConfigIssue::NoOpSelector {
                key: key.into(),
                reason: "No live, configurable rules in this group belong to this tool.",
            });
        }
        matches
    }

    /// Exact selectors can refer to rules that have moved or retired.
    fn select_id(&mut self, key: &str, rule: Option<&'static Rule>) -> Option<&'static Rule> {
        let Some(rule) = rule else {
            self.issues.push(ConfigIssue::Unknown { key: key.into() });
            return None;
        };
        if rule.owner() != self.owner {
            self.issues.push(ConfigIssue::OtherOwner {
                key: key.into(),
                owner: rule.owner(),
            });
            return None;
        }
        let rule = match rule.status() {
            Status::Live => rule,
            Status::Retired => {
                self.issues.push(ConfigIssue::Retired { key: key.into() });
                return None;
            },
            Status::Redirect(to) => {
                self.issues.push(ConfigIssue::Redirected {
                    key: key.into(),
                    to,
                });
                let target = find_rule(self.table, to)
                    .filter(|target| target.owner() == self.owner && target.is_live());
                let Some(target) = target else {
                    self.issues.push(ConfigIssue::Unknown { key: to.into() });
                    return None;
                };
                target
            },
        };
        if !rule.configurable() {
            self.issues.push(ConfigIssue::NotConfigurable {
                key: key.into(),
                code: rule.code(),
            });
            return None;
        }
        Some(rule)
    }
}

/// Resolved level overrides, with configuration issues in input order.
pub struct LevelResolution {
    levels: BTreeMap<&'static str, Level>,
    issues: Vec<ConfigIssue>,
}

impl LevelResolution {
    /// Returns the most specific configured level for the rule.
    pub fn level_for(&self, rule: &Rule) -> Option<Level> {
        self.levels.get(rule.code()).copied()
    }

    /// Returns the issues encountered during resolution.
    pub fn issues(&self) -> &[ConfigIssue] {
        &self.issues
    }
}

/// Resolves severity overrides. Exact IDs take precedence over categories and `WL`.
pub fn resolve_levels(
    table: &[&'static Rule],
    owner: Owner,
    aliases: &[Alias],
    entries: &[(String, Level)],
) -> LevelResolution {
    let mut resolver = Resolver {
        table,
        owner,
        aliases,
        issues: Vec::new(),
    };
    let mut selected: BTreeMap<_, (Specificity, &str, Level)> = BTreeMap::new();
    for (key, level) in entries {
        let (specificity, rules) = resolver.expand(key);
        for rule in rules {
            let code = rule.code();
            match selected.get(code) {
                Some(&(Specificity::Exact, first, _)) if specificity == Specificity::Exact => {
                    resolver.issues.push(ConfigIssue::Conflict {
                        first: first.into(),
                        second: key.clone(),
                        code,
                    });
                },
                Some(&(previous, _, _)) if previous > specificity => {},
                _ => {
                    selected.insert(code, (specificity, key, *level));
                },
            }
        }
    }
    LevelResolution {
        levels: selected
            .into_iter()
            .map(|(code, (_, _, level))| (code, level))
            .collect(),
        issues: resolver.issues,
    }
}

/// Resolved set of rule IDs, with configuration issues in input order.
pub struct SetResolution {
    codes: BTreeSet<&'static str>,
    issues: Vec<ConfigIssue>,
}

impl SetResolution {
    /// Returns whether any selector selected the rule.
    pub fn contains(&self, rule: &Rule) -> bool {
        self.codes.contains(rule.code())
    }

    /// Returns the issues encountered during resolution.
    pub fn issues(&self) -> &[ConfigIssue] {
        &self.issues
    }
}

/// Resolves a set of selectors by taking the union of their matches.
pub fn resolve_set(
    table: &[&'static Rule],
    owner: Owner,
    aliases: &[Alias],
    keys: &[String],
) -> SetResolution {
    let mut resolver = Resolver {
        table,
        owner,
        aliases,
        issues: Vec::new(),
    };
    let codes = keys
        .iter()
        .flat_map(|key| resolver.expand(key).1)
        .map(Rule::code)
        .collect();
    SetResolution {
        codes,
        issues: resolver.issues,
    }
}

#[cfg(test)]
mod tests {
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

    fn configure(owner: Owner, entries: &[(&str, Level)]) -> LevelResolution {
        let entries: Vec<_> = entries
            .iter()
            .map(|(key, level)| ((*key).into(), *level))
            .collect();
        resolve_levels(all(), owner, ALIASES, &entries)
    }

    #[test]
    fn registry_codes_and_names_are_unique_and_well_formed() {
        let mut codes = BTreeSet::new();
        let mut names = BTreeSet::new();
        for rule in all() {
            let code = rule.code().as_bytes();
            assert_eq!(code.len(), 6);
            assert!(code.starts_with(b"WL"));
            assert!(b"BCSXTFPAM".contains(&code[2]));
            assert!(code[3..].iter().all(u8::is_ascii_digit));
            assert!(rule.code().starts_with(rule.category().prefix()));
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
        assert_eq!(all().len(), 58);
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
                WeaftLint => rule.code() != "WLF003",
            };
            assert_eq!(rule.escalates(), escalates, "{rule}");
        }
    }

    #[test]
    fn fixture_redirects_have_unique_sources_and_live_targets_of_the_same_owner() {
        let mut sources = BTreeSet::new();
        for rule in fixture() {
            if let Status::Redirect(target_code) = rule.status() {
                assert!(sources.insert(rule.code()));
                assert!(
                    !fixture()
                        .iter()
                        .any(|other| other.is_live() && other.code() == rule.code())
                );
                let target = fixture()
                    .iter()
                    .find(|other| other.code() == target_code)
                    .unwrap();
                assert_eq!(target.status(), Status::Live);
                assert_eq!(target.owner(), rule.owner());
            }
        }
        assert_eq!(sources, BTreeSet::from(["WLC101"]));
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
        let resolution = resolve_levels(fixture(), Weaft, &[], &entries);
        assert_eq!(resolution.level_for(&WLB101), Some(Off));
        assert_eq!(resolution.level_for(&WLB102), None);
        assert_eq!(resolution.level_for(&WLC101), None);
        assert!(matches!(
            resolution.issues(),
            [ConfigIssue::Retired { key: retired }, ConfigIssue::Redirected { key: redirected, to: "WLB101" }]
                if retired == "WLB102" && redirected == "WLC101"
        ));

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
}

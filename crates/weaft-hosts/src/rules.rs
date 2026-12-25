//! Lint rule IDs and configuration selectors shared by both tools.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Tool that owns a rule ID.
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

/// Profiles shared by both lint invocations.
pub const PROFILES: &[&str] = &["portable", "authoring"];

/// Find a profile required by an exact or category selector that cannot run yet.
pub fn inactive_profile(selector: &str, active: &[&str]) -> Option<&'static str> {
    let profile =
        match Category::from_prefix(selector).or_else(|| by_code(selector).map(Rule::category)) {
            Some(Category::Guidelines) => "authoring",
            Some(Category::AgentSkills) => "portable",
            _ => return None,
        };
    (!active.contains(&profile)).then_some(profile)
}

/// Tool invocation for which configuration selects rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Select rules owned by one tool.
    Owner(Owner),
    /// Select compiler rules and eligible rules from the embedded native linter.
    EmbeddedCompiler,
}

impl Scope {
    fn includes(self, rule: &Rule) -> bool {
        match self {
            Self::Owner(owner) => rule.owner() == owner,
            Self::EmbeddedCompiler => rule.runs_in_compiler(),
        }
    }

    fn accepts_legacy_aliases(self) -> bool {
        matches!(self, Self::Owner(Owner::Weaft) | Self::EmbeddedCompiler)
    }
}

impl From<Owner> for Scope {
    fn from(owner: Owner) -> Self {
        Self::Owner(owner)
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
    Hooks,
    Guidelines,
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
            Self::Hooks => "WLH",
            Self::Guidelines => "WLG",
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
            Self::Hooks,
            Self::Guidelines,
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
///     embedded: false,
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
    embedded: bool,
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

    /// Returns whether the rule is in scope for compiler lint.
    pub const fn runs_in_compiler(&self) -> bool {
        matches!(self.owner, Owner::Weaft) || self.embedded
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
    (@embedded) => { false };
    (@embedded embedded) => { true };
    (
        $table:ident;
        $($code:ident, $name:literal, $category:ident, $owner:ident, $status:expr,
            $configurable:literal, $escalates:literal $(, $scope:ident)?;)+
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
                embedded: declare_rules!(@embedded $($scope)?),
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
    WLC008, "key-ignored-by-host", Capability, WeaftLint, Status::Live, true, true, embedded;
    WLC009, "key-rejected-by-host", Capability, WeaftLint, Status::Live, true, true, embedded;
    WLC010, "plugin-agent-key-ignored", Capability, WeaftLint, Status::Live, true, false, embedded;
    WLC011, "deprecated-host-key", Capability, WeaftLint, Status::Live, true, false, embedded;
    WLC012, "unknown-or-stripped-tool", Capability, WeaftLint, Status::Live, true, false, embedded;
    WLC013, "ungranted-tool-reference", Capability, WeaftLint, Status::Live, true, false, embedded;
    WLC014, "unscoped-bash-grant", Capability, WeaftLint, Status::Live, true, false, embedded;
    WLC015, "companion-skipped", Capability, Weaft, Status::Live, true, false;
    WLC016, "conditional-override", Capability, Weaft, Status::Live, false, false;
    WLC017, "model-value-unmapped", Capability, Weaft, Status::Live, true, false;
    WLC018, "antigravity-restriction", Capability, Weaft, Status::Live, false, false;
    WLS001, "required-field", Schema, Weaft, Status::Live, false, false;
    WLS002, "invalid-name", Schema, Weaft, Status::Live, false, false;
    WLS003, "missing-skill-md", Schema, Weaft, Status::Live, false, false;
    WLS004, "yaml-parse", Schema, WeaftLint, Status::Live, true, true;
    WLS005, "codex-config-invalid", Schema, WeaftLint, Status::Live, true, true;
    WLS006, "required-frontmatter", Schema, WeaftLint, Status::Live, true, true;
    WLS007, "agent-name-format", Schema, WeaftLint, Status::Live, true, true, embedded;
    WLS008, "invalid-enum-value", Schema, WeaftLint, Status::Live, true, true, embedded;
    WLS009, "description-listing-cap", Schema, WeaftLint, Status::Live, true, true, embedded;
    WLS010, "duplicate-yaml-key", Schema, WeaftLint, Status::Live, true, false, embedded;
    WLS011, "invalid-field-type", Schema, WeaftLint, Status::Live, true, false, embedded;
    WLS012, "agent-name-filename-mismatch", Schema, WeaftLint, Status::Live, true, false, embedded;
    WLS014, "unclosed-code-fence", Schema, WeaftLint, Status::Live, true, false, embedded;
    WLS015, "main-agent-type", Schema, Weaft, Status::Live, false, false;
    WLX001, "duplicate-name", Conflict, Weaft, Status::Live, false, false;
    WLX002, "duplicate-skill", Conflict, Weaft, Status::Live, false, true;
    WLX003, "same-name-subagent", Conflict, WeaftLint, Status::Live, true, true;
    WLX004, "instruction-shadowed", Conflict, WeaftLint, Status::Live, true, true;
    WLX005, "codex-doc-unreadable", Conflict, WeaftLint, Status::Live, true, true;
    WLX006, "broken-artifact-path", Conflict, WeaftLint, Status::Live, true, false, embedded;
    WLX007, "unknown-dispatched-agent", Conflict, WeaftLint, Status::Live, true, false, embedded;
    WLT001, "render", Template, Weaft, Status::Live, false, false;
    WLT002, "unused-parameter", Template, Weaft, Status::Live, true, false;
    WLT003, "empty-render", Template, Weaft, Status::Live, true, false;
    WLT004, "dynamic-include", Template, Weaft, Status::Live, true, false;
    WLT005, "conditional-include", Template, Weaft, Status::Live, true, false;
    WLT006, "operation-fallback", Template, Weaft, Status::Live, true, false;
    WLT007, "prefer-portable-operation", Template, Weaft, Status::Live, true, false;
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
    WLP016, "undeclared-plugin-dependency", Plugin, WeaftLint, Status::Live, true, false, embedded;
    WLP017, "plugin-symlink", Plugin, WeaftLint, Status::Live, true, false, embedded;
    WLP018, "version-drift", Plugin, WeaftLint, Status::Live, true, false, embedded;
    WLP019, "malformed-variant-name", Plugin, Weaft, Status::Live, false, false;
    WLP020, "missing-variant-fallback", Plugin, Weaft, Status::Live, true, false;
    WLP021, "plugin-entry-skipped", Plugin, Weaft, Status::Live, true, false;
    WLP022, "plugin-files-skipped", Plugin, Weaft, Status::Live, true, false;
    WLP023, "manifest-metadata-skipped", Plugin, Weaft, Status::Live, true, false;
    WLA001, "portable-unknown-key", AgentSkills, WeaftLint, Status::Live, true, true, embedded;
    WLA002, "portable-required", AgentSkills, WeaftLint, Status::Live, true, true, embedded;
    WLA003, "portable-name-format", AgentSkills, WeaftLint, Status::Live, true, true, embedded;
    WLA004, "portable-name-dir-mismatch", AgentSkills, WeaftLint, Status::Live, true, true, embedded;
    WLA005, "portable-description-length", AgentSkills, WeaftLint, Status::Live, true, true, embedded;
    WLA006, "portable-compatibility-length", AgentSkills, WeaftLint, Status::Live, true, true, embedded;
    WLA007, "portable-yaml-parse", AgentSkills, WeaftLint, Status::Live, true, true, embedded;
    WLM001, "prompt-frontmatter-parse", Prompt, WeaftLint, Status::Live, true, true;
    WLM002, "prompt-size", Prompt, WeaftLint, Status::Live, true, true;
    WLH001, "hook-schema-invalid", Hooks, WeaftLint, Status::Live, true, false, embedded;
    WLH002, "hook-script-missing-or-not-exec", Hooks, WeaftLint, Status::Live, true, false, embedded;
    WLH003, "hook-computed-or-inline-command", Hooks, WeaftLint, Status::Live, true, false, embedded;
    WLH004, "hook-shell-safety", Hooks, WeaftLint, Status::Live, true, false, embedded;
    WLH005, "hook-route", Hooks, Weaft, Status::Live, false, false;
    WLH006, "hook-translation-failed", Hooks, Weaft, Status::Live, false, false;
    WLH007, "hook-empty", Hooks, Weaft, Status::Live, true, false;
    WLH008, "hook-output-unsafe", Hooks, Weaft, Status::Live, false, false;
    WLG001, "all-caps-emphasis", Guidelines, WeaftLint, Status::Live, true, false, embedded;
    WLG002, "explicit-agent-contract", Guidelines, WeaftLint, Status::Live, true, false, embedded;
    WLG003, "description-hygiene", Guidelines, WeaftLint, Status::Live, true, false, embedded;
    WLG004, "ask-header-length", Guidelines, WeaftLint, Status::Live, true, false, embedded;
    WLG005, "skill-file-structure", Guidelines, WeaftLint, Status::Live, true, false, embedded;
    WLG006, "guideline-number-citation", Guidelines, WeaftLint, Status::Live, true, false, embedded;
    WLG007, "skill-description-xml", Guidelines, WeaftLint, Status::Live, true, false, embedded;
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
    scope: Scope,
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
            .find(|alias| self.scope.accepts_legacy_aliases() && alias.name == key)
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
                self.scope.includes(rule)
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
        if !self.scope.includes(rule) {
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
                let target = find_rule(self.table, to).filter(|target| {
                    target.owner() == rule.owner()
                        && target.is_live()
                        && self.scope.includes(target)
                });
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
    scope: impl Into<Scope>,
    aliases: &[Alias],
    entries: &[(String, Level)],
) -> LevelResolution {
    let mut resolver = Resolver {
        table,
        scope: scope.into(),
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
    scope: impl Into<Scope>,
    aliases: &[Alias],
    keys: &[String],
) -> SetResolution {
    let mut resolver = Resolver {
        table,
        scope: scope.into(),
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
        "WLX006", "WLX007", "WLP016", "WLP017", "WLP018", "WLH001", "WLH002", "WLH003", "WLH004",
        "WLG001", "WLG002", "WLG003", "WLG004", "WLG005", "WLG006", "WLG007",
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
        assert_eq!(all().len(), 102);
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
            "WLC008", "WLC009", "WLS007", "WLS008", "WLS009", "WLA001", "WLA002", "WLA003",
            "WLA004", "WLA005", "WLA006", "WLA007",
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
}

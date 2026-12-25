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
#[path = "rules_tests.rs"]
mod tests;

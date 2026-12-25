//! The rule model: owners, categories, status, the `Rule` record and configuration types.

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

/// Tool invocation for which configuration selects rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Select rules owned by one tool.
    Owner(Owner),
    /// Select compiler rules and eligible rules from the embedded native linter.
    EmbeddedCompiler,
}

impl Scope {
    pub(super) fn includes(self, rule: &Rule) -> bool {
        match self {
            Self::Owner(owner) => rule.owner() == owner,
            Self::EmbeddedCompiler => rule.runs_in_compiler(),
        }
    }

    pub(super) fn accepts_legacy_aliases(self) -> bool {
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
    pub(super) code: &'static str,
    pub(super) name: &'static str,
    pub(super) category: Category,
    pub(super) owner: Owner,
    pub(super) status: Status,
    pub(super) configurable: bool,
    pub(super) escalates: bool,
    pub(super) embedded: bool,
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

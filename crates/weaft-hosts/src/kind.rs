//! Artifact kind taxonomy.
//!
//! [`ArtifactKind`] is the closed set of things weaft compiles. It is *closed* on purpose:
//! the unbounded variation between hosts is carried as opaque fields on the capability
//! matrix and the artifact frontmatter, never as new kinds. Extending this set is a
//! governance act (an ADR), not a casual code change, because every pipeline stage matches
//! it exhaustively and a new variant ripples through all of them.
//!
//! Five kinds are *prose* — they are discovered by the folder a source file lives in
//! ([`ArtifactKind::from_folder`]). The remaining four are *manifest-only* singleton config
//! declared in `weaft.yaml`; they are never reached by folder lookup.

use serde::{Deserialize, Serialize};

/// The closed set of artifact kinds weaft compiles.
///
/// Variants are exhaustively matched throughout the pipeline, so this enum is deliberately
/// *not* `#[non_exhaustive]`: a wildcard arm would silently swallow a newly added kind and
/// defeat the compile-time check that every stage handles every kind.
///
/// `Deserialize` is derived so a `kind:` frontmatter override (`ArtifactMeta`) parses
/// straight into this closed set — an out-of-set value is a parse error, not a new kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactKind {
    Instruction,
    Skill,
    Subagent,
    Command,
    McpServer,
    Settings,
    Plugin,
    Hook,
    Ignore,
}

/// Stable declaration order; also the source of [`ArtifactKind::index`] slots, so the order
/// here is the key for every array-backed capability table. Do not reorder without updating
/// any persisted index assumptions.
const ALL: [ArtifactKind; 9] = [
    ArtifactKind::Instruction,
    ArtifactKind::Skill,
    ArtifactKind::Subagent,
    ArtifactKind::Command,
    ArtifactKind::McpServer,
    ArtifactKind::Settings,
    ArtifactKind::Plugin,
    ArtifactKind::Hook,
    ArtifactKind::Ignore,
];

impl ArtifactKind {
    /// The stable string label. For the five prose kinds this is exactly the source folder
    /// name, so `as_str` round-trips through [`ArtifactKind::from_folder`].
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            ArtifactKind::Instruction => "instructions",
            ArtifactKind::Skill => "skills",
            ArtifactKind::Subagent => "agents",
            ArtifactKind::Command => "commands",
            ArtifactKind::McpServer => "mcp_server",
            ArtifactKind::Settings => "settings",
            ArtifactKind::Plugin => "plugin",
            ArtifactKind::Hook => "hooks",
            ArtifactKind::Ignore => "ignore",
        }
    }

    /// The canonical snake_case identifier for this kind — the same string the derived
    /// `Serialize` emits (`Subagent` → `"subagent"`). Distinct from [`ArtifactKind::as_str`],
    /// which returns the *folder* name (`Subagent` → `"agents"`). This is the template-facing
    /// key, e.g. the `host.supports.<kind>` map keys built in `compile.rs`. The exhaustive
    /// match keeps it in lockstep with the `#[serde(rename_all = "snake_case")]` derive.
    #[must_use]
    pub const fn serde_name(self) -> &'static str {
        match self {
            ArtifactKind::Instruction => "instruction",
            ArtifactKind::Skill => "skill",
            ArtifactKind::Subagent => "subagent",
            ArtifactKind::Command => "command",
            ArtifactKind::McpServer => "mcp_server",
            ArtifactKind::Settings => "settings",
            ArtifactKind::Plugin => "plugin",
            ArtifactKind::Hook => "hook",
            ArtifactKind::Ignore => "ignore",
        }
    }

    /// Stable index in `0..9`, used as the key into array-backed capability tables. The
    /// mapping is a bijection onto `0..9` (see [`ArtifactKind::all`] order).
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            ArtifactKind::Instruction => 0,
            ArtifactKind::Skill => 1,
            ArtifactKind::Subagent => 2,
            ArtifactKind::Command => 3,
            ArtifactKind::McpServer => 4,
            ArtifactKind::Settings => 5,
            ArtifactKind::Plugin => 6,
            ArtifactKind::Hook => 7,
            ArtifactKind::Ignore => 8,
        }
    }

    /// Map a source *folder* name to its kind. Only the five prose kinds are folder-backed;
    /// the four manifest-only kinds (and any unknown name) return `None`.
    #[must_use]
    pub fn from_folder(name: &str) -> Option<Self> {
        match name {
            "skills" => Some(ArtifactKind::Skill),
            "agents" => Some(ArtifactKind::Subagent),
            "instructions" => Some(ArtifactKind::Instruction),
            "commands" => Some(ArtifactKind::Command),
            "hooks" => Some(ArtifactKind::Hook),
            _ => None,
        }
    }

    /// Every kind in stable declaration order.
    #[must_use]
    pub const fn all() -> &'static [ArtifactKind; 9] {
        &ALL
    }
}

#[cfg(test)]
#[path = "kind_tests.rs"]
mod tests;

//! One file per host, plus the field maps several hosts share.

mod agents_md;
mod antigravity;
mod claude_code;
mod codex;
mod cursor;
mod opencode;
mod pi;

pub use agents_md::AGENTS_MD;
pub use antigravity::ANTIGRAVITY;
pub use claude_code::{
    CLAUDE_CODE, CLAUDE_MEMORY_SCOPES, CLAUDE_MEMORY_TOOLS, CLAUDE_NON_WRITING_TOOLS,
    CLAUDE_PERMISSION_MODES, CLAUDE_SKILL_CONTEXTS, CLAUDE_WRITE_TOOLS,
};
pub use codex::CODEX;
pub use cursor::CURSOR;
pub use opencode::OPENCODE;
pub use pi::{PI, PI_SUBAGENTS, PI_SUBAGENTS_VERSION};

use super::{FieldRule, FieldSource};

/// The skill field map opencode and Codex share.
const CLAUDE_SKILL_FIELDS: &[FieldRule] = &[
    FieldRule {
        canonical: FieldSource::TopLevel("name"),
        emitted: Some("name"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TopLevel("description"),
        emitted: Some("description"),
        transform: false,
    },
    // Read from the current host's own override block, emitted hyphenated.
    FieldRule {
        canonical: FieldSource::TargetOverride("allowed_tools"),
        emitted: Some("allowed-tools"),
        transform: false,
    },
    FieldRule {
        canonical: FieldSource::TargetOverride("model"),
        emitted: Some("model"),
        transform: false,
    },
];
const HOST_NAME: FieldRule = FieldRule {
    canonical: FieldSource::TopLevel("name"),
    emitted: Some("name"),
    transform: false,
};
const HOST_DESCRIPTION: FieldRule = FieldRule {
    canonical: FieldSource::TopLevel("description"),
    emitted: Some("description"),
    transform: false,
};
const PORTABLE_SKILL_FIELDS: &[FieldRule] = &[HOST_NAME, HOST_DESCRIPTION];

#[cfg(test)]
#[path = "hosts_tests.rs"]
mod tests;

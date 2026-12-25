//! Expected frontmatter value types for each host and file kind.

use crate::file_kind::FileKind;
use crate::rules::content::{ANTIGRAVITY, CLAUDE, CURSOR, OPENCODE, PI};
use FieldType::{
    Boolean, Integer, Mapping as Map, OpenCodePermission, PositiveInteger, String as Text, Strings,
    Tools,
};
use yaml_serde::Value;

const CLAUDE_AGENT_TYPES: &[(&str, FieldType)] = &[
    ("model", Text),
    ("effort", Text),
    ("permissionMode", Text),
    ("memory", Text),
    ("initialPrompt", Text),
    ("background", Boolean),
    ("omitClaudeMd", Boolean),
    ("maxTurns", Integer),
    ("autoCompactWindow", FieldType::CompactWindow),
    ("tools", Tools),
    ("disallowedTools", Tools),
    ("hooks", Map),
    ("skills", Strings),
    ("mcpServers", FieldType::StringOrObjectList),
    ("isolation", Text),
    ("experimental", Map),
];

const CLAUDE_SKILL_TYPES: &[(&str, FieldType)] = &[
    ("name", Text),
    ("description", Text),
    ("argument-hint", Text),
    ("when_to_use", Text),
    ("model", Text),
    ("effort", Text),
    ("context", Text),
    ("agent", Text),
    ("background", Boolean),
    ("disable-model-invocation", Boolean),
    ("user-invocable", Boolean),
    ("allowed-tools", Tools),
    ("disallowed-tools", Tools),
    ("hooks", Map),
    ("metadata", Map),
    ("paths", Tools),
    ("shell", Text),
    ("license", Text),
    ("compatibility", Text),
];

const CURSOR_AGENT_TYPES: &[(&str, FieldType)] = &[
    ("name", Text),
    ("description", Text),
    ("model", Text),
    ("readonly", Boolean),
    ("is_background", Boolean),
];

const ANTIGRAVITY_AGENT_TYPES: &[(&str, FieldType)] = &[
    ("tools", Strings),
    ("model", Text),
    ("subagent", Boolean),
    ("mainAgent", Boolean),
    ("commandExecutionPolicy", Text),
    ("mcpServers", FieldType::Objects),
    ("skills", Strings),
    ("plugins", Strings),
];

const PI_AGENT_TYPES: &[(&str, FieldType)] = &[
    ("model", Text),
    ("tools", FieldType::PiList),
    ("extensions", FieldType::PiList),
    ("subagentOnlyExtensions", FieldType::PiList),
    ("async", FieldType::BooleanScalar),
];

const OPENCODE_AGENT_TYPES: &[(&str, FieldType)] = &[
    ("description", Text),
    ("mode", Text),
    ("model", Text),
    ("hidden", Boolean),
    ("disable", Boolean),
    ("steps", PositiveInteger),
    ("maxSteps", Integer),
    ("tools", FieldType::LegacyToolMap),
    ("permission", OpenCodePermission),
    ("permissions", FieldType::Objects),
];

pub(crate) fn field_types(
    host: Option<&str>,
    kind: FileKind,
) -> &'static [(&'static str, FieldType)] {
    match (host, kind) {
        (Some(CLAUDE), FileKind::ClaudeSubagent) => CLAUDE_AGENT_TYPES,
        (Some(CLAUDE), FileKind::ClaudeSkill | FileKind::ClaudeCommand | FileKind::AgentSkill) => {
            CLAUDE_SKILL_TYPES
        },
        (Some(CURSOR), FileKind::CursorAgent | FileKind::ClaudeSubagent) => CURSOR_AGENT_TYPES,
        (Some(CURSOR), FileKind::CursorRule) => &[("description", Text), ("alwaysApply", Boolean)],
        (Some(OPENCODE), FileKind::OpencodeAgent) => OPENCODE_AGENT_TYPES,
        (Some(ANTIGRAVITY), FileKind::AntigravityAgent) => ANTIGRAVITY_AGENT_TYPES,
        (Some(ANTIGRAVITY), FileKind::AgentSkill) => &[("name", Text)],
        (Some(PI), FileKind::PiAgent) => PI_AGENT_TYPES,
        (Some(PI), FileKind::PiSkill | FileKind::AgentSkill) => {
            &[("name", Text), ("disable-model-invocation", Boolean)]
        },
        _ => &[],
    }
}

pub(crate) enum FieldType {
    String,
    Boolean,
    BooleanScalar,
    Integer,
    PositiveInteger,
    CompactWindow,
    Mapping,
    Strings,
    Objects,
    StringOrObjectList,
    Tools,
    PiList,
    LegacyToolMap,
    OpenCodePermission,
}

impl FieldType {
    pub(crate) fn accepts(&self, value: &Value) -> bool {
        match self {
            Self::String => value.is_string(),
            Self::Boolean => value.is_bool(),
            Self::BooleanScalar => {
                value.is_bool() || matches!(value.as_str(), Some("true" | "false"))
            },
            Self::Integer => value.is_i64() || value.is_u64(),
            Self::PositiveInteger => value.as_u64().is_some_and(|number| number > 0),
            Self::CompactWindow => value.as_u64().is_some_and(|number| number >= 100_000),
            Self::Mapping => value.is_mapping(),
            Self::Strings => value
                .as_sequence()
                .is_some_and(|items| items.iter().all(Value::is_string)),
            Self::Objects => value
                .as_sequence()
                .is_some_and(|items| items.iter().all(Value::is_mapping)),
            Self::StringOrObjectList => value.as_sequence().is_some_and(|items| {
                items
                    .iter()
                    .all(|item| item.is_string() || item.is_mapping())
            }),
            Self::Tools => value.is_string() || Self::Strings.accepts(value),
            Self::PiList => value.is_null() || Self::Tools.accepts(value),
            Self::LegacyToolMap => value.as_mapping().is_some_and(|map| {
                map.iter()
                    .all(|(key, value)| key.is_string() && value.is_bool())
            }),
            Self::OpenCodePermission => value.is_string() || value.is_mapping(),
        }
    }

    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::String => "a string",
            Self::Boolean => "a YAML boolean",
            Self::BooleanScalar => "`true` or `false`",
            Self::Integer => "an integer",
            Self::PositiveInteger => "a positive integer",
            Self::CompactWindow => "an integer of at least 100,000",
            Self::Mapping => "a mapping",
            Self::Strings => "a list of strings",
            Self::Objects => "a list of mappings",
            Self::StringOrObjectList => "a list of strings or mappings",
            Self::Tools => "a string or a list of strings",
            Self::PiList => "a comma-separated string, an indented list, or an empty value",
            Self::LegacyToolMap => "a mapping of tool names to booleans",
            Self::OpenCodePermission => "a string or a mapping",
        }
    }
}

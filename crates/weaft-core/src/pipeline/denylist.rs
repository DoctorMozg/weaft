//! Guard-value parsing, top-level alias fallback resolution, and Claude `disallowedTools`
//! combining shared by field mapping and guard classification (ADR-0049).

use crate::ir::Artifact;
use crate::pipeline::map::MappedFields;
use weaft_hosts::capability::{self, CLAUDE_CODE, CLAUDE_PERMISSION_MODES, CLAUDE_SKILL_CONTEXTS};
use weaft_hosts::kind::ArtifactKind;
use yaml_serde::Value;

/// Result of reading a top-level fallback group (canonical key plus host-native aliases).
#[derive(Debug, Clone)]
pub(crate) enum FallbackRead<'a> {
    Absent,
    Single { key: &'a str, value: &'a Value },
    Conflict { first_key: &'a str },
}

/// Parse a documented Claude string list (comma-separated string or YAML list of nonempty strings).
pub(crate) fn parse_string_list(value: &Value) -> Result<Vec<String>, ()> {
    match value {
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Ok(Vec::new());
            }
            let mut items = Vec::new();
            for part in trimmed.split(',') {
                let item = part.trim();
                if item.is_empty() {
                    return Err(());
                }
                items.push(item.to_owned());
            }
            Ok(items)
        },
        Value::Sequence(seq) => {
            let mut items = Vec::new();
            for elem in seq {
                let Some(text) = elem.as_str() else {
                    return Err(());
                };
                let item = text.trim();
                if item.is_empty() {
                    return Err(());
                }
                items.push(item.to_owned());
            }
            Ok(items)
        },
        _ => Err(()),
    }
}

/// Read the authored top-level fallback for `(host, kind, field)`, checking alias agreement.
pub(crate) fn read_top_level_fallback<'a>(
    artifact: &'a Artifact,
    host: &str,
    kind: ArtifactKind,
    field: &str,
) -> FallbackRead<'a> {
    let keys = capability::top_level_fallbacks(host, kind, field);
    if keys.is_empty() {
        return FallbackRead::Absent;
    }
    let present: Vec<(&str, &Value)> = artifact
        .frontmatter
        .fields
        .iter()
        .filter_map(|(k, v)| {
            let ks = k.as_str();
            keys.contains(&ks).then_some((ks, v))
        })
        .collect();
    let Some(&(first_key, first_val)) = present.first() else {
        return FallbackRead::Absent;
    };
    let string_list = matches!(field, "disallowed_tools" | "paths");
    for &(_, other_val) in &present[1..] {
        if !values_agree(first_val, other_val, string_list) {
            return FallbackRead::Conflict { first_key };
        }
    }
    FallbackRead::Single {
        key: first_key,
        value: first_val,
    }
}

/// Whether two authored aliases in the same block express the same value.
pub(crate) fn values_agree(a: &Value, b: &Value, string_list: bool) -> bool {
    if a == b {
        return true;
    }
    if string_list {
        if let (Ok(la), Ok(lb)) = (parse_string_list(a), parse_string_list(b)) {
            return la == lb;
        }
    }
    false
}

/// Whether `field` was already read at direct `targets.claude-code` override position in 0.2.0.
pub(crate) fn is_legacy_claude_override(host: &str, kind: ArtifactKind, field: &str) -> bool {
    host == CLAUDE_CODE.id
        && kind == ArtifactKind::Skill
        && matches!(field, "disable_model_invocation" | "user_invocable")
}

/// Normalize and validate a guard value for emission on `host`.
///
/// Direct values on positions 0.2.0 already read keep their previous pass-through output (except
/// `null`, which clears the guard and omits the emitted key). Newly read positions omit invalid
/// or empty values so ordinary mode never emits broken host frontmatter (ADR-0049).
pub(crate) fn validate_emitted_fallback(
    host: &str,
    kind: ArtifactKind,
    field: &str,
    value: Value,
    from_override: bool,
) -> Option<Value> {
    if value.is_null() {
        return None;
    }
    if from_override && is_legacy_claude_override(host, kind, field) {
        return Some(value);
    }
    if host != CLAUDE_CODE.id {
        return Some(value);
    }
    match (kind, field) {
        (ArtifactKind::Skill, "disable_model_invocation" | "user_invocable") => {
            value.is_bool().then_some(value)
        },
        (ArtifactKind::Skill | ArtifactKind::Subagent, "disallowed_tools")
        | (ArtifactKind::Skill, "paths") => {
            let items = parse_string_list(&value).ok()?;
            (!items.is_empty())
                .then(|| Value::Sequence(items.into_iter().map(Value::String).collect()))
        },
        (ArtifactKind::Skill | ArtifactKind::Subagent, "hooks") => value
            .as_mapping()
            .is_some_and(|m| !m.is_empty())
            .then_some(value),
        (ArtifactKind::Skill, "context") => value
            .as_str()
            .is_some_and(|s| CLAUDE_SKILL_CONTEXTS.items.contains(&s))
            .then_some(value),
        (ArtifactKind::Skill, "agent") => value
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
            .then_some(value),
        (ArtifactKind::Subagent, "permission_mode") => value
            .as_str()
            .is_some_and(|s| CLAUDE_PERMISSION_MODES.items.contains(&s))
            .then_some(value),
        _ => Some(value),
    }
}

/// Push `(emitted, value)` into `out`, merging into an existing `disallowedTools` sequence so
/// `readonly: true` and an authored denylist share one key without duplicates (ADR-0049).
pub(crate) fn push_or_merge(out: &mut MappedFields, emitted: &str, value: Value) {
    if emitted == "disallowedTools" {
        if let Some((_, Value::Sequence(existing))) = out.iter_mut().find(|(key, _)| key == emitted)
        {
            if let Value::Sequence(extra) = value {
                for item in extra {
                    if !existing.contains(&item) {
                        existing.push(item);
                    }
                }
            }
            return;
        }
    }
    out.push((emitted.to_owned(), value));
}

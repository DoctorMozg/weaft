use crate::diag::Diagnostic;
use std::path::PathBuf;
use weaft_hosts::ordered_json::JsonValue;
use weaft_hosts::rules::{WLC005, WLP022};

/// One parsed `hooks/hooks.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookDocument {
    pub description: Option<String>,
    /// Members of the document object other than `description`/`hooks`, in order (advisory).
    pub extra: Vec<(String, JsonValue)>,
    /// Events in source order.
    pub events: Vec<HookEvent>,
    /// Every document member name in source order, so identity output keeps positions.
    pub member_order: Vec<String>,
}

/// One event and its matcher groups, in source order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookEvent {
    pub name: String,
    pub groups: Vec<HookGroup>,
}

/// One matcher group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookGroup {
    pub matcher: Option<String>,
    /// Group members other than `matcher`/`hooks`, in order.
    pub extra: Vec<(String, JsonValue)>,
    pub handlers: Vec<HookHandler>,
    /// Every group member name in source order.
    pub member_order: Vec<String>,
}

/// One handler with its authored routes split off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookHandler {
    /// Every member except `targets`, in source order, values verbatim.
    pub fields: Vec<(String, JsonValue)>,
    /// Parsed `targets` block, in source order; empty when absent.
    pub routes: Vec<(String, RouteAction)>,
}

impl HookHandler {
    /// The handler's `type` (validated as a string when parsed).
    #[must_use]
    pub fn handler_type(&self) -> &str {
        match self.get("type") {
            Some(JsonValue::String(t)) => t,
            _ => "",
        }
    }

    /// The first field named `key`.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        self.fields.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
}

/// One authored route for one host (ADR-0028 determination 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteAction {
    Move {
        event: String,
    },
    Drop,
    Adapt,
    Replace {
        event: String,
        matcher: Option<String>,
        handler: Vec<(String, JsonValue)>,
    },
}

/// A sourced non-fatal finding about a hook declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookAdvisory {
    pub path: PathBuf,
    pub pointer: String,
    pub kind: HookAdvisoryKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookAdvisoryKind {
    UnknownEvent {
        event: String,
    },
    UnknownHandlerType {
        handler_type: String,
    },
    UnknownHandlerKey {
        key: String,
        handler_type: String,
    },
    /// A document or group member outside Claude's shape.
    UnknownMember {
        key: String,
    },
    /// A non-hooks.json entry under `hooks/`.
    UnrelatedFile,
}

impl HookAdvisory {
    /// The warning this advisory reports, located at its source path.
    #[must_use]
    pub fn to_diagnostic(&self) -> Diagnostic {
        let at = &self.pointer;
        let diagnostic = match &self.kind {
            HookAdvisoryKind::UnknownEvent { event } => Diagnostic::warning(
                &WLC005,
                format!("hook event `{event}` at {at} is not a documented Claude Code event"),
            ),
            HookAdvisoryKind::UnknownHandlerType { handler_type } => Diagnostic::warning(
                &WLC005,
                format!("hook handler type `{handler_type}` at {at} is not a documented type"),
            ),
            HookAdvisoryKind::UnknownHandlerKey { key, handler_type } => Diagnostic::warning(
                &WLC005,
                format!("hook handler key `{key}` at {at} is not documented for `{handler_type}`"),
            ),
            HookAdvisoryKind::UnknownMember { key } => Diagnostic::warning(
                &WLC005,
                format!("hook member `{key}` at {at} is outside Claude Code's hooks.json shape"),
            ),
            HookAdvisoryKind::UnrelatedFile => {
                let name = self.path.file_name().map_or_else(
                    || self.path.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                Diagnostic::warning(
                    &WLP022,
                    format!("`{name}` under hooks/ is not shipped: only hooks/hooks.json is read"),
                )
            },
        };
        diagnostic.with_location(self.path.display().to_string())
    }
}

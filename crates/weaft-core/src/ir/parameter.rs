use serde::{Deserialize, Serialize};

/// A user-settable parameter declared in `weaft.yaml`, surfaced to templates as
/// `{{ params.<name> }}` and overridable via `--param name=value`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Parameter {
    String {
        #[serde(default)]
        default: Option<String>,
        #[serde(default)]
        description: Option<String>,
    },
    Bool {
        #[serde(default)]
        default: Option<bool>,
        #[serde(default)]
        description: Option<String>,
    },
    Int {
        #[serde(default)]
        default: Option<i64>,
        #[serde(default)]
        description: Option<String>,
    },
}

impl Parameter {
    pub fn description(&self) -> Option<&str> {
        match self {
            Parameter::String { description, .. }
            | Parameter::Bool { description, .. }
            | Parameter::Int { description, .. } => description.as_deref(),
        }
    }
}

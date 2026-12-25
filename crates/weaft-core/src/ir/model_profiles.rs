use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use yaml_serde::Value;

/// Host-specific metadata under an explicitly selected project tier.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelSelection {
    #[serde(default, deserialize_with = "selection_value")]
    pub model: Option<String>,
    #[serde(default, deserialize_with = "selection_value")]
    pub reasoning_effort: Option<String>,
}

fn selection_value<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    string(Some(&value), "profile value")
        .map(|value| value.map(str::to_owned))
        .map_err(serde::de::Error::custom)
}

#[derive(Debug, Clone, Copy, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelTier {
    Light,
    Standard,
    Advanced,
    Flagship,
    Inherit,
}

impl ModelTier {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Standard => "standard",
            Self::Advanced => "advanced",
            Self::Flagship => "flagship",
            Self::Inherit => "inherit",
        }
    }
}

pub type ModelProfiles = BTreeMap<ModelTier, BTreeMap<String, ModelSelection>>;

pub(crate) fn string<'a>(value: Option<&'a Value>, name: &str) -> Result<Option<&'a str>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if !text.is_empty() && text.trim() == text => Ok(Some(text)),
        Some(_) => Err(format!(
            "{name} must be a nonempty string without surrounding whitespace"
        )),
    }
}

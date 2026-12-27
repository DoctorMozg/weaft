//! Runtime option declarations for plugin manifests (ADR-0050).

use super::collection::MetadataString;
use serde::{Deserialize, Deserializer, Serialize};
use yaml_serde::Number;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum UserConfigType {
    String,
    Number,
    Boolean,
    Directory,
    File,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum UserConfigDefault {
    String(String),
    Number(Number),
    Boolean(bool),
    Strings(Vec<String>),
}

/// A plugin option supplied by the host at runtime.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct UserConfigOption {
    #[serde(rename = "type")]
    pub kind: UserConfigType,
    #[serde(deserialize_with = "strict_string")]
    pub title: String,
    #[serde(deserialize_with = "strict_string")]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<UserConfigDefault>,
    #[serde(
        default,
        deserialize_with = "strict_options",
        skip_serializing_if = "Option::is_none"
    )]
    pub options: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiple: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensitive: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<Number>,
}

impl UserConfigOption {
    /// Validate the option without including its values in errors.
    pub fn validate(&self, key: &str) -> Result<(), &'static str> {
        let mut bytes = key.bytes();
        if !bytes
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
            || !bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err("the option name must be an identifier");
        }
        if self.multiple == Some(true) && self.kind != UserConfigType::String {
            return Err("`multiple` requires a string option");
        }
        if (self.min.is_some() || self.max.is_some()) && self.kind != UserConfigType::Number {
            return Err("`min` and `max` require a number option");
        }
        let min = self.min.as_ref().and_then(Number::as_f64);
        let max = self.max.as_ref().and_then(Number::as_f64);
        if min.into_iter().chain(max).any(|bound| !bound.is_finite()) {
            return Err("`min` and `max` must be finite");
        }
        if min.zip(max).is_some_and(|(min, max)| min > max) {
            return Err("`min` must be at most `max`");
        }
        if let Some(default) = &self.default {
            use UserConfigDefault as DefaultValue;
            use UserConfigType as Kind;
            match (self.kind, default) {
                (Kind::String | Kind::Directory | Kind::File, DefaultValue::String(_))
                | (Kind::Boolean, DefaultValue::Boolean(_)) => (),
                (Kind::String, DefaultValue::Strings(_)) if self.multiple == Some(true) => (),
                (Kind::Number, DefaultValue::Number(value)) => {
                    if value.as_f64().is_some_and(|value| {
                        !value.is_finite()
                            || min.is_some_and(|min| value < min)
                            || max.is_some_and(|max| value > max)
                    }) {
                        return Err("`default` is outside the option's bounds");
                    }
                },
                _ => return Err("`default` does not match the option type"),
            }
        }
        self.options
            .as_deref()
            .map_or(Ok(()), |options| self.validate_options(options))
    }

    fn validate_options(&self, options: &[String]) -> Result<(), &'static str> {
        if self.kind != UserConfigType::String
            || self.multiple == Some(true)
            || self.sensitive == Some(true)
        {
            return Err("`options` requires a single, non-sensitive string option");
        }
        if options.is_empty()
            || options
                .iter()
                .any(|option| !(1..=64).contains(&option.chars().count()))
        {
            return Err("`options` must contain labels of 1 to 64 characters");
        }
        match &self.default {
            Some(UserConfigDefault::String(value)) if options.contains(value) => (),
            None if self.required == Some(true) => (),
            _ => return Err("`options` requires a listed default or `required: true`"),
        }
        Ok(())
    }
}

fn strict_string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    MetadataString::deserialize(d).map(|value| value.0)
}

fn strict_options<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<String>>, D::Error> {
    Option::<Vec<MetadataString>>::deserialize(d)
        .map(|values| values.map(|items| items.into_iter().map(|text| text.0).collect()))
}

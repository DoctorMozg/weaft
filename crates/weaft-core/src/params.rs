//! Resolution of user-settable parameters.
//!
//! Parameters are declared in `weaft.yaml` (`[parameters]`), each with a type and
//! optional default. At build time the declared defaults are overridden by any
//! `--param key=value` flags, coerced to the declared type, and exposed to templates
//! as `{{ params.<name> }}`.

use crate::diag::WeftError;
use crate::ir::Parameter;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// A resolved parameter value, serialized to templates as its native type.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(untagged)]
pub enum ParamValue {
    String(String),
    Bool(bool),
    Int(i64),
}

/// Map of fully-resolved parameter values (name -> value).
pub type ParamValues = BTreeMap<String, ParamValue>;

/// Parse a single `key=value` CLI override into its parts.
pub fn parse_override(raw: &str) -> Result<(String, String), WeftError> {
    match raw.split_once('=') {
        Some((k, v)) if !k.is_empty() => Ok((k.to_string(), v.to_string())),
        _ => Err(WeftError::BadParam {
            raw: raw.to_string(),
        }),
    }
}

/// Resolve declared parameters against CLI overrides.
///
/// Every declared parameter gets a value (its default, or the coerced override).
/// Overrides naming an undeclared parameter are still accepted as strings, so authors
/// can pass ad-hoc values templates reference directly.
pub fn resolve(
    declared: &BTreeMap<String, Parameter>,
    overrides: &[(String, String)],
) -> Result<ParamValues, WeftError> {
    let mut out = defaults(declared);
    for (name, value) in coerced_overrides(declared, overrides) {
        out.insert(name.clone(), value?);
    }
    Ok(out)
}

/// Values available for diagnostic selection, alongside the first fatal error.
pub struct SelectionParams {
    pub values: ParamValues,
    pub unresolved: BTreeSet<String>,
    pub error: Option<WeftError>,
}

/// Retain independent values for diagnostics when an override fails to coerce.
pub fn resolve_for_selection(
    declared: &BTreeMap<String, Parameter>,
    overrides: &[(String, String)],
) -> SelectionParams {
    let mut selection = SelectionParams {
        values: defaults(declared),
        unresolved: BTreeSet::new(),
        error: None,
    };
    for (name, value) in coerced_overrides(declared, overrides) {
        match value {
            Ok(value) => {
                selection.values.insert(name.clone(), value);
            },
            Err(error) => {
                selection.unresolved.insert(name.clone());
                selection.error.get_or_insert(error);
            },
        }
    }
    // An invalid flag is fatal even if a later flag names the same parameter.
    for name in &selection.unresolved {
        selection.values.remove(name);
    }
    selection
}

fn defaults(declared: &BTreeMap<String, Parameter>) -> ParamValues {
    declared
        .iter()
        .filter_map(|(name, param)| default_value(param).map(|value| (name.clone(), value)))
        .collect()
}

fn coerced_overrides<'a>(
    declared: &'a BTreeMap<String, Parameter>,
    overrides: &'a [(String, String)],
) -> impl Iterator<Item = (&'a String, Result<ParamValue, WeftError>)> {
    overrides.iter().map(|(name, raw)| {
        let value = match declared.get(name) {
            Some(param) => coerce(name, param, raw),
            None => Ok(ParamValue::String(raw.clone())),
        };
        (name, value)
    })
}

fn default_value(param: &Parameter) -> Option<ParamValue> {
    match param {
        Parameter::String { default, .. } => default.clone().map(ParamValue::String),
        Parameter::Bool { default, .. } => default.map(ParamValue::Bool),
        Parameter::Int { default, .. } => default.map(ParamValue::Int),
    }
}

fn coerce(name: &str, param: &Parameter, raw: &str) -> Result<ParamValue, WeftError> {
    match param {
        Parameter::String { .. } => Ok(ParamValue::String(raw.to_string())),
        Parameter::Bool { .. } => match raw {
            "true" | "1" | "yes" => Ok(ParamValue::Bool(true)),
            "false" | "0" | "no" => Ok(ParamValue::Bool(false)),
            _ => Err(WeftError::ParamType {
                name: name.to_string(),
                expected: "bool",
                got: raw.to_string(),
            }),
        },
        Parameter::Int { .. } => {
            raw.parse::<i64>()
                .map(ParamValue::Int)
                .map_err(|_| WeftError::ParamType {
                    name: name.to_string(),
                    expected: "int",
                    got: raw.to_string(),
                })
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decl() -> BTreeMap<String, Parameter> {
        let mut m = BTreeMap::new();
        m.insert(
            "project_name".to_string(),
            Parameter::String {
                default: Some("unknown".to_string()),
                description: None,
            },
        );
        m.insert(
            "strict".to_string(),
            Parameter::Bool {
                default: Some(false),
                description: None,
            },
        );
        m
    }

    #[test]
    fn defaults_applied() {
        let r = resolve(&decl(), &[]).unwrap();
        assert_eq!(r["project_name"], ParamValue::String("unknown".into()));
        assert_eq!(r["strict"], ParamValue::Bool(false));
    }

    #[test]
    fn override_coerces_bool() {
        let ov = vec![("strict".to_string(), "true".to_string())];
        let r = resolve(&decl(), &ov).unwrap();
        assert_eq!(r["strict"], ParamValue::Bool(true));
    }

    #[test]
    fn bad_bool_errors() {
        let ov = vec![("strict".to_string(), "maybe".to_string())];
        let err = resolve(&decl(), &ov).unwrap_err();
        assert!(
            matches!(&err, WeftError::ParamType { name, expected: "bool", got }
                if name == "strict" && got == "maybe"),
            "{err:?}"
        );
    }

    #[test]
    fn parse_override_splits() {
        assert_eq!(
            parse_override("a=b=c").unwrap(),
            ("a".to_string(), "b=c".to_string())
        );
        let err = parse_override("nokey").unwrap_err();
        assert!(
            matches!(&err, WeftError::BadParam { raw } if raw == "nokey"),
            "{err:?}"
        );
    }
}

use crate::diag::{Diagnostic, FieldPath};
use crate::ir::{Artifact, Parameter};
use std::collections::{BTreeMap, BTreeSet};
use weaft_hosts::capability::{self, FieldSource};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::model_aliases;
use weaft_hosts::rules::WLC016;
use yaml_serde::Value;

/// The reserved key that holds conditional branches inside a host block.
pub(super) const WHEN: &str = "when";

/// One authored value under `targets.<host>` or `targets.<host>.when.<param>`.
#[derive(Debug, Clone, PartialEq)]
pub struct AuthoredLeaf {
    /// Display form of the authored path, such as `targets.codex.when.fast.model`.
    pub path: String,
    pub host: String,
    /// The selecting parameter; `None` for a direct leaf.
    pub param: Option<String>,
    pub key: String,
    pub value: Value,
    /// Whether the leaf takes part in the effective block for this selection.
    pub active: bool,
}

impl AuthoredLeaf {
    /// The authored position with literal field and parameter names kept as single segments.
    pub fn field_path(&self) -> FieldPath {
        FieldPath::override_leaf(&self.host, self.param.as_deref(), &self.key)
    }
}

pub(super) struct Selection<'a> {
    pub(super) artifact: &'a Artifact,
    pub(super) host: &'a str,
    pub(super) leaves: Vec<AuthoredLeaf>,
    pub(super) errors: Vec<Diagnostic>,
    /// The `when.<param>` names whose branch has an error.
    pub(super) rejected: BTreeSet<String>,
    pub(super) unknown_writers: bool,
}

impl<'a> Selection<'a> {
    pub(super) fn new(artifact: &'a Artifact, host: &'a str) -> Self {
        Self {
            artifact,
            host,
            leaves: Vec::new(),
            errors: Vec::new(),
            rejected: BTreeSet::new(),
            unknown_writers: false,
        }
    }

    pub(super) fn read_block(
        artifact: &'a Artifact,
        host: &'a str,
        declared: &BTreeMap<String, Parameter>,
        selected_bool: &impl Fn(&str) -> Option<bool>,
    ) -> Option<Self> {
        let block = artifact.frontmatter.targets.override_for(host)?;
        let mut selection = Self::new(artifact, host);
        let Value::Mapping(block) = block else {
            selection.unknown_writers = true;
            selection.error(format!("`targets.{host}` must be a mapping"));
            return Some(selection);
        };
        for (key, value) in block {
            match key.as_str() {
                Some(WHEN) => selection.branches(value, declared, selected_bool),
                Some(key) => selection.push(key, None, value, true),
                None => selection.error(format!(
                    "`targets.{host}` has a field name that is not a string"
                )),
            }
        }
        Some(selection)
    }

    pub(super) fn branches(
        &mut self,
        when: &Value,
        declared: &BTreeMap<String, Parameter>,
        selected_bool: &impl Fn(&str) -> Option<bool>,
    ) {
        let path = FieldPath::when_container(self.host);
        let Value::Mapping(branches) = when else {
            self.unknown_writers = true;
            self.error(format!(
                "`{path}` must map Boolean parameter names to field mappings"
            ));
            return;
        };
        for (name, branch) in branches {
            let Some(name) = name.as_str() else {
                self.unknown_writers = true;
                self.error(format!(
                    "`{path}` has a parameter name that is not a string"
                ));
                continue;
            };
            let branch_path = FieldPath::when_branch(self.host, name);
            let selected = selected_bool(name);
            let Value::Mapping(fields) = branch else {
                self.unknown_writers |= selected != Some(false);
                self.reject(name, format!("`{branch_path}` must be a mapping of fields"));
                continue;
            };
            match declared.get(name) {
                Some(Parameter::Bool { .. }) => {},
                Some(_) => self.reject(
                    name,
                    format!("`{branch_path}`: parameter `{name}` is not a Boolean"),
                ),
                None => self.reject(
                    name,
                    format!("`{branch_path}`: `{name}` is not a declared Boolean parameter"),
                ),
            }
            let active = selected == Some(true);
            for (key, value) in fields {
                match key.as_str() {
                    Some(WHEN) => {
                        self.unknown_writers |= selected != Some(false);
                        self.reject(
                            name,
                            format!(
                                "`{branch_path}.{WHEN}` nests a condition; `when` branches cannot nest"
                            ),
                        );
                    },
                    Some(key) => self.push(key, Some(name), value, active),
                    None => self.reject(
                        name,
                        format!("`{branch_path}` has a field name that is not a string"),
                    ),
                }
            }
        }
    }

    pub(super) fn push(&mut self, key: &str, param: Option<&str>, value: &Value, active: bool) {
        let path = FieldPath::override_leaf(self.host, param, key).to_string();
        self.leaves.push(AuthoredLeaf {
            path,
            host: self.host.to_owned(),
            param: param.map(str::to_owned),
            key: key.to_owned(),
            value: value.clone(),
            active,
        });
    }

    /// Check every leaf, active or not, against the row that receives it on this host.
    pub(super) fn check_shapes(&mut self) -> BTreeSet<FieldPath> {
        let kind = self.artifact.kind;
        let mut errors = Vec::new();
        for leaf in &self.leaves {
            let Some(shape) = Shape::for_row(self.host, kind, &leaf.key, leaf.param.is_some())
            else {
                continue;
            };
            if let Some(problem) = shape.problem(&leaf.value) {
                errors.push((leaf.field_path(), leaf.param.clone(), problem));
            }
        }
        let mut invalid = BTreeSet::new();
        for (path, param, problem) in errors {
            if let Some(param) = param {
                self.rejected.insert(param);
            }
            self.error(format!("`{path}` {problem}"));
            invalid.insert(path);
        }
        invalid
    }

    /// Two active branches may not set the same key.
    pub(super) fn check_writers(&mut self) -> BTreeSet<String> {
        let mut writers: BTreeMap<&str, Vec<&AuthoredLeaf>> = BTreeMap::new();
        for leaf in self
            .leaves
            .iter()
            .filter(|leaf| leaf.active && leaf.param.is_some())
        {
            writers.entry(&leaf.key).or_default().push(leaf);
        }
        let conflicts: Vec<(String, String)> = writers
            .into_iter()
            .filter(|(_, leaves)| leaves.len() > 1)
            .map(|(key, leaves)| {
                let paths: Vec<String> = leaves
                    .iter()
                    .map(|leaf| format!("`{}`", leaf.field_path()))
                    .collect();
                let params: Vec<String> = leaves
                    .iter()
                    .filter_map(|leaf| leaf.param.as_deref())
                    .map(|param| format!("`{param}`"))
                    .collect();
                let message = format!(
                    "{} set `{key}` because {} are true; only one active branch may set a key",
                    paths.join(" and "),
                    params.join(" and ")
                );
                (key.to_owned(), message)
            })
            .collect();
        conflicts
            .into_iter()
            .map(|(key, message)| {
                self.error(message);
                key
            })
            .collect()
    }

    fn reject(&mut self, param: &str, message: String) {
        self.rejected.insert(param.to_owned());
        self.error(message);
    }

    fn error(&mut self, message: String) {
        self.errors.push(
            Diagnostic::error(&WLC016, message)
                .with_artifact(self.artifact.kind, &self.artifact.frontmatter.name)
                .with_host(self.host),
        );
    }
}

/// The value shape a receiving field-map row accepts from an authored override (ADR-0031 §3).
#[derive(Clone, Copy)]
enum Shape {
    /// A description with at least one non-whitespace character.
    Text,
    /// A Claude subagent tool list.
    ToolList,
    StringOrList,
    NonEmptyString,
    Boolean,
    Integer,
    /// A YAML mapping (such as scoped `hooks`).
    Mapping,
    /// A value a mapped-value table checks next.
    String,
    /// A conditional position whose host wire shape is not yet verified.
    Deferred,
}

impl Shape {
    fn for_row(host: &str, kind: ArtifactKind, key: &str, conditional: bool) -> Option<Self> {
        if capability::reads_override_first(host, kind, key) {
            return match key {
                "description" => Some(Self::Text),
                "tools" => Some(Self::ToolList),
                _ => Some(Self::String),
            };
        }
        let cell = capability::by_id(host)?.kinds.get(kind);
        let override_row =
            cell.field_map.0.iter().any(
                |rule| matches!(rule.canonical, FieldSource::TargetOverride(read) if read == key),
            );
        if !override_row {
            return None;
        }
        if model_aliases::has_policy(host, kind, key) {
            return Some(Self::String);
        }
        // Direct skill and Cursor values keep their existing, unchecked behavior.
        if !conditional {
            return None;
        }
        match key {
            "globs" => Some(Self::Deferred),
            "allowed_tools" | "disallowed_tools" | "paths" => Some(Self::StringOrList),
            "hooks" => Some(Self::Mapping),
            "model" | "agent" => Some(Self::NonEmptyString),
            "always_apply" | "disable_model_invocation" | "user_invocable" | "omit_claude_md" => {
                Some(Self::Boolean)
            },
            "max_turns" => Some(Self::Integer),
            "argument_hint" | "color" | "memory" | "isolation" | "context" | "permission_mode" => {
                Some(Self::String)
            },
            _ => None,
        }
    }

    /// Why `value` does not fit, or `None` when it does.
    fn problem(self, value: &Value) -> Option<&'static str> {
        let fits = match self {
            Self::Text => value.as_str().is_some_and(|text| !text.trim().is_empty()),
            Self::ToolList => value.as_sequence().is_some_and(|tools| {
                !tools.is_empty()
                    && tools
                        .iter()
                        .all(|tool| tool.as_str().is_some_and(|tool| !tool.is_empty()))
            }),
            Self::StringOrList => {
                value.is_string()
                    || value
                        .as_sequence()
                        .is_some_and(|items| items.iter().all(Value::is_string))
            },
            Self::NonEmptyString => value.as_str().is_some_and(|text| !text.is_empty()),
            Self::Boolean => value.is_bool(),
            Self::Integer => value.is_i64() || value.is_u64(),
            Self::Mapping => value.is_mapping(),
            Self::String => value.is_string(),
            Self::Deferred => false,
        };
        (!fits).then_some(match self {
            Self::Text => "must be a string with at least one non-whitespace character",
            Self::ToolList => {
                "must be a nonempty list of tool names; an explicit empty list is not supported yet"
            },
            Self::StringOrList => "must be a string or a list of strings",
            Self::NonEmptyString => "must be a nonempty string",
            Self::Boolean => "must be a Boolean",
            Self::Integer => "must be an integer",
            Self::Mapping => "must be a mapping",
            Self::String => "must be a string",
            Self::Deferred => {
                "is not supported yet; set the direct `targets.cursor.globs` value instead"
            },
        })
    }
}

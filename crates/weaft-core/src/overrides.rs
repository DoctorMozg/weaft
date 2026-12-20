//! Effective `targets.<host>` override views with `when.<param>` branches (ADR-0031).
//!
//! The effective block is the direct `targets.<host>` mapping without its `when` key, with every
//! branch whose declared Boolean resolves to `true` merged over it key by key. A selected key
//! replaces the whole direct value. Grammar and value shapes are checked in every branch,
//! active or not, and each authored leaf keeps its exact dotted path for diagnostics.

use crate::diag::{Diagnostic, FieldPath};
use crate::ir::{Artifact, Parameter};
use crate::params::{ParamValue, ParamValues};
use crate::pipeline::resolve::{Placement, Resolved, Scope, resolve};
use std::collections::{BTreeMap, BTreeSet};
use weaft_hosts::capability::{self, FieldSource};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::model_aliases;
use weaft_hosts::rules::WLC016;
use yaml_serde::{Mapping, Value};

/// The reserved key that holds conditional branches inside a host block.
const WHEN: &str = "when";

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

/// The validated, selected override block of one artifact for one host.
#[derive(Debug, Clone, Default)]
pub struct OverrideView {
    effective: Option<Mapping>,
    leaves: Vec<AuthoredLeaf>,
    unresolved_fields: BTreeSet<String>,
}

impl OverrideView {
    /// The view of an artifact that authored no block for the host.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// The effective block; `None` when the artifact authored no block for the host.
    pub fn effective(&self) -> Option<&Mapping> {
        self.effective.as_ref()
    }

    /// The effective value of `key`. An authored null is `Some(Value::Null)`.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.effective.as_ref()?.get(key)
    }

    /// Every direct and conditional leaf, active and inactive, in authored order.
    pub fn leaves(&self) -> &[AuthoredLeaf] {
        &self.leaves
    }

    /// The leaf that supplied the effective value of `key`.
    pub fn leaf(&self, key: &str) -> Option<&AuthoredLeaf> {
        if self.is_unresolved(key) {
            return None;
        }
        let mut matching = self.leaves.iter().filter(|leaf| leaf.key == key);
        let selected = matching
            .clone()
            .find(|leaf| leaf.active && leaf.param.is_some());
        selected.or_else(|| matching.find(|leaf| leaf.param.is_none()))
    }

    pub(crate) fn is_unresolved(&self, key: &str) -> bool {
        self.unresolved_fields.contains(key)
    }
}

/// Validate `artifact`'s `targets.<host_id>` block against the owning unit's `declared`
/// parameters and select it with the resolved `params`.
///
/// Errors are WLC016 findings naming the full authored path, the artifact and the host; the
/// caller adds the plugin.
pub fn select(
    artifact: &Artifact,
    host_id: &str,
    declared: &BTreeMap<String, Parameter>,
    params: &ParamValues,
) -> Result<OverrideView, Vec<Diagnostic>> {
    select_known(artifact, host_id, declared, params, &BTreeSet::new())
}

/// Validate every branch and select known values for diagnostics after a parameter error.
pub fn select_known(
    artifact: &Artifact,
    host_id: &str,
    declared: &BTreeMap<String, Parameter>,
    params: &ParamValues,
    unresolved: &BTreeSet<String>,
) -> Result<OverrideView, Vec<Diagnostic>> {
    let (view, errors) = select_for_diagnostics(artifact, host_id, declared, params, unresolved);
    if errors.is_empty() {
        Ok(view.expect("valid overrides have a view"))
    } else {
        Err(errors)
    }
}

/// Select a diagnostic view even after field errors, leaving uncertain winners unresolved.
/// An unreadable set of writers has no view. Any returned error prevents emission.
pub fn select_for_diagnostics(
    artifact: &Artifact,
    host_id: &str,
    declared: &BTreeMap<String, Parameter>,
    params: &ParamValues,
    unresolved: &BTreeSet<String>,
) -> (Option<OverrideView>, Vec<Diagnostic>) {
    select_for_consumer(artifact, host_id, declared, (params, unresolved), true)
}

/// Select overrides for an artifact whose placement is already resolved.
pub fn select_resolved_for_diagnostics(
    artifact: &Artifact,
    resolved: &Resolved<'_>,
    declared: &BTreeMap<String, Parameter>,
    params: &ParamValues,
    unresolved: &BTreeSet<String>,
) -> (Option<OverrideView>, Vec<Diagnostic>) {
    select_for_consumer(
        artifact,
        resolved.host_id,
        declared,
        (params, unresolved),
        reads_mapped_overrides(artifact.kind, resolved),
    )
}

// OpenCode's Inline skill serializer uses base metadata and the rendered body directly.
pub(crate) fn reads_mapped_overrides(kind: ArtifactKind, resolved: &Resolved<'_>) -> bool {
    !(kind == ArtifactKind::Skill
        && resolved.host_id == capability::OPENCODE.id
        && resolved.placement == Placement::Inline)
}

fn selector_value(
    name: &str,
    declared: &BTreeMap<String, Parameter>,
    params: &ParamValues,
    unresolved: &BTreeSet<String>,
) -> Option<bool> {
    if unresolved.contains(name) {
        return None;
    }
    match (declared.get(name), params.get(name)) {
        (Some(Parameter::Bool { .. }), Some(ParamValue::Bool(value))) => Some(*value),
        (Some(Parameter::Bool { default: None, .. }), None) => Some(false),
        _ => None,
    }
}

fn select_for_consumer(
    artifact: &Artifact,
    host_id: &str,
    declared: &BTreeMap<String, Parameter>,
    (params, unresolved): (&ParamValues, &BTreeSet<String>),
    reads_overrides: bool,
) -> (Option<OverrideView>, Vec<Diagnostic>) {
    let selected_bool = |name: &str| selector_value(name, declared, params, unresolved);
    let Some(mut selection) = Selection::read_block(artifact, host_id, declared, &selected_bool)
    else {
        return (Some(OverrideView::empty()), Vec::new());
    };
    // Grammar rejection leaves writes uncertain unless the selector is known false.
    let mut unresolved_fields: BTreeSet<_> = selection
        .leaves
        .iter()
        .filter(|leaf| {
            leaf.param.as_ref().is_some_and(|name| {
                unresolved.contains(name)
                    || (selection.rejected.contains(name) && selected_bool(name) != Some(false))
            })
        })
        .map(|leaf| leaf.key.clone())
        .collect();
    let invalid_leaves = if reads_overrides {
        selection.check_shapes()
    } else {
        BTreeSet::new()
    };
    unresolved_fields.extend(selection.check_writers());
    if selection.unknown_writers {
        return (None, selection.errors);
    }
    // Insert direct values first so authored key order never changes the winner.
    let mut effective = Mapping::new();
    let mut bad_winners = BTreeSet::new();
    let direct = selection.leaves.iter().filter(|leaf| leaf.param.is_none());
    let active = selection
        .leaves
        .iter()
        .filter(|leaf| leaf.active && leaf.param.is_some());
    for leaf in direct.chain(active) {
        effective.insert(Value::String(leaf.key.clone()), leaf.value.clone());
        if invalid_leaves.contains(&leaf.field_path()) {
            bad_winners.insert(leaf.key.as_str());
        } else {
            bad_winners.remove(leaf.key.as_str());
        }
    }
    unresolved_fields.extend(bad_winners.into_iter().map(str::to_owned));
    for key in &unresolved_fields {
        effective.remove(key);
    }
    (
        Some(OverrideView {
            effective: Some(effective),
            unresolved_fields,
            leaves: selection.leaves,
        }),
        selection.errors,
    )
}

/// Direct leaves and structurally valid branches, even when a receiving row rejects a value.
pub(crate) fn structurally_valid_leaves(
    artifact: &Artifact,
    host_id: &str,
    declared: &BTreeMap<String, Parameter>,
) -> Vec<AuthoredLeaf> {
    let Some(mut selection) = Selection::read_block(artifact, host_id, declared, &|_| None) else {
        return Vec::new();
    };
    selection.leaves.retain(|leaf| {
        leaf.param
            .as_ref()
            .is_none_or(|param| !selection.rejected.contains(param))
    });
    selection.leaves
}

/// The authored leaves of `artifact`'s `targets.<host_id>` block whose selection failed, so checks
/// of authored positions alone still run (ADR-0035 D2). It has no effective block, no leaf is
/// active and every key counts as unresolved.
pub fn authored_view(artifact: &Artifact, host_id: &str) -> OverrideView {
    let Some(Value::Mapping(block)) = artifact.frontmatter.targets.override_for(host_id) else {
        return OverrideView::empty();
    };
    let mut selection = Selection::new(artifact, host_id);
    for (key, value) in block {
        match key.as_str() {
            Some(WHEN) => selection.branches(value, &BTreeMap::new(), &|_| None),
            Some(key) => selection.push(key, None, value, false),
            None => {},
        }
    }
    OverrideView {
        effective: None,
        unresolved_fields: selection
            .leaves
            .iter()
            .map(|leaf| leaf.key.clone())
            .collect(),
        leaves: selection.leaves,
    }
}

/// The `when.<param>` names of `artifact` that are valid selectors for the `declared` parameters,
/// whether or not they are active (ADR-0031 §7). Branches under unregistered hosts, and branches
/// with any grammar or shape error, do not count.
pub fn valid_selectors<'a>(
    artifact: &'a Artifact,
    declared: &BTreeMap<String, Parameter>,
) -> Vec<&'a str> {
    valid_selectors_in_scope(artifact, declared, Scope::Project)
}

pub(crate) fn valid_selectors_in_scope<'a>(
    artifact: &'a Artifact,
    declared: &BTreeMap<String, Parameter>,
    scope: Scope<'_>,
) -> Vec<&'a str> {
    let mut names = Vec::new();
    for (host, block) in &artifact.frontmatter.targets.overrides {
        let Some(when @ Value::Mapping(branches)) =
            block.as_mapping().and_then(|block| block.get(WHEN))
        else {
            continue;
        };
        let Some(capabilities) = capability::by_id(host) else {
            continue;
        };
        let mut selection = Selection::new(artifact, host);
        selection.branches(when, declared, &|_| None);
        if reads_mapped_overrides(artifact.kind, &resolve(artifact, capabilities, scope)) {
            selection.check_shapes();
        }
        names.extend(
            branches
                .keys()
                .filter_map(Value::as_str)
                .filter(|name| !selection.rejected.contains(*name)),
        );
    }
    names
}

struct Selection<'a> {
    artifact: &'a Artifact,
    host: &'a str,
    leaves: Vec<AuthoredLeaf>,
    errors: Vec<Diagnostic>,
    /// The `when.<param>` names whose branch has an error.
    rejected: BTreeSet<String>,
    unknown_writers: bool,
}

impl<'a> Selection<'a> {
    fn new(artifact: &'a Artifact, host: &'a str) -> Self {
        Self {
            artifact,
            host,
            leaves: Vec::new(),
            errors: Vec::new(),
            rejected: BTreeSet::new(),
            unknown_writers: false,
        }
    }

    fn read_block(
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

    fn branches(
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

    fn push(&mut self, key: &str, param: Option<&str>, value: &Value, active: bool) {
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
    fn check_shapes(&mut self) -> BTreeSet<FieldPath> {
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
    fn check_writers(&mut self) -> BTreeSet<String> {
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
            "allowed_tools" => Some(Self::StringOrList),
            "model" => Some(Self::NonEmptyString),
            "always_apply" | "disable_model_invocation" | "user_invocable" | "omit_claude_md" => {
                Some(Self::Boolean)
            },
            "max_turns" => Some(Self::Integer),
            "argument_hint" | "color" | "memory" | "isolation" => Some(Self::String),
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
            Self::String => "must be a string",
            Self::Deferred => {
                "is not supported yet; set the direct `targets.cursor.globs` value instead"
            },
        })
    }
}

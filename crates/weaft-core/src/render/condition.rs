//! Evaluating `when:` conditions, which see only the host and the parameters.

use super::error::render_error;
use super::values::format_value;
use crate::diag::WeftError;
use crate::ir::Artifact;
use crate::params::{ParamValues, SelectionParams};
use minijinja::value::{Enumerator, Object, Rest, ValueKind};
use minijinja::{Environment, Error, ErrorKind, UndefinedBehavior, Value, context};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use weaft_hosts::capability::{HostCapabilities, by_id, known_ids};

pub(super) fn expression_environment(host: &'static str) -> Environment<'static> {
    let mut env = Environment::new();
    env.set_undefined_behavior(UndefinedBehavior::Strict);
    env.set_formatter(format_value);
    env.add_function("host_is", move |ids: Rest<String>| host_matches(host, &ids));
    env
}

pub(super) fn host_matches(host: &str, ids: &[String]) -> Result<bool, Error> {
    let mut matches = false;
    for id in ids {
        if by_id(id).is_none() {
            return Err(Error::new(
                ErrorKind::InvalidOperation,
                format!(
                    "unknown host `{id}`; known hosts: {}",
                    known_ids().join(", ")
                ),
            ));
        }
        matches |= id == host;
    }
    Ok(matches)
}

/// Check target support and evaluate the artifact condition without reading its body.
pub fn artifact_enabled_for(
    artifact: &Artifact,
    host: &HostCapabilities,
    params: &ParamValues,
) -> Result<bool, WeftError> {
    if !artifact.frontmatter.targets.supports(host.id) {
        return Ok(false);
    }
    let Some(when) = artifact.frontmatter.when.as_deref() else {
        return Ok(true);
    };
    let label = artifact.source_path.display().to_string();
    condition_holds(host, &label, when, &Value::from_serialize(params))
}

/// Lint still evaluates independent guards after an override fails coercion.
pub fn lint_artifact_enabled_for(
    artifact: &Artifact,
    host: &HostCapabilities,
    values: &SelectionParams,
) -> Result<Option<bool>, WeftError> {
    if values.unresolved.is_empty() {
        return artifact_enabled_for(artifact, host, &values.values).map(Some);
    }
    if !artifact.frontmatter.targets.supports(host.id) {
        return Ok(Some(false));
    }
    let Some(when) = artifact.frontmatter.when.as_deref() else {
        return Ok(Some(true));
    };
    let unresolved_read = Arc::new(AtomicBool::new(false));
    let params = Value::from_object(GuardParams {
        known: values.values.clone(),
        unresolved: values.unresolved.clone(),
        unresolved_read: unresolved_read.clone(),
    });
    let env = expression_environment(host.id);
    let label = artifact.source_path.display().to_string();
    let result = eval_when_value(&env, &label, when, host, &params);
    if unresolved_read.load(Ordering::Relaxed) {
        Ok(None)
    } else {
        result.map(Some)
    }
}

#[derive(Debug)]
pub(super) struct GuardParams {
    known: ParamValues,
    unresolved: BTreeSet<String>,
    unresolved_read: Arc<AtomicBool>,
}

impl Object for GuardParams {
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        let key = key.as_str()?;
        if self.unresolved.contains(key) {
            self.unresolved_read.store(true, Ordering::Relaxed);
        }
        self.known.get(key).map(Value::from_serialize)
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        // A whole-map operation can observe keys that failed to resolve.
        self.unresolved_read.store(true, Ordering::Relaxed);
        let keys = self
            .known
            .keys()
            .map(|key| Value::from(key.as_str()))
            .collect::<Vec<_>>();
        Enumerator::Iter(Box::new(keys.into_iter()))
    }
}

/// Evaluate a `when:` with the host and parameters only, before any operation is available.
pub(crate) fn condition_holds(
    host: &HostCapabilities,
    label: &str,
    when: &str,
    params: &Value,
) -> Result<bool, WeftError> {
    eval_when_value(&expression_environment(host.id), label, when, host, params)
}

pub(super) fn eval_when_value(
    env: &Environment<'static>,
    label: &str,
    when: &str,
    host: &HostCapabilities,
    params: &Value,
) -> Result<bool, WeftError> {
    let value = env
        .compile_expression_owned(when.to_owned())
        .and_then(|expr| expr.eval(context! { host, params }))
        .map_err(|source| render_error(host.id, label, source))?;
    if value.kind() == ValueKind::Bool {
        Ok(value.is_true())
    } else {
        Err(render_error(
            host.id,
            label,
            Error::new(
                ErrorKind::InvalidOperation,
                format!(
                    "`when:` must return a Boolean, got {}; declare its parameter with `type: bool`",
                    value.kind()
                ),
            ),
        ))
    }
}

//! Antigravity workspace customizations.

use weaft_core::diag::{Diagnostic, FieldPath, WeftError};
use weaft_core::ir::Artifact;
use weaft_core::overrides::OverrideView;
use weaft_core::pipeline::map::FieldTransformSet;
use weaft_core::plugin::Marketplace;
use weaft_hosts::capability::{self, HostCapabilities};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{WLC018, WLS015};
use yaml_serde::Value;

use crate::package::manifest_and_index;
use crate::{EmittedFile, PluginPackage, Rejection, Target, agent_rejections};

/// ADR-0029/0030: validated description and model metadata are not restrictions.
const ADMITTED: &[&str] = &["description", "model"];

pub struct Antigravity;

impl Target for Antigravity {
    fn id(&self) -> &'static str {
        capability::ANTIGRAVITY.id
    }

    fn capabilities(&self) -> &'static HostCapabilities {
        &capability::ANTIGRAVITY
    }

    fn package_files(
        &self,
        host: &HostCapabilities,
        packages: &[PluginPackage<'_>],
        marketplace: Option<&Marketplace>,
    ) -> Result<Vec<EmittedFile>, Vec<Diagnostic>> {
        manifest_and_index(host, packages, marketplace)
    }

    /// The first [`Target::preflight`] finding, for callers that validate one artifact alone.
    fn validate_artifact(&self, artifact: &Artifact, view: &OverrideView) -> Result<(), WeftError> {
        match self.preflight(artifact, view).into_iter().next() {
            Some(finding) => Err(WeftError::SubagentRestriction {
                host: self.id(),
                artifact: artifact.frontmatter.name.clone(),
                reason: finding.message,
            }),
            None => Ok(()),
        }
    }

    /// Every restriction is its own WLC018 error at its authored leaf, and a non-Boolean
    /// `main_agent` is a WLS015 error; none of them can be configured away.
    fn preflight(&self, artifact: &Artifact, view: &OverrideView) -> Vec<Diagnostic> {
        if artifact.kind != ArtifactKind::Subagent {
            return Vec::new();
        }
        let host = self.id();
        let mut out: Vec<Diagnostic> = tool_restrictions(artifact)
            .into_iter()
            .chain(agent_rejections(host, artifact, view, ADMITTED))
            .map(|Rejection { path, reason }| {
                Diagnostic::error(&WLC018, format!("`{host}` {reason}"))
                    .with_artifact(artifact.kind, &artifact.frontmatter.name)
                    .with_host(host)
                    .guarding(path)
            })
            .collect();
        if let Some(value) = artifact
            .frontmatter
            .fields
            .get("main_agent")
            .filter(|value| !value.is_bool())
        {
            out.push(
                Diagnostic::error(
                    &WLS015,
                    format!(
                        "`main_agent` must be a Boolean for `{host}`; found {}",
                        type_name(value)
                    ),
                )
                .with_artifact(artifact.kind, &artifact.frontmatter.name)
                .with_host(host),
            );
        }
        out
    }

    fn field_transforms(&self) -> &'static dyn FieldTransformSet {
        &RoleFlags
    }
}

/// Top-level `tools` and `readonly: true` need verified workspace enforcement (ADR-0029).
fn tool_restrictions(artifact: &Artifact) -> Vec<Rejection> {
    let fields = &artifact.frontmatter.fields;
    let tools = fields.get("tools");
    let mut out = Vec::new();
    if let Some(tools) = tools {
        let reason = match tools.as_sequence() {
            Some(list) if list.is_empty() => {
                "cannot represent the authored `tools` empty list; an explicit empty tool list needs verified Antigravity workspace enforcement"
            },
            Some(list)
                if list
                    .iter()
                    .all(|tool| tool.as_str().is_some_and(|tool| !tool.is_empty())) =>
            {
                "cannot represent the authored `tools` restriction; restricted tools require verified Antigravity workspace enforcement"
            },
            _ => "cannot represent the authored `tools` value; expected a list of tool names",
        };
        out.push(Rejection {
            path: FieldPath::top_level("tools"),
            reason: reason.to_owned(),
        });
    }
    if fields.get("readonly") == Some(&Value::Bool(true)) {
        // ADR-0029 D4: name the authored list entry, bare or scoped, that grants the shell.
        let shell = tools
            .and_then(Value::as_sequence)
            .into_iter()
            .flatten()
            .enumerate()
            .find_map(|(index, tool)| {
                tool.as_str()
                    .filter(|tool| *tool == "Bash" || tool.starts_with("Bash("))
                    .map(|tool| (index, tool))
            });
        let reason = match shell {
            Some((index, grant)) => format!(
                "cannot keep the authored `readonly` restriction beside the shell grant `{grant}` at `tools[{index}]`"
            ),
            None => "cannot represent the authored `readonly` restriction; read-only mode requires verified Antigravity workspace enforcement".to_owned(),
        };
        out.push(Rejection {
            path: FieldPath::top_level("readonly"),
            reason,
        });
    }
    out
}

fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a Boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Sequence(_) => "a list",
        Value::Mapping(_) => "a mapping",
        Value::Tagged(_) => "a tagged value",
    }
}

struct RoleFlags;

impl FieldTransformSet for RoleFlags {
    fn transform(
        &self,
        _host_id: &str,
        _kind: ArtifactKind,
        _field: &str,
        current: Option<Value>,
        _artifact: &Artifact,
    ) -> Option<Value> {
        let value = current?;
        value.as_str()?.parse::<bool>().ok().map(Value::Bool)
    }
}

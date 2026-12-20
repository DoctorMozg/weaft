//! Pi skill output and opt-in subagents for nicobailon/pi-subagents 0.90.0.

use weaft_core::diag::WeftError;
use weaft_core::ir::Artifact;
use weaft_core::overrides::OverrideView;
use weaft_core::pipeline::map::{FieldTransformSet, MappedFields};
use weaft_core::pipeline::resolve::Resolved;
use weaft_hosts::capability::{self, HostCapabilities};
use weaft_hosts::kind::ArtifactKind;
use yaml_serde::Value;

use crate::{Target, reject_agent_overrides, serialize};

pub struct Pi {
    subagents: bool,
}

impl Pi {
    pub const fn new(subagents: bool) -> Self {
        Self { subagents }
    }
}

impl Target for Pi {
    fn id(&self) -> &'static str {
        capability::PI.id
    }

    fn capabilities(&self) -> &'static HostCapabilities {
        if self.subagents {
            &capability::PI_SUBAGENTS
        } else {
            &capability::PI
        }
    }

    fn validate_artifact(&self, artifact: &Artifact, view: &OverrideView) -> Result<(), WeftError> {
        if !self.subagents || artifact.kind != ArtifactKind::Subagent {
            return Ok(());
        }

        reject_agent_overrides(self.id(), artifact, view, &[])?;
        validate_definition(artifact).map_err(|reason| WeftError::SubagentRestriction {
            host: self.id(),
            artifact: artifact.frontmatter.name.clone(),
            reason,
        })
    }

    fn field_transforms(&self) -> &'static dyn FieldTransformSet {
        &AgentTools
    }

    fn frame_artifact(
        &self,
        resolved: &Resolved<'_>,
        mut fields: MappedFields,
        body: &str,
    ) -> String {
        let description = (resolved.effective_kind == ArtifactKind::Subagent)
            .then(|| fields.iter().position(|(key, _)| key == "description"))
            .flatten()
            .map(|index| fields.remove(index).1);
        let mut output = serialize::frame(resolved.cell.format, &fields, body);
        if let Some(description) = description.as_ref().and_then(Value::as_str) {
            // Pi recognizes `|-` but does not decode YAML chomp modifiers or escaped quotes.
            let description = description.replace("\r\n", "\n").replace('\r', "\n");
            let mut block = String::from("description: |-\n");
            for line in description.trim().lines() {
                if !line.trim().is_empty() {
                    block.push_str("  ");
                    block.push_str(line);
                }
                block.push('\n');
            }
            output.insert_str("---\n".len(), &block);
        }
        output
    }
}

fn validate_definition(artifact: &Artifact) -> Result<(), String> {
    let name = artifact.frontmatter.name.as_str();
    #[expect(
        clippy::case_sensitive_file_extension_comparisons,
        reason = "the pinned extension treats .chain.md as a case-sensitive suffix"
    )]
    if name.ends_with(".chain") {
        return Err("the `.chain.md` suffix is reserved for Pi chains".to_owned());
    }
    if matches!(name, "claude-code" | "codex-exec" | "cursor-agent") {
        return Err("the name is reserved for a built-in Pi external runner".to_owned());
    }
    let description = &artifact.frontmatter.description;
    if description.trim().is_empty() {
        return Err("Pi requires a nonempty description".to_owned());
    }
    if description
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
    {
        return Err("the description contains control characters Pi cannot represent".to_owned());
    }
    closed_tools(artifact).map(|_| ())
}

const READ_TOOLS: &[&str] = &["read", "grep", "find", "ls"];

fn closed_tools(artifact: &Artifact) -> Result<Option<Vec<&'static str>>, String> {
    let fields = &artifact.frontmatter.fields;
    let Some(tools) = fields.get("tools") else {
        let readonly = fields.get("readonly") == Some(&Value::Bool(true));
        return Ok(readonly.then(|| READ_TOOLS.to_vec()));
    };

    let entries = tools
        .as_sequence()
        .ok_or_else(|| "expected a list for the authored tools allowlist".to_owned())?;
    let mut selected = Vec::new();
    for tool in entries {
        let native = match tool.as_str() {
            Some("Read" | "read") => "read",
            Some("Grep" | "grep") => "grep",
            Some("Find" | "find") => "find",
            Some("Ls" | "ls") => "ls",
            _ => {
                return Err(format!(
                    "tool {tool:?} has no verified read-only Pi mapping"
                ));
            },
        };
        if !selected.contains(&native) {
            selected.push(native);
        }
    }
    if !selected.is_empty() && !selected.contains(&"read") {
        return Err(
            "a nonempty Pi tool allowlist must include Read because lazy skill loading can add it"
                .to_owned(),
        );
    }
    Ok(Some(selected))
}

struct AgentTools;

impl FieldTransformSet for AgentTools {
    fn transform(
        &self,
        _host_id: &str,
        _kind: ArtifactKind,
        field: &str,
        current: Option<Value>,
        artifact: &Artifact,
    ) -> Option<Value> {
        // Validation reports unsupported tools before rendering. Keep this seam closed if called alone.
        let tools = closed_tools(artifact).unwrap_or_else(|_| Some(Vec::new()))?;
        match field {
            "tools" => Some(Value::String(tools.join(", "))),
            "extensions" | "subagentOnlyExtensions" => Some(Value::String(String::new())),
            _ => current,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Artifact, ArtifactKind, OverrideView, Pi, Target, WeftError};
    use weaft_core::pipeline::map::map_fields;
    use weaft_core::pipeline::resolve::{Scope, resolve};

    fn subagent(fields: &str) -> Artifact {
        Artifact {
            kind: ArtifactKind::Subagent,
            frontmatter: yaml_serde::from_str(&format!(
                "name: reviewer\ndescription: Reviews files.\n{fields}"
            ))
            .expect("valid fixture fields"),
            body: "Review files.".to_owned(),
            source_path: "reviewer.md".into(),
        }
    }

    #[test]
    fn nonempty_allowlist_without_read_is_rejected_before_lazy_loading_can_widen_it() {
        let error = Pi::new(true)
            .validate_artifact(&subagent("tools: [Grep, Ls]"), &OverrideView::empty())
            .expect_err("the pinned Pi extension can add read to a nonempty allowlist");
        assert!(matches!(
            error,
            WeftError::SubagentRestriction { host: "pi", .. }
        ));
        assert!(error.to_string().contains("must include Read"));
    }

    #[test]
    fn omitted_and_empty_tools_frame_differently_for_the_pinned_parser() {
        let target = Pi::new(true);
        for (fields, expected) in [("", false), ("tools: []", true)] {
            let agent = subagent(fields);
            target
                .validate_artifact(&agent, &OverrideView::empty())
                .expect("supported tool selection");
            let resolved = resolve(&agent, target.capabilities(), Scope::Project);
            let mapped = map_fields(
                &resolved,
                &agent,
                &OverrideView::empty(),
                target.field_transforms(),
            );
            let framed = target.frame_artifact(&resolved, mapped, &agent.body);
            for key in ["tools", "extensions", "subagentOnlyExtensions"] {
                let empty = framed.lines().any(|line| {
                    line.split_once(": ").is_some_and(|(field, value)| {
                        field == key && matches!(value, "''" | "\"\"")
                    })
                });
                assert_eq!(empty, expected, "{key}: {framed}");
            }
        }
    }
}

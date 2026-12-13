//! Antigravity workspace customizations.

use serde_yaml_ng::Value;
use weaft_core::diag::WeftError;
use weaft_core::ir::Artifact;
use weaft_core::pipeline::map::FieldTransformSet;
use weaft_hosts::capability::{self, HostCapabilities};
use weaft_hosts::kind::ArtifactKind;

use crate::{Target, reject_agent_overrides};

pub struct Antigravity;

impl Target for Antigravity {
    fn id(&self) -> &'static str {
        capability::ANTIGRAVITY.id
    }

    fn capabilities(&self) -> &'static HostCapabilities {
        &capability::ANTIGRAVITY
    }

    fn validate_artifact(&self, artifact: &Artifact) -> Result<(), WeftError> {
        if artifact.kind != ArtifactKind::Subagent {
            return Ok(());
        }
        reject_agent_overrides(self.id(), artifact)?;
        let fields = &artifact.frontmatter.fields;
        if fields.contains_key("tools") || fields.get("readonly") == Some(&Value::Bool(true)) {
            return Err(WeftError::SubagentRestriction {
                host: self.id(),
                artifact: artifact.frontmatter.name.clone(),
                reason: "restricted tools require verified Antigravity workspace enforcement"
                    .to_owned(),
            });
        }
        Ok(())
    }

    fn field_transforms(&self) -> &'static dyn FieldTransformSet {
        &RoleFlags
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

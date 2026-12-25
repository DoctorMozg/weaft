use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Supported target ids plus per-target override blocks: any other key (`claude-code:`,
/// `cursor:`) is captured verbatim into `overrides` for the target backend.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Targets {
    #[serde(default)]
    pub supported: Vec<String>,
    #[serde(flatten)]
    pub overrides: BTreeMap<String, yaml_serde::Value>,
}

impl Targets {
    /// Fetch the raw override block for a given target id, if present.
    pub fn override_for(&self, target_id: &str) -> Option<&yaml_serde::Value> {
        self.overrides.get(target_id)
    }

    /// Resolve a registered host using the project profile, when one is declared.
    pub fn host(&self, id: &str) -> Option<&'static weaft_hosts::capability::HostCapabilities> {
        use weaft_hosts::capability::{self, PI_SUBAGENTS, PI_SUBAGENTS_VERSION};

        if id == "pi"
            && self
                .override_for(id)
                .and_then(|options| options.get("subagents"))
                .and_then(yaml_serde::Value::as_str)
                == Some(PI_SUBAGENTS_VERSION)
        {
            return Some(&PI_SUBAGENTS);
        }
        capability::by_id(id)
    }

    /// Does this list allow `target_id`? An empty list allows every target; which ones a project
    /// builds by default is up to the lint pass.
    pub fn supports(&self, target_id: &str) -> bool {
        self.supported.is_empty() || self.supported.iter().any(|t| t == target_id)
    }
}

pub(super) fn deserialize_project_targets<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Targets, D::Error> {
    // Treat Pi as a named field so Serde rejects repeated profile declarations.
    #[derive(Deserialize)]
    struct ProjectTargets {
        #[serde(default)]
        supported: Vec<String>,
        #[serde(default, deserialize_with = "deserialize_pi_options")]
        pi: Option<yaml_serde::Value>,
        #[serde(flatten)]
        overrides: BTreeMap<String, yaml_serde::Value>,
    }
    let ProjectTargets {
        supported,
        pi,
        mut overrides,
    } = ProjectTargets::deserialize(d)?;
    if let Some(pi) = pi {
        overrides.insert("pi".to_owned(), pi);
    }
    Ok(Targets {
        supported,
        overrides,
    })
}

fn deserialize_pi_options<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<yaml_serde::Value>, D::Error> {
    use serde::de::Error as _;
    use weaft_hosts::capability::PI_SUBAGENTS_VERSION;

    let pi = yaml_serde::Value::deserialize(d)?;
    let options = pi.as_mapping().ok_or_else(|| {
        D::Error::custom("targets.pi expects a map with an optional subagents profile")
    })?;
    for (key, value) in options {
        if key.as_str() != Some("subagents") {
            return Err(D::Error::custom(format!(
                "unknown targets.pi option {key:?}"
            )));
        }
        if value.as_str() != Some(PI_SUBAGENTS_VERSION) {
            return Err(D::Error::custom(format!(
                "targets.pi.subagents expects `{PI_SUBAGENTS_VERSION}`, got {value:?}"
            )));
        }
    }
    Ok(Some(pi))
}

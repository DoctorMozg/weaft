//! Resolve opt-in model profiles for a subagent's selected host.

use crate::dispatch::{RolePin, RolePins};
use crate::ir::{Artifact, ProjectInfo};
use crate::overrides::OverrideView;
use crate::pipeline::map::{MappedFields, NoTransforms, map_fields};
use crate::pipeline::resolve::{Scope, resolve as resolve_placement};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::model_aliases::{self, MappedValue};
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
    fn label(self) -> &'static str {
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

/// Metadata selected for compilation. Runtime availability is checked at dispatch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Profile {
    pub tier: String,
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl Profile {
    /// Apply the resolved selection to the mapped native metadata.
    pub fn apply(&self, fields: &mut MappedFields, host: &HostCapabilities) {
        fn set(fields: &mut MappedFields, key: &str, value: Option<&str>) {
            let Some(value) = value else {
                fields.retain(|(name, _)| name != key);
                return;
            };
            let value = Value::String(value.to_owned());
            if let Some((_, current)) = fields.iter_mut().find(|(name, _)| name == key) {
                *current = value;
            } else {
                fields.push((key.into(), value));
            }
        }

        set(fields, "model", self.model.as_deref());
        if let Some(key) = effort_field(host.id) {
            set(fields, key, self.effort.as_deref());
        }
    }

    /// Supply the selected launch fields to a reference-role dispatch call.
    pub fn apply_pins(&self, pins: &mut RolePins, host: &HostCapabilities, view: &OverrideView) {
        let pin = |key: &str, value: Option<&str>| {
            let value = value?;
            let authored = view
                .leaf(key)
                .filter(|leaf| leaf.value.as_str() == Some(value))
                .cloned();
            Some(RolePin {
                value: value.to_owned(),
                authored,
            })
        };
        pins.flagship = self.tier == "flagship";
        pins.model = pin("model", self.model.as_deref());
        pins.effort = effort_field(host.id).and_then(|key| pin(key, self.effort.as_deref()));
    }
}

pub(crate) const PROFILE_FIELDS: [&str; 2] = ["model_tier", "reasoning_effort"];

/// Whether the subagent author requested portable profile resolution.
pub fn opted_in(artifact: &Artifact) -> bool {
    artifact.kind == ArtifactKind::Subagent
        && PROFILE_FIELDS.iter().any(|key| {
            artifact
                .frontmatter
                .fields
                .get(*key)
                .is_some_and(|value| !value.is_null())
        })
}

/// Resolve an opted-in subagent profile using the effective project's exact host mapping.
///
/// Native overrides and role fields take precedence independently for model and effort.
pub fn resolve(
    artifact: &Artifact,
    info: &ProjectInfo,
    host: &HostCapabilities,
    view: &OverrideView,
) -> Result<Option<Profile>, String> {
    let fields = &artifact.frontmatter.fields;
    if !opted_in(artifact) {
        return Ok(None);
    }

    let host_id = host.id;
    let error = |message: &str| {
        format!(
            "model profile for subagent `{}` on {host_id}: {message}",
            artifact.frontmatter.name
        )
    };
    let tier = match fields.get("model_tier").filter(|value| !value.is_null()) {
        Some(value) => Some(
            yaml_serde::from_value::<ModelTier>(value.clone())
                .map_err(|err| error(&format!("invalid model_tier: {err}")))?,
        ),
        None => None,
    };
    let selection = tier
        .and_then(|tier| info.model_profiles.get(&tier))
        .and_then(|hosts| hosts.get(host_id));
    let request = ProfileRequest {
        artifact,
        host: host_id,
        tier,
        selection,
        view,
    };
    let model = resolve_model(&request, info).map_err(|message| error(&message))?;
    let effort = resolve_effort(&request).map_err(|message| error(&message))?;
    Ok(Some(Profile {
        tier: tier
            .map_or_else(|| native_tier(info, host_id, model), ModelTier::label)
            .into(),
        model: model.map(str::to_owned),
        effort: effort.map(str::to_owned),
    }))
}

/// Describe an addressed role, including any pin emitted through legacy field mappings.
pub fn for_reference(
    artifact: &Artifact,
    info: &ProjectInfo,
    host: &HostCapabilities,
    scope: Scope<'_>,
    view: &OverrideView,
) -> Result<Profile, String> {
    if artifact.kind != ArtifactKind::Subagent {
        return Err(format!(
            "model profiles require a subagent, but `{}` is a {}",
            artifact.frontmatter.name,
            artifact.kind.as_str()
        ));
    }
    if let Some(profile) = resolve(artifact, info, host, view)? {
        return Ok(profile);
    }
    let placement = resolve_placement(artifact, host, scope);
    let fields = map_fields(&placement, artifact, view, &NoTransforms);
    let value = |key: &str| {
        fields.iter().find_map(
            |(name, value)| {
                if name == key { value.as_str() } else { None }
            },
        )
    };
    let model = value("model").filter(|model| {
        host.id != "opencode"
            || placement.placement != crate::pipeline::resolve::Placement::Inline
            || valid_model(host.id, model)
    });
    let effort = effort_field(host.id).and_then(value);
    Ok(Profile {
        tier: native_tier(info, host.id, model).into(),
        model: model.map(str::to_owned),
        effort: effort.map(str::to_owned),
    })
}

pub(crate) fn native_tier(info: &ProjectInfo, host: &str, model: Option<&str>) -> &'static str {
    let Some(model) = model.filter(|model| *model != "inherit") else {
        return "inherit";
    };
    let flagship = info
        .model_profiles
        .get(&ModelTier::Flagship)
        .and_then(|hosts| hosts.get(host))
        .and_then(|entry| entry.model.as_deref());
    if flagship == Some(model) || (host == "claude-code" && model == "fable") {
        "flagship"
    } else {
        "native"
    }
}

struct ProfileRequest<'a> {
    artifact: &'a Artifact,
    host: &'a str,
    tier: Option<ModelTier>,
    selection: Option<&'a ModelSelection>,
    view: &'a OverrideView,
}

impl<'a> ProfileRequest<'a> {
    fn native(&self, key: &str) -> Option<&'a Value> {
        self.view.get(key)
    }
}

fn resolve_model<'a>(
    request: &ProfileRequest<'a>,
    info: &ProjectInfo,
) -> Result<Option<&'a str>, String> {
    let host_id = request.host;
    let native_model = string(request.native("model"), "native model")?;
    let role_model =
        if request.tier.is_some() || matches!(host_id, "claude-code" | "cursor" | "opencode") {
            string(request.artifact.frontmatter.fields.get("model"), "model")?
        } else {
            None
        };
    let mapped_model = request.selection.and_then(|entry| entry.model.as_deref());
    let mut model = native_model.or(role_model).or(mapped_model);
    match request.tier {
        Some(ModelTier::Inherit) => {
            if [native_model, role_model, mapped_model]
                .into_iter()
                .flatten()
                .any(|model| model != "inherit")
            {
                return Err("model_tier inherit conflicts with a model pin".into());
            }
            model = matches!(host_id, "claude-code" | "antigravity").then_some("inherit");
        },
        Some(tier) if model == Some("inherit") => {
            return Err(format!("model_tier {} cannot select inherit", tier.label()));
        },
        Some(tier) if model.is_none() => {
            return Err(format!("no model mapping for tier `{}`", tier.label()));
        },
        _ => {},
    }
    if let Some(model) = model {
        if request.tier.is_some_and(|tier| tier != ModelTier::Flagship)
            && native_tier(info, host_id, Some(model)) == "flagship"
        {
            return Err("this model requires an explicit flagship tier".into());
        }
        if !valid_model(host_id, model) {
            return Err(format!(
                "model `{model}` has no supported native representation"
            ));
        }
    }

    Ok(model)
}

fn resolve_effort<'a>(request: &ProfileRequest<'a>) -> Result<Option<&'a str>, String> {
    let native_effort = effort_field(request.host).and_then(|key| request.native(key));
    let native_effort = string(native_effort, "native reasoning effort")?;
    let role_effort = string(
        request.artifact.frontmatter.fields.get("reasoning_effort"),
        "reasoning_effort",
    )?;
    let legacy_effort = if request.host == "claude-code" {
        string(request.artifact.frontmatter.fields.get("effort"), "effort")?
    } else {
        None
    };
    let effort = native_effort.or(role_effort).or(legacy_effort).or_else(|| {
        request
            .selection
            .and_then(|entry| entry.reasoning_effort.as_deref())
    });
    if let Some(effort) = effort.filter(|effort| !valid_effort(request.host, effort)) {
        return Err(format!(
            "reasoning effort `{effort}` has no supported native representation"
        ));
    }

    Ok(effort)
}

fn string<'a>(value: Option<&'a Value>, name: &str) -> Result<Option<&'a str>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if !text.is_empty() && text.trim() == text => Ok(Some(text)),
        Some(_) => Err(format!(
            "{name} must be a nonempty string without surrounding whitespace"
        )),
    }
}

fn effort_field(host: &str) -> Option<&'static str> {
    match host {
        "claude-code" => Some("effort"),
        "codex" => Some("model_reasoning_effort"),
        _ => None,
    }
}

fn valid_effort(host: &str, effort: &str) -> bool {
    match host {
        "claude-code" => matches!(effort, "low" | "medium" | "high" | "xhigh" | "max"),
        "codex" => matches!(
            model_aliases::lookup_override(
                host,
                ArtifactKind::Subagent,
                "model_reasoning_effort",
                Some(effort),
            ),
            MappedValue::Mapped(_)
        ),
        _ => false,
    }
}

fn valid_model(host: &str, model: &str) -> bool {
    if model.is_empty() || model.chars().any(char::is_whitespace) {
        return false;
    }
    match host {
        "claude-code" | "cursor" => true,
        "codex" => model != "inherit",
        "antigravity" => matches!(
            model_aliases::lookup_override(host, ArtifactKind::Subagent, "model", Some(model)),
            MappedValue::Mapped(_)
        ),
        "opencode" => model.split_once('/').is_some_and(|(provider, id)| {
            !provider.is_empty()
                && !provider.contains('#')
                && !id.is_empty()
                && id.split_once('#').is_none_or(|(id, variant)| {
                    !id.is_empty() && !variant.is_empty() && !variant.contains('#')
                })
        }),
        _ => false,
    }
}

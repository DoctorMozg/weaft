//! Resolve opt-in model profiles for a subagent's selected host.

use crate::ir::model_profiles::string;
use crate::ir::{Artifact, ModelSelection, ModelTier, ProjectInfo};
use crate::pipeline::map::{MappedFields, NoTransforms, map_fields};
use crate::pipeline::overrides::{AuthoredLeaf, OverrideView};
use crate::pipeline::resolve::{Placement, Scope, resolve as resolve_placement};
use serde::Serialize;
use weaft_hosts::capability::{EffortRules, EffortValues, HostCapabilities, ModelNames};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::model_aliases::{self, MappedValue};
use yaml_serde::Value;

#[derive(Debug, Clone)]
pub struct RolePin {
    pub value: String,
    pub authored: Option<AuthoredLeaf>,
}

#[derive(Debug, Clone)]
pub struct RolePins {
    pub flagship: bool,
    pub model: Option<RolePin>,
    pub effort: Option<RolePin>,
}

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
        if let Some(key) = effort_field(host) {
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
        pins.effort = effort_field(host).and_then(|key| pin(key, self.effort.as_deref()));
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
        host,
        tier,
        selection,
        view,
    };
    let model = resolve_model(&request, info).map_err(|message| error(&message))?;
    let effort = resolve_effort(&request).map_err(|message| error(&message))?;
    Ok(Some(Profile {
        tier: tier
            .map_or_else(|| native_tier(info, host, model), ModelTier::label)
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
    // An inline role is written by a code-plugin generator, which drops a malformed path.
    let checks_path = placement.placement == Placement::Inline
        && host
            .models
            .is_some_and(|rules| rules.names == ModelNames::ProviderPath);
    let model = value("model").filter(|model| !checks_path || valid_model(host, model));
    let effort = effort_field(host).and_then(value);
    Ok(Profile {
        tier: native_tier(info, host, model).into(),
        model: model.map(str::to_owned),
        effort: effort.map(str::to_owned),
    })
}

pub(crate) fn native_tier(
    info: &ProjectInfo,
    host: &HostCapabilities,
    model: Option<&str>,
) -> &'static str {
    let Some(model) = model.filter(|model| *model != "inherit") else {
        return "inherit";
    };
    let flagship = info
        .model_profiles
        .get(&ModelTier::Flagship)
        .and_then(|hosts| hosts.get(host.id))
        .and_then(|entry| entry.model.as_deref());
    let native_flagship = host.models.and_then(|rules| rules.flagship);
    if flagship == Some(model) || native_flagship == Some(model) {
        "flagship"
    } else {
        "native"
    }
}

struct ProfileRequest<'a> {
    artifact: &'a Artifact,
    host: &'a HostCapabilities,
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
    let host = request.host;
    let native_model = string(request.native("model"), "native model")?;
    let role_model =
        if request.tier.is_some() || host.models.is_some_and(|rules| rules.reads_role_model) {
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
            model = host
                .models
                .filter(|rules| rules.writes_inherit)
                .map(|_| "inherit");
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
            && native_tier(info, host, Some(model)) == "flagship"
        {
            return Err("this model requires an explicit flagship tier".into());
        }
        if !valid_model(host, model) {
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
    let rules = effort_rules(request.host);
    let legacy_effort = if rules.is_some_and(|rules| rules.reads_legacy_field) {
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

fn effort_rules(host: &HostCapabilities) -> Option<EffortRules> {
    host.models.and_then(|rules| rules.effort)
}

/// The host's own field for a subagent's reasoning effort.
pub(crate) fn effort_field(host: &HostCapabilities) -> Option<&'static str> {
    effort_rules(host).map(|rules| rules.field)
}

fn valid_effort(host: &HostCapabilities, effort: &str) -> bool {
    effort_rules(host).is_some_and(|rules| match rules.values {
        EffortValues::Listed(values) => values.contains(&effort),
        EffortValues::DatedTable => in_dated_table(host.id, rules.field, effort),
    })
}

fn valid_model(host: &HostCapabilities, model: &str) -> bool {
    if model.is_empty() || model.chars().any(char::is_whitespace) {
        return false;
    }
    host.models.is_some_and(|rules| match rules.names {
        ModelNames::Any => true,
        ModelNames::AnyButInherit => model != "inherit",
        ModelNames::ProviderPath => is_provider_path(model),
        ModelNames::DatedTable => in_dated_table(host.id, "model", model),
    })
}

/// A lookup passes any value through for a host without a table, so that case is rejected here.
fn in_dated_table(host: &str, field: &str, value: &str) -> bool {
    let kind = ArtifactKind::Subagent;
    model_aliases::has_policy(host, kind, field)
        && matches!(
            model_aliases::lookup_override(host, kind, field, Some(value)),
            MappedValue::Mapped(_)
        )
}

/// `provider/model` or `provider/model#variant`.
fn is_provider_path(model: &str) -> bool {
    model.split_once('/').is_some_and(|(provider, id)| {
        !provider.is_empty()
            && !provider.contains('#')
            && !id.is_empty()
            && id.split_once('#').is_none_or(|(id, variant)| {
                !id.is_empty() && !variant.is_empty() && !variant.contains('#')
            })
    })
}

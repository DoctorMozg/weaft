//! Every host's answer to a set of subagent model requests.

use super::recorded::{assert_recorded, record};
use std::path::PathBuf;
use weaft_core::ir::{Artifact, ProjectInfo};
use weaft_core::pipeline::overrides::{self, OverrideView};
use weaft_core::pipeline::resolve::Scope;
use weaft_core::profiles::{self, Profile, RolePin, RolePins};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::kind::ArtifactKind;
use yaml_serde::Value;

/// `standard` maps to a model each host's own name rules can judge, `flagship` to `top/model`.
const TIERS: &str = "\
model_profiles:
  standard: {HOST: {model: pro, reasoning_effort: medium}}
  advanced: {HOST: {model: vendor/mapped, reasoning_effort: medium}}
  flagship: {HOST: {model: top/model}}
";

/// Requests that differ in where the model and its tier come from.
const SOURCES: &[(&str, &str)] = &[
    ("nothing requested", ""),
    ("role model, no tier", "model: sonnet"),
    ("role model inherit, no tier", "model: inherit"),
    ("role model fable, no tier", "model: fable"),
    ("role model with a provider, no tier", "model: vendor/role"),
    (
        "host model, no tier",
        "targets: {HOST: {model: vendor/own}}",
    ),
    (
        "host model without a provider, no tier",
        "targets: {HOST: {model: own}}",
    ),
    (
        "effort and role model, no tier",
        "reasoning_effort: high\nmodel: sonnet",
    ),
    (
        "effort and malformed role model, no tier",
        "reasoning_effort: high\nmodel: two words",
    ),
    (
        "effort and host model inherit, no tier",
        "reasoning_effort: high\ntargets: {HOST: {model: inherit}}",
    ),
    ("role's legacy effort, no tier", "effort: xhigh"),
    (
        "host effort, no tier",
        "targets: {HOST: {effort: low, model_reasoning_effort: low}}",
    ),
    ("tier inherit", "model_tier: inherit"),
    (
        "tier inherit, role model",
        "model_tier: inherit\nmodel: sonnet",
    ),
    (
        "tier inherit, role model inherit",
        "model_tier: inherit\nmodel: inherit",
    ),
    (
        "tier inherit, host model",
        "model_tier: inherit\ntargets: {HOST: {model: vendor/own}}",
    ),
    ("tier standard from project", "model_tier: standard"),
    ("tier advanced from project", "model_tier: advanced"),
    ("tier light without mapping", "model_tier: light"),
    (
        "tier light, role model fable",
        "model_tier: light\nmodel: fable",
    ),
    (
        "tier light, project's flagship model",
        "model_tier: light\nmodel: top/model",
    ),
    ("tier flagship from project", "model_tier: flagship"),
    (
        "tier flagship, role model fable",
        "model_tier: flagship\nmodel: fable",
    ),
    (
        "tier standard, host model over role model",
        "model_tier: standard\nmodel: vendor/role\ntargets: {HOST: {model: vendor/own}}",
    ),
];

const MODELS: &[&str] = &[
    "sonnet",
    "opus",
    "haiku",
    "flash",
    "pro",
    "flash_lite",
    "inherit",
    "two words",
    "vendor/model",
    "vendor/model/more",
    "vendor/model#high",
    "vendor/",
    "/model",
    "a#b/model",
    "vendor/model#",
    "vendor/#high",
    "vendor/model#a#b",
];

const EFFORTS: &[&str] = &[
    "none",
    "minimal",
    "low",
    "medium",
    "high",
    "xhigh",
    "max",
    "persistent",
];

/// The same effort request with one source fewer each time, highest precedence first.
const EFFORT_SOURCES: &[(&str, &str)] = &[
    (
        "host, role, legacy and project effort",
        "model_tier: standard\nreasoning_effort: high\neffort: xhigh\n\
         targets: {HOST: {effort: low, model_reasoning_effort: low}}",
    ),
    (
        "role, legacy and project effort",
        "model_tier: standard\nreasoning_effort: high\neffort: xhigh",
    ),
    (
        "legacy and project effort",
        "model_tier: standard\neffort: xhigh",
    ),
    ("project effort", "model_tier: standard"),
];

struct Case {
    info: ProjectInfo,
    role: Artifact,
    host: &'static HostCapabilities,
    view: OverrideView,
}

impl Case {
    fn new(host: &'static HostCapabilities, tiers: &str, fields: &str) -> Self {
        let yaml = |text: &str| text.replace("HOST", host.id);
        let info: ProjectInfo =
            yaml_serde::from_str(&format!("name: example\nversion: 1\n{}", yaml(tiers))).unwrap();
        let role = Artifact {
            kind: ArtifactKind::Subagent,
            frontmatter: yaml_serde::from_str(&format!(
                "name: reviewer\ndescription: Review\n{}",
                yaml(fields)
            ))
            .unwrap(),
            source_path: PathBuf::from("agents/reviewer.md"),
            body: String::new(),
        };
        let values = weaft_core::params::resolve(&info.parameters, &[]).unwrap();
        let view = overrides::select(&role, host.id, &info.parameters, &values).unwrap();
        Self {
            info,
            role,
            host,
            view,
        }
    }

    fn resolve(&self) -> Result<Option<Profile>, String> {
        profiles::resolve(&self.role, &self.info, self.host, &self.view)
    }

    /// What `profile()` reports for the role when `scope` places it.
    fn referenced(&self, scope: Scope<'_>) -> String {
        describe(
            profiles::for_reference(&self.role, &self.info, self.host, scope, &self.view).map(Some),
        )
    }

    fn answer(&self) -> String {
        let resolved = describe(self.resolve());
        let project = self.referenced(Scope::Project);
        let package = self.referenced(Scope::Package {
            plugin: Some("tools"),
        });
        if resolved == project && project == package {
            return resolved;
        }
        format!("{resolved} | in project: {project} | in plugin: {package}")
    }
}

fn describe(result: Result<Option<Profile>, String>) -> String {
    match result {
        Ok(None) => "no profile".into(),
        Ok(Some(profile)) => format!(
            "{} model={} effort={}",
            profile.tier,
            profile.model.as_deref().unwrap_or("-"),
            profile.effort.as_deref().unwrap_or("-"),
        ),
        Err(error) => format!("error: {error}"),
    }
}

#[test]
fn model_sources_match_the_recorded_answers() {
    let mut table = String::from("request, then each host's tier, model and effort or its error\n");
    for (title, fields) in SOURCES {
        record(&mut table, title, |host| {
            Case::new(host, TIERS, fields).answer()
        });
    }
    assert_recorded("profile-model-sources.txt", &table);
}

#[test]
fn host_model_names_match_the_recorded_answers() {
    let mut table = String::from(
        "model, set for the host in tier light unless noted, then each host's answer\n",
    );
    for model in MODELS {
        let fields = format!("model_tier: light\ntargets: {{HOST: {{model: '{model}'}}}}");
        record(&mut table, model, |host| {
            Case::new(host, "", &fields).answer()
        });
    }
    for model in MODELS {
        let fields = format!("model: '{model}'");
        record(
            &mut table,
            &format!("role model {model}, no tier"),
            |host| Case::new(host, "", &fields).answer(),
        );
    }
    assert_recorded("profile-model-names.txt", &table);
}

#[test]
fn efforts_match_the_recorded_answers() {
    let mut table = String::from("effort request, then each host's answer\n");
    for effort in EFFORTS {
        let fields = format!("reasoning_effort: '{effort}'");
        record(&mut table, effort, |host| {
            Case::new(host, "", &fields).answer()
        });
    }
    for (title, fields) in EFFORT_SOURCES {
        record(&mut table, title, |host| {
            Case::new(host, TIERS, fields).answer()
        });
    }
    assert_recorded("profile-efforts.txt", &table);
}

#[test]
fn written_fields_and_dispatch_pins_match_the_recorded_answers() {
    let mut table = String::from("profile, then the fields and dispatch pins each host writes\n");
    let profile = |tier: &str, model: Option<&str>, effort: Option<&str>| Profile {
        tier: tier.into(),
        model: model.map(str::to_owned),
        effort: effort.map(str::to_owned),
    };
    for (title, profile) in [
        (
            "flagship with model and effort",
            profile("flagship", Some("vendor/own"), Some("low")),
        ),
        ("native without either", profile("native", None, None)),
    ] {
        record(&mut table, title, |host| written(host, &profile));
    }
    assert_recorded("profile-writes.txt", &table);
}

/// A pin traced to a value the author set for the host names that field in parentheses.
fn written(host: &'static HostCapabilities, profile: &Profile) -> String {
    let case = Case::new(
        host,
        "",
        "targets: {HOST: {model: vendor/own, effort: low, model_reasoning_effort: low}}",
    );
    let mut fields = ["model", "effort", "model_reasoning_effort"]
        .map(|key| (key.to_owned(), Value::String("old".into())))
        .to_vec();
    profile.apply(&mut fields, host);
    let fields: Vec<_> = fields
        .iter()
        .map(|(key, value)| format!("{key}={}", value.as_str().unwrap()))
        .collect();

    let mut pins = RolePins {
        flagship: false,
        model: None,
        effort: None,
    };
    profile.apply_pins(&mut pins, host, &case.view);
    let pin = |pin: &Option<RolePin>| {
        pin.as_ref().map_or_else(
            || "-".to_owned(),
            |pin| match &pin.authored {
                Some(leaf) => format!("{}({})", pin.value, leaf.key),
                None => pin.value.clone(),
            },
        )
    };
    format!(
        "{} | flagship={} model={} effort={}",
        fields.join(" "),
        pins.flagship,
        pin(&pins.model),
        pin(&pins.effort)
    )
}

//! Translate documented Claude metadata to weaft's typed source fields.

use super::selection::{ComponentKind, Selection};
use miette::{IntoDiagnostic, Result, bail};
use serde_json::{Map, Value, json};
use std::path::Path;
use weaft_core::plugin::is_kebab_name;
use weaft_hosts::capability::{CLAUDE_CODE, FieldSource};
use weaft_hosts::kind::ArtifactKind;

pub(super) type Json = Map<String, Value>;

pub(super) fn name(value: &str) -> Option<String> {
    if is_kebab_name(value) {
        return Some(value.to_owned());
    }
    let parts = value.split(|c: char| !c.is_ascii_alphanumeric());
    let normalized = parts
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();
    is_kebab_name(&normalized).then_some(normalized)
}

pub(super) struct Prose {
    pub destination: String,
    pub bytes: Vec<u8>,
    pub omissions: Vec<String>,
}

pub(super) fn prose(path: &Path, kind: ComponentKind, source: &str) -> Result<Prose> {
    let fallback = if matches!(kind, ComponentKind::Skill) {
        path.parent().and_then(Path::file_name)
    } else {
        path.file_stem()
    }
    .and_then(|name| name.to_str())
    .unwrap_or_default();
    let (header, body) = weaft_core::parse::markdown_header::<Json>(path, source)?;
    let mut input = header.unwrap_or_default();
    let authored = input.remove("name");
    let upstream = if matches!(kind, ComponentKind::Command) {
        fallback
    } else {
        authored
            .as_ref()
            .and_then(Value::as_str)
            .unwrap_or(fallback)
    };
    let Some(id) = name(upstream) else {
        bail!("cannot derive a portable name for {}", path.display());
    };
    let kind = match kind {
        ComponentKind::Skill => ArtifactKind::Skill,
        ComponentKind::Command => ArtifactKind::Command,
        ComponentKind::Agent => ArtifactKind::Subagent,
        ComponentKind::Workflow => unreachable!("workflows are copied as bytes"),
    };
    let destination = match kind {
        ArtifactKind::Skill => format!("skills/{id}/SKILL.md"),
        ArtifactKind::Command => format!("commands/{id}.md"),
        ArtifactKind::Subagent => format!("agents/{id}.md"),
        _ => unreachable!("only prose plugin components are moved here"),
    };
    let mut omissions = Vec::new();
    if id != upstream {
        omissions.push(format!("component name changed from {upstream} to {id}"));
    }
    let mut metadata = json!({"name": id}).as_object().expect("object").clone();
    let description = input.remove("description");
    if description.as_ref().and_then(Value::as_str).is_none() && kind != ArtifactKind::Command {
        omissions.push("description was missing; review generated source metadata".into());
    }
    if let Some(description) = description.filter(Value::is_string) {
        metadata.insert("description".into(), description);
    } else if kind != ArtifactKind::Command {
        metadata.insert("description".into(), json!(format!("Imported {upstream}.")));
    }
    map_fields(&mut metadata, input, kind, &mut omissions);
    let header = serde_json::to_string_pretty(&metadata).into_diagnostic()?;
    Ok(Prose {
        destination,
        bytes: format!("---\n{header}\n---\n{body}").into_bytes(),
        omissions,
    })
}

fn map_fields(metadata: &mut Json, input: Json, kind: ArtifactKind, omissions: &mut Vec<String>) {
    let native_fields = CLAUDE_CODE.kinds.get(kind).field_map.0;
    let mut claude = Json::new();
    for (key, mut value) in input {
        let rule = native_fields
            .iter()
            .find(|rule| rule.emitted == Some(key.as_str()));
        match rule.map(|rule| rule.canonical) {
            Some(FieldSource::TargetOverride(_)) if is_guard(&key) => {
                metadata.insert(key, value);
            },
            Some(FieldSource::TargetOverride(target)) => {
                claude.insert(target.into(), value);
            },
            Some(FieldSource::TopLevel(canonical)) => {
                if kind == ArtifactKind::Subagent && canonical == "tools" {
                    if let Some(tools) = value.as_str() {
                        value = json!(tool_list(tools));
                    }
                }
                metadata.insert(canonical.into(), value);
            },
            Some(FieldSource::TopLevelFlag { key, .. }) if value.is_boolean() => {
                metadata.insert(key.into(), value);
            },
            _ => omissions.push(format!("no verified frontmatter mapping for {key}")),
        }
    }
    if !claude.is_empty() {
        metadata.insert("targets".into(), json!({"claude-code": claude}));
    }
}

fn is_guard(key: &str) -> bool {
    matches!(
        key,
        "disable-model-invocation"
            | "user-invocable"
            | "disallowed-tools"
            | "disallowedTools"
            | "paths"
            | "hooks"
            | "context"
            | "agent"
            | "permissionMode"
    )
}

fn tool_list(text: &str) -> Vec<&str> {
    let mut depth: usize = 0;
    text.split(|ch| match ch {
        '(' => {
            depth += 1;
            false
        },
        ')' => {
            depth = depth.saturating_sub(1);
            false
        },
        ',' => depth == 0,
        _ => false,
    })
    .map(str::trim)
    .filter(|tool| !tool.is_empty())
    .collect()
}

pub(super) fn plugin_metadata(selection: &Selection) -> (Json, Vec<String>) {
    let mut out = Json::new();
    let mut omissions = Vec::new();
    for (key, value) in selection
        .authored_manifest
        .as_ref()
        .unwrap_or(&selection.manifest)
    {
        match key.as_str() {
            "name" | "skills" | "commands" | "agents" | "workflows" | "hooks" | "mcpServers"
            | "userConfig" | "types" => {},
            "displayName" | "documentationUrl" | "supportUrl" | "privacyPolicyUrl"
            | "termsOfServiceUrl" => {
                let mapped = match key.as_str() {
                    "displayName" => "display_name",
                    "documentationUrl" => "documentation_url",
                    "supportUrl" => "support_url",
                    "privacyPolicyUrl" => "privacy_policy_url",
                    _ => "terms_of_service_url",
                };
                out.insert(mapped.into(), value.clone());
            },
            "version" | "description" | "author" | "license" | "repository" | "homepage"
            | "keywords" | "dependencies" | "category" => {
                out.insert(key.clone(), value.clone());
            },
            _ => omissions.push(format!("no verified plugin manifest mapping for {key}")),
        }
    }
    if !out.contains_key("version") {
        if let Some(version) = selection.manifest.get("version") {
            out.insert("version".into(), version.clone());
        }
    }
    if let Some(entry) = &selection.marketplace_entry {
        let listing = listing_fields(entry);
        if !listing.is_empty() {
            out.insert("marketplace_entry".into(), Value::Object(listing));
        }
    }
    (out, omissions)
}

fn listing_fields(input: &Json) -> Json {
    input
        .iter()
        .filter_map(|(key, value)| {
            let mapped = match key.as_str() {
                "description" | "category" | "author" | "homepage" | "repository" | "license"
                | "keywords" | "tags" | "strict" => key.as_str(),
                "displayName" => "display_name",
                "defaultEnabled" => "default_enabled",
                _ => return None,
            };
            Some((mapped.into(), value.clone()))
        })
        .collect()
}

pub(super) fn secret_path(value: &Value, at: &str) -> Option<String> {
    match value {
        Value::Object(fields) => fields.iter().find_map(|(key, child)| {
            let path = format!("{at}.{key}");
            let url_credentials =
                key.eq_ignore_ascii_case("url") && child.as_str().is_some_and(url_credentials);
            if url_credentials
                || (sensitive_field(key)
                    && child
                        .as_str()
                        .is_some_and(|text| !text.is_empty() && !runtime_ref(text)))
            {
                Some(path)
            } else {
                secret_path(child, &path)
            }
        }),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .find_map(|(index, child)| secret_path(child, &format!("{at}[{index}]"))),
        _ => None,
    }
}

pub(super) fn sensitive_field(key: &str) -> bool {
    let lower = key.to_ascii_lowercase().replace('-', "_");
    [
        "token",
        "secret",
        "password",
        "authorization",
        "api_key",
        "apikey",
        "cookie",
        "credential",
        "private_key",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

fn url_credentials(url: &str) -> bool {
    let userinfo = url
        .split_once("://")
        .and_then(|(_, rest)| rest.split(['/', '?', '#']).next())
        .is_some_and(|authority| authority.contains('@'));
    let query = url.split_once('?').is_some_and(|(_, query)| {
        query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .any(|(key, value)| sensitive_field(key) && !value.is_empty() && !runtime_ref(value))
    });
    userinfo || query
}

pub(super) fn runtime_ref(value: &str) -> bool {
    let value = value.strip_prefix("Bearer ").unwrap_or(value);
    value
        .strip_prefix("${")
        .and_then(|value| value.strip_suffix('}'))
        .is_some_and(|key| {
            !key.is_empty()
                && key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.".contains(&b))
        })
}

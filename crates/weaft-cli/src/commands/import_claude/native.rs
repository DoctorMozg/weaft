//! Stage native registrations and flag runtime inputs that need author review.

use super::mapping::{self, Json};
use super::plan::{json_bytes, read};
use super::report::Entry;
use super::selection::{Document, Selection};
use crate::paths::filesystem_member_path;
use miette::{IntoDiagnostic, Result, bail};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use weaft_core::plugin::declared_files::{overlaps, relative_file_path, reserved_paths};
use weaft_hosts::capability::CLAUDE_CODE;

#[derive(Default)]
pub(super) struct Native {
    pub metadata: Json,
    pub hooks: Vec<Hook>,
    pub accounted: Vec<Entry>,
    pub issues: Vec<String>,
}

pub(super) struct Hook {
    pub source: Option<PathBuf>,
    pub host: &'static str,
    pub from: String,
    pub destination: String,
    pub bytes: Vec<u8>,
}

pub(super) fn collect(
    root: &Path,
    selected: &Selection,
    codex_hooks: Option<&Path>,
    codex_mcp: bool,
    targets: &[String],
) -> Result<Native> {
    let mut native = Native::default();
    if (codex_hooks.is_some() || codex_mcp) && !targets.iter().any(|target| target == "codex") {
        bail!("Codex runtime selections require --target codex");
    }
    for (index, document) in selected.hooks.iter().enumerate() {
        if let Some(hook) = hook(root, "claude-code", document, index, &mut native.issues)? {
            native.hooks.push(hook);
        }
    }
    for path in &selected.materialized_hook_sources {
        native.accounted.push(Entry::mapped(
            path,
            Path::new("hooks"),
            "merged-hook-source",
            &["claude-code"],
        ));
    }
    if let Some(path) = codex_hooks {
        let path = relative_file_path(&filesystem_member_path(path))
            .map_err(|reason| miette::miette!("--codex-hooks: {reason}"))?
            .to_owned();
        let bytes = read(root, &path)?;
        let value = serde_json::from_slice(&bytes).into_diagnostic()?;
        let document = Document {
            path: Some(path),
            value,
        };
        if let Some(hook) = hook(root, "codex", &document, 0, &mut native.issues)? {
            native.hooks.push(hook);
        }
    }
    if !native.hooks.is_empty() {
        let mut hosts: std::collections::BTreeMap<&str, Vec<Value>> = Default::default();
        for hook in &native.hooks {
            hosts
                .entry(hook.host)
                .or_default()
                .push(json!({"from": hook.from, "path": hook.destination}));
        }
        native.metadata.insert("native_hooks".into(), json!(hosts));
    }
    runtime_metadata(&mut native, selected, codex_mcp);
    Ok(native)
}

fn hook(
    root: &Path,
    host: &'static str,
    document: &Document,
    index: usize,
    issues: &mut Vec<String>,
) -> Result<Option<Hook>> {
    let mut value = document.value.clone();
    if host == "claude-code" {
        omit_foreign_powershell(&mut value, issues);
    }
    if value
        .get("hooks")
        .and_then(Value::as_object)
        .is_none_or(serde_json::Map::is_empty)
    {
        return Ok(None);
    }
    if let Some(field) = mapping::secret_path(&value, "hooks") {
        issues.push(format!(
            "{host}: omitted hook with a credential in {field}; use a runtime reference"
        ));
        return Ok(None);
    }
    let from = format!("native/{host}/imported-{index}.json");
    let destination = if host == "codex" {
        "hooks/hooks.json".into()
    } else if let Some(path) = &document.path {
        let path = filesystem_member_path(path);
        if Path::new(&path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            && !reserved_non_hook(&path)
        {
            path
        } else {
            format!("hooks/imported-{index}.json")
        }
    } else {
        format!("hooks/imported-{index}.json")
    };
    let unchanged = document
        .path
        .as_deref()
        .map(|path| read(root, path))
        .transpose()?
        .filter(|bytes| serde_json::from_slice::<Value>(bytes).is_ok_and(|parsed| parsed == value));
    let bytes = if let Some(bytes) = unchanged {
        bytes
    } else {
        json_bytes(&value)?
    };
    Ok(Some(Hook {
        source: document.path.clone(),
        host,
        from,
        destination,
        bytes,
    }))
}

fn omit_foreign_powershell(value: &mut Value, issues: &mut Vec<String>) {
    let Some(events) = value.get_mut("hooks").and_then(Value::as_object_mut) else {
        return;
    };
    for (event, matchers) in events {
        let groups = matchers.as_array_mut().into_iter().flatten();
        for group in groups {
            let hooks = group
                .get_mut("hooks")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten();
            for hook in hooks.filter_map(Value::as_object_mut) {
                if hook.remove("powershell").is_some() {
                    issues.push(format!(
                        "Claude hook {event}: omitted the Copilot-specific powershell field"
                    ));
                }
            }
        }
    }
}

fn reserved_non_hook(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    reserved_paths(&CLAUDE_CODE).any(|reserved| {
        !(reserved == "hooks" || reserved == "hooks/hooks.json")
            && overlaps(&path, &reserved.to_ascii_lowercase())
    })
}

fn runtime_metadata(native: &mut Native, selection: &Selection, codex_mcp: bool) {
    let mut servers = Json::new();
    for document in &selection.mcp {
        if let Some(map) = document.value.as_object() {
            servers.extend(map.clone());
        }
        if let Some(path) = &document.path {
            native.accounted.push(Entry::mapped(
                path,
                Path::new(".mcp.json"),
                "mcp-source",
                &["claude-code"],
            ));
        }
    }
    servers.retain(|server, value| {
        if let Some(field) = mapping::secret_path(value, &format!("mcpServers.{server}")) {
            native.issues.push(format!(
                "omitted MCP server with a credential in {field}; use a runtime reference"
            ));
            return false;
        }
        true
    });
    if !servers.is_empty() {
        native
            .metadata
            .insert("mcp_servers".into(), Value::Object(servers));
        if codex_mcp {
            native
                .metadata
                .insert("targets".into(), json!({"codex": {"mcp_servers": true}}));
        }
    }
    runtime_options(native, &selection.manifest);
}

fn runtime_options(native: &mut Native, manifest: &Json) {
    if let Some(options) = manifest.get("userConfig").and_then(Value::as_object) {
        let mut typed = Json::new();
        for (key, value) in options {
            let secret = (value.get("sensitive").and_then(Value::as_bool) == Some(true)
                || mapping::sensitive_field(key))
                && value
                    .get("default")
                    .is_some_and(|value| !value.as_str().is_some_and(mapping::runtime_ref));
            if secret {
                native.issues.push(format!("omitted literal credential in userConfig.{key}.default; use a runtime reference"));
            } else if serde_json::from_value::<weaft_core::ir::UserConfigOption>(value.clone())
                .is_ok_and(|option| option.validate(key).is_ok())
            {
                typed.insert(key.clone(), value.clone());
            } else {
                native.issues.push(format!(
                    "omitted unsupported runtime option userConfig.{key}"
                ));
            }
        }
        if !typed.is_empty() {
            native
                .metadata
                .insert("user_config".into(), Value::Object(typed));
        }
    }
}

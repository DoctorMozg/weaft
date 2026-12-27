use crate::compile::mode::{CompileMode, HostRun};
use crate::compile::output::{Companion, GateEntry};
use crate::compile::state::Built;
use crate::output::archive::inventory::{
    EntryKind, FileOrigin, portable_path_key, validate_inventory,
};
use crate::paths::{claude_hook_modules, filesystem_member_path};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use weaft_core::diag::Diagnostic;
use weaft_core::ir::{NativeHookDecl, Plugin, Unit, package_root};
use weaft_core::pipeline::resolve::Placement;
use weaft_core::plugin::declared_files::{
    contained_file, overlaps, relative_file_path, reserved_paths,
};
use weaft_hosts::capability::HostCapabilities;
use weaft_hosts::hooks::{HookDialect, claude_handler_keys};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::{rules, sourcemap::SourceEntry};

pub(in crate::compile) fn plan_native_hooks(
    run: &HostRun<'_>,
    built: &mut Built,
    unit: Unit<'_>,
) -> bool {
    let Some(plugin) = unit.plugin else {
        return false;
    };
    let host = run.host();
    let Some(declared) = plugin.manifest.native_hooks.get(host.id) else {
        return false;
    };
    let included = run.input.filter.includes(Some(&plugin.name));
    if included {
        built.emissions.push_entry(GateEntry {
            plugin: Some(plugin.name.clone()),
            kind: ArtifactKind::Hook,
            name: "hooks".into(),
            placement: Placement::Package,
        });
    }
    let result = plan_files(run, unit, plugin, declared, included);
    match result {
        Ok(files) => {
            for file in files {
                if included {
                    built.emissions.push_package_companion(file);
                } else {
                    built.emissions.push_companion(file);
                }
            }
        },
        Err(error) if included => built.diags.push(
            Diagnostic::error(
                &rules::WLH006,
                format!("native_hooks for `{}`: {error}", host.id),
            )
            .with_host(host.id)
            .with_plugin(Some(&plugin.name)),
        ),
        Err(_) => {},
    }
    true
}

fn plan_files(
    run: &HostRun<'_>,
    unit: Unit<'_>,
    plugin: &Plugin,
    files: &[NativeHookDecl],
    included: bool,
) -> Result<Vec<Companion>, String> {
    let host = run.host();
    let dialect = match host.id {
        "claude-code" if !files.is_empty() => host.hook_dialect,
        "codex" if files.len() == 1 => host.hook_dialect,
        "claude-code" | "codex" => {
            return Err("Claude requires a nonempty list and Codex exactly one file".into());
        },
        _ => return Err("this host has no verified native hook package layout".into()),
    }
    .expect("native hook host has a dialect");
    let mut seen = BTreeSet::new();
    for (index, file) in files.iter().enumerate() {
        validate_destination(host, &file.path)?;
        let key = portable_path_key(&file.path);
        if dialect.native_source && file.path == "hooks/hooks.json" && index != 0 {
            return Err(
                "Claude discovers hooks/hooks.json first; declare it before explicit files".into(),
            );
        }
        if let Some(other) = plugin
            .root_files
            .declared
            .iter()
            .find(|entry| overlaps(&key, &portable_path_key(&entry.path)))
        {
            return Err(format!(
                "destination `{}` conflicts with package_files path `{}`",
                file.path, other.path
            ));
        }
        if !seen.insert(key) {
            return Err(format!("destination `{}` is declared twice", file.path));
        }
    }
    validate_inventory(
        files
            .iter()
            .map(|file| (Path::new(&file.path), EntryKind::File)),
    )
    .map_err(|error| error.to_string())?;
    let with_bytes = included && run.mode != CompileMode::Tokens;
    files
        .iter()
        .map(|decl| plan_file(unit, plugin, decl, dialect, (included, with_bytes)))
        .collect()
}

fn validate_destination(host: &HostCapabilities, text: &str) -> Result<(), String> {
    relative_file_path(text)?;
    let key = portable_path_key(text);
    if let Some(path) = reserved_paths(host).find(|path| {
        let reserved = portable_path_key(path);
        reserved != "hooks" && reserved != "hooks/hooks.json" && overlaps(&reserved, &key)
    }) {
        return Err(format!(
            "destination `{text}` overlaps reserved path `{path}`"
        ));
    }
    if !json_extension(Path::new(text))
        || (overlaps(&key, "hooks/hooks.json") && text != "hooks/hooks.json")
    {
        return Err(format!(
            "destination `{text}` must be a JSON path with its native spelling"
        ));
    }
    Ok(())
}

fn plan_file(
    unit: Unit<'_>,
    plugin: &Plugin,
    decl: &NativeHookDecl,
    dialect: &HookDialect,
    (included, with_bytes): (bool, bool),
) -> Result<Companion, String> {
    let from = relative_file_path(&decl.from)?;
    if !from.starts_with("native") || !json_extension(from) {
        return Err(format!(
            "source `{}` must be a JSON file below native/",
            decl.from
        ));
    }
    let source = plugin.dir.join(from);
    let bytes = with_bytes
        .then(|| {
            let input = contained_file(&plugin.dir, from)?;
            let bytes = input.read_bytes().map_err(|error| error.to_string())?;
            validate_hooks(&bytes, dialect, decl, plugin)
                .map_err(|error| format!("`{}`: {error}", decl.from))?;
            Ok::<_, String>(bytes)
        })
        .transpose()?;
    Ok(Companion {
        path: package_root(&plugin.name).join(&decl.path),
        plugin: Some(plugin.name.clone()),
        source: SourceEntry {
            artifact: plugin.name.clone(),
            kind: "native-hook".into(),
            source_path: filesystem_member_path(
                source
                    .strip_prefix(&unit.project.root)
                    .expect("project source"),
            ),
        },
        bytes,
        stream_source: None,
        mode: 0o644,
        budget: None,
        icon: false,
        origin: FileOrigin::Local,
        reserved: !included,
    })
}

fn json_extension(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "json")
}

fn validate_hooks(
    bytes: &[u8],
    dialect: &HookDialect,
    decl: &NativeHookDecl,
    plugin: &Plugin,
) -> Result<(), String> {
    let root: Value = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    let fields = root.as_object().ok_or("expected a hook document object")?;
    if let Some(key) = fields.keys().find(|key| {
        !(matches!(key.as_str(), "description" | "hooks")
            || dialect.native_source && key.as_str() == "modules")
    }) {
        return Err(format!("unsupported hook document field `{key}`"));
    }
    let modules = root.get("modules");
    if let Some(modules) = modules {
        for path in claude_hook_modules(Path::new(&decl.path), modules)? {
            if !plugin.root_files.declared.iter().any(|file| {
                Path::new(&file.path) == path
                    && file.skill_owner.is_none()
                    && file.targets.iter().any(|host| host == "claude-code")
            }) {
                return Err(format!(
                    "module `{}` must name a Claude package_files entry",
                    path.display()
                ));
            }
        }
    }
    let events = match root.get("hooks") {
        Some(Value::Object(events)) if !events.is_empty() || modules.is_some() => events,
        None if modules.is_some() => return Ok(()),
        _ => return Err("expected a nonempty top-level hooks object or Claude modules".into()),
    };
    for (name, groups) in events {
        if dialect.event(name).is_none() {
            return Err(format!("unverified hook event `{name}`"));
        }
        let groups = groups
            .as_array()
            .filter(|groups| !groups.is_empty())
            .ok_or_else(|| format!("event `{name}` requires a nonempty matcher list"))?;
        for group in groups {
            if group
                .get("matcher")
                .is_some_and(|matcher| !matcher.is_string())
            {
                return Err(format!("event `{name}` has a non-string matcher"));
            }
            let handlers = group
                .get("hooks")
                .and_then(Value::as_array)
                .filter(|handlers| !handlers.is_empty())
                .ok_or_else(|| format!("event `{name}` requires a nonempty handler list"))?;
            for handler in handlers {
                validate_handler(handler, dialect)
                    .map_err(|error| format!("event `{name}`: {error}"))?;
            }
        }
    }
    Ok(())
}

fn validate_handler(handler: &Value, dialect: &HookDialect) -> Result<(), String> {
    let handler = handler
        .as_object()
        .ok_or("expected a hook handler object")?;
    let kind = handler
        .get("type")
        .and_then(Value::as_str)
        .ok_or("expected a handler type")?;
    let valid_keys = if dialect.native_source {
        claude_handler_keys(kind)
    } else {
        dialect
            .handler_types
            .contains(&kind)
            .then_some(dialect.handler_fields)
    }
    .ok_or_else(|| format!("unsupported handler type `{kind}`"))?;
    if let Some(key) = handler
        .keys()
        .find(|key| !valid_keys.contains(&key.as_str()))
    {
        return Err(format!("unsupported handler field `{key}`"));
    }
    let required = match kind {
        "command" => &["command"][..],
        "http" => &["url"],
        "mcp_tool" => &["server", "tool"],
        _ => &["prompt"],
    };
    for key in required {
        if handler
            .get(*key)
            .and_then(Value::as_str)
            .is_none_or(|text| text.trim().is_empty())
        {
            return Err(format!(
                "handler `{kind}` requires a nonempty `{key}` string"
            ));
        }
    }
    Ok(())
}

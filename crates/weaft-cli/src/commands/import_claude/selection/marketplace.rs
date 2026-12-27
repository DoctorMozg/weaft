use super::{Marketplace, Omission, paths};
use miette::{Result, bail, miette};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

const ENTRY_COMPONENTS: &[&str] = &[
    "commands",
    "agents",
    "skills",
    "hooks",
    "outputStyles",
    "themes",
];
const ENTRY_RUNTIME: &[&str] = &[
    "mcpServers",
    "lspServers",
    "userConfig",
    "channels",
    "workflows",
];
const DISPLAY_FIELDS: &[&str] = &[
    "displayName",
    "description",
    "author",
    "homepage",
    "repository",
    "license",
    "keywords",
    "defaultEnabled",
];

pub(super) struct Listing {
    pub(super) name: Option<String>,
    pub(super) source: String,
    pub(super) at_root: bool,
    pub(super) entry: Map<String, Value>,
}

pub(super) fn load(plugin_root: &Path, input: Marketplace<'_>) -> Result<Listing> {
    let path = paths::checked_file(input.path)?;
    let catalog = paths::object(&path)?;
    let plugins = catalog
        .get("plugins")
        .and_then(Value::as_array)
        .ok_or_else(|| miette!("marketplace `{}` must have a plugins array", path.display()))?;
    let mut matches = plugins
        .iter()
        .filter_map(Value::as_object)
        .filter(|entry| entry.get("name").and_then(Value::as_str) == Some(input.entry));
    let entry = matches.next().ok_or_else(|| {
        miette!(
            "marketplace `{}` has no entry named `{}`",
            path.display(),
            input.entry
        )
    })?;
    if matches.next().is_some() {
        bail!(
            "marketplace `{}` lists `{}` more than once",
            path.display(),
            input.entry
        );
    }
    let source = entry.get("source").and_then(Value::as_str).ok_or_else(|| {
        miette!(
            "marketplace entry `{}` needs a local relative source",
            input.entry
        )
    })?;
    let directory = path.parent().expect("checked file has a parent");
    let base = if directory.ends_with(".claude-plugin") {
        directory
            .parent()
            .expect("absolute marketplace path has a root")
    } else {
        directory
    };
    let source_path = local_source(&catalog, source, input.entry)?;
    let selected = paths::checked_dir(&base.join(&source_path))?;
    if selected != plugin_root {
        bail!(
            "marketplace entry `{}` selects `{}`, but the plugin root is `{}`",
            input.entry,
            selected.display(),
            plugin_root.display(),
        );
    }
    Ok(Listing {
        name: catalog
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_owned),
        source: source.to_owned(),
        at_root: source_path.as_os_str().is_empty(),
        entry: entry.clone(),
    })
}

fn local_source(catalog: &Map<String, Value>, source: &str, entry: &str) -> Result<PathBuf> {
    if source == "." || source.starts_with("./") {
        return paths::declared(source, "marketplace source");
    }
    if source.contains('/') {
        bail!("marketplace entry `{entry}` needs a local source starting with ./");
    }
    let prefix = catalog
        .get("metadata")
        .and_then(|value| value.get("pluginRoot"))
        .and_then(Value::as_str)
        .ok_or_else(|| miette!("bare marketplace source requires metadata.pluginRoot"))?;
    Ok(paths::relative(prefix, "metadata.pluginRoot")?
        .join(paths::relative(source, "marketplace source")?))
}

pub(super) fn check_precedence(
    source: Option<&Map<String, Value>>,
    entry: Option<&Map<String, Value>>,
    omissions: &mut Vec<Omission>,
) -> Result<()> {
    let Some(entry) = entry else {
        return Ok(());
    };
    let strict = match entry.get("strict") {
        Some(value) => value
            .as_bool()
            .ok_or_else(|| miette!("marketplace entry strict must be a boolean"))?,
        None => true,
    };
    if source.is_some() {
        let conflicts: Vec<_> = ENTRY_COMPONENTS
            .iter()
            .copied()
            .filter(|field| entry.contains_key(*field))
            .chain(has_experimental_themes(entry).then_some("experimental.themes"))
            .collect();
        if !strict && !conflicts.is_empty() {
            bail!(
                "conflicting manifests: strict=false entry declares {} alongside plugin.json",
                conflicts.join(", ")
            );
        }
        for field in ENTRY_RUNTIME
            .iter()
            .filter(|field| entry.contains_key(**field))
        {
            omissions.push(Omission::field(
                format!("marketplace.{field}"),
                "entry field has no effect when plugin.json exists",
            ));
        }
    }
    if entry.get("hooks").is_some_and(|value| !value.is_object()) {
        bail!("marketplace entry hooks must be an inline event map");
    }
    Ok(())
}

pub(super) fn has_experimental_themes(manifest: &Map<String, Value>) -> bool {
    manifest
        .get("experimental")
        .and_then(|value| value.get("themes"))
        .is_some()
}

pub(super) fn apply_metadata(
    entry: Option<&Map<String, Value>>,
    manifest: &mut Map<String, Value>,
) {
    if let Some(entry) = entry {
        for field in DISPLAY_FIELDS {
            if let Some(value) = entry.get(*field) {
                manifest.insert((*field).to_owned(), value.clone());
            }
        }
        if !manifest.contains_key("version") {
            if let Some(version) = entry.get("version") {
                manifest.insert("version".to_owned(), version.clone());
            }
        }
    }
}

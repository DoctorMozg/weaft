mod components;
mod documents;
mod marketplace;
mod paths;

use miette::{Result, bail, miette};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

const MANIFEST: &str = ".claude-plugin/plugin.json";

#[derive(Clone, Copy)]
pub(super) struct Marketplace<'a> {
    pub(super) path: &'a Path,
    pub(super) entry: &'a str,
}

#[derive(Debug)]
pub(super) struct Selection {
    pub(super) manifest: Map<String, Value>,
    pub(super) authored_manifest: Option<Map<String, Value>>,
    pub(super) marketplace_entry: Option<Map<String, Value>>,
    pub(super) marketplace_name: Option<String>,
    pub(super) marketplace_source: Option<String>,
    pub(super) components: Vec<Component>,
    pub(super) hooks: Vec<Document>,
    pub(super) materialized_hook_sources: Vec<PathBuf>,
    pub(super) mcp: Vec<Document>,
    pub(super) omissions: Vec<Omission>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ComponentKind {
    Skill,
    Command,
    Agent,
    Workflow,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Component {
    pub(super) kind: ComponentKind,
    pub(super) path: PathBuf,
}

#[derive(Debug)]
pub(super) struct Document {
    pub(super) path: Option<PathBuf>,
    pub(super) value: Value,
}

#[derive(Debug)]
pub(super) struct Omission {
    pub(super) path: Option<PathBuf>,
    pub(super) field: String,
    pub(super) reason: String,
}

impl Omission {
    fn field(field: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            path: None,
            field: field.into(),
            reason: reason.into(),
        }
    }
}

pub(super) fn select(
    plugin_root: &Path,
    marketplace: Option<Marketplace<'_>>,
) -> Result<Selection> {
    let root = paths::checked_dir(plugin_root)?;
    let source = paths::optional_object(&root, Path::new(MANIFEST))?;
    let listing = marketplace
        .map(|input| marketplace::load(&root, input))
        .transpose()?;
    let entry = listing.as_ref().map(|listing| &listing.entry);
    let mut omissions = Vec::new();
    marketplace::check_precedence(source.as_ref(), entry, &mut omissions)?;

    let effective = source.as_ref().or(entry);
    let empty = Map::new();
    let manifest = effective.unwrap_or(&empty);
    let additions = entry.filter(|_| source.is_some());
    let root_entry_skills = listing
        .as_ref()
        .is_some_and(|listing| listing.at_root && listing.entry.contains_key("skills"));
    let components = components::select(
        &root,
        manifest,
        additions,
        root_entry_skills,
        &mut omissions,
    )?;
    let (hooks, materialized_hook_sources) =
        documents::hooks(&root, source.as_ref(), entry, &mut omissions)?;
    let mcp = documents::mcp(&root, manifest.get("mcpServers"), &mut omissions)?;
    let mut manifest = manifest.clone();
    marketplace::apply_metadata(entry, &mut manifest);
    ensure_name(&root, &mut manifest, effective.is_none())?;
    let (marketplace_entry, marketplace_name, marketplace_source) = listing
        .map_or((None, None, None), |listing| {
            (Some(listing.entry), listing.name, Some(listing.source))
        });
    Ok(Selection {
        manifest,
        authored_manifest: source,
        marketplace_entry,
        marketplace_name,
        marketplace_source,
        components,
        hooks,
        materialized_hook_sources,
        mcp,
        omissions,
    })
}

fn ensure_name(root: &Path, manifest: &mut Map<String, Value>, derive_name: bool) -> Result<()> {
    if derive_name {
        let name = root
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| {
                miette!(
                    "cannot derive plugin name from directory `{}`",
                    root.display()
                )
            })?;
        manifest.insert("name".to_owned(), Value::String(name.to_owned()));
    }
    if manifest
        .get("name")
        .and_then(Value::as_str)
        .is_none_or(str::is_empty)
    {
        bail!("Claude plugin manifest name must be a nonempty string");
    }
    Ok(())
}

#[cfg(test)]
#[path = "selection_tests.rs"]
mod tests;

//! Materialize one canonical source tree and account for each inspected input.

use super::Args;
mod readme_links;
mod source_files;

use super::inventory::{self, Input, Inventory};
use super::mapping::{self, Json};
use super::native;
use super::report::{Entry, Report};
use super::selection::Selection;
use crate::output::archive::inventory::{EntryKind, validate_inventory};
use crate::output::containment;
use miette::{IntoDiagnostic, Result, WrapErr, bail};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use weaft_core::plugin::declared_files::relative_file_path;
use weaft_hosts::capability;

pub(super) struct Migration {
    root: PathBuf,
    files: BTreeMap<PathBuf, Payload>,
    report: Report,
}

enum Payload {
    Copied(PathBuf, u32),
    Edited(Vec<u8>, u32),
    Generated(Vec<u8>),
}

impl Migration {
    pub(super) fn write(&self, output: &Path) -> Result<()> {
        validate_inventory(
            self.files
                .keys()
                .map(|path| (path.as_path(), EntryKind::File)),
        )?;
        for (path, payload) in &self.files {
            match payload {
                Payload::Generated(bytes) => containment::write(output, path, bytes, 0o644)?,
                Payload::Edited(bytes, mode) => containment::write(output, path, bytes, *mode)?,
                Payload::Copied(source, mode) => {
                    let file =
                        weaft_core::plugin::declared_files::contained_file(&self.root, source)
                            .map_err(|reason| miette::miette!("{reason}"))?;
                    containment::write(output, path, &file.read_bytes()?, *mode)?;
                },
            }
        }
        Ok(())
    }

    pub(super) fn report_json(&self) -> Result<String> {
        serde_json::to_string_pretty(&self.report).into_diagnostic()
    }
}

struct Plan<'a> {
    output: Migration,
    plugin_root: PathBuf,
    targets: &'a [String],
    mappings: BTreeMap<PathBuf, PathBuf>,
    literal: BTreeSet<String>,
    package_files: Vec<Value>,
}

pub(super) fn plan(
    root: &Path,
    selected: &Selection,
    input: Inventory,
    args: &Args,
) -> Result<Migration> {
    let (name, mut metadata) = project_metadata(root, selected)?;
    let targets = targets(&args.targets)?;
    let mut plan = Plan {
        output: Migration {
            root: root.to_owned(),
            files: BTreeMap::new(),
            report: Report::new(&name, &targets, selected),
        },
        plugin_root: Path::new("plugins").join(&name),
        targets: &targets,
        mappings: BTreeMap::new(),
        literal: BTreeSet::new(),
        package_files: Vec::new(),
    };
    let originals: BTreeMap<_, _> = input
        .files
        .into_iter()
        .map(|file| (file.path.clone(), file))
        .collect();
    let explicit = included_paths(&args.include_files, &originals)?;
    plan.account_manifest(selected, &originals);
    let skill_roots = plan.components(selected, &originals)?;
    let native = native::collect(
        root,
        selected,
        args.codex_hooks.as_deref(),
        args.codex_mcp,
        &targets,
    );
    let native = native?;
    for path in &native.claude_files {
        let file = originals.get(path).ok_or_else(|| {
            miette::miette!(
                "Claude native hook input `{}` is missing or excluded",
                path.display()
            )
        })?;
        plan.root_file(file, &["claude-code"], true)?;
    }
    plan.native(native, &mut metadata)?;
    plan.remaining(&originals, &skill_roots, &explicit)?;
    for info in input.omissions {
        plan.output
            .report
            .entries
            .push(Entry::omitted(&info.path, info.reason));
    }
    if args.rewrite_readme_links {
        plan.rewrite_readme_links(selected)?;
    }
    plan.references(&originals)?;
    plan.finish(&name, metadata, selected)
}

fn included_paths(raw: &[String], files: &BTreeMap<PathBuf, Input>) -> Result<BTreeSet<PathBuf>> {
    let explicit: BTreeSet<_> = raw
        .iter()
        .map(|path| relative_file_path(path).map(Path::to_path_buf))
        .collect::<std::result::Result<_, _>>()
        .map_err(|reason| miette::miette!("--include-file: {reason}"))?;
    for file in &explicit {
        if !files.contains_key(file) {
            bail!(
                "--include-file path {} is missing or excluded",
                file.display()
            );
        }
    }
    Ok(explicit)
}

impl Plan<'_> {
    fn account_manifest(&mut self, selected: &Selection, originals: &BTreeMap<PathBuf, Input>) {
        if selected.authored_manifest.is_some() {
            self.output.report.entries.push(Entry::mapped(
                Path::new(".claude-plugin/plugin.json"),
                Path::new("plugin.yaml"),
                "manifest",
                &self.targets.iter().map(String::as_str).collect::<Vec<_>>(),
            ));
        }
        if originals.contains_key(Path::new("package.json"))
            && [
                "package-lock.json",
                "npm-shrinkwrap.json",
                "pnpm-lock.yaml",
                "yarn.lock",
                "bun.lock",
            ]
            .iter()
            .any(|lock| originals.contains_key(Path::new(lock)))
        {
            self.output.report.issues.push("package.json and an install lockfile can affect installation; verify cache-copy and in-place installation separately".into());
        }
    }

    fn native(&mut self, native: native::Native, metadata: &mut Json) -> Result<()> {
        metadata.extend(native.metadata);
        self.output.report.issues.extend(native.issues);
        self.output.report.entries.extend(native.accounted);
        for file in native.hooks {
            self.add(
                &self.plugin_root.join(&file.from),
                Payload::Generated(file.bytes),
            )?;
            if let Some(path) = file.source {
                let to = Path::new(&file.destination);
                self.mappings
                    .entry(path.clone())
                    .or_insert_with(|| to.to_owned());
                self.output
                    .report
                    .entries
                    .push(Entry::mapped(&path, to, "hook", &[file.host]));
            }
        }
        Ok(())
    }

    fn references(&mut self, originals: &BTreeMap<PathBuf, Input>) -> Result<()> {
        for (from, to) in &self.mappings {
            if !originals.contains_key(from) || !might_reference_files(from) {
                continue;
            }
            let bytes = read(&self.output.root, from)?;
            if let Ok(text) = std::str::from_utf8(&bytes) {
                let references = inventory::references(from, to, text, &self.mappings);
                self.output
                    .report
                    .references
                    .extend(references.iter().map(super::report::reference));
            }
        }
        Ok(())
    }

    fn copy(
        &mut self,
        file: &Input,
        to: &Path,
        (kind, hosts): (&'static str, &[&str]),
        executable: bool,
    ) -> Result<()> {
        let mode = if executable { 0o755 } else { 0o644 };
        self.register(
            (&file.path, to),
            Payload::Copied(file.path.clone(), mode),
            (kind, hosts),
        )?;
        let entry = self
            .output
            .report
            .entries
            .last_mut()
            .expect("registered copy");
        entry.mode_evidence = Some(file.mode_evidence.to_string());
        entry.executable = Some(executable);
        Ok(())
    }

    fn register(
        &mut self,
        (from, to): (&Path, &Path),
        payload: Payload,
        (kind, hosts): (&'static str, &[&str]),
    ) -> Result<()> {
        self.add(&self.plugin_root.join(to), payload)?;
        self.mappings.insert(from.to_owned(), to.to_owned());
        self.output
            .report
            .entries
            .push(Entry::mapped(from, to, kind, hosts));
        Ok(())
    }

    fn add(&mut self, path: &Path, payload: Payload) -> Result<()> {
        if self.output.files.contains_key(path) {
            bail!("more than one source maps to {}", path.display());
        }
        self.output.files.insert(path.to_owned(), payload);
        Ok(())
    }

    fn finish(
        mut self,
        name: &str,
        mut metadata: Json,
        selection: &Selection,
    ) -> Result<Migration> {
        metadata.insert("literal_markdown".into(), json!(self.literal));
        metadata.insert("package_files".into(), json!(self.package_files));
        let marketplace = selection
            .marketplace_name
            .as_deref()
            .and_then(mapping::name)
            .unwrap_or_else(|| format!("{name}-imported"));
        let owner = metadata
            .get("author")
            .and_then(|v| v.get("name"))
            .and_then(Value::as_str)
            .unwrap_or(name);
        let project = json!({
            "name": name, "version": metadata.get("version").and_then(Value::as_str).unwrap_or("0.0.0"),
            "description": metadata.get("description").and_then(Value::as_str).unwrap_or_default(),
            "targets": {"supported": self.targets},
            "plugins_dir": "plugins", "marketplace": {"name": marketplace, "owner": {"name": owner}},
        });
        self.add(
            Path::new("weaft.yaml"),
            Payload::Generated(json_bytes(&project)?),
        )?;
        self.add(
            &self.plugin_root.join("plugin.yaml"),
            Payload::Generated(json_bytes(&metadata)?),
        )?;
        self.output
            .report
            .entries
            .sort_by(|a, b| a.source.cmp(&b.source));
        Ok(self.output)
    }
}

fn project_metadata(root: &Path, selected: &Selection) -> Result<(String, Json)> {
    let raw = selected
        .manifest
        .get("name")
        .and_then(Value::as_str)
        .or_else(|| root.file_name()?.to_str())
        .unwrap_or_default();
    let Some(name) = mapping::name(raw) else {
        bail!("cannot derive a portable plugin name");
    };
    Ok((name, mapping::plugin_metadata(selected).0))
}

fn targets(requested: &[String]) -> Result<Vec<String>> {
    if requested.is_empty() {
        return Ok(vec!["claude-code".into()]);
    }
    let mut selected = vec!["claude-code".to_owned()];
    for id in requested {
        if capability::by_id(id).is_none() {
            bail!("unknown import target {id}");
        }
        if !selected.contains(id) {
            selected.push(id.clone());
        }
    }
    Ok(selected)
}

pub(super) fn read(root: &Path, path: &Path) -> Result<Vec<u8>> {
    weaft_core::plugin::declared_files::contained_file(root, path)
        .map_err(|reason| miette::miette!("{reason}"))?
        .read_bytes()
        .into_diagnostic()
        .wrap_err_with(|| format!("reading {}", path.display()))
}

pub(super) fn json_bytes(value: &impl serde::Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec_pretty(value).into_diagnostic()
}

fn might_reference_files(path: &Path) -> bool {
    is_markdown(path)
        || path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ["sh", "bash", "js", "mjs", "cjs", "py", "json"].contains(&ext))
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
}

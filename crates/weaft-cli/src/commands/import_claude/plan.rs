//! Materialize one canonical source tree and account for each inspected input.

use super::Args;
use super::inventory::{self, Input, Inventory};
use super::mapping::{self, Json};
use super::native;
use super::report::{Entry, Report};
use super::selection::{ComponentKind, Selection};
use crate::output::archive::inventory::{EntryKind, validate_inventory};
use crate::output::containment;
use crate::paths::filesystem_member_path;
use miette::{IntoDiagnostic, Result, WrapErr, bail};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use weaft_core::plugin::declared_files::{overlaps, relative_file_path, reserved_paths};
use weaft_hosts::capability;

pub(super) struct Migration {
    root: PathBuf,
    files: BTreeMap<PathBuf, Payload>,
    report: Report,
}

enum Payload {
    Copied(PathBuf, u32),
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
    selected: Selection,
    input: Inventory,
    args: &Args,
) -> Result<Migration> {
    let (name, mut metadata) = project_metadata(root, &selected)?;
    let targets = targets(&args.targets)?;
    let mut plan = Plan {
        output: Migration {
            root: root.to_owned(),
            files: BTreeMap::new(),
            report: Report::new(&name, &targets, &selected),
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
    let explicit: BTreeSet<_> = args
        .include_files
        .iter()
        .map(|path| relative_file_path(path).map(Path::to_path_buf))
        .collect::<std::result::Result<_, _>>()
        .map_err(|reason| miette::miette!("--include-file: {reason}"))?;
    if selected.authored_manifest.is_some() {
        plan.output.report.entries.push(Entry::mapped(
            Path::new(".claude-plugin/plugin.json"),
            Path::new("plugin.yaml"),
            "manifest",
            &targets.iter().map(String::as_str).collect::<Vec<_>>(),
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
        plan.output.report.issues.push("package.json and an install lockfile can affect installation; verify cache-copy and in-place installation separately".into());
    }
    for file in &explicit {
        if !originals.contains_key(file) {
            bail!(
                "--include-file path {} is missing or excluded",
                file.display()
            );
        }
    }
    let skill_roots = plan.components(&selected, &originals)?;
    let native = native::collect(
        root,
        &selected,
        args.codex_hooks.as_deref(),
        args.codex_mcp,
        &targets,
    );
    plan.native(native?, &mut metadata)?;
    plan.remaining(&originals, &skill_roots, &explicit)?;
    for info in input.omissions {
        plan.output
            .report
            .entries
            .push(Entry::omitted(&info.path, info.reason));
    }
    plan.references(&originals)?;
    plan.finish(&name, metadata, &selected)
}

impl Plan<'_> {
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
                self.mappings.insert(path.clone(), to.to_owned());
                self.output
                    .report
                    .entries
                    .push(Entry::mapped(&path, to, "hook", &[file.host]));
            }
        }
        Ok(())
    }

    fn components(
        &mut self,
        selected: &Selection,
        originals: &BTreeMap<PathBuf, Input>,
    ) -> Result<BTreeMap<PathBuf, PathBuf>> {
        let mut skills = BTreeMap::new();
        for item in &selected.components {
            let Some(file) = originals.get(&item.path) else {
                self.output.report.entries.push(Entry::omitted(
                    &item.path,
                    "selected path is outside the regular input inventory",
                ));
                continue;
            };
            if item.kind == ComponentKind::Workflow {
                let to =
                    Path::new("workflows").join(item.path.file_name().expect("workflow file name"));
                self.copy(file, &to, "workflow", &["claude-code"], false)?;
                continue;
            }
            let data = read(&self.output.root, &item.path)?;
            let text = std::str::from_utf8(&data).into_diagnostic()?;
            let mapped = mapping::prose(&item.path, item.kind, text)?;
            let to = PathBuf::from(mapped.destination);
            let (component, hosts) = match item.kind {
                ComponentKind::Skill => {
                    ("skill", self.targets.iter().map(String::as_str).collect())
                },
                ComponentKind::Agent => {
                    ("agent", self.targets.iter().map(String::as_str).collect())
                },
                ComponentKind::Command => ("command", vec!["claude-code"]),
                ComponentKind::Workflow => unreachable!("handled above"),
            };
            for omission in mapped.omissions {
                self.output
                    .report
                    .issues
                    .push(format!("{}: {omission}", item.path.display()));
            }
            self.literal.insert(filesystem_member_path(&to));
            self.register(
                &item.path,
                &to,
                Payload::Generated(mapped.bytes),
                component,
                &hosts,
            )?;
            if item.kind == ComponentKind::Skill {
                let parent = item.path.parent().expect("skill path has a parent");
                if !parent.as_os_str().is_empty() {
                    skills.insert(
                        parent.to_owned(),
                        to.parent().expect("skill folder").to_owned(),
                    );
                }
            }
        }
        Ok(skills)
    }

    fn remaining(
        &mut self,
        originals: &BTreeMap<PathBuf, Input>,
        skills: &BTreeMap<PathBuf, PathBuf>,
        explicit: &BTreeSet<PathBuf>,
    ) -> Result<()> {
        let planned: BTreeSet<_> = self
            .output
            .report
            .entries
            .iter()
            .map(|entry| entry.source.clone())
            .collect();
        for (path, file) in originals {
            if planned.contains(path) {
                continue;
            }
            let companion = skills
                .iter()
                .filter_map(|(from, to)| {
                    path.strip_prefix(from)
                        .ok()
                        .map(|suffix| (from.components().count(), to.join(suffix)))
                })
                .max_by_key(|(depth, _)| *depth);
            if let Some((_, to)) =
                companion.filter(|_| !private_payload(path) && !is_skill_source(path))
            {
                if is_markdown(path) {
                    self.literal.insert(filesystem_member_path(&to));
                }
                let hosts = self.targets.iter().map(String::as_str).collect::<Vec<_>>();
                self.copy(file, &to, "companion", &hosts, file.executable)?;
            } else if explicit.contains(path) || (root_payload(path) && !private_payload(path)) {
                self.root_file(file, explicit.contains(path))?;
            } else {
                let reason = if is_skill_source(path) {
                    "outside the effective skill selection"
                } else {
                    "outside the selected components and recognized package files"
                };
                self.output
                    .report
                    .entries
                    .push(Entry::omitted(path, reason));
            }
        }
        Ok(())
    }

    fn root_file(&mut self, file: &Input, explicit: bool) -> Result<()> {
        let hosts: Vec<_> = self
            .targets
            .iter()
            .map(String::as_str)
            .filter(|id| {
                capability::by_id(id)
                    .and_then(|host| host.package)
                    .is_some_and(|spec| spec.plugin_files)
            })
            .collect();
        let text = filesystem_member_path(&file.path);
        let invalid = relative_file_path(&text).is_err()
            || private_payload(&file.path)
            || hosts
                .iter()
                .filter_map(|id| capability::by_id(id))
                .any(|host| {
                    let key = crate::output::archive::inventory::portable_path_key(&text);
                    reserved_paths(host).any(|reserved| {
                        overlaps(
                            &key,
                            &crate::output::archive::inventory::portable_path_key(reserved),
                        )
                    })
                });
        if invalid || hosts.is_empty() {
            let reason = if invalid {
                "reserved, private or nonportable literal path"
            } else {
                "no selected target ships literal package files"
            };
            if explicit {
                bail!("--include-file {}: {reason}", file.path.display());
            }
            self.output
                .report
                .entries
                .push(Entry::omitted(&file.path, reason));
            return Ok(());
        }
        self.package_files
            .push(json!({"path": text, "targets": hosts, "executable": file.executable}));
        self.copy(file, &file.path, "package-file", &hosts, file.executable)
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
                    .extend(references.into_iter().map(super::report::reference));
            }
        }
        Ok(())
    }

    fn copy(
        &mut self,
        file: &Input,
        to: &Path,
        kind: &'static str,
        hosts: &[&str],
        executable: bool,
    ) -> Result<()> {
        let mode = if executable { 0o755 } else { 0o644 };
        self.register(
            &file.path,
            to,
            Payload::Copied(file.path.clone(), mode),
            kind,
            hosts,
        )?;
        let entry = self
            .output
            .report
            .entries
            .last_mut()
            .expect("registered copy");
        entry.mode_evidence = Some(file.mode_evidence.to_string());
        Ok(())
    }

    fn register(
        &mut self,
        from: &Path,
        to: &Path,
        payload: Payload,
        kind: &'static str,
        hosts: &[&str],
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

fn root_payload(path: &Path) -> bool {
    let Some(root) = path
        .components()
        .next()
        .and_then(|part| part.as_os_str().to_str())
    else {
        return false;
    };
    matches!(
        root,
        "scripts"
            | "assets"
            | "references"
            | "shared"
            | "package.json"
            | "package-lock.json"
            | "npm-shrinkwrap.json"
            | "pnpm-lock.yaml"
            | "yarn.lock"
            | "bun.lock"
            | "README.md"
    ) || root.starts_with("LICENSE")
        || root.starts_with("NOTICE")
        || root.starts_with("COPYING")
}

fn is_skill_source(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("SKILL.md"))
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
}

fn might_reference_files(path: &Path) -> bool {
    is_markdown(path)
        || path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ["sh", "bash", "js", "mjs", "cjs", "py", "json"].contains(&ext))
}

fn private_payload(path: &Path) -> bool {
    path.iter()
        .any(|part| part.to_str().is_none_or(|part| part.starts_with('.')))
}

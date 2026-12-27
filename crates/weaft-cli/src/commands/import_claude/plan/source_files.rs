//! Place selected artifacts, skill companions and admitted package files.

use super::{Payload, Plan, is_markdown, read};
use crate::commands::import_claude::{
    inventory::Input,
    mapping,
    report::Entry,
    selection::{ComponentKind, Selection},
};
use crate::paths::{filesystem_member_path, legacy_companion_is_executable};
use miette::{IntoDiagnostic, Result, bail};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use weaft_core::plugin::declared_files::{
    overlaps, relative_file_path, reserved_paths, skill_companion_owner,
};
use weaft_hosts::capability;

impl Plan<'_> {
    pub(super) fn components(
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
                self.copy(file, &to, ("workflow", &["claude-code"]), false)?;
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
                (&item.path, &to),
                Payload::Generated(mapped.bytes),
                (component, &hosts),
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

    pub(super) fn remaining(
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
        let package_targets = package_file_targets(self.targets);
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
                self.copy_companion(file, &to)?;
            } else if explicit.contains(path) || (root_payload(file) && !private_payload(path)) {
                self.root_file(file, &package_targets, explicit.contains(path))?;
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

    fn copy_companion(&mut self, file: &Input, to: &Path) -> Result<()> {
        let logical = to.iter().skip(2).collect::<PathBuf>();
        let legacy_executable = legacy_companion_is_executable(&logical);
        if legacy_executable != file.executable {
            let path = filesystem_member_path(to);
            if skill_companion_owner(&path).is_some() {
                let hosts = package_file_targets(self.targets);
                self.package_files.push(json!({
                    "path": path, "targets": hosts, "executable": file.executable,
                }));
                return self.copy(file, to, ("companion", &hosts), file.executable);
            }
            self.output.report.issues.push(format!(
                "{}: execute mode needs review at reserved companion path {path}",
                file.path.display()
            ));
        }
        if is_markdown(&file.path) {
            self.literal.insert(filesystem_member_path(to));
        }
        let hosts = self.targets.iter().map(String::as_str).collect::<Vec<_>>();
        self.copy(file, to, ("companion", &hosts), file.executable)
    }

    pub(super) fn root_file(&mut self, file: &Input, hosts: &[&str], required: bool) -> Result<()> {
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
            if required {
                bail!("required package file {}: {reason}", file.path.display());
            }
            self.output
                .report
                .entries
                .push(Entry::omitted(&file.path, reason));
            return Ok(());
        }
        self.package_files
            .push(json!({"path": text, "targets": hosts, "executable": file.executable}));
        self.copy(file, &file.path, ("package-file", hosts), file.executable)
    }
}

fn package_file_targets(targets: &[String]) -> Vec<&str> {
    targets
        .iter()
        .map(String::as_str)
        .filter(|id| {
            capability::by_id(id)
                .and_then(|host| host.package)
                .is_some_and(|spec| spec.plugin_files)
        })
        .collect()
}

fn root_payload(file: &Input) -> bool {
    let path = &file.path;
    let Some(root) = path
        .components()
        .next()
        .and_then(|part| part.as_os_str().to_str())
    else {
        return false;
    };
    if root == "hooks" {
        if path.extension().is_none() {
            return file.executable;
        }
        return path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                ["cmd", "sh", "bash", "ps1", "py", "js", "mjs", "cjs"].contains(&ext)
            });
    }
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

fn private_payload(path: &Path) -> bool {
    path.iter()
        .any(|part| part.to_str().is_none_or(|part| part.starts_with('.')))
}

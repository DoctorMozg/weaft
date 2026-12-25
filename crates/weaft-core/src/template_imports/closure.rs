//! The fragment closure of `template_imports`: every declared fragment and the `fragments/`
//! files it reaches through literal `include`, `import`, `from` and `extends` tags.

use super::OPS_MODULE;
use super::validate::{check_static, is_fragment_path, is_raw_variant};
use crate::diag::WeftError;
use crate::ir::TemplateImport;
use crate::source_text::frontmatter::declares_when;
use crate::source_text::template_tags::{Blocks, literal_name, split_tag};
use crate::variants::{variant_claim, variant_for_host};
use minijinja::Environment;
use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use weaft_hosts::capability::all;

/// Every reachable authored fragment, including host siblings, in physical path order.
pub(crate) fn fragment_closure(
    project_root: &Path,
    imports: &[TemplateImport],
) -> Result<Vec<(String, PathBuf)>, WeftError> {
    if imports.is_empty() {
        return Ok(Vec::new());
    }
    check_static(imports)?;
    let mut walk = Walk {
        root: project_root,
        entry: 0,
        families: BTreeMap::new(),
        files: BTreeMap::new(),
        expressions: Environment::new(),
    };
    for (index, import) in imports.iter().enumerate() {
        if import.from == OPS_MODULE {
            continue;
        }
        walk.entry = index;
        walk.collect(&import.from)?;
        for host in all() {
            walk.check_cycles(host.id, &import.from, &mut Vec::new(), &mut BTreeSet::new())?;
        }
    }
    Ok(walk.files.into_iter().collect())
}

type Family = BTreeMap<Option<&'static str>, Vec<String>>;

struct Walk<'r> {
    root: &'r Path,
    /// The manifest entry whose closure is being walked, for error reporting.
    entry: usize,
    families: BTreeMap<String, Family>,
    files: BTreeMap<String, PathBuf>,
    expressions: Environment<'static>,
}

impl Walk<'_> {
    fn fail(&self, message: String) -> WeftError {
        WeftError::TemplateImport {
            entry: self.entry,
            message,
        }
    }

    fn collect(&mut self, logical: &str) -> Result<(), WeftError> {
        if self.families.contains_key(logical) {
            return Ok(());
        }
        let mut family = Family::new();
        for (host, authored) in self.find_members(logical)? {
            let path = self.check_path(&authored, false, &authored)?;
            family.insert(host, self.dependencies(&authored, &path)?);
            self.files.insert(authored, path);
        }
        // Validate every sibling. Cycles are checked below on selected edges only.
        let dependencies: Vec<String> = family.values().flatten().cloned().collect();
        self.families.insert(logical.to_owned(), family);
        for dependency in dependencies {
            self.collect(&dependency)?;
        }
        Ok(())
    }

    fn find_members(
        &self,
        logical: &str,
    ) -> Result<BTreeMap<Option<&'static str>, String>, WeftError> {
        let (parent, name) = logical.rsplit_once('/').expect("checked fragment path");
        let directory = self.check_path(parent, true, logical)?;
        let read_error = |source| WeftError::Read {
            path: directory.clone(),
            source,
        };
        let mut members = BTreeMap::new();
        for entry in std::fs::read_dir(&directory).map_err(read_error)? {
            let filename = entry.map_err(read_error)?.file_name();
            if filename == name {
                members.insert(None, logical.to_owned());
                continue;
            }
            let variant = variant_claim(Path::new(&filename), true)
                .ok()
                .flatten()
                .filter(|(base, _)| base == Path::new(name));
            if let Some((_, host)) = variant {
                members.insert(
                    Some(host),
                    format!("{parent}/{}", filename.to_string_lossy()),
                );
            }
        }
        if members.is_empty() {
            return Err(self.fail(format!("does not exist: {logical}")));
        }
        Ok(members)
    }

    fn dependencies(&self, rel: &str, path: &Path) -> Result<Vec<String>, WeftError> {
        let source = std::fs::read_to_string(path).map_err(|source| WeftError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        if declares_when(&source) {
            return Err(self.fail(format!("guarded by `when:`: {rel}")));
        }
        let mut dependencies = Vec::new();
        for block in Blocks::for_inventory(&source) {
            let (tag, argument) = split_tag(&source[block]);
            if !matches!(tag, "include" | "import" | "from" | "extends") {
                continue;
            }
            let Some(target) = literal_name(&self.expressions, tag, argument) else {
                continue;
            };
            if !target.starts_with("fragments/") {
                continue;
            }
            if is_raw_variant(&target) {
                return Err(self.fail(format!("raw variant: {target}")));
            }
            if !is_fragment_path(&target) {
                return Err(self.fail(format!("invalid include `{target}` in {rel}")));
            }
            dependencies.push(target);
        }
        Ok(dependencies)
    }

    fn check_cycles<'a>(
        &'a self,
        host: &'static str,
        logical: &'a str,
        stack: &mut Vec<&'a str>,
        visited: &mut BTreeSet<&'a str>,
    ) -> Result<(), WeftError> {
        if let Some(first) = stack.iter().position(|&open| open == logical) {
            let mut cycle = stack[first..].to_vec();
            cycle.push(logical);
            return Err(self.fail(format!("cycle: {}", cycle.join(" -> "))));
        }
        if !visited.insert(logical) {
            return Ok(());
        }
        if let Some(dependencies) = variant_for_host(&self.families[logical], host) {
            stack.push(logical);
            for dependency in dependencies {
                self.check_cycles(host, dependency, stack, visited)?;
            }
            stack.pop();
        }
        Ok(())
    }

    /// Stat each component after the root without following links; nothing is canonicalized.
    fn check_path(&self, rel: &str, directory: bool, logical: &str) -> Result<PathBuf, WeftError> {
        let segments: Vec<&str> = rel.split('/').collect();
        for end in 1..=segments.len() {
            let component = segments[..end].join("/");
            let path = self.root.join(&component);
            let metadata = match std::fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    return Err(self.fail(format!("does not exist: {logical}")));
                },
                Err(source) => return Err(WeftError::Read { path, source }),
            };
            let file_type = metadata.file_type();
            if file_type.is_symlink() {
                return Err(self.fail(format!("symlink: {component}")));
            }
            let must_be_directory = directory || end < segments.len();
            if must_be_directory && !file_type.is_dir() {
                return Err(self.fail(format!("not a directory: {component}")));
            }
            if !must_be_directory && !file_type.is_file() {
                return Err(self.fail(format!("not a regular file: {rel}")));
            }
        }
        Ok(self.root.join(rel))
    }
}

#[cfg(test)]
#[path = "closure_tests.rs"]
mod tests;

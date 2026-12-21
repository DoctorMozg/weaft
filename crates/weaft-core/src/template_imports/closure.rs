//! The fragment closure of `template_imports`: every declared fragment and the `fragments/`
//! files it reaches through literal `include`, `import`, `from` and `extends` tags.

use super::validate::{check_static, is_fragment_path, is_raw_variant};
use super::{OPS_MODULE, TemplateImport};
use crate::compile::declares_when;
use crate::diag::WeftError;
use crate::parse::template_tags::{Blocks, literal_name, split_tag};
use minijinja::Environment;
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Every declared fragment and its `fragments/` dependencies, sorted and deduplicated, as
/// `(relative "fragments/…" name, project_root.join(name))`. Same errors as `check`.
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
        stack: Vec::new(),
        visited: BTreeMap::new(),
        expressions: Environment::new(),
    };
    for (index, import) in imports.iter().enumerate() {
        if import.from == OPS_MODULE {
            continue;
        }
        walk.entry = index;
        walk.visit(&import.from)?;
    }
    Ok(walk.visited.into_iter().collect())
}

struct Walk<'r> {
    root: &'r Path,
    /// The manifest entry whose closure is being walked, for error reporting.
    entry: usize,
    stack: Vec<String>,
    visited: BTreeMap<String, PathBuf>,
    expressions: Environment<'static>,
}

impl Walk<'_> {
    fn fail(&self, message: String) -> WeftError {
        WeftError::TemplateImport {
            entry: self.entry,
            message,
        }
    }

    /// Depth-first in tag order; `rel` has already passed the string checks.
    fn visit(&mut self, rel: &str) -> Result<(), WeftError> {
        if let Some(first) = self.stack.iter().position(|open| open == rel) {
            let mut cycle = self.stack[first..].to_vec();
            cycle.push(rel.to_owned());
            return Err(self.fail(format!("cycle: {}", cycle.join(" -> "))));
        }
        if self.visited.contains_key(rel) {
            return Ok(());
        }
        let path = self.check_file(rel)?;
        let source = std::fs::read_to_string(&path).map_err(|source| WeftError::Read {
            path: path.clone(),
            source,
        })?;
        if declares_when(&source) {
            return Err(self.fail(format!("guarded by `when:`: {rel}")));
        }
        self.stack.push(rel.to_owned());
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
            self.visit(&target)?;
        }
        self.stack.pop();
        self.visited.insert(rel.to_owned(), path);
        Ok(())
    }

    /// Stat each component after the root without following links; nothing is canonicalized.
    fn check_file(&self, rel: &str) -> Result<PathBuf, WeftError> {
        let segments: Vec<&str> = rel.split('/').collect();
        for end in 1..=segments.len() {
            let component = segments[..end].join("/");
            let path = self.root.join(&component);
            let metadata = match std::fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    return Err(self.fail(format!("does not exist: {rel}")));
                },
                Err(source) => return Err(WeftError::Read { path, source }),
            };
            let file_type = metadata.file_type();
            if file_type.is_symlink() {
                return Err(self.fail(format!("symlink: {component}")));
            }
            if end < segments.len() && !file_type.is_dir() {
                return Err(self.fail(format!("not a directory: {component}")));
            }
            if end == segments.len() && !file_type.is_file() {
                return Err(self.fail(format!("not a regular file: {rel}")));
            }
        }
        Ok(self.root.join(rel))
    }
}

#[cfg(test)]
#[path = "closure_tests.rs"]
mod tests;

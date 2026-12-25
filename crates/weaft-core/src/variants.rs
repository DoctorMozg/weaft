//! Files that share a logical destination: host-specific variants and their fallback.

use crate::diag::Diagnostic;
use crate::fs::relative_display;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use weaft_hosts::rules::WLP019;
use weaft_hosts::variants::{has_variant_marker, variant_path};

pub(crate) fn markdown(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "md")
}

/// Files with the same logical destination share a fallback and host-specific alternatives.
#[derive(Debug, Clone)]
pub struct VariantInventory<T> {
    families: BTreeMap<PathBuf, VariantFamily<T>>,
    pub errors: Vec<MalformedVariant>,
}

pub(crate) type VariantFamily<T> = BTreeMap<Option<&'static str>, T>;

pub(crate) fn variant_for_host<'a, T>(
    members: &'a VariantFamily<T>,
    host: &'static str,
) -> Option<&'a T> {
    members.get(&Some(host)).or_else(|| members.get(&None))
}

impl<T> Default for VariantInventory<T> {
    fn default() -> Self {
        Self {
            families: BTreeMap::new(),
            errors: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct MalformedVariant {
    pub authored: PathBuf,
    pub reason: String,
}

impl<T> VariantInventory<T> {
    pub(crate) fn family(&self, path: &Path) -> Option<&VariantFamily<T>> {
        self.families.get(path)
    }
    pub(crate) fn is_varied(&self, path: &Path) -> bool {
        self.family(path)
            .is_some_and(|family| family.keys().any(Option::is_some))
    }

    pub(crate) fn authored_members(&self) -> impl Iterator<Item = &T> {
        self.families.values().flat_map(BTreeMap::values)
    }
    pub(crate) fn diagnostics_at<'a>(
        &'a self,
        prefix: PathBuf,
        plugin: Option<&'a str>,
        host: Option<&'static str>,
    ) -> impl Iterator<Item = Diagnostic> + 'a {
        self.errors.iter().map(move |error| {
            malformed_variant(host, plugin, &prefix.join(&error.authored), &error.reason)
        })
    }

    pub fn check_directory(&mut self, path: &Path) {
        if path.file_name().is_some_and(has_variant_marker) {
            self.reject(
                path,
                "variant markers are only allowed in file names".into(),
            );
        }
    }

    pub(crate) fn reject(&mut self, path: &Path, reason: String) {
        self.errors.push(MalformedVariant {
            authored: path.to_path_buf(),
            reason,
        });
    }

    pub(crate) fn insert(
        &mut self,
        path: &Path,
        file: T,
        renderable: bool,
        include_only: impl Fn(&Path) -> Option<PathBuf>,
    ) {
        let (logical, host) = match variant_claim(path, renderable) {
            Ok(Some((logical, host))) => {
                if let Some(included) = [path, logical.as_path()].into_iter().find_map(include_only)
                {
                    if renderable {
                        return;
                    }
                    self.reject(path, format!(
                        "variant family for `{}` uses include-only file `{}`; use a separate include path",
                        logical.display(), included.display()
                    ));
                    return;
                }
                (logical, Some(host))
            },
            Ok(None) if include_only(path).is_some() => return,
            Ok(None) => (path.to_path_buf(), None),
            Err(reason) => {
                self.reject(path, reason);
                return;
            },
        };

        match self.families.entry(logical).or_default().entry(host) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(file);
            },
            std::collections::btree_map::Entry::Occupied(slot) => {
                let reason = format!(
                    "duplicate variant claim for `{}`",
                    slot.key().unwrap_or("fallback")
                );
                self.reject(path, reason);
            },
        }
    }

    /// Return logical destinations in order, including absent families for fallback diagnostics.
    pub fn select(&self, host: &'static str) -> impl Iterator<Item = (&Path, Option<&T>)> {
        self.families
            .iter()
            .map(move |(path, sources)| (path.as_path(), variant_for_host(sources, host)))
    }

    /// Consume the inventory and return the selected member for `host`, in destination order.
    pub(crate) fn into_selected(self, host: &'static str) -> Vec<T> {
        self.families
            .into_values()
            .filter_map(|mut sources| {
                sources
                    .remove(&Some(host))
                    .or_else(|| sources.remove(&None))
            })
            .collect()
    }
}

/// The variant claim of a source name, rejecting the destinations of ADR-0024 determination 3.
pub(crate) fn variant_claim(
    path: &Path,
    renderable: bool,
) -> Result<Option<(PathBuf, &'static str)>, String> {
    let Some((logical, host)) = variant_path(path)? else {
        return Ok(None);
    };
    if logical
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("SKILL.md"))
    {
        return Err("SKILL.md is a reserved entry point; vary an included body instead".into());
    }
    if markdown(&logical) && !renderable {
        return Err(format!(
            "Markdown destination `{}` cannot have variants",
            logical.display()
        ));
    }
    Ok(Some((logical, host)))
}

pub fn malformed_variant(
    host: Option<&'static str>,
    plugin: Option<&str>,
    source: &Path,
    reason: &str,
) -> Diagnostic {
    let message = format!(
        "malformed variant `{}`: {reason}",
        relative_display(Path::new(""), source)
    );
    let diag = match host {
        Some(host) => Diagnostic::error(&WLP019, format!("`{host}`: {message}")).with_host(host),
        None => Diagnostic::error(&WLP019, message),
    };
    diag.with_plugin(plugin)
}

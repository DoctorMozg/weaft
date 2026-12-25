//! Symbolic links inside plugin directories.

use crate::finding::{Finding, Severity};
use crate::hosts::CLAUDE;
use crate::hosts::rules::WLP017;
use crate::rules::plain_files::plain_metadata;
use crate::rules::plugins::model::Plugins;
use std::fs;
use std::path::{Component, Path};

impl Plugins<'_> {
    pub(super) fn links(&self, findings: &mut Vec<Finding>) {
        // Symlinks exist only in a checkout.
        if self.ctx.evidence.is_compiled() {
            return;
        }
        for relative in self.ctx.discovery.symlinks() {
            let link = Path::new(relative);
            let Some(parent) = link.parent() else {
                continue;
            };
            if !plain_metadata(&self.ctx.root, parent).is_ok_and(|metadata| metadata.is_some()) {
                continue;
            }
            let Ok(target) = fs::read_link(self.ctx.root.join(link)) else {
                continue;
            };
            for host in [CLAUDE, "cursor", "codex"] {
                if !self.ctx.hosts.contains(host) {
                    continue;
                }
                let Some(plugin) = self.ctx.discovery.plugin_root(host, relative) else {
                    continue;
                };
                let marketplace = if host == CLAUDE {
                    self.location(plugin)
                        .map(|(market, _)| Path::new(market.root))
                } else {
                    None
                };
                let result = link_target(&self.ctx.root, link, &target, marketplace);
                let message = match result {
                    LinkTarget::Missing => {
                        format!("Plugin symlink target `{}` is missing", target.display())
                    },
                    LinkTarget::Itself => format!(
                        "Plugin symlink target `{}` leads back to the link itself",
                        target.display()
                    ),
                    LinkTarget::Escapes => format!(
                        "Plugin symlink target `{}` is outside its marketplace copy boundary",
                        target.display()
                    ),
                    LinkTarget::PresentOrUnknown => continue,
                };
                findings.push(
                    Finding::new(&WLP017, Severity::Warning, relative, message).for_host(host),
                );
            }
        }
    }
}

enum LinkTarget {
    PresentOrUnknown,
    Missing,
    Itself,
    Escapes,
}

fn link_target(root: &Path, link: &Path, target: &Path, boundary: Option<&Path>) -> LinkTarget {
    let (mut relative, tail) = if target.is_absolute() {
        let Ok(tail) = target.strip_prefix(root) else {
            return if boundary.is_some() {
                LinkTarget::Escapes
            } else {
                LinkTarget::PresentOrUnknown
            };
        };
        (Path::new("").to_path_buf(), tail)
    } else {
        (link.parent().unwrap_or(link).to_path_buf(), target)
    };
    let parts: Vec<_> = tail.components().collect();
    for (index, part) in parts.iter().enumerate() {
        match part {
            Component::Normal(name) => relative.push(name),
            Component::CurDir => {},
            Component::ParentDir if relative.pop() => {},
            Component::ParentDir => {
                return if boundary.is_some() {
                    LinkTarget::Escapes
                } else {
                    LinkTarget::PresentOrUnknown
                };
            },
            _ => return LinkTarget::PresentOrUnknown,
        }
        if index + 1 == parts.len()
            && boundary.is_some_and(|boundary| !relative.starts_with(boundary))
        {
            return LinkTarget::Escapes;
        }
        if relative == link {
            return LinkTarget::Itself;
        }
        match plain_metadata(root, &relative) {
            Ok(None) => return LinkTarget::Missing,
            Ok(Some(metadata)) if index + 1 < parts.len() && !metadata.is_dir() => {
                return LinkTarget::Missing;
            },
            Ok(Some(_)) => {},
            Err(_) => return LinkTarget::PresentOrUnknown,
        }
    }
    LinkTarget::PresentOrUnknown
}

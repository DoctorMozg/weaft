//! Validate opt-in literal Markdown against the plugin's ordinary source inventory.

use crate::diag::WeftError;
use crate::fs::{companion_files, has_hidden_component};
use crate::ir::Plugin;
use crate::variants::markdown;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use weaft_hosts::{kind::ArtifactKind, variants::variant_path};

pub(super) fn validate_paths(plugin: &str, root: &Path, paths: &[String]) -> Result<(), WeftError> {
    let mut seen = BTreeSet::new();
    for spelling in paths {
        if spelling.split('/').any(|part| {
            part.is_empty()
                || part.starts_with('.')
                || part.ends_with(['.', ' '])
                || part
                    .chars()
                    .any(|ch| ch.is_control() || "<>:\"\\|?*".contains(ch))
        }) {
            return Err(invalid(
                plugin,
                spelling,
                "expected an exact plugin-relative file path",
            ));
        }
        if !seen.insert(spelling.to_ascii_lowercase()) {
            return Err(invalid(
                plugin,
                spelling,
                "conflicts with another literal_markdown path",
            ));
        }
        let relative = Path::new(spelling);
        if !markdown(relative)
            && !variant_path(relative).is_ok_and(|variant| {
                let logical = variant
                    .as_ref()
                    .map_or(relative, |(path, _)| path.as_path());
                markdown(logical) || super::files::renders_markdown(logical)
            })
        {
            return Err(invalid(plugin, spelling, "expected a Markdown source file"));
        }
        let mut path = root.to_path_buf();
        let mut parts = spelling.split('/').peekable();
        while let Some(part) = parts.next() {
            path.push(part);
            let metadata = path.symlink_metadata().map_err(|error| {
                invalid(
                    plugin,
                    spelling,
                    format!("cannot inspect `{part}`: {error}"),
                )
            })?;
            if is_link(&metadata) {
                return Err(invalid(
                    plugin,
                    spelling,
                    format!("contains symlink `{part}`"),
                ));
            }
            if (parts.peek().is_some() && !metadata.is_dir())
                || (parts.peek().is_none() && !metadata.is_file())
            {
                return Err(invalid(plugin, spelling, "expected a regular file"));
            }
        }
    }
    Ok(())
}

fn is_link(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x0400 != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

pub(super) fn validate_discovery(plugin: &Plugin) -> Result<(), WeftError> {
    let mut walks = BTreeMap::new();
    let skills = plugin.dir.join(ArtifactKind::Skill.as_str());
    for spelling in &plugin.manifest.literal_markdown {
        let path = plugin.dir.join(spelling);
        if plugin
            .artifacts
            .iter()
            .any(|artifact| artifact.source_path == path)
            || plugin
                .root_files
                .readme
                .iter()
                .any(|file| file.authored == path)
            || plugin
                .root_files
                .files
                .authored_members()
                .any(|file| file.authored == path)
        {
            continue;
        }
        let Some(root) = plugin.artifacts.iter().find_map(|artifact| {
            let root = artifact.source_path.parent()?;
            (artifact.kind == ArtifactKind::Skill
                && artifact.source_path.ends_with("SKILL.md")
                && root.parent() == Some(skills.as_path())
                && path.starts_with(root)
                && !has_hidden_component(root.strip_prefix(&plugin.dir).ok()?))
            .then_some(root)
        }) else {
            return Err(not_discovered(plugin, spelling));
        };
        let walk = match walks.entry(root) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(companion_files(&plugin.dir, root)?)
            },
        };
        if !walk
            .inventory
            .files
            .iter()
            .any(|file| file.authored == path)
            || crate::variants::variant_claim(
                path.strip_prefix(root).expect("skill companion path"),
                true,
            )
            .is_err()
        {
            return Err(not_discovered(plugin, spelling));
        }
    }
    Ok(())
}

fn not_discovered(plugin: &Plugin, spelling: &str) -> WeftError {
    invalid(
        &plugin.name,
        spelling,
        "is not a discovered Markdown artifact or companion",
    )
}

fn invalid(plugin: &str, spelling: &str, reason: impl std::fmt::Display) -> WeftError {
    WeftError::PluginConfig {
        plugin: plugin.to_owned(),
        message: format!("literal_markdown `{spelling}`: {reason}"),
    }
}

#[cfg(test)]
#[path = "literal_markdown_tests.rs"]
mod tests;

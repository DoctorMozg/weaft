//! Path spellings shared by the compile, output and command layers.

use serde_json::Value;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use weaft_core::plugin::declared_files::relative_file_path;

/// Apply the class-relative executable convention shared by host and source archives.
pub(crate) fn file_mode(relative: &Path) -> u32 {
    if legacy_companion_is_executable(relative) {
        0o755
    } else {
        0o644
    }
}

/// Whether an undeclared companion would ship executable, given its class-relative logical path.
pub(crate) fn legacy_companion_is_executable(relative: &Path) -> bool {
    relative
        .components()
        .any(|part| part.as_os_str() == "scripts")
        || relative
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| name.as_bytes().ends_with(b".sh"))
}

/// Normalize a path to a forward-slash string (C-DETERMINISM): emitted keys are `/`-separated
/// regardless of host OS, so the merged map is byte-identical across platforms.
pub(crate) fn normalize_separators(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Join the actual filesystem components, including literal Unix backslashes.
pub(crate) fn filesystem_member_path(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::CurDir => None,
            _ => Some(component.as_os_str().to_string_lossy()),
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Claude resolves local hook modules relative to their registration document.
pub(crate) fn claude_hook_modules(
    document: &Path,
    modules: &Value,
) -> Result<Vec<PathBuf>, String> {
    let entries = modules
        .as_array()
        .filter(|entries| !entries.is_empty())
        .ok_or("modules must be a nonempty list of local module paths")?;
    let parent = document.parent().ok_or("expected a hook document path")?;
    let mut seen = BTreeSet::new();
    entries
        .iter()
        .map(|entry| {
            let raw = entry
                .as_str()
                .and_then(|path| path.strip_prefix("./"))
                .ok_or("module paths must begin with ./")?;
            let path =
                relative_file_path(raw).map_err(|error| format!("module `{raw}`: {error}"))?;
            if !matches!(
                path.extension().and_then(|ext| ext.to_str()),
                Some("js" | "jsx" | "mjs" | "ts" | "tsx" | "mts")
            ) || raw.ends_with(".d.ts")
            {
                return Err(format!(
                    "module `{raw}` must name a JavaScript or TypeScript file"
                ));
            }
            if !seen.insert(raw.to_ascii_lowercase()) {
                return Err(format!("module `{raw}` is declared more than once"));
            }
            Ok(parent.join(path))
        })
        .collect()
}

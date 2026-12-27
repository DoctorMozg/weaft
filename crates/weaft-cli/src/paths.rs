//! Path spellings shared by the compile, output and command layers.

use std::ffi::OsStr;
use std::path::{Component, Path};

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

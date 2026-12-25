//! Lexical helpers for slash-separated installed paths.

/// Keep configured paths from matching sibling names that share the same initial letters.
pub(crate) fn path_prefix_matches(path: &str, prefix: &str) -> bool {
    path.strip_prefix(prefix).is_some_and(|rest| {
        !prefix.is_empty() && (rest.is_empty() || prefix.ends_with('/') || rest.starts_with('/'))
    })
}

/// Resolve an installed reference below its declaring root.
pub(crate) fn normalize_from(root: &str, relative: &str) -> Option<String> {
    if relative.is_empty() || relative.starts_with('/') || relative.contains(['\\', ':', '\0']) {
        return None;
    }
    let mut parts = Vec::new();
    for part in relative.split('/') {
        match part {
            "" | "." => {},
            ".." => {
                parts.pop()?;
            },
            name => parts.push(name),
        }
    }
    let child = parts.join("/");
    if root.is_empty() || child.is_empty() {
        return Some(format!("{root}{child}"));
    }
    Some(format!("{root}/{child}"))
}

pub(crate) fn supported_path(rel: &str) -> bool {
    !rel.contains(['\\', '\0']) && rel.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

pub(crate) fn strip_layout_root<'a>(path: &'a str, root: &str) -> Option<&'a str> {
    if root.is_empty() {
        Some(path)
    } else {
        path.strip_prefix(root)?.strip_prefix('/')
    }
}

pub(crate) fn has_extension(name: &str, extensions: &[&str]) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(stem, extension)| !stem.is_empty() && extensions.contains(&extension))
}

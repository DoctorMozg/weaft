//! Parsing and checking of Codex `apply_patch` commands and responses.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy)]
pub(super) enum Edit<'a> {
    Add(&'a str),
    Update(&'a str),
    Delete(&'a str),
}

pub(super) fn patch_edits(command: &str) -> Result<Vec<Edit<'_>>, String> {
    let mut lines = command.lines();
    if lines.next() != Some("*** Begin Patch") {
        return Err("apply_patch is missing its opening marker".to_owned());
    }
    let mut edit = None;
    let mut destinations = Vec::new();
    while let Some(line) = lines.next() {
        let next = if let Some(path) = line.strip_prefix("*** Add File: ") {
            Edit::Add(validate_patch_path(path)?)
        } else if let Some(path) = line.strip_prefix("*** Update File: ") {
            let path = validate_patch_path(path)?;
            let path = lines
                .clone()
                .next()
                .and_then(|line| line.strip_prefix("*** Move to: "))
                .map(|destination| {
                    lines.next();
                    validate_patch_path(destination)
                })
                .transpose()?
                .unwrap_or(path);
            Edit::Update(path)
        } else if let Some(path) = line.strip_prefix("*** Delete File: ") {
            Edit::Delete(validate_patch_path(path)?)
        } else if line == "*** End Patch" && lines.next().is_none() && edit.is_some() {
            destinations.extend(edit);
            return Ok(destinations);
        } else if match edit {
            Some(Edit::Add(_)) => line.starts_with('+'),
            Some(Edit::Update(_)) => {
                line.starts_with(['+', '-', ' '])
                    || line == "@@"
                    || line.starts_with("@@ ")
                    || line == "*** End of File"
            },
            _ => false,
        } {
            continue;
        } else {
            return Err(format!("unexpected apply_patch line: {line:?}"));
        };
        destinations.extend(edit.replace(next));
    }
    Err("apply_patch is missing its closing marker".to_owned())
}

pub(super) fn verify_response(response: &str, edits: &[Edit<'_>]) -> Result<(), String> {
    let mut lines = response.lines();
    if lines.next() != Some("Exit code: 0")
        || !lines.next().is_some_and(|line| {
            line.strip_prefix("Wall time: ")
                .and_then(|value| value.strip_suffix(" seconds"))
                .and_then(|value| value.parse::<f64>().ok())
                .is_some_and(|seconds| seconds.is_finite() && seconds >= 0.0)
        })
        || lines.next() != Some("Output:")
        || lines.next() != Some("Success. Updated the following files:")
    {
        return Err("unrecognized or unsuccessful Codex patch response".into());
    }
    // Codex groups by action in its response. Dispatch order still follows the patch.
    let mut expected = edits
        .iter()
        .map(|edit| match edit {
            Edit::Add(path) => format!("A {path}"),
            Edit::Update(path) => format!("M {path}"),
            Edit::Delete(path) => format!("D {path}"),
        })
        .collect::<Vec<_>>();
    let mut observed = lines.collect::<Vec<_>>();
    expected.sort_unstable();
    observed.sort_unstable();
    if expected != observed {
        return Err("Codex patch response does not match the requested edits".into());
    }
    Ok(())
}

fn validate_patch_path(path: &str) -> Result<&str, String> {
    if path.trim().is_empty() || path.contains('\0') {
        return Err(format!("invalid apply_patch path {path:?}"));
    }
    Ok(path)
}

pub(super) fn markdown_destinations(
    workspace: &Path,
    cwd: &Path,
    paths: &[&str],
) -> Result<Vec<String>, String> {
    let workspace = workspace
        .canonicalize()
        .map_err(|err| format!("could not resolve workspace {}: {err}", workspace.display()))?;
    if !workspace.is_dir() {
        return Err(format!(
            "workspace {} is not a directory",
            workspace.display()
        ));
    }
    let cwd = cwd
        .canonicalize()
        .map_err(|err| format!("could not resolve hook cwd {}: {err}", cwd.display()))?;
    if !cwd.is_dir() || !cwd.starts_with(&workspace) {
        return Err(format!(
            "hook cwd {} is outside its workspace",
            cwd.display()
        ));
    }
    let mut seen = HashSet::new();
    let mut destinations = Vec::new();
    for path in paths {
        let destination = cwd.join(path);
        if !lexical_path(&destination).starts_with(&workspace) || !is_markdown(&destination) {
            continue;
        }
        let resolved = destination
            .canonicalize()
            .map_err(|err| format!("could not resolve edited path {path:?}: {err}"))?;
        let Ok(relative) = resolved.strip_prefix(&workspace) else {
            continue;
        };
        if !resolved.is_file() || !is_markdown(relative) {
            continue;
        }
        let components = relative
            .iter()
            .map(|part| part.to_str().ok_or("edited path must be UTF-8"))
            .collect::<Result<Vec<_>, _>>()?;
        let normalized = components.join("/");
        if seen.insert(normalized.clone()) {
            destinations.push(normalized);
        }
    }
    Ok(destinations)
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
}

fn lexical_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {},
            Component::ParentDir => {
                normalized.pop();
            },
            _ => normalized.push(component),
        }
    }
    normalized
}

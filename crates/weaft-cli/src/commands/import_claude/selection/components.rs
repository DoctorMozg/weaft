use super::{Component, ComponentKind, Omission, marketplace, paths};
use miette::{IntoDiagnostic, Result, WrapErr, bail, miette};
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub(super) fn select(
    root: &Path,
    manifest: &Map<String, Value>,
    additions: Option<&Map<String, Value>>,
    root_entry_skills: bool,
    omissions: &mut Vec<Omission>,
) -> Result<Vec<Component>> {
    let mut selected = BTreeSet::new();
    let entry_skills = additions.and_then(|entry| entry.get("skills"));
    for path in skills(
        root,
        manifest.get("skills"),
        entry_skills,
        root_entry_skills,
        omissions,
    )? {
        selected.insert(Component {
            kind: ComponentKind::Skill,
            path,
        });
    }

    for (field, kind, extension) in [
        ("commands", ComponentKind::Command, "md"),
        ("agents", ComponentKind::Agent, "md"),
        ("workflows", ComponentKind::Workflow, "js"),
    ] {
        let own = manifest.get(field);
        let extra = additions
            .filter(|_| kind != ComponentKind::Workflow)
            .and_then(|entry| entry.get(field));
        if own.is_none() && extra.is_none() && directory_exists(root, Path::new(field))? {
            for path in scan_files(root, Path::new(field), extension)? {
                selected.insert(Component { kind, path });
            }
        }
        for value in [own, extra].into_iter().flatten() {
            for path in declared_paths(value, field, omissions)? {
                for path in explicit_files(root, path, kind, extension)? {
                    selected.insert(Component { kind, path });
                }
            }
        }
    }

    report_unsupported(manifest, additions, omissions);
    Ok(selected.into_iter().collect())
}

fn skills(
    root: &Path,
    manifest_skills: Option<&Value>,
    entry_skills: Option<&Value>,
    root_entry_skills: bool,
    omissions: &mut Vec<Omission>,
) -> Result<Vec<PathBuf>> {
    let mut selected = Vec::new();
    let default_dir = Path::new("skills");
    if !root_entry_skills && directory_exists(root, default_dir)? {
        selected.extend(scan_skills(root, default_dir)?);
    } else if manifest_skills.is_none() && entry_skills.is_none() {
        selected.extend(skill_file(root, Path::new(""))?);
    }
    for value in [manifest_skills, entry_skills].into_iter().flatten() {
        for path in declared_paths(value, "skills", omissions)? {
            if !directory_exists(root, &path)? {
                bail!("skills directory `{}` does not exist", path.display());
            }
            if let Some(file) = skill_file(root, &path)? {
                selected.push(file);
            } else {
                selected.extend(scan_skills(root, &path)?);
            }
        }
    }
    Ok(selected)
}

fn report_unsupported(
    manifest: &Map<String, Value>,
    additions: Option<&Map<String, Value>>,
    omissions: &mut Vec<Omission>,
) {
    for (prefix, definition) in [("", Some(manifest)), ("marketplace.", additions)] {
        if let Some(definition) = definition {
            for field in ["outputStyles", "themes", "experimental.themes"] {
                let declared = if field == "experimental.themes" {
                    marketplace::has_experimental_themes(definition)
                } else {
                    definition.contains_key(field)
                };
                if declared {
                    omissions.push(Omission::field(
                        format!("{prefix}{field}"),
                        "Claude component has no import mapping",
                    ));
                }
            }
        }
    }
}

fn declared_paths(
    value: &Value,
    field: &str,
    omissions: &mut Vec<Omission>,
) -> Result<Vec<PathBuf>> {
    let values = value
        .as_array()
        .map_or_else(|| std::slice::from_ref(value), Vec::as_slice);
    let mut result = Vec::new();
    for (index, value) in values.iter().enumerate() {
        let label = if values.len() > 1 {
            format!("{field}[{index}]")
        } else {
            field.to_owned()
        };
        match value {
            Value::String(raw) => result.push(paths::declared(raw, field)?),
            Value::Object(commands) if field == "commands" => {
                for name in commands.keys() {
                    omissions.push(Omission::field(
                        format!("{label}.{name}"),
                        "named command definitions have no import mapping",
                    ));
                }
            },
            _ => omissions.push(Omission::field(label, "expected a local component path")),
        }
    }
    Ok(result)
}

fn directory_exists(root: &Path, path: &Path) -> Result<bool> {
    match paths::inspect(root, path)? {
        Some(kind) if kind.is_dir() => Ok(true),
        Some(_) => bail!("`{}` must be a directory", root.join(path).display()),
        None => Ok(false),
    }
}

fn explicit_files(
    root: &Path,
    path: PathBuf,
    kind: ComponentKind,
    extension: &str,
) -> Result<Vec<PathBuf>> {
    let info = paths::inspect(root, &path)?
        .ok_or_else(|| miette!("selected path `{}` does not exist", path.display()))?;
    if info.is_dir() && kind != ComponentKind::Agent {
        return scan_files(root, &path, extension);
    }
    if !info.is_file() || path.extension().is_none_or(|ext| ext != extension) {
        bail!(
            "selected path `{}` must be a regular .{extension} file",
            path.display()
        );
    }
    Ok(vec![path])
}

fn skill_file(root: &Path, dir: &Path) -> Result<Option<PathBuf>> {
    let path = dir.join("SKILL.md");
    match paths::inspect(root, &path)? {
        Some(kind) if kind.is_file() => Ok(Some(path)),
        Some(_) => bail!("`{}` must be a regular file", root.join(&path).display()),
        None => Ok(None),
    }
}

fn scan_skills(root: &Path, dir: &Path) -> Result<Vec<PathBuf>> {
    let mut skills = Vec::new();
    for entry in std::fs::read_dir(root.join(dir))
        .into_diagnostic()
        .wrap_err_with(|| format!("reading skills directory `{}`", root.join(dir).display()))?
    {
        let entry = entry.into_diagnostic()?;
        let path = dir.join(entry.file_name());
        if paths::require(&entry.path())?.is_dir() {
            skills.extend(skill_file(root, &path)?);
        }
    }
    Ok(skills)
}

fn scan_files(root: &Path, dir: &Path, extension: &str) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in WalkDir::new(root.join(dir))
        .min_depth(1)
        .follow_links(false)
    {
        let entry = entry.into_diagnostic()?;
        if entry.file_type().is_symlink() {
            bail!("linked input path `{}`", entry.path().display());
        }
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == extension) && !entry.file_type().is_dir() {
            if !entry.file_type().is_file() {
                bail!("`{}` must be a regular file", path.display());
            }
            files.push(
                path.strip_prefix(root)
                    .expect("walk starts below root")
                    .to_owned(),
            );
        }
    }
    Ok(files)
}

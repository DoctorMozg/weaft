use miette::{IntoDiagnostic, Result, WrapErr, bail};
use serde_json::{Map, Value};
use std::fs::{self, File, FileType};
use std::io::{BufReader, ErrorKind};
use std::path::{Component, Path, PathBuf};

pub(super) fn checked_dir(path: &Path) -> Result<PathBuf> {
    let path = checked_absolute(path)?;
    if !require(&path)?.is_dir() {
        bail!("`{}` must be a directory", path.display());
    }
    Ok(path)
}

pub(super) fn checked_file(path: &Path) -> Result<PathBuf> {
    let path = checked_absolute(path)?;
    regular_file(&path)?;
    Ok(path)
}

fn checked_absolute(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path).into_diagnostic()?;
    let mut normalized = PathBuf::new();
    let mut parts = absolute.components().peekable();
    while let Some(part) = parts.next() {
        match part {
            Component::ParentDir => {
                normalized.pop();
            },
            Component::Prefix(_) | Component::RootDir => normalized.push(part),
            Component::Normal(_) => {
                normalized.push(part);
                let kind = require(&normalized)?;
                if parts.peek().is_some() && !kind.is_dir() {
                    bail!("`{}` must be a directory", normalized.display());
                }
            },
            Component::CurDir => {},
        }
    }
    Ok(normalized)
}

pub(super) fn declared(raw: &str, field: &str) -> Result<PathBuf> {
    if !raw.starts_with("./") && raw != "." {
        bail!("{field} path `{raw}` must begin with ./");
    }
    let path = relative(raw, field)?;
    if path.as_os_str().is_empty() && field != "skills" && field != "marketplace source" {
        bail!("{field} path `{raw}` must identify a component below the plugin root");
    }
    Ok(path)
}

pub(super) fn relative(raw: &str, field: &str) -> Result<PathBuf> {
    let path = Path::new(raw);
    if raw.is_empty()
        || raw.contains(['\\', ':', '\0'])
        || path
            .components()
            .any(|part| !matches!(part, Component::CurDir | Component::Normal(_)))
    {
        bail!("{field} path `{raw}` must stay within its root");
    }
    Ok(path
        .components()
        .filter(|part| *part != Component::CurDir)
        .collect())
}

pub(super) fn inspect(root: &Path, relative: &Path) -> Result<Option<FileType>> {
    if relative.as_os_str().is_empty() {
        return Ok(Some(require(root)?));
    }
    let mut path = root.to_path_buf();
    let mut parts = relative.components().peekable();
    while let Some(part) = parts.next() {
        path.push(part);
        let Some(kind) = lstat(&path)? else {
            return Ok(None);
        };
        if parts.peek().is_none() {
            return Ok(Some(kind));
        }
        if !kind.is_dir() {
            bail!("`{}` must be a directory", path.display());
        }
    }
    unreachable!("nonempty relative path")
}

fn lstat(path: &Path) -> Result<Option<FileType>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_symlink() => bail!("linked input path `{}`", path.display()),
        Ok(meta) => Ok(Some(meta.file_type())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error)
            .into_diagnostic()
            .wrap_err_with(|| format!("inspecting input path `{}`", path.display())),
    }
}

pub(super) fn require(path: &Path) -> Result<FileType> {
    lstat(path)?.ok_or_else(|| miette::miette!("input path `{}` does not exist", path.display()))
}

fn regular_file(path: &Path) -> Result<()> {
    if !require(path)?.is_file() {
        bail!("`{}` must be a regular file", path.display());
    }
    Ok(())
}

pub(super) fn optional_object(root: &Path, relative: &Path) -> Result<Option<Map<String, Value>>> {
    if inspect(root, relative)?.is_none() {
        return Ok(None);
    }
    object(&root.join(relative)).map(Some)
}

pub(super) fn object(path: &Path) -> Result<Map<String, Value>> {
    regular_file(path)?;
    let file = File::open(path)
        .into_diagnostic()
        .wrap_err_with(|| format!("opening input `{}`", path.display()))?;
    // Parse errors can quote a value. Only emit its location to keep credentials out of diagnostics.
    serde_json::from_reader(BufReader::new(file)).map_err(|error| {
        miette::miette!(
            "expected a JSON object in `{}` (line {}, column {})",
            path.display(),
            error.line(),
            error.column()
        )
    })
}

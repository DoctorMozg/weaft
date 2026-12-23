//! Canonical authored names for per-host file variants.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Check whether a source path component contains the variant marker.
pub fn has_variant_marker(name: &OsStr) -> bool {
    name.as_encoded_bytes().windows(2).any(|pair| pair == b"##")
}

/// Return the stripped name only when the source uses the registry's canonical variant spelling.
pub fn variant_path(path: &Path) -> Result<Option<(PathBuf, &'static str)>, String> {
    if path
        .parent()
        .is_some_and(|parent| parent.iter().any(has_variant_marker))
    {
        return Err("variant markers are only allowed in file names".into());
    }
    let Some(name) = path.file_name().filter(|name| has_variant_marker(name)) else {
        return Ok(None);
    };
    let name = name.to_str().ok_or("variant file name is not UTF-8")?;
    let Some((stem, suffix)) = name.split_once("##") else {
        return Ok(None);
    };
    if stem.is_empty() || suffix.contains("##") {
        return Err("expected a nonempty stem and exactly one variant marker".into());
    }
    let (id, extension) = suffix
        .find('.')
        .map_or((suffix, ""), |dot| suffix.split_at(dot));
    let host = crate::capability::by_id(id).ok_or_else(|| {
        let ids = crate::capability::known_ids();
        format!(
            "unknown variant host `{id}`; expected one of: {}",
            ids.join(", ")
        )
    })?;
    let dest = format!("{stem}{extension}");
    let dest_path = Path::new(&dest);
    let canonical = match dest_path.extension().and_then(|ext| ext.to_str()) {
        Some(ext) => format!(
            "{}##{}.{ext}",
            dest_path.file_stem().expect("file stem").to_string_lossy(),
            host.id
        ),
        None => format!("{dest}##{}", host.id),
    };
    if name != canonical {
        return Err(format!("noncanonical variant spelling; use `{canonical}`"));
    }
    Ok(Some((path.with_file_name(dest), host.id)))
}

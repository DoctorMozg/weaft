//! Exact-byte provenance for an emitted scan.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path};

use serde::Serialize;

use crate::finding::{Finding, Source};
use crate::hosts::{SourceMap, SourceMapError, fnv1a64_hex};

/// Whether the caller supplied a sidecar and the reader recognized it.
#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    None,
    Used,
    Unreadable,
    Unsupported,
}

/// Mapping status and stale count are additive output fields for emitted scans.
#[derive(Serialize)]
pub struct Summary {
    #[serde(rename = "sourcemap")]
    status: Status,
    #[serde(rename = "sourcemap_stale")]
    stale: usize,
}

/// Attach verified provenance after rules run so sidecar failures never affect severity.
pub fn attach(root: &Path, sidecar: Option<&Path>, findings: &mut [Finding]) -> Summary {
    let (status, files) = match sidecar.map(read) {
        None => (Status::None, Vec::new()),
        Some(Ok(map)) => (Status::Used, map.files),
        Some(Err(SourceMapError::Unreadable)) => (Status::Unreadable, Vec::new()),
        Some(Err(SourceMapError::UnsupportedVersion(_))) => (Status::Unsupported, Vec::new()),
    };
    let mut by_path = BTreeMap::new();
    for file in files {
        let Some(bytes) = emitted_bytes(root, &file.path) else {
            continue;
        };
        if fnv1a64_hex(&bytes) != file.fnv1a64 {
            // A stale row invalidates attribution for this path regardless of row order.
            by_path.insert(file.path, None);
            continue;
        }
        by_path.entry(file.path).or_insert_with(|| {
            Some(
                file.sources
                    .into_iter()
                    .map(|entry| Source {
                        artifact: entry.artifact,
                        source_path: entry.source_path,
                    })
                    .collect::<Vec<_>>(),
            )
        });
    }
    for finding in findings {
        if let Some(sources) = by_path.get(&finding.path).and_then(Option::as_ref) {
            finding.sources.clone_from(sources);
        }
        let authored = finding
            .related_path
            .as_ref()
            .and_then(|related| by_path.get(related))
            .and_then(Option::as_deref)
            .and_then(|sources| match sources {
                [source] => Some(source.source_path.as_str()),
                _ => None,
            });
        finding.explain_related(authored);
    }
    Summary {
        status,
        stale: by_path.values().filter(|sources| sources.is_none()).count(),
    }
}

/// The explicitly named sidecar may be outside the emitted root.
fn read(path: &Path) -> Result<SourceMap, SourceMapError> {
    let bytes = read_regular_file(path).ok_or(SourceMapError::Unreadable)?;
    let json = std::str::from_utf8(&bytes).map_err(|_| SourceMapError::Unreadable)?;
    SourceMap::from_json(json)
}

/// Sidecar entries may only name files under the canonical emitted root.
fn emitted_bytes(root: &Path, relative: &str) -> Option<Vec<u8>> {
    let path = Path::new(relative);
    if (cfg!(windows) && relative.contains('\\'))
        || relative
            .split('/')
            .any(|part| matches!(part, "" | "." | ".."))
        || !path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return None;
    }
    let path = root.join(path).canonicalize().ok()?;
    if !path.starts_with(root) {
        return None;
    }
    read_regular_file(&path)
}

/// Refuse special files before reading so a sidecar cannot block on a FIFO.
fn read_regular_file(path: &Path) -> Option<Vec<u8>> {
    if !fs::metadata(path).ok()?.is_file() {
        return None;
    }
    fs::read(path).ok()
}

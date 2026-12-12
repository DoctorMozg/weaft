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

impl Summary {
    /// Unavailable maps cannot contribute stale entries.
    const fn unavailable(status: Status) -> Self {
        Self { status, stale: 0 }
    }
}

/// Attach verified provenance after rules run so sidecar failures never affect severity.
pub fn attach(root: &Path, sidecar: Option<&Path>, findings: &mut Vec<Finding>) -> Summary {
    let Some(sidecar) = sidecar else {
        return Summary::unavailable(Status::None);
    };
    let map = match read(sidecar) {
        Ok(map) => map,
        Err(SourceMapError::Unreadable) => return Summary::unavailable(Status::Unreadable),
        Err(SourceMapError::UnsupportedVersion(_)) => {
            return Summary::unavailable(Status::Unsupported);
        },
    };
    let mut by_path = BTreeMap::new();
    for file in map.files {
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
    *findings = std::mem::take(findings)
        .into_iter()
        .map(
            |finding| match by_path.get(&finding.path).and_then(Option::as_ref) {
                Some(sources) => finding.with_sources(sources.clone()),
                None => finding,
            },
        )
        .collect();
    Summary {
        status: Status::Used,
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
    if relative.contains('\\')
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

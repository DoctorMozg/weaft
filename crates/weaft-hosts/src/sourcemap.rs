//! Source map sidecar shared by the compiler and the emitted-file linter.

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The sidecar format version supported by this crate.
pub const VERSION: u32 = 1;

/// Provenance for the files emitted for one host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceMap {
    pub version: u32,
    pub files: Vec<SourceMapFile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub omitted: Vec<SourceMapOmitted>,
}

/// A file deliberately excluded from this host by its authored condition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceMapOmitted {
    pub path: String,
    pub source_path: String,
    pub when: String,
}

/// An emitted file and its contributing artifacts in section order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceMapFile {
    /// Path relative to the host output directory, with slash separators.
    pub path: String,
    /// Digest of the emitted bytes as 16 lowercase hexadecimal digits.
    pub fnv1a64: String,
    pub sources: Vec<SourceEntry>,
}

/// The project artifact responsible for a section of an emitted file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceEntry {
    pub artifact: String,
    /// An open set so readers can retain unfamiliar artifact kinds.
    pub kind: String,
    /// Path relative to the project root, with slash separators.
    pub source_path: String,
}

/// Why a sidecar could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceMapError {
    Unreadable,
    UnsupportedVersion(u32),
}

impl fmt::Display for SourceMapError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable => formatter.write_str("unreadable source map JSON"),
            Self::UnsupportedVersion(version) => {
                write!(formatter, "unsupported source map version {version}")
            },
        }
    }
}

impl std::error::Error for SourceMapError {}

impl SourceMap {
    /// Serialize as pretty JSON with a trailing newline, preserving file and source order.
    pub fn to_json(&self) -> String {
        let mut json = serde_json::to_string_pretty(self)
            .expect("source maps contain only JSON-compatible data");
        json.push('\n');
        json
    }

    /// Read a supported sidecar, ignoring additive fields.
    pub fn from_json(json: &str) -> Result<Self, SourceMapError> {
        /// Decode the version even if a future format changes the rest of the schema.
        #[derive(Deserialize)]
        struct Header {
            version: u32,
        }

        if !json.trim_start().starts_with('{') {
            return Err(SourceMapError::Unreadable);
        }
        let header: Header = serde_json::from_str(json).map_err(|_| SourceMapError::Unreadable)?;
        if header.version != VERSION {
            return Err(SourceMapError::UnsupportedVersion(header.version));
        }
        serde_json::from_str(json).map_err(|_| SourceMapError::Unreadable)
    }
}

/// Compute the 64-bit FNV-1a digest of the emitted bytes.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for &byte in bytes {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Format the digest as 16 lowercase hexadecimal digits, including leading zeroes.
pub fn fnv1a64_hex(bytes: &[u8]) -> String {
    format!("{:016x}", fnv1a64(bytes))
}

/// Locate a host's sidecar under the build output root.
pub fn sidecar_path(out: &Path, host_id: &str) -> PathBuf {
    out.join(".weaft").join(format!("{host_id}.sourcemap.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_display_their_reason() {
        assert_eq!(
            SourceMapError::Unreadable.to_string(),
            "unreadable source map JSON"
        );
        assert_eq!(
            SourceMapError::UnsupportedVersion(7).to_string(),
            "unsupported source map version 7"
        );
    }

    #[test]
    fn from_json_classifies_unreadable_and_unsupported_input() {
        let cases = [
            ("not json", "nope", SourceMapError::Unreadable),
            ("array", "[1]", SourceMapError::Unreadable),
            ("no version", "{\"files\": []}", SourceMapError::Unreadable),
            (
                "future version with other schema",
                "{\"version\": 2, \"layout\": \"new\"}",
                SourceMapError::UnsupportedVersion(2),
            ),
            (
                "version 0",
                "{\"version\": 0, \"files\": []}",
                SourceMapError::UnsupportedVersion(0),
            ),
            (
                "supported version, broken body",
                "{\"version\": 1, \"files\": 3}",
                SourceMapError::Unreadable,
            ),
        ];
        for (case, json, expected) in cases {
            assert_eq!(SourceMap::from_json(json), Err(expected), "{case}");
        }
    }
}

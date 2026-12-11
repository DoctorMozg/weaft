//! Files and host selections shared by lint rules.

use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::discovery::{Entry, FileKind};

/// One installed file selected for checking.
pub struct CheckedFile {
    /// Root-relative path with slash separators.
    pub rel: String,
    /// Absolute installed path, including a symlink's own name.
    #[expect(
        dead_code,
        reason = "rules will use the absolute path for related files"
    )]
    pub abs: PathBuf,
    /// Kind reported for this file.
    pub kind: FileKind,
    /// Discovery entry, absent for an explicitly named prompt.
    pub entry: Option<&'static Entry>,
    /// UTF-8 input supplied to the rule engine.
    #[cfg_attr(not(test), expect(dead_code, reason = "rule execution lands in U16"))]
    pub contents: String,
}

/// Inventory and selections for one invocation.
pub struct Context {
    /// Scan and configuration root.
    pub root: PathBuf,
    /// Selected host IDs.
    pub hosts: BTreeSet<&'static str>,
    /// Selected profile IDs.
    #[expect(dead_code, reason = "profile selection lands with configuration")]
    pub profiles: BTreeSet<&'static str>,
    /// Checked files in report order.
    pub files: Vec<CheckedFile>,
}

impl Context {
    /// Whether the selected host reads this installed file.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "host-specific rules land in U16")
    )]
    pub fn host_reads(&self, host: &str, file: &CheckedFile) -> bool {
        self.hosts.contains(host)
            && file.entry.is_some_and(|entry| {
                entry.primary == Some(host)
                    || entry.readers.iter().any(|reader| reader.host == host)
            })
    }
}

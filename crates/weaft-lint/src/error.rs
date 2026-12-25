//! The failure type that ends a run with exit code 2.

use std::fmt;
use std::io;
use std::path::Path;

use crate::finding::Finding;
/// Failure that makes a run invalid and exits with code 2.
pub struct ToolError {
    /// Diagnostic shown to the caller.
    pub message: String,
    /// Notices collected before the scan failed.
    pub notices: Vec<Finding>,
}

impl ToolError {
    /// Make a diagnostic for a failed run.
    pub fn new(message: String) -> Self {
        Self {
            message,
            notices: Vec::new(),
        }
    }

    /// Preserve the path and the original I/O diagnostic.
    pub fn io(action: &str, path: &Path, error: &io::Error) -> Self {
        Self::new(format!("cannot {action} {}: {error}", path.display()))
    }
}

impl fmt::Debug for ToolError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ToolError")
            .field("message", &self.message)
            .field("notice_count", &self.notices.len())
            .finish()
    }
}

impl fmt::Display for ToolError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ToolError {}

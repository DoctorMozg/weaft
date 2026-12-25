use crate::diag::Diagnostic;
use crate::fs::CompanionFile;
use crate::variants::VariantInventory;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharedResourceDecl {
    pub from: String,
    pub plugins: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct SharedResource {
    pub root: PathBuf,
    pub from: String,
    pub plugins: Vec<String>,
    /// Inventory paths are relative to the declared directory.
    pub files: VariantInventory<CompanionFile>,
    pub(crate) members: Vec<CompanionFile>,
}

impl SharedResource {
    pub fn serves(&self, plugin: &str) -> bool {
        self.plugins.iter().any(|name| name == plugin)
    }

    pub fn diagnostics<'a>(
        &'a self,
        project_root: &Path,
        host: Option<&'static str>,
    ) -> impl Iterator<Item = Diagnostic> + 'a {
        let prefix = self
            .root
            .strip_prefix(project_root)
            .unwrap_or(&self.root)
            .to_path_buf();
        self.files.diagnostics_at(prefix, None, host)
    }
}

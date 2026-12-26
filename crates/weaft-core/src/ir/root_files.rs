use crate::fs::CompanionFile;
use crate::variants::VariantInventory;
use std::path::PathBuf;

#[derive(Debug, Clone, Default)]
pub struct RootFiles {
    pub files: VariantInventory<CompanionFile>,
    pub(crate) members: Vec<CompanionFile>,
    pub readme: Option<CompanionFile>,
    pub icon: Option<Icon>,
    pub workflows: Vec<CompanionFile>,
}

#[derive(Debug, Clone)]
pub struct Icon {
    pub source: CompanionFile,
    pub(crate) extension: String,
}

impl Icon {
    /// Fill the package's single icon destination from the validated source extension.
    pub fn destination(&self, template: &str) -> PathBuf {
        template.replace("{ext}", &self.extension).into()
    }
}

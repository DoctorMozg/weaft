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
    pub declared: Vec<DeclaredPackageFile>,
}

#[derive(Debug, Clone)]
pub struct DeclaredPackageFile {
    pub path: String,
    pub targets: Vec<String>,
    pub mode: u32,
    pub source: CompanionFile,
    /// Authored `SKILL.md` path for a declaration owned by a directory skill.
    pub skill_owner: Option<PathBuf>,
}

impl RootFiles {
    pub fn declares_source(&self, path: &std::path::Path) -> bool {
        self.declared
            .iter()
            .any(|file| file.source.authored == path)
    }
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

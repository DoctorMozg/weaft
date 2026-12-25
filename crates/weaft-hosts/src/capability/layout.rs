//! Where a kind's output lands and what the host does with the kind.

use serde::Serialize;

use crate::kind::ArtifactKind;

/// What a host does with an artifact of a given kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    /// Emit a real file for this kind.
    Native,
    /// Fold this kind into another kind's output (e.g. an instruction into a merged file).
    Fold { into: ArtifactKind },
    /// The host cannot represent this kind; the pipeline emits a warning instead of a file.
    Drop,
}

/// Where an emitted file lands and whether artifacts merge into it.
/// `path_template` is substituted at emit time, e.g. `"skills/{name}/SKILL.md"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Layout {
    pub path_template: &'static str,
    pub merge: bool,
}

impl Layout {
    /// Whether each artifact gets its own directory, which other files can ship in.
    #[must_use]
    pub fn has_skill_directory(&self) -> bool {
        !self.merge && self.path_template.ends_with("/{name}/SKILL.md")
    }
}

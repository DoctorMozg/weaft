use serde::{Deserialize, Serialize};

/// One `template_imports` entry: bind `names` from the module at `from`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateImport {
    pub from: String,
    pub names: Vec<String>,
}

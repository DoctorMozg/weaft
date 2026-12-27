//! Apply an explicit, reported transformation to the imported package README.

use super::{Payload, Plan, read};
use crate::commands::import_claude::inventory;
use crate::commands::import_claude::selection::{ComponentKind, Selection};
use miette::Result;
use std::path::Path;

impl Plan<'_> {
    pub(super) fn rewrite_readme_links(&mut self, selected: &Selection) -> Result<()> {
        let path = Path::new("README.md");
        let Some(payload) = self.output.files.get_mut(&self.plugin_root.join(path)) else {
            return Ok(());
        };
        let Payload::Copied(source, mode) = payload else {
            return Ok(());
        };
        let bytes = read(&self.output.root, source)?;
        let Ok(text) = std::str::from_utf8(&bytes) else {
            return Ok(());
        };
        let skills = selected
            .components
            .iter()
            .filter_map(|item| {
                let path = item.path.as_path();
                let destination = self.mappings.get(path)?;
                (item.kind == ComponentKind::Skill).then_some((path, destination.as_path()))
            })
            .collect();
        let (output, rewrites) = inventory::rewrite_readme_links(text, &skills);
        if !rewrites.is_empty() {
            let entry = self
                .output
                .report
                .entries
                .iter_mut()
                .find(|entry| entry.source == *path)
                .expect("planned README copy");
            entry.component = "generated-readme";
            self.output.report.readme_link_rewrites = rewrites;
            *payload = Payload::Edited(output, *mode);
        }
        Ok(())
    }
}

//! opencode backend.
//!
//! A thin shell like the other v2 backends: the host's layout, frontmatter keys, and
//! disposition are all matrix data (`weaft_hosts::capability::OPENCODE`), so the generic
//! [`crate::target::Target::emit_artifact`] default produces the files. For reference, the matrix
//! declares: skills → `.opencode/skills/<name>/SKILL.md` with the Claude YAML-frontmatter
//! field shape; subagents → `.opencode/agent/<name>.md` (note the singular `agent/`
//! segment, distinct from the `agents/` of claude/cursor) with `description`/`mode`/`model`
//! (ADR-0008: no `name`, no Claude `tools` list). opencode needs no value transforms, so it keeps the
//! default no-op [`crate::target::Target::field_transforms`].

use crate::emitted::EmittedFile;
use crate::opencode_plugin::render_index_ts;
use crate::package::PluginPackage;
use crate::package::{opencode_packages, validate_manifest_values};
use crate::target::Target;
use weaft_core::diag::Diagnostic;
use weaft_core::plugin::{Marketplace, package_root};
use weaft_hosts::capability::{self, HostCapabilities};

pub struct Opencode;

impl Target for Opencode {
    fn capabilities(&self) -> &'static HostCapabilities {
        &capability::OPENCODE
    }

    fn package_files(
        &self,
        _host: &HostCapabilities,
        packages: &[PluginPackage<'_>],
        _marketplace: Option<&Marketplace>,
    ) -> Result<Vec<EmittedFile>, Vec<Diagnostic>> {
        let active = opencode_packages(packages);

        let mut errors = Vec::new();
        for pkg in &active {
            validate_manifest_values(pkg, self.id(), &mut errors);
        }
        if !errors.is_empty() {
            return Err(errors);
        }

        let mut files = Vec::new();
        for pkg in active {
            let mut file = EmittedFile::text(
                package_root(pkg.name).join("index.ts"),
                render_index_ts(pkg),
            );
            file.plugin = Some(pkg.name.to_owned());
            files.push(file);
        }
        Ok(files)
    }
}

#[cfg(test)]
#[path = "opencode_tests.rs"]
mod tests;

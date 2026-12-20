//! opencode backend.
//!
//! A thin shell like the other v2 backends: the host's layout, frontmatter keys, and
//! disposition are all matrix data (`weaft_hosts::capability::OPENCODE`), so the generic
//! [`crate::Target::emit_artifact`] default produces the files. For reference, the matrix
//! declares: skills → `.opencode/skills/<name>/SKILL.md` with the Claude YAML-frontmatter
//! field shape; subagents → `.opencode/agent/<name>.md` (note the singular `agent/`
//! segment, distinct from the `agents/` of claude/cursor) with `description`/`mode`/`model`
//! (ADR-0008: no `name`, no Claude `tools` list). opencode needs no value transforms, so it keeps the
//! default no-op [`crate::Target::field_transforms`].

use crate::opencode_plugin::render_index_ts;
use crate::package::{opencode_packages, validate_manifest_values};
use crate::{EmittedFile, PluginPackage, Target};
use weaft_core::diag::Diagnostic;
use weaft_core::plugin::{Marketplace, package_root};
use weaft_hosts::capability::{self, HostCapabilities};

pub struct Opencode;

impl Target for Opencode {
    fn id(&self) -> &'static str {
        "opencode"
    }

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
mod tests {
    use super::Opencode;
    use crate::{InlineArtifact, PluginPackage, Target};
    use weaft_core::plugin::PluginManifest;
    use weaft_hosts::capability;
    use weaft_hosts::kind::ArtifactKind;
    use weaft_hosts::rules;

    fn inline_skill(name: &str) -> InlineArtifact {
        InlineArtifact {
            kind: ArtifactKind::Skill,
            name: name.into(),
            description: "Desc.".into(),
            body: "Hi.\n".into(),
            fields: Vec::new(),
        }
    }

    #[test]
    fn package_files_validates_manifest_and_sorts_by_name() {
        let bad_manifest = PluginManifest {
            version: Some("1.0.0\nalert(1)".into()),
            ..PluginManifest::default()
        };
        let bad_pkg = PluginPackage {
            name: "alpha",
            manifest: &bad_manifest,
            icon_path: None,
            files: Vec::new(),
            inline: vec![inline_skill("s")],
        };
        let err = Opencode
            .package_files(&capability::OPENCODE, &[bad_pkg], None)
            .unwrap_err();
        assert_eq!(err.len(), 1, "expected WLP006; got: {err:#?}");
        assert_eq!(err[0].rule(), &rules::WLP006);

        let good_manifest = PluginManifest::default();
        let pkgs = [
            PluginPackage {
                name: "zeta",
                manifest: &good_manifest,
                icon_path: None,
                files: Vec::new(),
                inline: vec![inline_skill("z")],
            },
            PluginPackage {
                name: "alpha",
                manifest: &good_manifest,
                icon_path: None,
                files: Vec::new(),
                inline: vec![inline_skill("a")],
            },
        ];
        let files = Opencode
            .package_files(&capability::OPENCODE, &pkgs, None)
            .unwrap();
        let names: Vec<_> = files.iter().map(|f| f.plugin.as_deref()).collect();
        assert_eq!(names, [Some("alpha"), Some("zeta")]);
    }
}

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

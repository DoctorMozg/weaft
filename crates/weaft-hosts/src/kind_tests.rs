use super::*;

/// The five prose kinds are the only ones a source *folder* maps to. The four
/// manifest-only kinds (mcp_server / settings / plugin / ignore) are singleton config
/// and must NOT be reachable through folder lookup.
const PROSE_FOLDERS: [(&str, ArtifactKind); 5] = [
    ("skills", ArtifactKind::Skill),
    ("agents", ArtifactKind::Subagent),
    ("instructions", ArtifactKind::Instruction),
    ("commands", ArtifactKind::Command),
    ("hooks", ArtifactKind::Hook),
];

#[test]
fn from_folder_maps_each_prose_folder() {
    for (folder, expected) in PROSE_FOLDERS {
        assert_eq!(
            ArtifactKind::from_folder(folder),
            Some(expected),
            "folder {folder:?} should map to {expected:?}",
        );
    }
}

#[test]
fn from_folder_rejects_manifest_only_kinds() {
    // These kinds are declared in weaft.yaml, never discovered by folder name.
    for folder in ["mcp_server", "settings", "plugin", "ignore"] {
        assert_eq!(
            ArtifactKind::from_folder(folder),
            None,
            "manifest-only folder {folder:?} must not resolve to a kind",
        );
    }
}

#[test]
fn from_folder_rejects_unknown_folder() {
    assert_eq!(ArtifactKind::from_folder("not_a_folder"), None);
    assert_eq!(ArtifactKind::from_folder(""), None);
}

#[test]
fn all_is_the_closed_set_in_index_order() {
    // Extending the set is a governance act per C-ARTIFACT-KINDS; the array-backed
    // capability table keys on `index()`, so it must equal the position here.
    let expected = [
        ArtifactKind::Instruction,
        ArtifactKind::Skill,
        ArtifactKind::Subagent,
        ArtifactKind::Command,
        ArtifactKind::McpServer,
        ArtifactKind::Settings,
        ArtifactKind::Plugin,
        ArtifactKind::Hook,
        ArtifactKind::Ignore,
    ];
    assert_eq!(ArtifactKind::all(), &expected);
    for (position, kind) in expected.into_iter().enumerate() {
        assert_eq!(kind.index(), position, "{kind:?}");
    }
}

#[test]
fn as_str_roundtrips_through_from_folder_for_prose_kinds() {
    // For the five folder-backed kinds, the string label must be exactly the folder
    // name, so as_str -> from_folder is the identity.
    for (folder, kind) in PROSE_FOLDERS {
        assert_eq!(
            kind.as_str(),
            folder,
            "{kind:?}.as_str() should equal its source folder name",
        );
        assert_eq!(
            ArtifactKind::from_folder(kind.as_str()),
            Some(kind),
            "as_str -> from_folder must round-trip for {kind:?}",
        );
    }
}

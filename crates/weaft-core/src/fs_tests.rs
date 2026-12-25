use super::*;

#[test]
fn no_assets_dir_yields_empty() {
    let tmp = std::env::temp_dir().join(format!("weaft-fs-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    assert!(list_assets(&tmp).unwrap().is_empty());
    drop(std::fs::remove_dir_all(&tmp));
}

// BEGIN D13 TOKEN COMPANION PROBE FS FIXTURES
#[test]
fn strict_companion_walk_preserves_directory_failure_order() {
    use crate::test_support::Tree;

    let tree = Tree::new("strict-companion-failure-order", "");
    tree.file("skills/check/a-early/SKILL.md", "nested")
        .file("skills/check/m-usable/notes.md", "independent")
        .file("skills/check/z-late/SKILL.md", "nested");
    let root = tree.root().canonicalize().unwrap();
    let owner = tree.root().join("skills/check");
    for path in ["z-late/SKILL.md", "a-early/SKILL.md"] {
        let error =
            walk_companions(&root, &owner, owner.canonicalize().unwrap(), true).unwrap_err();
        let WeftError::Read {
            path: found,
            source,
        } = error
        else {
            panic!("unexpected companion walk error: {error:?}");
        };
        assert_eq!(found, owner.join(path));
        assert_eq!(source.kind(), ErrorKind::InvalidData);
        assert_eq!(source.to_string(), "nested SKILL.md in skill directory");
        std::fs::remove_file(found).unwrap();
    }
    let inventory = walk_companions(&root, &owner, owner.canonicalize().unwrap(), true).unwrap();
    let files: Vec<_> = inventory
        .files
        .into_iter()
        .map(|file| file.authored)
        .collect();
    assert_eq!(files, [owner.join("m-usable/notes.md")]);
}
// END D13 TOKEN COMPANION PROBE FS FIXTURES

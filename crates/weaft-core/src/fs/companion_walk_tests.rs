use super::*;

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

#[test]
fn companion_files_collects_safe_pruned_files_under_nested_skill_without_extra_errors() {
    use crate::test_support::Tree;

    let tree = Tree::new("companion-walk-pruned-files", "");
    tree.file("skills/check/usable.md", "Healthy sibling.")
        .file("skills/check/m-nested/0-before.md", "Before SKILL.md.")
        .file("skills/check/m-nested/0-child/early.md", "Queued child.")
        .file("skills/check/m-nested/SKILL.md", "Nested skill.")
        .file("skills/check/m-nested/z-after.md", "After SKILL.md.")
        .file("skills/check/m-nested/z-child/SKILL.md", "Deeper nested.")
        .file("skills/check/m-nested/z-child/deep.md", "Deeper sibling.")
        .file("skills/check/m-nested/.hidden.md", "Hidden file.");
    let owner = tree.root().join("skills/check");
    #[cfg(unix)]
    let outside = Tree::new("companion-walk-pruned-outside", "");
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        outside.file("ext.md", "Outside unit.");
        symlink("m-nested/z-after.md", owner.join("a-alias.md")).unwrap();
        symlink(".hidden.md", owner.join("m-nested/hidden-link.md")).unwrap();
        symlink(
            outside.root().join("ext.md"),
            owner.join("m-nested/escape.md"),
        )
        .unwrap();
        symlink(".", owner.join("m-nested/loop")).unwrap();
    }

    let walk = companion_files(tree.root(), &owner).unwrap();
    let [WeftError::Read { path, source }] = walk.errors.as_slice() else {
        panic!("unexpected walk errors: {:?}", walk.errors);
    };
    assert_eq!(path, &owner.join("m-nested/SKILL.md"));
    assert_eq!(source.kind(), ErrorKind::InvalidData);
    assert_eq!(source.to_string(), NESTED_SKILL_ERROR);

    let kept: Vec<_> = walk
        .inventory
        .files
        .iter()
        .map(|file| file.authored.as_path())
        .collect();
    assert_eq!(kept, [owner.join("usable.md").as_path()]);

    let pruned: Vec<_> = walk
        .inventory
        .rejected
        .pruned_files
        .iter()
        .map(|file| file.authored.strip_prefix(&owner).unwrap())
        .collect();
    let expected = [
        #[cfg(unix)]
        Path::new("a-alias.md"),
        Path::new("m-nested/0-before.md"),
        Path::new("m-nested/0-child/early.md"),
        Path::new("m-nested/z-after.md"),
        Path::new("m-nested/z-child/deep.md"),
    ];
    assert_eq!(pruned, expected);
}

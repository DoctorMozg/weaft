//! Loading the hooks directory of a project.

use crate::test_support::Tree;

#[test]
fn hooks_that_is_a_plain_file_fails_the_load() {
    let tree = Tree::new("hooks-plain-file", "");
    tree.file("hooks", "not a directory");

    let err = tree.load().expect_err("`hooks` is a file");
    assert_eq!(
        err.to_string(),
        format!(
            "invalid hook declaration {}: `hooks` must be a directory holding hooks/hooks.json; hooks are declared in a regular hooks/hooks.json",
            tree.root().join("hooks").display()
        ),
    );
}

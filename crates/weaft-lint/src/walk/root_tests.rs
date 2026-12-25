use super::collect_tests::{BODY, options};
use crate::file_kind::FileKind;
use crate::run::{build_context, execute};
use crate::test_tree::Tree;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

#[test]
fn root_detection_uses_git_files_and_stops_at_nested_git_markers() {
    let tree = Tree::new();
    tree.git_file(".");
    tree.file("AGENTS.md", BODY);
    tree.dir("pkg/src");
    tree.git_dir("pkg/nested-dir");
    tree.file("pkg/nested-dir/CLAUDE.md", BODY);
    tree.dir("pkg/nested-dir/child");
    tree.git_file("pkg/nested-file");
    tree.file("pkg/nested-file/AGENTS.override.md", BODY);
    tree.dir("pkg/nested-file/child");

    let outer = execute(&options(&[]), &tree.path().join("pkg/src")).unwrap();
    assert_eq!(
        outer.files_checked,
        [("AGENTS.md".to_owned(), FileKind::AgentsMd)]
    );

    let inner = execute(&options(&[]), &tree.path().join("pkg/nested-dir/child")).unwrap();
    assert_eq!(
        inner.files_checked,
        [("CLAUDE.md".to_owned(), FileKind::ClaudeMemory)]
    );

    let inner = execute(&options(&[]), &tree.path().join("pkg/nested-file/child")).unwrap();
    assert_eq!(
        inner.files_checked,
        [("AGENTS.override.md".to_owned(), FileKind::AgentsOverride)]
    );
}

#[test]
fn cwd_parent_components_are_resolved_before_selecting_a_git_root() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("AGENTS.md", BODY);
    tree.git_dir("outer/nested");
    tree.file("outer/nested/CLAUDE.md", BODY);

    let ctx = build_context(&options(&[]), &tree.path().join("outer/nested/..")).unwrap();
    assert_eq!(ctx.root, tree.path());
    let [file] = ctx.files.as_slice() else {
        panic!("expected exactly one file");
    };
    assert_eq!(file.rel, "AGENTS.md");
}

#[test]
fn root_defaults_to_cwd_when_no_git_marker_exists() {
    let bases = [
        std::env::temp_dir(),
        #[cfg(unix)]
        PathBuf::from("/tmp"),
    ];
    let tree = bases
        .iter()
        .find_map(|base| {
            let base = base.canonicalize().ok()?;
            let markerless = base.ancestors().all(|ancestor| {
                fs::symlink_metadata(ancestor.join(".git"))
                    .is_err_and(|error| error.kind() == ErrorKind::NotFound)
            });
            if markerless {
                Tree::new_in(&base).ok()
            } else {
                None
            }
        })
        .unwrap_or_else(|| panic!("no writable fixture base without a .git ancestor: {bases:?}"));
    tree.file("CLAUDE.md", BODY);
    tree.file("pkg/AGENTS.md", BODY);
    let result = execute(&options(&[]), &tree.path().join("pkg")).unwrap();
    assert_eq!(
        result.files_checked,
        [("AGENTS.md".to_owned(), FileKind::AgentsMd)]
    );
}

#[test]
fn root_override_controls_inventory_but_relative_inputs_use_cwd() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("AGENTS.md", BODY);
    tree.file("some/dir/.cursor/rules/a.mdc", BODY);
    for paths in [&[][..], &["some/dir/.cursor/rules/a.mdc"][..]] {
        let mut opts = options(paths);
        opts.root = Some("some/dir".into());
        let result = execute(&opts, tree.path()).unwrap();
        assert_eq!(
            result.files_checked,
            [(".cursor/rules/a.mdc".to_owned(), FileKind::CursorRule)]
        );
    }
}

#[cfg(unix)]
#[test]
fn parent_component_follows_the_directory_links_target() {
    let tree = Tree::new();
    tree.git_dir(".");
    tree.file("AGENTS.md", "Wrong file\n");
    tree.file("elsewhere/AGENTS.md", "Linked file\n");
    tree.dir("elsewhere/child");
    tree.symlink("link", "elsewhere/child");

    let ctx = build_context(&options(&["link/../AGENTS.md"]), tree.path()).unwrap();
    let [file] = ctx.files.as_slice() else {
        panic!("expected exactly one file");
    };
    assert_eq!(file.rel, "elsewhere/AGENTS.md");
    assert_eq!(file.contents, "Linked file\n");
}

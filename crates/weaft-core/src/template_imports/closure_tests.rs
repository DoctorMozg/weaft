use crate::diag::WeftError;
use crate::ir::TemplateImport;
use crate::template_imports::{check, fragment_closure};
use crate::test_support::Tree;

fn declared(from: &str) -> Vec<TemplateImport> {
    vec![TemplateImport {
        from: from.to_owned(),
        names: vec!["helper".to_owned()],
    }]
}

fn include(target: &str) -> String {
    format!("{{% include \"{target}\" %}}\n")
}

fn closure_error(tree: &Tree, from: &str) -> String {
    match fragment_closure(tree.root(), &declared(from)) {
        Err(WeftError::TemplateImport { entry: 0, message }) => message,
        other => panic!("expected a closure error, got {other:?}"),
    }
}

fn check_error(tree: &Tree, from: &str) -> String {
    match check(tree.root(), &declared(from)) {
        Err(WeftError::TemplateImport { entry: 0, message }) => message,
        other => panic!("expected a closure error, got {other:?}"),
    }
}

#[test]
fn closure_follows_literal_deps() {
    let tree = Tree::new("template-imports-closure-deps", "");
    tree.file(
        "fragments/a.j2",
        "{% import \"fragments/b.j2\" as b %}{% from \"weaft/ops.j2\" import confirm %}",
    )
    .file("fragments/b.j2", &include("fragments/c.j2"))
    .file("fragments/c.j2", &include("phases/x.md"));
    let root = tree.root();
    assert_eq!(
        fragment_closure(root, &declared("fragments/a.j2")).unwrap(),
        vec![
            ("fragments/a.j2".to_owned(), root.join("fragments/a.j2")),
            ("fragments/b.j2".to_owned(), root.join("fragments/b.j2")),
            ("fragments/c.j2".to_owned(), root.join("fragments/c.j2")),
        ]
    );
}

#[test]
fn closure_collects_authored_host_siblings_and_their_dependencies() {
    let tree = Tree::new("template-imports-host-closure", "");
    tree.file("fragments/a.j2", &include("fragments/shared.j2"))
        .file("fragments/a##codex.j2", &include("fragments/local.j2"))
        .file("fragments/shared.j2", "Fallback")
        .file("fragments/local##codex.j2", "Codex only")
        .file("fragments/unused##claude-code.j2", "Unrelated");
    let names: Vec<_> = fragment_closure(tree.root(), &declared("fragments/a.j2"))
        .unwrap()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        names,
        [
            "fragments/a##codex.j2",
            "fragments/a.j2",
            "fragments/local##codex.j2",
            "fragments/shared.j2",
        ]
    );
    // Other hosts have no member, but the declaration names a real family.
    check(tree.root(), &declared("fragments/local.j2")).unwrap();
}

#[test]
fn closure_checks_cycles_on_each_hosts_own_selection() {
    let tree = Tree::new("template-imports-host-closure-cycles", "");
    tree.file("fragments/a.j2", "Default A")
        .file("fragments/a##codex.j2", &include("fragments/b.j2"))
        .file("fragments/b.j2", "Default B")
        .file("fragments/b##claude-code.j2", &include("fragments/a.j2"));
    check(tree.root(), &declared("fragments/a.j2")).unwrap();
    tree.file("fragments/b##codex.j2", &include("fragments/a.j2"));
    assert_eq!(
        closure_error(&tree, "fragments/a.j2"),
        "cycle: fragments/a.j2 -> fragments/b.j2 -> fragments/a.j2"
    );
}

#[test]
fn closure_rejects_guarded_members_and_absent_dependency_families() {
    let tree = Tree::new("template-imports-host-closure-guard", "");
    tree.file("fragments/a.j2", "Fallback")
        .file("fragments/a##codex.j2", "---\nwhen: params.t3\n---\nCodex");
    assert_eq!(
        closure_error(&tree, "fragments/a.j2"),
        "guarded by `when:`: fragments/a##codex.j2"
    );
    tree.file("fragments/a##codex.j2", &include("fragments/missing.j2"));
    assert_eq!(
        closure_error(&tree, "fragments/a.j2"),
        "does not exist: fragments/missing.j2"
    );
}

#[test]
fn closure_rejects_cycle_missing_invalid() {
    let two = Tree::new("template-imports-closure-cycle-two", "");
    two.file("fragments/a.j2", &include("fragments/b.j2"))
        .file("fragments/b.j2", &include("fragments/a.j2"));
    assert_eq!(
        closure_error(&two, "fragments/a.j2"),
        "cycle: fragments/a.j2 -> fragments/b.j2 -> fragments/a.j2"
    );

    let inner = Tree::new("template-imports-closure-cycle-inner", "");
    inner
        .file("fragments/a.j2", &include("fragments/b.j2"))
        .file("fragments/b.j2", &include("fragments/c.j2"))
        .file("fragments/c.j2", &include("fragments/b.j2"));
    assert_eq!(
        closure_error(&inner, "fragments/a.j2"),
        "cycle: fragments/b.j2 -> fragments/c.j2 -> fragments/b.j2"
    );

    let missing = Tree::new("template-imports-closure-missing", "");
    assert_eq!(
        closure_error(&missing, "fragments/z.j2"),
        "does not exist: fragments/z.j2"
    );

    let invalid = Tree::new("template-imports-closure-invalid", "");
    invalid.file("fragments/a.j2", &include("fragments/../s.j2"));
    assert_eq!(
        closure_error(&invalid, "fragments/a.j2"),
        "invalid include `fragments/../s.j2` in fragments/a.j2"
    );

    let diamond = Tree::new("template-imports-closure-diamond", "");
    diamond
        .file(
            "fragments/a.j2",
            &format!("{}{}", include("fragments/b.j2"), include("fragments/c.j2")),
        )
        .file("fragments/b.j2", "B")
        .file("fragments/c.j2", &include("fragments/b.j2"));
    let names: Vec<_> = fragment_closure(diamond.root(), &declared("fragments/a.j2"))
        .unwrap()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        names,
        ["fragments/a.j2", "fragments/b.j2", "fragments/c.j2"]
    );
}

#[test]
fn closure_file_checks() {
    let intermediate = Tree::new("template-imports-file-intermediate", "");
    intermediate.file("fragments/x", "not a directory");
    assert_eq!(
        check_error(&intermediate, "fragments/x/a.j2"),
        "not a directory: fragments/x"
    );

    let directory = Tree::new("template-imports-file-directory", "");
    directory.dir("fragments/x.j2");
    assert_eq!(
        check_error(&directory, "fragments/x.j2"),
        "not a regular file: fragments/x.j2"
    );

    let raw = Tree::new("template-imports-file-raw", "");
    raw.file("fragments/a.j2", &include("fragments/x##codex/b.j2"));
    assert_eq!(
        check_error(&raw, "fragments/a.j2"),
        "raw variant: fragments/x##codex/b.j2"
    );

    let guarded = Tree::new("template-imports-file-guarded", "");
    guarded
        .file("fragments/a.j2", &include("fragments/b.j2"))
        .file("fragments/b.j2", "---\nwhen: params.t3\n---\nT3");
    assert_eq!(
        check_error(&guarded, "fragments/a.j2"),
        "guarded by `when:`: fragments/b.j2"
    );

    #[cfg(unix)]
    symlink_checks();
}

#[cfg(unix)]
fn symlink_checks() {
    use std::os::unix::fs::symlink;

    let file = Tree::new("template-imports-file-symlink", "");
    file.file("outside.j2", "{% macro helper() %}{% endmacro %}")
        .dir("fragments");
    symlink("../outside.j2", file.root().join("fragments/a.j2")).unwrap();
    assert_eq!(
        check_error(&file, "fragments/a.j2"),
        "symlink: fragments/a.j2"
    );

    // The target is outside the project and must never be read.
    let dependency = Tree::new("template-imports-file-symlink-dep", "");
    dependency.file("fragments/a.j2", &include("fragments/b.j2"));
    symlink("/etc/hostname", dependency.root().join("fragments/b.j2")).unwrap();
    assert_eq!(
        check_error(&dependency, "fragments/a.j2"),
        "symlink: fragments/b.j2"
    );
}

#[cfg(unix)]
#[test]
fn symlinked_fragments_dir_rejected_in_both_layouts() {
    use std::os::unix::fs::symlink;

    let tail = "template_imports:\n  - {from: fragments/a.j2, names: [helper]}\n";
    let flat = Tree::new("template-imports-symlink-dir-flat", tail);
    let collection = Tree::collection("template-imports-symlink-dir-collection", tail);
    for tree in [&flat, &collection] {
        tree.file("real_fragments/a.j2", "{% macro helper() %}{% endmacro %}");
        symlink("real_fragments", tree.root().join("fragments")).unwrap();
        match tree.load() {
            Err(WeftError::TemplateImport { entry, message }) => {
                assert_eq!((entry, message.as_str()), (0, "symlink: fragments"));
            },
            other => panic!("expected the template_imports symlink error, got {other:?}"),
        }
    }
}

use super::*;
use crate::test_support::Tree;

fn discover_in(tree: &Tree) -> Result<RootFiles, WeftError> {
    discover(
        tree.root(),
        ("alpha", &tree.root().join("plugins/alpha")),
        Vec::new(),
        &mut Vec::new(),
    )
}

#[test]
fn readme_variants_other_than_the_template_form_are_rejected() {
    let rejection = "README variants must use README.md##<host-id>.j2";
    let cases = [
        ("README##codex.j2", vec![("README##codex.j2", rejection)]),
        ("README.md##codex.j2", Vec::new()),
    ];
    for (name, expected) in cases {
        let tree = Tree::collection("files-readme-variant", "");
        tree.file(&format!("plugins/alpha/{name}"), "x");
        let files = discover_in(&tree).unwrap();
        let rejected: Vec<_> = files
            .files
            .errors
            .iter()
            .map(|e| (e.authored.to_str().unwrap(), e.reason.as_str()))
            .collect();
        assert_eq!(rejected, expected, "{name}");
    }
}

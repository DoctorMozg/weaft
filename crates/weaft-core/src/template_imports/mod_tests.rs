use super::{OPS_PRIVATE, OPS_PUBLIC};
use crate::diag::WeftError;
use crate::ir::{ProjectInfo, TemplateImport};
use crate::parse::load_project;
use crate::source_text::template_tags::{Blocks, split_tag};
use crate::test_support::Tree;
use std::collections::BTreeSet;

fn entry(from: &str, names: &[&str]) -> TemplateImport {
    TemplateImport {
        from: from.to_owned(),
        names: names.iter().map(ToString::to_string).collect(),
    }
}

#[test]
fn parses_entries_and_defaults_to_empty() {
    let declared: ProjectInfo = yaml_serde::from_str(concat!(
        "name: d\nversion: 0.1.0\ntemplate_imports:\n",
        "  - {from: weaft/ops.j2, names: [confirm, delegate]}\n",
        "  - {from: fragments/approvals.j2, names: [approve_plan]}\n",
    ))
    .unwrap();
    assert_eq!(
        declared.template_imports,
        vec![
            entry("weaft/ops.j2", &["confirm", "delegate"]),
            entry("fragments/approvals.j2", &["approve_plan"]),
        ]
    );
    let absent: ProjectInfo = yaml_serde::from_str("name: d\nversion: 0.1.0\n").unwrap();
    assert_eq!(absent.template_imports, Vec::<TemplateImport>::new());
}

#[test]
fn unknown_entry_key_is_manifest_error() {
    let tree = Tree::new(
        "template-imports-unknown-key",
        "template_imports:\n  - {from: weaft/ops.j2, names: [confirm], alias: x}\n",
    );
    match load_project(tree.root()) {
        Err(WeftError::Manifest { label, .. }) => assert!(label.contains("alias"), "{label}"),
        other => panic!("expected a manifest error, got {other:?}"),
    }
}

#[test]
fn plugin_yaml_rejects_template_imports() {
    let tree = Tree::collection("template-imports-plugin-yaml", "");
    tree.file(
        "plugins/p/plugin.yaml",
        "description: p\nversion: 1.0.0\ntemplate_imports: []\n",
    )
    .prose("plugins/p/skills/s/SKILL.md");
    assert!(
        matches!(
            load_project(tree.root()),
            Err(WeftError::PluginManifest { .. })
        ),
        "plugin.yaml must not accept template_imports"
    );
}

/// Top-level names a module exports: macros, `set` targets and `from … import` bindings.
fn exported_names(source: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut depth = 0usize;
    for range in Blocks::for_inventory(source) {
        let statement = source[range].trim_end_matches(|ch: char| ch == '-' || ch.is_whitespace());
        let (keyword, rest) = split_tag(statement);
        match keyword {
            "macro" => {
                if depth == 0 {
                    let name: String = rest
                        .chars()
                        .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
                        .collect();
                    names.insert(name);
                }
                depth += 1;
            },
            "endmacro" => depth -= 1,
            "set" if depth == 0 => {
                let target = rest.split('=').next().unwrap().trim();
                names.insert(target.to_owned());
            },
            "from" if depth == 0 => {
                let (_, imported) = rest
                    .split_once(" import ")
                    .unwrap_or_else(|| panic!("unparsed from tag: {statement}"));
                for binding in imported.split(',') {
                    let binding = binding.trim();
                    let bound = binding
                        .split_once(" as ")
                        .map_or(binding, |(_, alias)| alias.trim());
                    names.insert(bound.to_owned());
                }
            },
            _ => {},
        }
    }
    assert_eq!(depth, 0, "unbalanced macro tags");
    names
}

#[test]
fn ops_public_matches_module_source() {
    let mut exported = exported_names(include_str!("../render/templates/ops.j2"));
    exported.extend(exported_names(include_str!(
        "../render/templates/workflow.j2"
    )));
    let declared: BTreeSet<String> = OPS_PUBLIC
        .iter()
        .chain(OPS_PRIVATE)
        .map(ToString::to_string)
        .collect();
    assert_eq!(exported, declared);
    assert_eq!(exported.len(), 62);
    assert_eq!(OPS_PUBLIC.len(), 58);
    assert!(
        OPS_PUBLIC.windows(2).all(|pair| pair[0] < pair[1]),
        "OPS_PUBLIC must be sorted and unique"
    );
    assert!(OPS_PRIVATE.iter().all(|name| !OPS_PUBLIC.contains(name)));
}

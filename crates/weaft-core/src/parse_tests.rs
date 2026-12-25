use super::*;
use std::path::Path;
use weaft_hosts::kind::ArtifactKind;

#[test]
fn load_project_accepts_collections_and_flat_projects() {
    let root = std::env::temp_dir().join(format!("weaft-gate-flag-{}", std::process::id()));
    drop(std::fs::remove_dir_all(&root));
    std::fs::create_dir_all(root.join("plugins/a/skills")).unwrap();
    let manifest = root.join("weaft.yaml");

    std::fs::write(&manifest, "name: g\nversion: 0.1.0\nplugins_dir: plugins\n").unwrap();
    let collection = load_project(&root).unwrap();
    assert!(collection.is_collection());

    std::fs::write(&manifest, "name: g\nversion: 0.1.0\n").unwrap();
    let flat = load_project(&root).unwrap();
    assert!(!flat.is_collection());
    drop(std::fs::remove_dir_all(&root));
}

#[test]
fn plugin_keys_record_presence_including_null() {
    use yaml_serde::Value;
    let base = "name: demo\nversion: 0.1.0\n";

    let absent = parse_project_info(base).unwrap();
    assert!(absent.plugins_dir.is_none());
    assert!(absent.marketplace.is_none());

    let null = parse_project_info(&format!("{base}plugins_dir:\nmarketplace:\n")).unwrap();
    assert_eq!(null.plugins_dir, Some(Value::Null));
    assert_eq!(null.marketplace, Some(Value::Null));
    let tilde = parse_project_info(&format!("{base}plugins_dir: ~\n")).unwrap();
    assert_eq!(tilde.plugins_dir, Some(Value::Null));

    let set = parse_project_info(&format!(
        "{base}plugins_dir: plugins\nmarketplace:\n  name: m\n  owner:\n    name: o\n"
    ))
    .unwrap();
    assert_eq!(set.plugins_dir, Some(Value::String("plugins".into())));
    assert!(matches!(set.marketplace, Some(Value::Mapping(_))));

    // Raw values: a wrong type parses here and is rejected later, in collection mode only.
    let raw = parse_project_info(&format!("{base}plugins_dir: 3\n")).unwrap();
    assert_eq!(raw.plugins_dir, Some(Value::Number(3.into())));
}

fn kinds_and_names(project: &Project) -> Vec<(ArtifactKind, String)> {
    project
        .artifacts
        .iter()
        .map(|a| (a.kind, a.frontmatter.name.clone()))
        .collect()
}

#[test]
fn settings_and_ignore_are_project_level_in_collections() {
    use crate::test_support::Tree;
    let tree = Tree::collection(
        "project-level",
        "settings: {a: 1}\nignore: [x]\nmcp_servers:\n  fs: {command: npx}\nplugin: {name: id}\n",
    );
    tree.prose("plugins/alpha/skills/a.md");
    let project = tree.load().unwrap();
    assert_eq!(
        kinds_and_names(&project),
        [
            (ArtifactKind::Settings, "settings".to_owned()),
            (ArtifactKind::Ignore, "ignore".to_owned()),
        ]
    );
    let alpha = &project.collection.as_ref().unwrap().plugins[0];
    assert!(alpha.artifacts.iter().all(|a| !matches!(
        a.kind,
        ArtifactKind::Settings | ArtifactKind::Ignore | ArtifactKind::Plugin
    )));
}

#[test]
fn flat_singletons_byte_identical() {
    let quickstart = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/quickstart");
    let expected = [
        (ArtifactKind::Instruction, "overview"),
        (ArtifactKind::Skill, "hello"),
        (ArtifactKind::Skill, "safe-deleter"),
        (ArtifactKind::Subagent, "code-reviewer"),
        (ArtifactKind::McpServer, "mcp"),
        (ArtifactKind::Settings, "settings"),
    ]
    .map(|(kind, name)| (kind, name.to_owned()));
    let project = load_project(&quickstart).unwrap();
    assert_eq!(kinds_and_names(&project), expected);
    assert!(project.collection.is_none() && project.warnings.is_empty());

    let tree = crate::test_support::Tree::new(
        "flat-singletons",
        "settings: {a: 1}\nignore: [x]\nmcp_servers:\n  fs: {command: npx}\nplugin: {name: id}\n",
    );
    let project = tree.load().unwrap();
    assert_eq!(
        kinds_and_names(&project),
        [
            (ArtifactKind::McpServer, "mcp".to_owned()),
            (ArtifactKind::Settings, "settings".to_owned()),
            (ArtifactKind::Plugin, "id".to_owned()),
            (ArtifactKind::Ignore, "ignore".to_owned()),
        ]
    );
}

#[test]
fn non_string_models_fail_to_load_at_the_model_value() {
    let tree = crate::test_support::Tree::new(
        "model-types-api",
        "targets: {supported: [codex, claude-code]}\n",
    );
    for value in ["true", "1", "1.5", "[opus]", "{tier: opus}"] {
        tree.file(
            "agents/reviewer.md",
            &format!(
                "---\nname: reviewer\ndescription: Reviews files.\nmodel: {value}\ntargets:\n  codex: {{model: gpt-6.2-sol}}\n---\nReview files.\n"
            ),
        );
        match load_project(tree.root()) {
            Err(WeftError::Frontmatter {
                path, src, span, ..
            }) => {
                assert!(
                    path.ends_with("agents/reviewer.md"),
                    "{value}: {}",
                    path.display()
                );
                let line_start = src[..span.offset()].rfind('\n').map_or(0, |at| at + 1);
                assert!(
                    src[line_start..].starts_with("model:"),
                    "{value}: span points at {:?}",
                    &src[line_start..]
                );
            },
            Err(other) => panic!("{value}: expected a frontmatter error, got {other:?}"),
            Ok(_) => panic!("{value}: a non-string model must not load"),
        }
    }
}

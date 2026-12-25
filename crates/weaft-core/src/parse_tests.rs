use super::*;
use std::path::Path;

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
fn splits_frontmatter_and_body() {
    let src = "---\nname: x\ndescription: y\n---\n# Body\nhello\n";
    let (fm, body) = split_frontmatter(Path::new("x.md"), src).unwrap();
    assert_eq!(fm, "name: x\ndescription: y\n");
    assert_eq!(body, "# Body\nhello\n");
}

#[test]
fn tolerates_leading_bom() {
    let src = "\u{feff}---\nname: x\n---\nbody\n";
    let (fm, body) = split_frontmatter(Path::new("x.md"), src).unwrap();
    assert_eq!(fm, "name: x\n");
    assert_eq!(body, "body\n");
}

#[test]
fn missing_frontmatter_errors() {
    let src = "# just a body\n";
    let err = split_frontmatter(Path::new("x.md"), src).unwrap_err();
    assert!(matches!(err, WeftError::NoFrontmatter { .. }));
}

#[test]
fn parses_skill_through_parse_artifact() {
    let src = "---\nname: demo\ndescription: A demo skill.\n---\nBody {{ skill.name }}\n";
    let artifact = parse_artifact(Path::new("demo.md"), src, ArtifactKind::Skill).unwrap();
    assert_eq!(artifact.kind, ArtifactKind::Skill);
    assert_eq!(artifact.frontmatter.name, "demo");
    assert_eq!(artifact.frontmatter.description, "A demo skill.");
    assert_eq!(artifact.body, "Body {{ skill.name }}\n");
}

#[test]
fn subagent_with_mistyped_tools_is_a_frontmatter_error() {
    // `tools` must be a sequence; a scalar is a type error. Validation moved to parse time, so
    // this surfaces as a span-bearing frontmatter error here rather than panicking later in
    // `ArtifactMeta::to_agent_meta` during compile.
    let src = "---\nname: rev\ndescription: Reviewer.\ntools: Read\n---\nBody.\n";
    let err = parse_artifact(Path::new("agents/rev.md"), src, ArtifactKind::Subagent).unwrap_err();
    assert!(
        matches!(err, WeftError::Frontmatter { .. }),
        "a mistyped subagent `tools` must be a frontmatter parse error, not a panic; got: {err:?}",
    );
}

#[test]
fn valid_subagent_parses_through_parse_artifact() {
    // The added Subagent validation must not reject a well-formed agent: the happy path still
    // yields a Subagent artifact whose body is preserved.
    let src = "---\nname: rev\ndescription: Reviewer.\ntools: [Read, Grep]\nmodel: inherit\n---\nYou review.\n";
    let artifact = parse_artifact(Path::new("agents/rev.md"), src, ArtifactKind::Subagent).unwrap();
    assert_eq!(artifact.kind, ArtifactKind::Subagent);
    assert_eq!(artifact.frontmatter.name, "rev");
    assert_eq!(artifact.body, "You review.\n");
    let agent = artifact.frontmatter.to_agent_meta();
    assert_eq!(agent.tools, vec!["Read", "Grep"]);
    assert_eq!(agent.model.as_deref(), Some("inherit"));
}

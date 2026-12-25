use super::*;
use std::fs;

fn write(root: &Path, name: &str, contents: &str) {
    let file = root.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, contents).unwrap();
}

#[test]
fn handoff_projection_keeps_only_the_pinned_skill() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "weaft.yaml",
        "name: mozg-pipelines\nversion: 1.0.0\nplugins_dir: plugins\n",
    );
    write(
        root,
        SKILL_SOURCE,
        "---\nname: handoff\ndescription: A handoff\n---\nBody\n",
    );
    write(
        root,
        "plugins/mz-handoff/skills/extra.md",
        "---\nname: extra\ndescription: Another skill\n---\nBody\n",
    );
    write(
        root,
        "plugins/mz-handoff/agents/extra.md",
        "---\nname: extra\ndescription: Another agent\n---\nBody\n",
    );
    write(root, "plugins/extra/plugin.yaml", "version: 1.0.0\n");
    let project = super::super::load(&root.canonicalize().unwrap()).unwrap();
    let projected = handoff_project(&project).unwrap();
    let units = projected.units();
    assert!(units[0].artifacts().is_empty());
    assert_eq!(units.len(), 2);
    assert_eq!(units[1].plugin_name(), Some(HANDOFF_PLUGIN));
    let [skill] = units[1].artifacts() else {
        panic!("expected just the handoff skill");
    };
    assert_eq!(
        skill.source_path,
        root.canonicalize().unwrap().join(SKILL_SOURCE)
    );
    assert_eq!(skill.kind, ArtifactKind::Skill);
}

#[test]
fn altered_hook_bytes_cannot_join_the_staged_bundle() {
    let hook_manifest = br#"{"name":"mz-handoff"}"#.to_vec();
    let skill_manifest = br#"{"name":"mz-handoff","logo":"assets/logo.png"}"#.to_vec();
    let script = "plugins/mz-handoff/scripts/handoff-session.sh";
    let hooks = Members::from([
        (MANIFEST.to_owned(), hook_manifest),
        (script.to_owned(), b"approved".to_vec()),
    ]);
    let handoff = Members::from([
        (MANIFEST.to_owned(), skill_manifest),
        (script.to_owned(), b"changed".to_vec()),
    ]);
    let error = join_approved_members(hooks, handoff).unwrap_err();
    assert!(error.to_string().contains(script));
}

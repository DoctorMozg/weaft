use super::compile_token_roles;
use crate::compile::input::CompileInput;
use crate::compile::plugin_filter::PluginFilter;
use std::path::PathBuf;

#[test]
fn tokens_retains_selected_raw_companion_metadata_without_payload() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let skill = "plugins/alpha/skills/entry";
    let destination = PathBuf::from(format!("{skill}/references/payload.bin"));
    let source = format!("{skill}/references/payload##codex.bin");
    std::fs::create_dir_all(root.join(skill).join("references")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: probe\nversion: 0.1.0\nplugins_dir: plugins\ntargets: {supported: [codex]}\n",
    )
    .unwrap();
    std::fs::write(
        root.join("plugins/alpha/plugin.yaml"),
        "description: Alpha package.\nversion: 1.0.0\nauthor: {name: Test}\n",
    )
    .unwrap();
    std::fs::write(
        root.join(skill).join("SKILL.md"),
        "---\nname: entry\ndescription: Entry skill.\n---\nBody.\n",
    )
    .unwrap();
    std::fs::write(root.join(&source), b"raw payload").unwrap();

    let project = weaft_core::parse::load_project(root).unwrap();
    let input = CompileInput::new(&project, &[], true, &PluginFilter::All);
    let target = weaft_targets::target_by_id("codex").unwrap();
    let inventory = compile_token_roles(&input, target);
    assert!(inventory.errors.is_empty());
    let output = inventory.output;
    assert!(output.package_paths["alpha"].contains(&PathBuf::from(format!("{skill}/SKILL.md"))));
    assert!(output.package_paths["alpha"].contains(&destination));
    let matching: Vec<_> = output
        .companions
        .iter()
        .filter(|item| item.path == destination)
        .collect();
    let [claim] = matching.as_slice() else {
        panic!("expected one companion claim, found {}", matching.len());
    };
    assert_eq!(claim.plugin.as_deref(), Some("alpha"));
    assert_eq!(claim.source.source_path, source);
    assert_eq!(claim.mode, 0o644);
    assert!(claim.bytes.is_none());
}

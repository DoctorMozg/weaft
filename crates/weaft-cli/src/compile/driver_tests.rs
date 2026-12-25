use super::compile_target;
use crate::compile::input::CompileInput;
use crate::compile::plugin_filter::PluginFilter;
use std::path::PathBuf;

#[test]
fn asset_plan_flat_matches_today() {
    let root = std::env::temp_dir().join(format!("weaft-asset-plan-{}", std::process::id()));
    drop(std::fs::remove_dir_all(&root));
    std::fs::create_dir_all(root.join("skills")).unwrap();
    std::fs::create_dir_all(root.join("assets")).unwrap();
    std::fs::write(
        root.join("weaft.yaml"),
        "name: flat\nversion: 0.1.0\ntargets:\n  supported: [claude-code, codex]\n",
    )
    .unwrap();
    std::fs::write(
        root.join("skills/s.md"),
        "---\nname: s\ndescription: Skill s.\n---\nBody.\n",
    )
    .unwrap();
    std::fs::write(root.join("assets/a.txt"), "hello\n").unwrap();

    let project = weaft_core::parse::load_project(&root).unwrap();
    let filter = PluginFilter::All;
    let input = CompileInput::new(&project, &[], false, &filter);

    let claude = weaft_targets::target_by_id("claude-code").unwrap();
    let out_claude = compile_target(&input, claude).unwrap();
    assert_eq!(out_claude.assets.len(), 1);
    assert_eq!(out_claude.assets[0].plugin, None);
    assert_eq!(out_claude.assets[0].dest, PathBuf::from("skills/s/a.txt"));

    let codex = weaft_targets::target_by_id("codex").unwrap();
    let out_codex = compile_target(&input, codex).unwrap();
    assert_eq!(out_codex.assets.len(), 1);
    assert_eq!(out_codex.assets[0].plugin, None);
    assert_eq!(
        out_codex.assets[0].dest,
        PathBuf::from(".agents/skills/s/a.txt")
    );

    drop(std::fs::remove_dir_all(&root));
}

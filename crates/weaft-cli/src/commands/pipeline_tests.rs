use super::{CompileOutput, finish_target, unit_params};
use crate::commands::plugin_filter::PluginFilter;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use weaft_core::diag::Diagnostic;
use weaft_core::ir::{Parameter, Project, ProjectInfo, Targets, Unit};
use weaft_core::params::ParamValue;
use weaft_core::plugin::{Collection, Plugin, PluginManifest};
use weaft_hosts::rules;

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
    let input = super::CompileInput::new(&project, &[], true, &PluginFilter::All);
    let target = weaft_targets::target_by_id("codex").unwrap();
    let inventory = super::compile_token_roles(&input, target);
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

fn info(parameters: BTreeMap<String, Parameter>) -> ProjectInfo {
    ProjectInfo {
        name: "fx".into(),
        version: "0.1.0".into(),
        description: String::new(),
        meta: Default::default(),
        targets: Targets::default(),
        parameters,
        model_profiles: BTreeMap::new(),
        template_imports: Vec::new(),
        shared_resources: Vec::new(),
        settings: None,
        mcp_servers: BTreeMap::new(),
        ignore: Vec::new(),
        plugin: None,
        lint: None,
        plugins_dir: None,
        marketplace: None,
    }
}

#[test]
fn unit_params_override_wins() {
    let strictness = Parameter::String {
        default: Some("high".into()),
        description: None,
    };
    let alpha = Plugin {
        name: "alpha".into(),
        dir: PathBuf::from("/r/plugins/alpha"),
        manifest: PluginManifest::default(),
        info: info(BTreeMap::from([("strictness".to_owned(), strictness)])),
        artifacts: Vec::new(),
        shadowed_skills: Vec::new(),
        root_files: Default::default(),
    };
    let project = Project {
        info: info(BTreeMap::new()),
        artifacts: Vec::new(),
        root: PathBuf::from("/r"),
        collection: Some(Collection {
            plugins_dir: PathBuf::from("/r/plugins"),
            marketplace: None,
            shared_resources: Vec::new(),
            plugins: vec![alpha],
        }),
        warnings: Vec::new(),
    };
    let unit: Unit<'_> = project.units()[1];
    let string = |s: &str| ParamValue::String(s.to_owned());

    let defaults = unit_params(unit, &[]).unwrap();
    assert_eq!(defaults.get("strictness"), Some(&string("high")));

    let low = unit_params(unit, &[("strictness".into(), "low".into())]).unwrap();
    assert_eq!(low.get("strictness"), Some(&string("low")));

    let extra = unit_params(unit, &[("mode".into(), "fast".into())]).unwrap();
    assert_eq!(extra.get("mode"), Some(&string("fast")));
    assert_eq!(extra.get("strictness"), Some(&string("high")));
}

#[test]
fn finish_target_filters_plugin_diags_and_keeps_untagged() {
    let out = CompileOutput {
        is_collection: false,
        host: weaft_hosts::capability::by_id("claude-code").unwrap(),
        specs: Vec::new(),
        diags: vec![
            Diagnostic::warning(&rules::WLC001, "alpha drop").with_plugin(Some("alpha")),
            Diagnostic::warning(&rules::WLC001, "beta drop").with_plugin(Some("beta")),
            Diagnostic::warning(&rules::WLC001, "root drop"),
        ],
        dependency_role_diags: Vec::new(),
        assets: Vec::new(),
        inline: BTreeMap::new(),
        package_paths: BTreeMap::new(),
        unrendered: Vec::new(),
        companions: Vec::new(),
        omitted: Vec::new(),
        incomplete_companion_roots: Vec::new(),
        entries: Vec::new(),
    };
    let filter = PluginFilter::Only(BTreeSet::from(["alpha".to_owned()]));
    let (_, diags) = finish_target(out, &filter);
    let messages: Vec<&str> = diags.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(messages, vec!["alpha drop", "root drop"]);
}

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
    let input = super::CompileInput::new(&project, &[], false, &filter);

    let claude = weaft_targets::target_by_id("claude-code").unwrap();
    let out_claude = super::compile_target(&input, claude).unwrap();
    assert_eq!(out_claude.assets.len(), 1);
    assert_eq!(out_claude.assets[0].plugin, None);
    assert_eq!(out_claude.assets[0].dest, PathBuf::from("skills/s/a.txt"));

    let codex = weaft_targets::target_by_id("codex").unwrap();
    let out_codex = super::compile_target(&input, codex).unwrap();
    assert_eq!(out_codex.assets.len(), 1);
    assert_eq!(out_codex.assets[0].plugin, None);
    assert_eq!(
        out_codex.assets[0].dest,
        PathBuf::from(".agents/skills/s/a.txt")
    );

    drop(std::fs::remove_dir_all(&root));
}

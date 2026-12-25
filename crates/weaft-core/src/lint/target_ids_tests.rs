use crate::ir::{Artifact, Meta, Project, ProjectInfo, Targets};
use crate::lint::targets::check;
use crate::lint::test_support::artifact;
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_hosts::capability;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

fn skill_with_override(name: &str, supported: &[&str], override_key: &str) -> Artifact {
    artifact(
        ArtifactKind::Skill,
        name,
        "body",
        Targets {
            supported: supported.iter().map(ToString::to_string).collect(),
            overrides: BTreeMap::from([(override_key.to_string(), yaml_serde::Value::Null)]),
        },
        PathBuf::from(format!("skills/{name}.md")),
    )
}

fn simple_project(artifacts: Vec<Artifact>, supported: &[&str]) -> Project {
    Project {
        info: ProjectInfo {
            name: "p".into(),
            version: "0".into(),
            description: String::new(),
            meta: Meta::default(),
            targets: Targets {
                supported: supported.iter().map(ToString::to_string).collect(),
                overrides: BTreeMap::new(),
            },
            parameters: BTreeMap::new(),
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
        },
        artifacts,
        root: PathBuf::from("/weaft-nonexistent-root"),
        collection: None,
        warnings: Vec::new(),
    }
}

#[test]
fn unknown_override_key_is_flagged_as_error() {
    // A typo in an override key (`claud-code:` instead of `claude-code:`) is silently
    // ignored at build time — the author's per-target customizations vanish. The lint
    // must surface this as a hard error naming the typo'd key.
    let p = simple_project(
        vec![skill_with_override("greet", &["claude-code"], "claud-code")],
        &["claude-code"],
    );
    let diags = check(&p);

    let unknown_errors: Vec<_> = diags
        .iter()
        .filter(|d| d.rule() == &rules::WLF002 && d.is_error())
        .collect();
    assert!(
        !unknown_errors.is_empty(),
        "a typo'd override key must produce a WLF002 error; got: {diags:?}",
    );
    assert!(
        unknown_errors
            .iter()
            .any(|d| d.message.contains("claud-code")),
        "the WLF002 error must name the typo'd key; got: {diags:?}",
    );
}

#[test]
fn valid_override_key_produces_no_error() {
    let p = simple_project(
        vec![skill_with_override(
            "greet",
            &["claude-code"],
            "claude-code",
        )],
        &["claude-code"],
    );
    let diags = check(&p);

    assert!(
        diags.iter().all(|d| d.rule() != &rules::WLF002),
        "a valid override key must not produce any WLF002 error; got: {diags:?}",
    );
}

#[test]
fn override_key_error_help_lists_known_targets() {
    let p = simple_project(
        vec![skill_with_override("greet", &["claude-code"], "not-a-host")],
        &["claude-code"],
    );
    let diags = check(&p);

    let unknown = diags
        .iter()
        .find(|d| d.rule() == &rules::WLF002 && d.message.contains("not-a-host"))
        .expect("must find WLF002 error for the bad override key");
    let help = unknown
        .help
        .as_deref()
        .expect("WLF002 error must carry help text");
    for id in capability::known_ids() {
        assert!(
            help.contains(id),
            "the help for an unknown override key must list every registry id; \
             `{id}` missing from: {help:?}",
        );
    }
}

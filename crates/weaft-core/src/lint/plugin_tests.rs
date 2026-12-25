use super::{check, missing_plugins_dir};
use crate::ir::{Meta, PluginIdentity, Project, ProjectInfo, Targets};
use crate::lint;
use crate::test_support::{collection_project, prose};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{WLP003, WLP010, WLP011};

fn fresh_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("weaft-lint-plugin-{tag}-{}", std::process::id()));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn flat_project(root: PathBuf, artifacts: Vec<crate::ir::Artifact>) -> Project {
    Project {
        info: ProjectInfo {
            name: "flat".into(),
            version: "0.1.0".into(),
            description: String::new(),
            meta: Meta::default(),
            targets: Targets::default(),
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
        root,
        collection: None,
        warnings: Vec::new(),
    }
}

#[test]
fn unused_identity_advisory() {
    let root = PathBuf::from("/tmp/weaft-unused-id");
    let mut project = collection_project(&root, &[("alpha", Vec::new())]);
    assert!(
        check(&project).iter().all(|d| d.rule() != &WLP010),
        "no plugin: key must not warn WLP010"
    );

    project.info.plugin = Some(PluginIdentity {
        name: "legacy".into(),
        version: None,
        extra: BTreeMap::new(),
    });
    let diags = check(&project);
    let hits: Vec<_> = diags.iter().filter(|d| d.rule() == &WLP010).collect();
    assert_eq!(hits.len(), 1, "expected one WLP010; got: {diags:#?}");
    assert!(!hits[0].is_error(), "WLP010 must be a warning");
    assert!(hits[0].plugin.is_none());
}

#[test]
fn missing_plugins_dir_hint() {
    let root = fresh_dir("missing-plugins-dir");
    fs::create_dir_all(root.join("my-plugins/alpha/skills")).unwrap();
    let project = flat_project(root.clone(), Vec::new());

    let diags = missing_plugins_dir(&project);
    assert_eq!(diags.len(), 1, "expected one WLP011; got: {diags:#?}");
    assert_eq!(diags[0].rule(), &WLP011);
    assert!(!diags[0].is_error());
    assert_eq!(
        diags[0].help.as_deref(),
        Some("set `plugins_dir: my-plugins`")
    );

    // Once a root kind folder exists, it is a normal flat project: no hint.
    fs::create_dir_all(root.join("skills")).unwrap();
    assert!(missing_plugins_dir(&project).is_empty());

    // Never fires on the quickstart example.
    let quickstart = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/quickstart");
    let qs_project = crate::parse::load_project(&quickstart).unwrap();
    assert!(missing_plugins_dir(&qs_project).is_empty());

    drop(fs::remove_dir_all(&root));
}

#[test]
fn bare_reference_forms() {
    let root = PathBuf::from("/tmp/weaft-bare-forms");
    let project = collection_project(
        &root,
        &[(
            "alpha",
            vec![
                prose(
                    ArtifactKind::Skill,
                    "ask",
                    "",
                    "Use @rev.\nRun /rev now.\nsubagent_type: \"rev\"\n",
                ),
                prose(ArtifactKind::Subagent, "rev", "", "Review code.\n"),
            ],
        )],
    );
    let diags: Vec<_> = check(&project)
        .into_iter()
        .filter(|d| d.rule() == &WLP003)
        .collect();
    assert_eq!(
        diags.len(),
        3,
        "expected 3 WLP003 warnings; got: {diags:#?}"
    );
    for d in &diags {
        assert!(!d.is_error());
        assert_eq!(d.plugin.as_deref(), Some("alpha"));
        assert_eq!(
            d.help.as_deref(),
            Some("qualify it per host, e.g. `/alpha:rev` on Claude Code")
        );
    }
    assert!(diags.iter().any(|d| d.message.contains("as `@rev`")));
    assert!(diags.iter().any(|d| d.message.contains("as `/rev`")));
    assert!(
        diags
            .iter()
            .any(|d| d.message.contains("as `subagent_type: \"rev\"`"))
    );

    // Verify `lint::run` registers `plugin::check` and filters tagged WLP003 via `include`.
    let filtered = lint::run(&project, false, &|p| p.is_none());
    assert!(
        filtered.iter().all(|d| d.rule() != &WLP003),
        "excluded plugin's WLP003 must be filtered out; got: {filtered:#?}"
    );
    let all = lint::run(&project, false, &|_| true);
    assert_eq!(
        all.iter().filter(|d| d.rule() == &WLP003).count(),
        3,
        "unfiltered lint::run must surface all 3 WLP003 warnings"
    );
}

#[test]
fn bare_reference_negatives() {
    let root = PathBuf::from("/tmp/weaft-bare-neg");
    let body = "\
        Qualified /alpha:rev is fine.\n\
        Path `/docs/guide.md` is fine.\n\
        URL https://x/rev is fine.\n\
        Prefix @revs and /revFoo are fine.\n\
        Filename rev.md, @rev.md and @rev.MD are fine.\n\
        Mismatched subagent_type: \"rev and subagent_type: \"rev' are fine.\n\
        Bare rev in prose is fine.\n\
        Other plugin /other and @other are fine.\n";
    let project = collection_project(
        &root,
        &[
            (
                "alpha",
                vec![
                    prose(ArtifactKind::Skill, "ask", "", body),
                    prose(ArtifactKind::Skill, "alpha", "", "Self-named skill.\n"),
                    prose(ArtifactKind::Skill, "docs", "", "Docs skill.\n"),
                    prose(ArtifactKind::Subagent, "rev", "", "Review.\n"),
                ],
            ),
            (
                "beta",
                vec![prose(ArtifactKind::Skill, "other", "", "Other.\n")],
            ),
        ],
    );
    let diags: Vec<_> = check(&project)
        .into_iter()
        .filter(|d| d.rule() == &WLP003)
        .collect();
    assert!(diags.is_empty(), "expected no WLP003; got: {diags:#?}");

    // Flat projects never emit bare_reference.
    let flat = flat_project(
        root,
        vec![
            prose(ArtifactKind::Skill, "ask", "", "Use @rev and /rev.\n"),
            prose(ArtifactKind::Subagent, "rev", "", "Review.\n"),
        ],
    );
    assert!(
        check(&flat).iter().all(|d| d.rule() != &WLP003),
        "flat project must never emit WLP003"
    );
}

//! Disposition-driven drop warnings, drop scope and registry-derived help.
//!
//! One generic disposition rule covers all nine kinds: for every artifact present in
//! `project.artifacts`, a `(artifact, host)` pair whose capability cell resolves
//! [`weaft_hosts::capability::Disposition::Drop`] yields a single drop warning naming both the
//! artifact and the host (C-SUPPORT-DISPOSITION). The scope is **present artifacts only**: an
//! undeclared config kind synthesizes no artifact, so it never floods the lint with warnings.
//!
//! The "known targets:" help on the [`rules::WLF002`] diagnostic is derived from
//! [`weaft_hosts::capability::known_ids`] rather than a hardcoded literal.
//!
//! A declared config singleton whose cell drops (e.g. `Settings` on cursor/agents-md) yields
//! exactly one drop warning.
//!
//! They build an in-memory [`Project`] from kind-tagged [`Artifact`]s (the same fixture shape the
//! sibling `ask_user` tests use), so no on-disk scaffolding is needed. The `root` is a path with
//! no `assets/` dir, keeping the legacy asset branch silent so each test isolates the drop rule.

use super::*;
use crate::ir::{Artifact, Meta, Project, ProjectInfo, Targets};
use crate::lint::field_test_support::artifact;
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_hosts::capability;
use weaft_hosts::kind::ArtifactKind;

fn targets(supported: &[&str]) -> Targets {
    Targets {
        supported: supported.iter().map(|s| (*s).to_string()).collect(),
        overrides: BTreeMap::new(),
    }
}

fn skill(name: &str, supported: &[&str]) -> Artifact {
    artifact(
        ArtifactKind::Skill,
        name,
        "body",
        targets(supported),
        PathBuf::from(format!("skills/{name}.md")),
    )
}

fn agent(name: &str, supported: &[&str]) -> Artifact {
    artifact(
        ArtifactKind::Subagent,
        name,
        "body",
        targets(supported),
        PathBuf::from(format!("agents/{name}.md")),
    )
}

/// A project from raw kind-tagged artifacts (so a singleton can be included alongside file
/// artifacts). `root` is a synthetic path with no `assets/` dir, so the legacy asset branch
/// stays silent and each test isolates the disposition drop rule.
fn project(artifacts: Vec<Artifact>, supported: &[&str]) -> Project {
    Project {
        info: ProjectInfo {
            name: "p".into(),
            version: "0".into(),
            description: String::new(),
            meta: Meta::default(),
            targets: targets(supported),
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

/// Drop warnings: warnings that name a host id the project targets, i.e. the
/// disposition-driven `(present artifact, host) -> Drop` diagnostics (independent of the exact
/// diagnostic code). The legacy asset branch is silent here (no `assets/` dir), so
/// the only warnings a populated project produces are drops.
fn drop_warnings(diags: &[Diagnostic]) -> Vec<&Diagnostic> {
    diags
        .iter()
        .filter(|d| !d.is_error())
        .filter(|d| {
            capability::known_ids()
                .iter()
                .any(|id| d.message.contains(id))
        })
        .collect()
}

#[test]
fn agents_md_subagent_drop_uses_the_generic_disposition_rule() {
    // The generic drop warning must name both the artifact and `agents-md`.
    let p = project(vec![agent("code-reviewer", &["agents-md"])], &["agents-md"]);
    let diags = check(&p);

    let drops = drop_warnings(&diags);
    assert_eq!(
        drops.len(),
        1,
        "exactly one drop warning for the agents-md subagent; got: {diags:?}",
    );
    let drop = drops[0];
    assert!(
        drop.message.contains("code-reviewer"),
        "the drop warning must name the artifact `code-reviewer`; got: {:?}",
        drop.message,
    );
    assert!(
        drop.message.contains("agents-md"),
        "the drop warning must name the host `agents-md`; got: {:?}",
        drop.message,
    );

    assert_eq!(drop.rule(), &rules::WLC001);
}

#[test]
fn declared_settings_singleton_targeting_cursor_drops_with_a_warning() {
    // A *declared* config singleton (Settings) whose cell on the target host is Drop (cursor
    // has no Settings cell) must produce exactly one drop warning.
    let settings =
        Artifact::from_singleton(ArtifactKind::Settings, "settings", yaml_serde::Value::Null);
    let p = project(vec![skill("greet", &["cursor"]), settings], &["cursor"]);
    let diags = check(&p);

    let drops = drop_warnings(&diags);
    assert_eq!(
        drops.len(),
        1,
        "a declared Settings singleton targeting cursor must drop with exactly one warning; \
         got: {diags:?}",
    );
    assert!(
        drops[0].message.contains("settings") && drops[0].message.contains("cursor"),
        "the singleton drop warning must name both `settings` and `cursor`; got: {:?}",
        drops[0].message,
    );
    // The natively-supported Skill on cursor must NOT drop — only the singleton does.
    assert!(
        !drops[0].message.contains("greet"),
        "a natively-supported skill must not produce a drop warning; got: {:?}",
        drops[0].message,
    );
}

#[test]
fn undeclared_config_kinds_produce_no_drop_warning_flood() {
    // Scope guard: a project that declares NO plugin/hook/ignore/command/mcp singletons
    // must produce no drop warnings for those kinds, even on claude-code where every one of
    // those cells is Drop. Only *present* artifacts can drop. The project here is a single
    // natively-supported skill, so there must be zero drop warnings at all.
    let p = project(vec![skill("greet", &["claude-code"])], &["claude-code"]);
    let diags = check(&p);

    assert!(
        drop_warnings(&diags).is_empty(),
        "undeclared config kinds must not flood the lint with drop warnings; got: {diags:?}",
    );
    // And specifically none of the always-Drop claude-code config kinds may be named.
    for kind in ["plugin", "hook", "ignore", "command", "mcp_server"] {
        assert!(
            !diags.iter().any(|d| d.message.contains(kind)),
            "no warning may mention the undeclared `{kind}` kind; got: {diags:?}",
        );
    }
}

#[test]
fn one_declared_drop_does_not_drag_in_undeclared_kinds() {
    // Combined scope assertion (flood guard): with a present Settings singleton
    // and a present skill on agents-md, exactly the singleton + the (agents-md) subagent-style
    // drops fire — and crucially NOT the undeclared plugin/hook/ignore kinds. Here only the
    // skill (Native on agents-md) and the settings singleton (Drop on agents-md) are present,
    // so there must be exactly one drop warning (settings), and zero for undeclared kinds.
    let settings =
        Artifact::from_singleton(ArtifactKind::Settings, "settings", yaml_serde::Value::Null);
    let p = project(
        vec![skill("greet", &["agents-md"]), settings],
        &["agents-md"],
    );
    let diags = check(&p);

    let drops = drop_warnings(&diags);
    assert_eq!(
        drops.len(),
        1,
        "only the present Settings singleton drops on agents-md (the skill is Native); \
         undeclared kinds must not appear, got: {diags:?}",
    );
    assert!(
        drops[0].message.contains("settings"),
        "the single drop must be the declared settings singleton; got: {:?}",
        drops[0].message,
    );
    for kind in ["plugin", "hook", "ignore", "command"] {
        assert!(
            !diags.iter().any(|d| d.message.contains(kind)),
            "undeclared `{kind}` must not be dragged into the drop set; got: {diags:?}",
        );
    }
}

#[test]
fn unknown_target_help_is_registry_derived() {
    // C-REGISTRY: the `UnknownTarget` help on the unknown-id error must be derived from
    // `capability::known_ids()`, not a hardcoded literal. Pinning that every known id appears
    // in the help makes a drift between the matrix and the help string fail.
    let p = project(
        vec![skill("greet", &["not-a-real-host"])],
        &["not-a-real-host"],
    );
    let diags = check(&p);

    let unknown = diags
        .iter()
        .find(|d| d.rule() == &rules::WLF002)
        .expect("an unknown target id must raise the UnknownTarget error");
    let help = unknown
        .help
        .as_deref()
        .expect("the unknown-target error must carry a help string");
    for id in capability::known_ids() {
        assert!(
            help.contains(id),
            "the unknown-target help must list every registry id (derived from known_ids()); \
             `{id}` is missing from: {help:?}",
        );
    }
}

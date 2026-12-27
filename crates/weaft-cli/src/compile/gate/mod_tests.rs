use super::check;
use crate::compile::merge::TaggedSpec;
use crate::compile::output::GateEntry;
use crate::compile::output::{AssetCopy, CompileOutput, Unrendered};
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_core::pipeline::emit::EmittedSpec;
use weaft_core::pipeline::resolve::Placement;
use weaft_hosts::capability::{self, HostCapabilities};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

#[test]
fn exemption_keeps_selected_and_other_recipient_claims() {
    use crate::output::archive::inventory::FileOrigin::{Local, Shared};
    use crate::output::archive::inventory::{ClaimProvenance, reservation_exempt};

    let shared = ClaimProvenance {
        plugin: Some("p"),
        origin: Shared,
        reserved: true,
    };
    let local = ClaimProvenance {
        plugin: Some("p"),
        origin: Local,
        reserved: true,
    };
    assert!(reservation_exempt(shared, local));
    assert!(reservation_exempt(local, shared));
    assert!(reservation_exempt(shared, shared));
    assert!(!reservation_exempt(local, local));
    assert!(!reservation_exempt(
        shared,
        ClaimProvenance {
            plugin: Some("q"),
            ..local
        }
    ));
    assert!(!reservation_exempt(
        shared,
        ClaimProvenance {
            reserved: false,
            ..local
        }
    ));
    assert!(!reservation_exempt(
        ClaimProvenance {
            plugin: None,
            ..local
        },
        ClaimProvenance {
            plugin: None,
            ..shared
        },
    ));
}

fn empty_out(host: &'static HostCapabilities) -> CompileOutput {
    CompileOutput {
        is_collection: true,
        host,
        specs: Vec::new(),
        diags: Vec::new(),
        dependency_role_diags: Vec::new(),
        assets: Vec::new(),
        inline: BTreeMap::new(),
        package_paths: BTreeMap::new(),
        unrendered: Vec::new(),
        companions: Vec::new(),
        omitted: Vec::new(),
        incomplete_companion_roots: Vec::new(),
        entries: Vec::new(),
    }
}

fn spec(path: &str, plugin: Option<&str>, merge: bool) -> TaggedSpec {
    TaggedSpec {
        spec: EmittedSpec {
            relative_path: PathBuf::from(path),
            contents: String::new(),
            merge,
            plugin: plugin.map(str::to_owned),
        },
        budget: None,
        host_id: "cursor",
        source: None,
    }
}

fn asset(dest: &str, plugin: Option<&str>) -> AssetCopy {
    AssetCopy {
        plugin: plugin.map(str::to_owned),
        source: PathBuf::from("src"),
        dest: PathBuf::from(dest),
        source_path: "src".to_owned(),
        mode: 0o644,
    }
}

fn entry(plugin: &str, kind: ArtifactKind, name: &str, placement: Placement) -> GateEntry {
    GateEntry {
        plugin: Some(plugin.to_owned()),
        kind,
        name: name.to_owned(),
        placement,
    }
}

#[test]
fn same_named_artifacts_clash_only_where_the_host_does_not_namespace() {
    let cursor = capability::by_id("cursor").unwrap();
    let claude = capability::by_id("claude-code").unwrap();

    // (a) namespaced == false, two plugins -> one clash; each pair reported once.
    let mut out = empty_out(cursor);
    out.entries = vec![
        entry("beta", ArtifactKind::Skill, "shared", Placement::Package),
        entry("alpha", ArtifactKind::Skill, "shared", Placement::Package),
        entry("alpha", ArtifactKind::Skill, "shared", Placement::Package),
    ];
    let diags = check(&out);
    assert_eq!(diags.len(), 1, "got: {diags:#?}");
    assert_eq!(diags[0].rule(), &rules::WLP002);
    assert!(diags[0].plugin.is_none());
    assert!(diags[0].message.contains("skill `shared`"));
    assert!(diags[0].message.contains("`alpha` and `beta`"));

    // (a) namespaced == true (claude-code skills) -> none.
    let mut out = empty_out(claude);
    out.entries = vec![
        entry("alpha", ArtifactKind::Skill, "shared", Placement::Package),
        entry("beta", ArtifactKind::Skill, "shared", Placement::Package),
    ];
    assert!(check(&out).is_empty());

    // (a) Inline pair -> none (weaft prefixes opencode ids).
    let mut out = empty_out(cursor);
    out.entries = vec![
        entry("alpha", ArtifactKind::Skill, "shared", Placement::Inline),
        entry("beta", ArtifactKind::Skill, "shared", Placement::Inline),
    ];
    assert!(check(&out).is_empty());
}

#[test]
fn path_and_asset_destinations_clash_or_duplicate() {
    let cursor = capability::by_id("cursor").unwrap();
    let claude = capability::by_id("claude-code").unwrap();

    // (b) same path two plugins -> clash; same plugin -> duplicate; `a\b` vs `a/b` collide.
    let mut out = empty_out(cursor);
    out.specs = vec![
        spec(r"a\b", Some("alpha"), false),
        spec("a/b", Some("beta"), false),
        spec("dup/file.md", Some("alpha"), false),
        spec("dup/file.md", Some("alpha"), false),
        spec("dup/file.md", Some("alpha"), false),
    ];
    let diags = check(&out);
    assert_eq!(diags.len(), 2, "each pair once; got: {diags:#?}");
    assert_eq!(diags[0].rule(), &rules::WLP002);
    assert!(diags[0].message.contains("`a/b`"));
    assert_eq!(diags[1].rule(), &rules::WLP015);
    assert!(diags[1].message.contains("`dup/file.md`"));

    // (c) asset dest equal to a spec path -> duplicate; asset hitting a merged path -> clash;
    // duplicate `/` and leading `./` segments normalize before matching.
    let mut out = empty_out(claude);
    out.specs = vec![
        spec("./p//s/SKILL.md", Some("alpha"), false),
        spec("CLAUDE.md", Some("alpha"), true),
        spec("CLAUDE.md", Some("beta"), true),
    ];
    out.assets = vec![
        asset("p/s/SKILL.md", Some("alpha")),
        asset("CLAUDE.md", Some("beta")),
    ];
    let diags = check(&out);
    assert_eq!(diags.len(), 3, "got: {diags:#?}");
    assert!(
        diags
            .iter()
            .any(|d| d.rule() == &rules::WLP015 && d.message.contains("`p/s/SKILL.md`"))
    );
    assert!(
        diags
            .iter()
            .any(|d| d.rule() == &rules::WLP002 && d.message.contains("`CLAUDE.md`"))
    );
    assert!(
        diags
            .iter()
            .any(|d| d.rule() == &rules::WLP015 && d.message.contains("`CLAUDE.md`"))
    );
}

#[test]
fn file_directory_and_unrendered_conflicts_are_reported() {
    let cursor = capability::by_id("cursor").unwrap();
    let claude = capability::by_id("claude-code").unwrap();

    // (d) file/dir conflict: same owner -> duplicate; different owner -> clash; sibling -> none.
    let mut out = empty_out(claude);
    out.specs = vec![spec("p/s/SKILL.md", Some("alpha"), false)];
    out.assets = vec![
        asset("p/s/SKILL.md/n.txt", Some("alpha")),
        asset("p/s/SKILL.md-x/n.txt", Some("alpha")),
    ];
    let diags = check(&out);
    assert_eq!(diags.len(), 1, "sibling must not match; got: {diags:#?}");
    assert_eq!(diags[0].rule(), &rules::WLP015);
    assert!(diags[0].message.contains("`p/s/SKILL.md`"));
    assert!(diags[0].message.contains("`p/s/SKILL.md/n.txt`"));

    let mut out = empty_out(claude);
    out.specs = vec![spec("p/s/SKILL.md", Some("alpha"), false)];
    out.assets = vec![asset("p/s/SKILL.md/n.txt", Some("beta"))];
    let diags = check(&out);
    assert_eq!(diags.len(), 1, "got: {diags:#?}");
    assert_eq!(diags[0].rule(), &rules::WLP002);

    // unrendered path equal to another plugin's spec -> clash.
    let mut out = empty_out(cursor);
    out.specs = vec![spec(".codex/agents/r.toml", Some("alpha"), false)];
    out.unrendered = vec![Unrendered {
        plugin: Some("beta".into()),
        path: PathBuf::from(".codex/agents/r.toml"),
        source: None,
    }];
    let diags = check(&out);
    assert_eq!(diags.len(), 1, "got: {diags:#?}");
    assert_eq!(diags[0].rule(), &rules::WLP002);
    assert!(diags[0].message.contains("`.codex/agents/r.toml`"));
}

#[test]
fn selected_variant_collides_with_an_excluded_reservation_at_the_same_destination() {
    use crate::compile::output::Companion;
    use crate::output::archive::inventory::FileOrigin;
    use weaft_hosts::sourcemap::SourceEntry;

    // Valid collection packages have separate roots. Build the shared destination at the gate.
    let destination = "plugins/selected/skills/review/scripts/run.sh";
    let selected = "plugins/selected/skills/review/scripts/run##claude-code.sh";
    let excluded = "plugins/excluded/skills/review/scripts/run##claude-code.sh";
    let mut out = empty_out(capability::by_id("claude-code").unwrap());
    out.companions.push(Companion {
        path: PathBuf::from(destination),
        plugin: Some("selected".into()),
        source: SourceEntry {
            artifact: "review".into(),
            kind: "companion".into(),
            source_path: selected.into(),
        },
        bytes: Some(b"#!/bin/sh\n".to_vec()),
        stream_source: None,
        mode: 0o755,
        budget: None,
        icon: false,
        origin: FileOrigin::Local,
        reserved: false,
    });
    assert!(check(&out).is_empty());

    out.companions.push(Companion {
        path: PathBuf::from(destination),
        plugin: Some("excluded".into()),
        source: SourceEntry {
            artifact: "review".into(),
            kind: "companion".into(),
            source_path: excluded.into(),
        },
        bytes: None,
        stream_source: None,
        mode: 0o755,
        budget: None,
        icon: false,
        origin: FileOrigin::Local,
        reserved: true,
    });
    let diags = check(&out);
    assert_eq!(diags.len(), 1, "{diags:#?}");
    assert_eq!(diags[0].rule(), &rules::WLP002);
    assert!(
        [selected, excluded, destination, "claude-code"]
            .iter()
            .all(|text| diags[0].message.contains(text)),
        "{diags:#?}"
    );

    out.companions.last_mut().unwrap().path =
        PathBuf::from("plugins/excluded/skills/review/scripts/run.sh");
    assert!(check(&out).is_empty());
}

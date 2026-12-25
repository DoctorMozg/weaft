use super::fixtures::{
    NESTED_SKILL_ERROR, assert_invalid_companion, assert_nested_skill_errors, candidate, emitted,
    owner, selected_probe_paths, tree,
};
use crate::params::ParamValues;
use crate::render::{RenderCtx, render_companion};
use crate::test_support::Tree;
use std::path::Path;
use weaft_hosts::capability::CODEX;

fn cached_walk_tree() -> Tree {
    let tree = tree("token-probe-cached-walk", "Parent skill.");
    tree.file(
        "skills/translate/a-obsolete/0-before.md",
        "inside invalid tree",
    )
    .file("skills/translate/a-obsolete/SKILL.md", "nested")
    .file(
        "skills/translate/m-usable/summary.md",
        "For {{ host.id }}.\n",
    )
    .file(
        "skills/translate/z-obsolete/0-before.md",
        "inside invalid tree",
    )
    .file("skills/translate/z-obsolete/SKILL.md", "nested")
    .file(
        "skills/translate/z-obsolete/0-queued/notes.md",
        "inside invalid tree",
    );
    tree
}

#[test]
fn token_companion_probe_reuses_the_walk_and_keeps_strict_error_precedence() {
    use super::SourceDiscovery;

    let tree = cached_walk_tree();
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let root = owner.source_path.parent().unwrap();
    let high = root.join("z-obsolete/SKILL.md");
    let low = root.join("a-obsolete/SKILL.md");
    let early_file = Path::new("a-obsolete/0-before.md");
    let late_file = Path::new("z-obsolete/0-before.md");
    let queued_file = Path::new("z-obsolete/0-queued/notes.md");
    let sources = SourceDiscovery::new(&project);
    std::fs::remove_file(&high).unwrap();
    let params = ParamValues::new();

    for _ in 0..2 {
        let probe = sources.token_companion_probe(owner, unit);
        assert_nested_skill_errors(&probe.errors, &[&high, &low]);
        assert_eq!(
            selected_probe_paths(&probe.discovery),
            [Path::new("m-usable/summary.md")]
        );
        for path in [early_file, late_file, queued_file] {
            assert_eq!(
                probe.sources.logical_path(&root.join(path)),
                None,
                "{path:?}"
            );
        }
        let summary = candidate(&probe.discovery, "m-usable/summary.md");
        let ctx = RenderCtx::with_sources(unit, &CODEX, &params, &probe.sources);
        let (bytes, _) = emitted(render_companion(owner, summary, &ctx).unwrap());
        assert_eq!(bytes, b"For codex.\n");
        assert_invalid_companion(
            &sources.companions(owner, unit, false).unwrap_err(),
            &high,
            NESTED_SKILL_ERROR,
        );
    }

    let refreshed = SourceDiscovery::new(&project);
    assert_invalid_companion(
        &refreshed.companions(owner, unit, false).unwrap_err(),
        &low,
        NESTED_SKILL_ERROR,
    );
    let probe = refreshed.token_companion_probe(owner, unit);
    assert_nested_skill_errors(&probe.errors, &[&low]);
    assert_eq!(
        selected_probe_paths(&probe.discovery),
        [Path::new("m-usable/summary.md"), late_file, queued_file]
    );
    assert_eq!(probe.sources.logical_path(&root.join(early_file)), None);
    for path in [late_file, queued_file] {
        assert_eq!(
            probe.sources.logical_path(&root.join(path)).as_deref(),
            Some(path)
        );
    }
}

#[test]
fn token_companion_probe_includes_healthy_skill_members() {
    use super::SourceDiscovery;

    let tree = tree("token-probe-healthy-skill", "Parent skill.");
    tree.file(
        "skills/translate/references/guide.md",
        "For {{ host.id }}.\n",
    )
    .file("skills/translate/scripts/check##codex.sh", "#!/bin/sh\n");
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let root = owner.source_path.parent().unwrap();
    let sources = SourceDiscovery::new(&project);
    let probe = sources.token_companion_probe(owner, unit);
    let expected = [
        Path::new("references/guide.md"),
        Path::new("scripts/check##codex.sh"),
    ];

    assert!(probe.errors.is_empty(), "{:?}", probe.errors);
    assert!(probe.discovery.variants.errors.is_empty());
    assert_eq!(selected_probe_paths(&probe.discovery), expected);
    assert_eq!(
        probe
            .sources
            .logical_path(&root.join(expected[0]))
            .as_deref(),
        Some(expected[0])
    );
    assert_eq!(
        probe
            .sources
            .logical_path(&root.join(expected[1]))
            .as_deref(),
        Some(Path::new("scripts/check.sh"))
    );
    let params = ParamValues::new();
    let ctx = RenderCtx::with_sources(unit, &CODEX, &params, &probe.sources);
    let guide = candidate(&probe.discovery, "references/guide.md");
    let (bytes, _) = emitted(render_companion(owner, guide, &ctx).unwrap());
    assert_eq!(bytes, b"For codex.\n");
}

use super::fixtures::{
    NESTED_SKILL_ERROR, assert_invalid_companion, assert_nested_skill_errors, assert_render_error,
    candidate, created_non_utf8_entry, emitted, owner, selected_probe_paths, tree,
};
use crate::diag::WeftError;
use crate::ir::Artifact;
use crate::params::ParamValues;
use crate::render::{RenderCtx, render, render_companion};
use crate::test_support::Tree;
use minijinja::ErrorKind;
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

#[cfg(unix)]
fn assert_unsafe_template_rendering(owner: &Artifact, ctx: &RenderCtx<'_>) {
    let mut caller = owner.clone();
    caller.body = "{% include 'a-escape/external.txt' %}".into();
    let escape = render(&caller, ctx).unwrap_err();
    let cause = assert_render_error(escape, "codex", "translate", ErrorKind::InvalidOperation);
    assert!(
        cause
            .to_string()
            .contains("resolves outside the project: `a-escape/external.txt`")
    );
    caller.body = "{% include '.shelf/private.txt' %}".into();
    let hidden = render(&caller, ctx).unwrap_err();
    assert_render_error(hidden, "codex", "translate", ErrorKind::TemplateNotFound);
    caller.body = "{% include 'c-hidden-alias.txt' %}".into();
    assert_eq!(render(&caller, ctx).unwrap(), "Private template.\n");
}

#[test]
#[cfg(unix)]
fn token_companion_probe_excludes_unsafe_entries_and_keeps_authored_error_paths() {
    use super::SourceDiscovery;
    use std::ffi::OsString;
    use std::os::unix::{ffi::OsStringExt, fs::symlink};

    let outside = Tree::new("token-probe-unsafe-entry-target", "");
    outside.file("external.txt", "Outside.");
    let tree = tree("token-probe-unsafe-entries", "Parent skill.");
    tree.file("skills/translate/.shelf/private.txt", "Private template.\n")
        .file("skills/translate/z-visible.md", "Useful notes.\n");
    let root = tree.root().join("skills/translate");
    symlink(outside.root(), root.join("a-escape")).unwrap();
    symlink(".", root.join("b-loop")).unwrap();
    for name in ["c-hidden-alias.txt", "c-hidden-variant##codex.txt"] {
        symlink(".shelf/private.txt", root.join(name)).unwrap();
    }
    symlink("z-visible.md", root.join(".hidden-authored.md")).unwrap();
    let non_utf8 = root.join(OsString::from_vec(b"d-non-utf8-\xff.md".to_vec()));
    let created = created_non_utf8_entry(std::fs::write(&non_utf8, "Unrepresentable path."));
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let sources = SourceDiscovery::new(&project);
    let probe = sources.token_companion_probe(owner, unit);

    assert_eq!(
        selected_probe_paths(&probe.discovery),
        [Path::new("z-visible.md")]
    );
    assert!(probe.discovery.variants.errors.is_empty());
    let [escape, cycle, rest @ ..] = probe.errors.as_slice() else {
        panic!("unexpected typed discovery errors: {:?}", probe.errors);
    };
    assert_invalid_companion(escape, &root.join("a-escape"), "resolves outside the unit");
    assert_invalid_companion(cycle, &root.join("b-loop"), "companion directory cycle");
    assert_eq!(rest.len(), usize::from(created));
    if created {
        assert_invalid_companion(&rest[0], &non_utf8, "companion path is not UTF-8");
    }
    assert_eq!(
        probe
            .sources
            .logical_path(&root.join("z-visible.md"))
            .as_deref(),
        Some(Path::new("z-visible.md"))
    );
    for name in [
        "a-escape/external.txt",
        "b-loop/z-visible.md",
        ".shelf/private.txt",
        ".hidden-authored.md",
        "c-hidden-alias.txt",
        "c-hidden-variant##codex.txt",
    ] {
        assert_eq!(probe.sources.logical_path(&root.join(name)), None, "{name}");
    }

    let params = ParamValues::new();
    for view in [&sources, &probe.sources] {
        let ctx = RenderCtx::with_sources(unit, &CODEX, &params, view);
        assert_unsafe_template_rendering(owner, &ctx);
    }
}

#[test]
#[cfg(unix)]
fn token_companion_probe_rejects_missing_and_escaped_owner_roots() {
    use super::SourceDiscovery;
    use std::os::unix::fs::symlink;

    let outside = Tree::new("token-probe-unsafe-owner-target", "");
    outside.file("outside.md", "Outside.");
    let tree = tree("token-probe-unsafe-owner", "Parent skill.");
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let root = owner.source_path.parent().unwrap();
    std::fs::remove_dir_all(root).unwrap();
    let missing = SourceDiscovery::new(&project).token_companion_probe(owner, unit);
    assert!(selected_probe_paths(&missing.discovery).is_empty());
    let [WeftError::Read { path, source }] = missing.errors.as_slice() else {
        panic!("unexpected missing-root errors: {:?}", missing.errors);
    };
    assert_eq!(path.as_path(), root);
    assert_eq!(source.kind(), std::io::ErrorKind::NotFound);

    symlink(outside.root(), root).unwrap();
    let sources = SourceDiscovery::new(&project);
    let probe = sources.token_companion_probe(owner, unit);

    assert!(selected_probe_paths(&probe.discovery).is_empty());
    assert!(probe.discovery.variants.errors.is_empty());
    assert_eq!(probe.sources.logical_path(&root.join("outside.md")), None);
    let [error] = probe.errors.as_slice() else {
        panic!("unexpected unsafe-root errors: {:?}", probe.errors);
    };
    assert_invalid_companion(error, root, "resolves outside the unit");
}

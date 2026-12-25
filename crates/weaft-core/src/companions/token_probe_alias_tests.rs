use super::fixtures::{
    NESTED_SKILL_ERROR, assert_invalid_companion, assert_nested_skill_errors, candidate,
    created_non_utf8_entry, emitted, owner, rejected_subtree_alias_tree, selected_probe_paths,
    tree,
};
use crate::diag::WeftError;
use crate::params::ParamValues;
use crate::render::{RenderCtx, render, render_companion};
use crate::test_support::Tree;
use std::path::Path;
use weaft_hosts::capability::CODEX;

#[test]
#[cfg(unix)]
fn token_companion_probe_keeps_malformed_variants_separate_from_read_errors() {
    use super::SourceDiscovery;
    use std::os::unix::fs::symlink;

    let tree = tree("token-probe-distinct-errors", "Parent skill.");
    tree.file("skills/translate/m-invalid##codx.md", "Malformed variant.")
        .file("skills/translate/z-readable.md", "Useful notes.");
    let root = tree.root().join("skills/translate");
    let broken = root.join("a-dangling.txt");
    symlink("absent.txt", &broken).unwrap();
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let sources = SourceDiscovery::new(&project);
    let probe = sources.token_companion_probe(owner(unit), unit);

    let [WeftError::Read { path, source }] = probe.errors.as_slice() else {
        panic!("unexpected typed discovery errors: {:?}", probe.errors);
    };
    assert_eq!(path.as_path(), broken.as_path());
    assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
    let [variant] = probe.discovery.variants.errors.as_slice() else {
        panic!(
            "unexpected variant errors: {:?}",
            probe.discovery.variants.errors
        );
    };
    assert_eq!(variant.authored, Path::new("m-invalid##codx.md"));
    assert!(variant.reason.contains("unknown variant host `codx`"));
    assert_eq!(
        selected_probe_paths(&probe.discovery),
        [Path::new("z-readable.md")]
    );
}

#[cfg(unix)]
fn partial_alias_tree() -> Tree {
    use std::os::unix::fs::symlink;

    let tree = tree(
        "token-probe-alias-scope",
        "{% include 'payload-template.txt' %}",
    );
    tree.file("shared/payload.txt", "Payload template.\n")
        .file("shared/neighbor.txt", "Independent template.\n")
        .file("skills/translate/a-retired/SKILL.md", "nested")
        .file(
            "skills/translate/m-readable/summary.md",
            "{% include 'neighbor-template.txt' %}",
        )
        .file("skills/translate/z-retired/SKILL.md", "nested")
        .prose("skills/neighbor/SKILL.md")
        .file("skills/neighbor/nested/SKILL.md", "nested");
    let root = tree.root().join("skills/translate");
    let neighbor = tree.root().join("skills/neighbor/neighbor##codex.txt");
    for name in ["payload##codex.txt", "payload-template.txt"] {
        symlink("../../shared/payload.txt", root.join(name)).unwrap();
    }
    symlink("../../shared/neighbor.txt", &neighbor).unwrap();
    symlink(
        "../../shared/neighbor.txt",
        root.join("neighbor-template.txt"),
    )
    .unwrap();
    tree
}

#[test]
#[cfg(unix)]
fn token_companion_probe_admits_only_its_owners_partial_aliases() {
    use super::SourceDiscovery;
    use crate::render::is_raw_variant_include;

    let tree = partial_alias_tree();
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let root = owner.source_path.parent().unwrap();
    let marked = root.join("payload##codex.txt");
    let alias = root.join("payload-template.txt");
    let neighbor = tree.root().join("skills/neighbor/neighbor##codex.txt");
    let sources = SourceDiscovery::new(&project);
    let high = root.join("z-retired/SKILL.md");
    let low = root.join("a-retired/SKILL.md");
    std::fs::remove_file(&high).unwrap();
    std::fs::remove_file(&low).unwrap();
    let params = ParamValues::new();
    let check_strict = || {
        let error = sources.companions(owner, unit, false).unwrap_err();
        assert_invalid_companion(&error, &high, NESTED_SKILL_ERROR);
        assert_eq!(sources.logical_path(&marked), None);
        assert_eq!(sources.logical_path(&alias), None);
        let ctx = RenderCtx::with_sources(unit, &CODEX, &params, &sources);
        assert_eq!(render(owner, &ctx).unwrap(), "Payload template.\n");
    };
    check_strict();

    let probe = sources.token_companion_probe(owner, unit);
    assert_nested_skill_errors(&probe.errors, &[&high, &low]);
    assert_eq!(
        probe.sources.logical_path(&marked).as_deref(),
        Some(Path::new("payload.txt"))
    );
    assert_eq!(
        probe.sources.logical_path(&alias).as_deref(),
        Some(Path::new("payload-template.txt"))
    );
    assert_eq!(probe.sources.logical_path(&neighbor), None);
    assert_eq!(
        selected_probe_paths(&probe.discovery),
        [
            Path::new("m-readable/summary.md"),
            Path::new("payload##codex.txt")
        ]
    );
    let ctx = RenderCtx::with_sources(unit, &CODEX, &params, &probe.sources);
    assert!(is_raw_variant_include(&render(owner, &ctx).unwrap_err()));
    let summary = candidate(&probe.discovery, "m-readable/summary.md");
    let (bytes, _) = emitted(render_companion(owner, summary, &ctx).unwrap());
    assert_eq!(bytes, b"Independent template.\n");
    check_strict();

    let refreshed = SourceDiscovery::new(&project);
    assert!(refreshed.companions(owner, unit, false).is_ok());
    let ctx = RenderCtx::with_sources(unit, &CODEX, &params, &refreshed);
    assert!(is_raw_variant_include(&render(owner, &ctx).unwrap_err()));
}

#[test]
#[cfg(unix)]
fn token_companion_probe_preserves_distinct_strict_walk_and_raw_include_errors() {
    use super::SourceDiscovery;
    use crate::render::is_raw_variant_include;
    use std::os::unix::fs::symlink;

    let tree = tree("token-probe-dual-errors", "{% include 'bridge.txt' %}");
    tree.prose("skills/indexer/SKILL.md")
        .file(
            "skills/indexer/bridge##codex.txt",
            "Raw host-specific content.",
        )
        .file("skills/translate/nested/SKILL.md", "nested")
        .file("skills/translate/notes.md", "Usable sibling.");
    let root = tree.root().join("skills/translate");
    symlink("../indexer/bridge##codex.txt", root.join("bridge.txt")).unwrap();
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let sources = SourceDiscovery::new(&project);
    let params = ParamValues::new();
    let check_strict = || {
        let strict = sources.companions(owner, unit, true).unwrap_err();
        assert_invalid_companion(
            &strict,
            &root.join("nested/SKILL.md"),
            "nested SKILL.md in skill directory",
        );
        let ctx = RenderCtx::with_sources(unit, &CODEX, &params, &sources);
        assert!(is_raw_variant_include(&render(owner, &ctx).unwrap_err()));
    };
    check_strict();
    let probe = sources.token_companion_probe(owner, unit);
    assert_eq!(
        selected_probe_paths(&probe.discovery),
        [Path::new("notes.md")]
    );
    let [error] = probe.errors.as_slice() else {
        panic!(
            "unexpected dual-fixture discovery errors: {:?}",
            probe.errors
        );
    };
    assert_invalid_companion(
        error,
        &root.join("nested/SKILL.md"),
        "nested SKILL.md in skill directory",
    );
    let ctx = RenderCtx::with_sources(unit, &CODEX, &params, &probe.sources);
    assert!(is_raw_variant_include(&render(owner, &ctx).unwrap_err()));
    check_strict();
}

#[test]
#[cfg(unix)]
fn token_companion_probe_does_not_scan_unencodable_standalone_markdown() {
    use super::SourceDiscovery;
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let tree = tree(
        "token-probe-unencodable-markdown",
        "{% include 'a-include.md' %}",
    );
    tree.file("skills/translate/a-include.md", "Included by the owner.")
        .file("skills/translate/b-leaf.md", "Included by a companion.")
        .file(
            "skills/translate/m-unrelated.md",
            "{% include 'b-leaf.md' %}",
        )
        .file("skills/translate/z-readable.md", "Standalone Markdown.");
    let root = tree.root().join("skills/translate");
    let rejected = root.join(OsString::from_vec(b"rejected-\xff.md".to_vec()));
    if !created_non_utf8_entry(std::fs::write(&rejected, "{% include 'z-readable.md' %}")) {
        return;
    }
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let sources = SourceDiscovery::new(&project);
    let probe = sources.token_companion_probe(owner, unit);

    assert_invalid_companion(
        &sources.companions(owner, unit, true).unwrap_err(),
        &rejected,
        "companion path is not UTF-8",
    );
    let [encoding] = probe.errors.as_slice() else {
        panic!("unexpected probe errors: {:?}", probe.errors);
    };
    assert_invalid_companion(encoding, &rejected, "companion path is not UTF-8");
    assert!(probe.discovery.variants.errors.is_empty());
    assert_eq!(probe.sources.logical_path(&rejected), None);
    assert_eq!(
        selected_probe_paths(&probe.discovery),
        [Path::new("m-unrelated.md"), Path::new("z-readable.md")]
    );
}

#[test]
#[cfg(unix)]
fn token_companion_probe_prunes_aliases_to_a_rejected_nested_skill() {
    use super::SourceDiscovery;

    let tree = rejected_subtree_alias_tree("token-probe-rejected-subtree-aliases");
    let root = tree.root().join("skills/translate");
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let sources = SourceDiscovery::new(&project);
    let probe = sources.token_companion_probe(owner, unit);

    let marker = root.join("m-nested/SKILL.md");
    assert_invalid_companion(
        &sources.companions(owner, unit, true).unwrap_err(),
        &marker,
        NESTED_SKILL_ERROR,
    );
    assert_nested_skill_errors(&probe.errors, &[&marker]);
    assert!(probe.discovery.variants.errors.is_empty());
    let safe_alias = Path::new("z-safe-alias.md");
    assert_eq!(
        probe
            .sources
            .logical_path(&root.join(safe_alias))
            .as_deref(),
        Some(safe_alias)
    );
    assert_eq!(
        selected_probe_paths(&probe.discovery),
        [Path::new("m-nested-safe.md"), safe_alias]
    );
    for path in [
        "a-directory-alias/guide.md",
        "a-file-alias.md",
        "m-nested/0-child/guide.md",
        "m-nested/notes.md",
        "z-directory-alias/guide.md",
    ] {
        assert_eq!(probe.sources.logical_path(&root.join(path)), None, "{path}");
    }
}

use super::fixtures::{
    NESTED_SKILL_ERROR, assert_invalid_companion, assert_nested_skill_errors,
    created_non_utf8_entry, error_chain, owner, rejected_subtree_alias_tree, selected_probe_paths,
    tree,
};
use crate::params::ParamValues;
use crate::render::{RenderCtx, render};
use std::path::Path;
use weaft_hosts::capability::CODEX;

#[test]
fn token_companion_probe_rejects_reached_templates_in_pruned_subtrees() {
    use super::{SourceDiscovery, is_rejected_companion_include};

    let tree = rejected_subtree_alias_tree("token-probe-rejected-template-loads");
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let sources = SourceDiscovery::new(&project);
    let probe = sources.token_companion_probe(owner, unit);
    let params = ParamValues::new();
    let ctx = RenderCtx::with_sources(unit, &CODEX, &params, &probe.sources);
    let strict_ctx = RenderCtx::with_sources(unit, &CODEX, &params, &sources);
    assert_eq!(render(owner, &ctx).unwrap(), "Parent skill.");

    let mut caller = owner.clone();
    for path in [
        "m-nested/notes.md",
        "a-file-alias.md",
        "a-directory-alias/guide.md",
        "m-nested/0-child/outbound.md",
        "z-directory-alias/outbound.md",
        "fragments/guide.md",
    ] {
        caller.body = format!("{{% include '{path}' %}}");
        let error = render(&caller, &ctx).unwrap_err();
        assert!(is_rejected_companion_include(&error), "{path}: {error:?}");
        assert!(render(&caller, &strict_ctx).is_ok(), "{path}");
    }
    caller.body = "{% include 'z-safe-alias.md' %}".into();
    assert_eq!(render(&caller, &ctx).unwrap(), "Independent sibling.");
}

#[test]
fn token_companion_probe_preserves_a_raw_claim_under_an_unencodable_directory() {
    use super::SourceDiscovery;
    use crate::render::is_raw_variant_include;
    use std::ffi::OsString;
    use std::os::unix::{ffi::OsStringExt, fs::symlink};

    let tree = tree("token-probe-unencodable-raw", "{% include 'alias.txt' %}");
    tree.file("skills/translate/keep.md", "Independent sibling.");
    let root = tree.root().join("skills/translate");
    let directory = OsString::from_vec(b"raw-\xff".to_vec());
    let raw = Path::new(&directory).join("template##codex.txt");
    let rejected = root.join(&raw);
    if !created_non_utf8_entry(std::fs::create_dir(root.join(&directory))) {
        return;
    }
    std::fs::write(&rejected, "Raw marker: {{ host.id }}").unwrap();
    symlink(&raw, root.join("alias.txt")).unwrap();
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let sources = SourceDiscovery::new(&project);
    let params = ParamValues::new();

    assert_invalid_companion(
        &sources.companions(owner, unit, true).unwrap_err(),
        &rejected,
        "companion path is not UTF-8",
    );
    let strict_ctx = RenderCtx::with_sources(unit, &CODEX, &params, &sources);
    assert!(is_raw_variant_include(
        &render(owner, &strict_ctx).unwrap_err()
    ));

    let probe = sources.token_companion_probe(owner, unit);
    let [encoding] = probe.errors.as_slice() else {
        panic!("unexpected probe errors: {:?}", probe.errors);
    };
    assert_invalid_companion(encoding, &rejected, "companion path is not UTF-8");
    assert!(probe.discovery.variants.errors.is_empty());
    assert_eq!(probe.sources.logical_path(&rejected), None);
    let alias = Path::new("alias.txt");
    assert_eq!(
        probe.sources.logical_path(&root.join(alias)).as_deref(),
        Some(alias)
    );
    assert_eq!(
        selected_probe_paths(&probe.discovery),
        [Path::new("keep.md")]
    );
    let probe_ctx = RenderCtx::with_sources(unit, &CODEX, &params, &probe.sources);
    let error = render(owner, &probe_ctx).expect_err("probe rendered a raw variant alias");
    assert!(is_raw_variant_include(&error), "{error:?}");
    assert!(error_chain(&error).contains("raw variant templates: `alias.txt`"));
}

#[test]
fn token_companion_probe_reports_a_malformed_rejected_directory_once() {
    use super::SourceDiscovery;

    let tree = tree("token-probe-rejected-variant-directory", "Parent skill.");
    tree.file(
        "skills/translate/invalid##codex/0-before.txt",
        "Unqualified descendant.",
    )
    .file(
        "skills/translate/invalid##codex/0-queued/child.txt",
        "Unqualified nested descendant.",
    )
    .file("skills/translate/invalid##codex/SKILL.md", "Nested skill.")
    .file("skills/translate/keep.md", "Independent sibling.");
    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let root = owner.source_path.parent().unwrap();
    let sources = SourceDiscovery::new(&project);
    let probe = sources.token_companion_probe(owner, unit);

    let marker = root.join("invalid##codex/SKILL.md");
    assert_invalid_companion(
        &sources.companions(owner, unit, true).unwrap_err(),
        &marker,
        NESTED_SKILL_ERROR,
    );
    assert_nested_skill_errors(&probe.errors, &[&marker]);
    assert_eq!(
        selected_probe_paths(&probe.discovery),
        [Path::new("keep.md")]
    );
    assert!(probe.sources.member(&root.join("keep.md")).is_some());
    for path in ["0-before.txt", "0-queued/child.txt"] {
        let authored = root.join("invalid##codex").join(path);
        assert!(probe.sources.member(&authored).is_none(), "{authored:?}");
    }
    let [variant] = probe.discovery.variants.errors.as_slice() else {
        panic!(
            "expected one malformed directory error, got {:?}",
            probe.discovery.variants.errors
        );
    };
    assert_eq!(variant.authored, Path::new("invalid##codex"));
    assert_eq!(
        variant.reason,
        "variant markers are only allowed in file names"
    );
}

#[test]
fn rejected_companion_probe_respects_healthy_variant_overrides_aliases_and_non_utf8() {
    use super::SourceDiscovery;
    use std::ffi::OsString;
    use std::os::unix::{ffi::OsStringExt, fs::symlink};
    use weaft_hosts::capability::CLAUDE_CODE;

    let tree = tree("rejected-probe-aliases-overrides", "Parent skill.");
    tree.file("skills/translate/sub/SKILL.md", "Nested skill.")
        .file("skills/translate/sub/part.txt", "Target text.")
        .file("skills/translate/sub/base.md", "Fallback in pruned.")
        .file(
            "skills/translate/override##codex.md",
            "Healthy codex override.",
        );
    let root = tree.root().join("skills/translate");
    symlink("sub/part.txt", root.join("alias.md")).unwrap();
    symlink("sub/base.md", root.join("override.md")).unwrap();
    let non_utf8 = root.join(OsString::from_vec(b"sub/bad-\xff.md".to_vec()));
    let _ = created_non_utf8_entry(std::fs::write(&non_utf8, "Non-UTF-8 path."));

    let project = tree.load().unwrap();
    let unit = project.units()[0];
    let owner = owner(unit);
    let sources = SourceDiscovery::new(&project);

    let codex = sources
        .rejected_companion_probe(owner, unit, CODEX.id)
        .expect("codex pruned companions");
    let codex_paths: Vec<_> = codex
        .candidates
        .iter()
        .map(|item| item.relative_path.as_path())
        .collect();
    assert_eq!(
        codex_paths,
        [Path::new("alias.md"), Path::new("sub/base.md")]
    );

    let claude = sources
        .rejected_companion_probe(owner, unit, CLAUDE_CODE.id)
        .expect("claude pruned companions");
    let claude_paths: Vec<_> = claude
        .candidates
        .iter()
        .map(|item| item.relative_path.as_path())
        .collect();
    assert_eq!(
        claude_paths,
        [
            Path::new("alias.md"),
            Path::new("override.md"),
            Path::new("sub/base.md"),
        ]
    );
}

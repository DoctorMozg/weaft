use super::{CompanionCandidate, CompanionDiscovery, CompanionFinding};
use crate::diag::WeftError;
use crate::fs::relative_display;
use crate::ir::{Artifact, Unit};
use crate::render::CompanionRender;
use crate::test_support::Tree;
use minijinja::ErrorKind;
use std::error::Error;
use std::fmt::Write as _;
use std::path::Path;
use weaft_hosts::capability::CODEX;

pub(crate) fn tree(tag: &str, body: &str) -> Tree {
    let tree = Tree::new(
        tag,
        "parameters:\n  flag:\n    type: bool\n    default: false\n",
    );
    tree.file(
        "skills/translate/SKILL.md",
        &format!("---\nname: translate\ndescription: Translate.\n---\n{body}"),
    );
    tree
}

pub(crate) fn owner(unit: Unit<'_>) -> &Artifact {
    unit.skills()
        .find(|skill| skill.frontmatter.name == "translate")
        .unwrap()
}

pub(crate) fn paths(discovery: &CompanionDiscovery) -> Vec<String> {
    discovery
        .variants
        .select(CODEX.id)
        .filter_map(|(_, candidate)| candidate)
        .map(|candidate| relative_display(Path::new(""), &candidate.relative_path))
        .collect()
}

pub(crate) fn candidate<'a>(
    discovery: &'a CompanionDiscovery,
    path: &str,
) -> &'a CompanionCandidate {
    discovery
        .variants
        .select(CODEX.id)
        .filter_map(|(_, candidate)| candidate)
        .find(|candidate| candidate.relative_path == Path::new(path))
        .unwrap_or_else(|| panic!("missing {path} in {:?}", paths(discovery)))
}

pub(crate) fn emitted(result: CompanionRender) -> (Vec<u8>, Vec<CompanionFinding>) {
    match result {
        CompanionRender::Emitted { bytes, findings } => (bytes, findings),
        CompanionRender::Omitted { when } => panic!("unexpected omission for {when}"),
    }
}

pub(crate) fn error_chain(error: &dyn Error) -> String {
    let mut message = error.to_string();
    let mut cause = error.source();
    while let Some(error) = cause {
        write!(message, "\n{error}").expect("writing to a String cannot fail");
        cause = error.source();
    }
    message
}

pub(crate) fn assert_render_error(
    error: WeftError,
    expected_host: &str,
    expected_artifact: &str,
    expected_kind: ErrorKind,
) -> minijinja::Error {
    assert_eq!(
        miette::Diagnostic::code(&error).unwrap().to_string(),
        "weaft::compile::render"
    );
    let WeftError::Render {
        host,
        artifact,
        source,
    } = error
    else {
        panic!("unexpected typed render error: {error:?}");
    };
    assert_eq!(host, expected_host);
    assert_eq!(artifact, expected_artifact);
    assert_eq!(source.kind(), expected_kind, "{source}");
    *source
}

// BEGIN D13 TOKEN COMPANION PROBE DISCOVERY FIXTURES
pub(crate) const NESTED_SKILL_ERROR: &str = "nested SKILL.md in skill directory";

pub(crate) fn selected_probe_paths(discovery: &CompanionDiscovery) -> Vec<&Path> {
    discovery
        .variants
        .select(CODEX.id)
        .map(|(logical, candidate)| {
            candidate
                .unwrap_or_else(|| panic!("unexpected unselected family {logical:?}"))
                .relative_path
                .as_path()
        })
        .collect()
}

pub(crate) fn assert_invalid_companion(error: &WeftError, authored: &Path, reason: &str) {
    let WeftError::Read { path, source } = error else {
        panic!("unexpected discovery error: {error:?}");
    };
    assert_eq!(path, authored);
    assert_eq!(source.kind(), std::io::ErrorKind::InvalidData);
    assert_eq!(source.to_string(), reason);
}

pub(crate) fn assert_nested_skill_errors(errors: &[WeftError], paths: &[&Path]) {
    assert_eq!(
        errors.len(),
        paths.len(),
        "unexpected discovery errors: {errors:?}"
    );
    for (error, path) in errors.iter().zip(paths) {
        assert_invalid_companion(error, path, NESTED_SKILL_ERROR);
    }
}

#[cfg(unix)]
pub(crate) fn created_non_utf8_entry(result: std::io::Result<()>) -> bool {
    match result {
        Ok(()) => true,
        // APFS rejects invalid UTF-8 names at creation with EILSEQ.
        Err(error) if cfg!(target_os = "macos") && error.raw_os_error() == Some(92) => false,
        Err(error) => panic!("creating non-UTF-8 fixture: {error}"),
    }
}

#[cfg(unix)]
pub(crate) fn rejected_subtree_alias_tree(tag: &str) -> Tree {
    use std::os::unix::fs::symlink;

    let tree = tree(
        tag,
        "{% if false %}{% include 'm-nested/notes.md' %}{% endif %}Parent skill.",
    );
    tree.file("skills/translate/m-nested/SKILL.md", "Nested skill.")
        .file(
            "skills/translate/m-nested/notes.md",
            "{% include 'm-nested-safe.md' %}",
        )
        .file(
            "skills/translate/m-nested/0-child/guide.md",
            "Nested descendant.",
        )
        .file("skills/translate/m-nested-safe.md", "Independent sibling.");
    let root = tree.root().join("skills/translate");
    symlink("m-nested/notes.md", root.join("a-file-alias.md")).unwrap();
    symlink("m-nested/0-child", root.join("a-directory-alias")).unwrap();
    symlink("m-nested/0-child", root.join("z-directory-alias")).unwrap();
    symlink("m-nested-safe.md", root.join("z-safe-alias.md")).unwrap();
    symlink(
        "../../m-nested-safe.md",
        root.join("m-nested/0-child/outbound.md"),
    )
    .unwrap();
    symlink(
        "skills/translate/m-nested/0-child",
        tree.root().join("fragments"),
    )
    .unwrap();
    tree
}

//! `Artifact::from_singleton` constructor.
//!
//! The manifest singleton parser synthesizes config artifacts (settings / mcp / plugin /
//! ignore) by packing an opaque `yaml_serde::Value` into an [`Artifact`] via
//! `Artifact::from_singleton(kind, name, value)`. The packed value is carried in
//! `frontmatter.fields` under the documented key `"__singleton"`, where
//! the JSON serializer reads it back as the document body.
//!
//! These tests pin that constructor's contract: kind, name, an empty body (the payload lives in
//! frontmatter, not the body), and a faithfully-retrievable value under the documented storage
//! key.

use super::*;
use weaft_hosts::kind::ArtifactKind;

/// The documented `frontmatter.fields` key under which `from_singleton` packs the opaque
/// singleton value. If the key ever changes, this constant is the single place to retune the
/// IR-level assertion.
const SINGLETON_KEY: &str = "__singleton";

/// Build a small YAML mapping value (`theme: dark`) to stand in for an opaque settings blob.
fn settings_value() -> yaml_serde::Value {
    yaml_serde::from_str("theme: dark\nfont_size: 14\n")
        .expect("settings fixture must be valid YAML")
}

#[test]
fn from_singleton_packs_the_value_whole_under_the_documented_key() {
    // The payload lives only in `fields["__singleton"]` (the JSON serializer reads it back as
    // the document), never in the body or flattened into structural frontmatter.
    let value = settings_value();
    let artifact = Artifact::from_singleton(ArtifactKind::Settings, "settings", value.clone());

    assert_eq!(artifact.kind, ArtifactKind::Settings);
    assert_eq!(artifact.frontmatter.name, "settings");
    assert_eq!(artifact.body, "");
    assert_eq!(
        artifact.frontmatter.fields,
        BTreeMap::from([(SINGLETON_KEY.to_string(), value)]),
    );
}

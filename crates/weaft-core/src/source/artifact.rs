//! Parse one artifact's source text into a kind-tagged [`Artifact`].

use crate::diag::{HookSourceError, WeftError};
use crate::ir::{AgentMeta, Artifact, ArtifactMeta};
use crate::source_text::frontmatter::{frontmatter_span, split_frontmatter};
use crate::source_text::yaml::{parse_yaml, yaml_label};
use serde::de::Visitor;
use serde::{Deserialize, Deserializer};
use std::path::Path;
use weaft_hosts::kind::ArtifactKind;
use yaml_serde::{Mapping, Value};

/// Parse one source file into a kind-tagged [`Artifact`]. The artifact's kind defaults to the
/// containing folder's `folder_kind`; a `kind:` frontmatter override (a closed [`ArtifactKind`]
/// value, so an out-of-set value is a parse error) reclassifies it (C-SOURCE-LAYOUT).
pub(super) fn parse_artifact(
    path: &Path,
    src: &str,
    folder_kind: ArtifactKind,
    literal: bool,
) -> Result<Artifact, WeftError> {
    let (fm_src, body) = split_artifact_source(path, src, folder_kind, literal)?;
    let frontmatter =
        parse_metadata(fm_src, path, folder_kind).map_err(|e| WeftError::Frontmatter {
            path: path.to_path_buf(),
            label: yaml_label(&e),
            span: frontmatter_span(&e, src, fm_src),
            src: src.to_string(),
        })?;
    let kind = frontmatter.kind_override.unwrap_or(folder_kind);
    if kind == ArtifactKind::Hook {
        return Err(HookSourceError {
            path: path.to_path_buf(),
            pointer: String::new(),
            message:
                "`kind: hook` is not read from Markdown; hooks are declared in hooks/hooks.json"
                    .to_owned(),
        }
        .into());
    }
    if frontmatter.when.is_some()
        && !matches!(
            kind,
            ArtifactKind::Instruction
                | ArtifactKind::Skill
                | ArtifactKind::Subagent
                | ArtifactKind::Command
        )
    {
        return Err(WeftError::Frontmatter {
            path: path.to_owned(),
            label: format!("`when` is not supported for {}", kind.as_str()),
            span: (0, fm_src.len()).into(),
            src: fm_src.to_owned(),
        });
    }
    // A Subagent's typed fields (tools/model/readonly/is_background) are not deserialized until
    // render time (`ArtifactMeta::to_agent_meta`), where a type mismatch would panic. Validate the
    // frontmatter as an `AgentMeta` here so a mistyped value (`tools: Read`, `readonly: maybe`)
    // surfaces as a span-bearing frontmatter error at parse time instead of a compile-time panic.
    if kind == ArtifactKind::Subagent {
        parse_yaml::<RawModel>(fm_src).map_err(|e| WeftError::Frontmatter {
            path: path.to_path_buf(),
            label: yaml_label(&e),
            span: frontmatter_span(&e, src, fm_src),
            src: src.to_string(),
        })?;
        parse_yaml::<AgentMeta>(fm_src).map_err(|e| WeftError::Frontmatter {
            path: path.to_path_buf(),
            label: yaml_label(&e),
            span: frontmatter_span(&e, src, fm_src),
            src: src.to_string(),
        })?;
    }
    Ok(Artifact {
        kind,
        frontmatter,
        body,
        source_path: path.to_path_buf(),
    })
}

fn split_artifact_source<'a>(
    path: &Path,
    src: &'a str,
    folder_kind: ArtifactKind,
    literal: bool,
) -> Result<(&'a str, String), WeftError> {
    let markdown = src.strip_prefix('\u{feff}').unwrap_or(src);
    if folder_kind == ArtifactKind::Command
        && !markdown.starts_with("---\n")
        && !markdown.starts_with("---\r\n")
    {
        return Ok((&src[..0], markdown.to_owned()));
    }
    split_frontmatter(path, src, literal)
}

fn parse_metadata(
    header: &str,
    path: &Path,
    folder_kind: ArtifactKind,
) -> Result<ArtifactMeta, yaml_serde::Error> {
    parse_yaml(header).or_else(|error| {
        let Ok(fields) = parse_yaml::<Option<Mapping>>(header) else {
            return Err(error);
        };
        let mut fields = fields.unwrap_or_default();
        let is_command = match fields.get("kind") {
            None | Some(Value::Null) => folder_kind == ArtifactKind::Command,
            Some(kind) => kind.as_str() == Some("command"),
        };
        if !is_command || (fields.contains_key("name") && fields.contains_key("description")) {
            return Err(error);
        }
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default();
        fields
            .entry("name".into())
            .or_insert_with(|| Value::String(stem.to_owned()));
        fields
            .entry("description".into())
            .or_insert_with(|| Value::String(String::new()));
        yaml_serde::from_value(Value::Mapping(fields))
    })
}

/// A subagent's raw `model`, checked before typed reconstruction (ADR-0030 determination 1): a
/// YAML string or null. Bare Booleans, numbers, sequences and mappings are rejected at the value.
#[derive(Deserialize)]
struct RawModel {
    #[serde(default)]
    #[expect(dead_code, reason = "deserialized only to validate the raw node")]
    model: Option<ModelText>,
}

struct ModelText;

impl<'de> Deserialize<'de> for ModelText {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ModelTextVisitor)
    }
}

struct ModelTextVisitor;

impl Visitor<'_> for ModelTextVisitor {
    type Value = ModelText;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(
            "a `model` string or null (quote a model id YAML reads as a Boolean or number)",
        )
    }

    fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<ModelText, E> {
        Ok(ModelText)
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<ModelText, E> {
        Ok(ModelText)
    }
}

#[cfg(test)]
#[path = "artifact_tests.rs"]
mod tests;

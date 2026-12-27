//! Parse a weaft project from disk into the [`Project`] IR.

use crate::diag::WeftError;
use crate::fs::read;
use crate::hooks::HookAdvisory;
use crate::ir::{Artifact, INVALID_LINT_TAG, Project, ProjectInfo};
use crate::source::read::ArtifactSource;
use crate::source::singletons::project_singletons;
use crate::source::walk::load_artifacts_with_shadowed;
use crate::source_text::yaml::{parse_yaml, yaml_label, yaml_span};
use serde::de::value::{MapAccessDeserializer, StringDeserializer};
use serde::de::{DeserializeSeed, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::path::{Path, PathBuf};

/// The project info file name.
const MANIFEST_NAME: &str = "weaft.yaml";

/// Read Markdown frontmatter as a caller-chosen type, leaving the source body intact.
pub fn markdown_header<'a, T: serde::de::DeserializeOwned>(
    path: &Path,
    source: &'a str,
) -> Result<(Option<T>, &'a str), WeftError> {
    let Some((header, body)) = crate::source_text::frontmatter::leading_frontmatter(source) else {
        if source
            .strip_prefix('\u{feff}')
            .unwrap_or(source)
            .lines()
            .next()
            == Some("---")
        {
            return Err(WeftError::NoFrontmatter {
                path: path.to_path_buf(),
            });
        }
        return Ok((None, source));
    };
    let meta = parse_yaml(header).map_err(|e| WeftError::Frontmatter {
        path: path.to_path_buf(),
        label: yaml_label(&e),
        span: crate::source_text::frontmatter::frontmatter_span(&e, source, header),
        src: source.to_owned(),
    })?;
    Ok((meta, body))
}

/// Load a whole project given a path to `weaft.yaml` (or a directory containing it).
pub fn load_project(manifest_path: &Path) -> Result<Project, WeftError> {
    load_project_observing(manifest_path, &mut |_, _| {})
}

/// Inspect successfully parsed Markdown using the same bytes as the loader.
pub fn load_project_observing(
    manifest_path: &Path,
    observe: &mut dyn FnMut(&Artifact, &str),
) -> Result<Project, WeftError> {
    let manifest = resolve_manifest(manifest_path)?;
    let root = manifest
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf);

    let src = read(&manifest)?;
    let info = parse_project_info(&src).map_err(|e| WeftError::Manifest {
        label: yaml_label(&e),
        span: yaml_span(&e, &src),
        src,
    })?;
    crate::template_imports::check(&root, &info.template_imports)?;
    if let Some(shared) = info
        .shared_resources
        .first()
        .filter(|_| info.plugins_dir.is_none())
    {
        return Err(shared.error("requires `plugins_dir`"));
    }
    if info.plugins_dir.is_some() {
        let root = if root.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            root
        };
        let (collection, warnings) =
            crate::plugin::discover::load_collection(&root, &info, observe)?;
        let artifacts = project_singletons(&info, true);
        return Ok(Project {
            info,
            artifacts,
            root,
            collection: Some(collection),
            warnings,
        });
    }

    let loaded = load_artifacts_with_shadowed(ArtifactSource::project(&root), observe)?;
    let mut artifacts = loaded.artifacts;
    // Append manifest singletons after the deterministically-sorted file-backed artifacts. They
    // are synthesized only when the manifest declares them so an undeclared config kind
    // never produces a synthetic artifact — and thus never a downstream drop-warning.
    artifacts.extend(project_singletons(&info, false));

    Ok(Project {
        info,
        artifacts,
        root,
        collection: None,
        warnings: loaded
            .hook_advisories
            .iter()
            .map(HookAdvisory::to_diagnostic)
            .collect(),
    })
}

/// Retry only to distinguish a malformed lint value from a malformed manifest.
fn parse_project_info(src: &str) -> Result<ProjectInfo, yaml_serde::Error> {
    use yaml_serde::Value;

    let error = match parse_yaml(src) {
        Ok(info) => return Ok(info),
        Err(error) => error,
    };
    let WithoutLint { mut info, skipped } = parse_yaml(src)?;
    if !skipped {
        return Err(error);
    }
    info.lint = Some(Value::Tagged(Box::new(yaml_serde::value::TaggedValue {
        tag: yaml_serde::value::Tag::new(INVALID_LINT_TAG),
        value: Value::String(yaml_label(&error)),
    })));
    Ok(info)
}

/// Deserialize the same manifest schema while consuming lint as opaque YAML events.
struct WithoutLint {
    info: ProjectInfo,
    skipped: bool,
}

impl<'de> Deserialize<'de> for WithoutLint {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(WithoutLintVisitor)
    }
}

/// Pass every non-lint field through the ordinary manifest deserializer.
struct WithoutLintVisitor;

impl<'de> Visitor<'de> for WithoutLintVisitor {
    type Value = WithoutLint;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a project manifest map")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        let mut map = SkipLint {
            map,
            skipped: false,
        };
        let info = ProjectInfo::deserialize(MapAccessDeserializer::new(&mut map))?;
        Ok(WithoutLint {
            info,
            skipped: map.skipped,
        })
    }
}

/// Ignore lint entries at the manifest root without reinterpreting other fields.
struct SkipLint<A> {
    map: A,
    skipped: bool,
}

impl<'de, A: MapAccess<'de>> MapAccess<'de> for SkipLint<A> {
    type Error = A::Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Self::Error> {
        while let Some(key) = self.map.next_key::<String>()? {
            if key != "lint" {
                return seed.deserialize(StringDeserializer::new(key)).map(Some);
            }
            self.map.next_value::<IgnoredAny>()?;
            self.skipped = true;
        }
        Ok(None)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(
        &mut self,
        seed: V,
    ) -> Result<V::Value, Self::Error> {
        self.map.next_value_seed(seed)
    }
}

/// Resolve a `--manifest-path` that may be the file itself or its directory.
fn resolve_manifest(path: &Path) -> Result<PathBuf, WeftError> {
    let candidate = if path.is_dir() {
        path.join(MANIFEST_NAME)
    } else {
        path.to_path_buf()
    };
    if candidate.is_file() {
        Ok(candidate)
    } else {
        Err(WeftError::MissingManifest(candidate))
    }
}

#[cfg(test)]
#[path = "parse_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "parse_folder_kind_tests.rs"]
mod folder_kind_tests;

#[cfg(test)]
#[path = "parse_singleton_tests.rs"]
mod singleton_tests;

#[cfg(test)]
#[path = "parse_hook_loader_tests.rs"]
mod hook_loader_tests;

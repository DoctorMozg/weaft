//! Parse a weaft project from disk into the [`Project`] IR.

use crate::diag::{HookSourceError, WeftError};
use crate::fs::{read, subdirectories};
use crate::hooks::HookAdvisory;
use crate::ir::{AgentMeta, Artifact, ArtifactMeta, Project, ProjectInfo};
use crate::source_text::frontmatter::{frontmatter_span, split_frontmatter};
use crate::source_text::yaml::{parse_yaml, yaml_label, yaml_span};
use serde::de::value::{MapAccessDeserializer, StringDeserializer};
use serde::de::{DeserializeSeed, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use weaft_hosts::kind::ArtifactKind;

/// The project info file name.
const MANIFEST_NAME: &str = "weaft.yaml";

/// Carries a YAML decoding error from the lint subtree to the lint command.
pub(crate) const INVALID_LINT_TAG: &str = "weaft-invalid-lint";

/// Load a whole project given a path to `weaft.yaml` (or a directory containing it).
pub fn load_project(manifest_path: &Path) -> Result<Project, WeftError> {
    load_project_observing(manifest_path, &mut |_, _| {})
}

pub(crate) type ArtifactObserver<'a> = dyn FnMut(&Artifact, &str) + 'a;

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

    let loaded = load_artifacts_with_shadowed(&root, None, observe)?;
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

/// Synthesize the project-level singleton config artifacts from the declared manifest fields
/// (C-SOURCE-LAYOUT). Each is built via [`Artifact::from_singleton`], which packs the opaque value
/// under [`crate::ir::SINGLETON_KEY`]. Conditional synthesis (only when declared) keeps undeclared
/// config kinds out of the pipeline entirely.
///
/// A flat project gets `mcp_servers`, `settings`, `plugin` and `ignore`, in that order. A
/// collection's project level gets only `settings` and `ignore`: each plugin carries its own
/// `McpServer` ([`plugin_singletons`]), and the `Plugin` singleton is never synthesized
/// (ADR-0010).
fn project_singletons(info: &ProjectInfo, collection: bool) -> Vec<Artifact> {
    if collection {
        [settings_singleton(info), ignore_singleton(info)]
            .into_iter()
            .flatten()
            .collect()
    } else {
        [
            mcp_singleton(info),
            settings_singleton(info),
            plugin_singleton(info),
            ignore_singleton(info),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// A plugin's singletons, from its effective info: one `McpServer` at most.
pub(crate) fn plugin_singletons(effective: &ProjectInfo) -> Vec<Artifact> {
    mcp_singleton(effective).into_iter().collect()
}

/// Aggregate every declared server into ONE `McpServer` artifact under the standard `mcpServers`
/// envelope — the host `.mcp.json` shape: a single document nesting each server under its name
/// key (`{ "mcpServers": { "<name>": <decl>, ... } }`). `McpServer` is Native only on claude-code
/// today, so the claude shape is the one emitted; a per-host MCP transform (e.g. Codex's TOML
/// `[mcp_servers.<name>]`) would be a future map-stage transform. One document is also why the
/// cell is merge:false — multiple artifacts would have concatenated into invalid JSON. The
/// `BTreeMap` iteration is key-sorted, so the envelope's order is deterministic (C-DETERMINISM).
fn mcp_singleton(info: &ProjectInfo) -> Option<Artifact> {
    if info.mcp_servers.is_empty() {
        return None;
    }
    let servers: yaml_serde::Mapping = info
        .mcp_servers
        .iter()
        .map(|(name, value)| (yaml_serde::Value::String(name.clone()), value.clone()))
        .collect();
    let mut envelope = yaml_serde::Mapping::new();
    envelope.insert(
        yaml_serde::Value::String("mcpServers".to_string()),
        yaml_serde::Value::Mapping(servers),
    );
    Some(Artifact::from_singleton(
        ArtifactKind::McpServer,
        "mcp",
        yaml_serde::Value::Mapping(envelope),
    ))
}

fn settings_singleton(info: &ProjectInfo) -> Option<Artifact> {
    info.settings.as_ref().map(|settings| {
        Artifact::from_singleton(ArtifactKind::Settings, "settings", settings.clone())
    })
}

fn plugin_singleton(info: &ProjectInfo) -> Option<Artifact> {
    info.plugin.as_ref().map(|plugin| {
        // Re-serialize the typed PluginIdentity back to an opaque value so the serialize stage
        // treats every singleton's payload uniformly. A serialize failure here is a logic bug
        // (PluginIdentity is a plain struct of serializable fields), not a user-input error.
        let value =
            yaml_serde::to_value(plugin).expect("PluginIdentity serializes to a YAML value");
        Artifact::from_singleton(ArtifactKind::Plugin, &plugin.name, value)
    })
}

fn ignore_singleton(info: &ProjectInfo) -> Option<Artifact> {
    if info.ignore.is_empty() {
        return None;
    }
    let value =
        yaml_serde::to_value(&info.ignore).expect("ignore patterns serialize to a YAML sequence");
    Some(Artifact::from_singleton(
        ArtifactKind::Ignore,
        "ignore",
        value,
    ))
}

/// A root's file-backed artifacts, the flat skills shadowed by directory skills, and the
/// advisories raised while reading `hooks/`.
pub(crate) struct LoadedArtifacts {
    pub(crate) artifacts: Vec<Artifact>,
    pub(crate) shadowed: Vec<PathBuf>,
    pub(crate) hook_advisories: Vec<HookAdvisory>,
}

/// Load every kind-folder under `root` into a single deterministically-ordered artifact list
/// The containing folder sets each artifact's kind via [`ArtifactKind::from_folder`];
/// a `kind:` frontmatter override then wins over the folder. Unknown top-level folders are not
/// folder-backed kinds, so they are simply skipped — never an error (C-SOURCE-LAYOUT).
pub(crate) fn load_artifacts_with_shadowed(
    root: &Path,
    containment: Option<(&str, &Path)>,
    observe: &mut ArtifactObserver<'_>,
) -> Result<LoadedArtifacts, WeftError> {
    let mut artifacts: Vec<Artifact> = Vec::new();
    let mut shadowed: Vec<PathBuf> = Vec::new();
    let mut hook_advisories = Vec::new();
    for kind in ArtifactKind::all() {
        // Only the prose kinds are folder-backed; `as_str` is exactly the folder name for
        // those and round-trips through `from_folder` (the manifest-only kinds return None).
        let folder = kind.as_str();
        if ArtifactKind::from_folder(folder) != Some(*kind) {
            continue;
        }
        // Skill is the only two-mode kind (flat `skills/<name>.md` PLUS directory
        // `skills/<name>/SKILL.md`, ADR-0007); every other folder-backed kind stays flat-only.
        if *kind == ArtifactKind::Skill {
            let (skills, hidden) = load_skill_dir(root, &root.join(folder), containment, observe)?;
            artifacts.extend(skills);
            shadowed.extend(hidden);
        } else if *kind == ArtifactKind::Hook {
            // ADR-0027: hooks are one structured hooks/hooks.json, never Markdown.
            let (hook, advisories) = crate::hooks::load_hooks_dir(root, containment)?;
            artifacts.extend(hook);
            hook_advisories = advisories;
        } else {
            artifacts.extend(load_kind_dir(
                root,
                &root.join(folder),
                *kind,
                containment,
                observe,
            )?);
        }
    }

    // Determinism (C-DETERMINISM): sort by (kind index, source path) so iteration order is
    // independent of the platform's read_dir ordering.
    artifacts.sort_by(|a, b| {
        a.kind
            .index()
            .cmp(&b.kind.index())
            .then_with(|| a.source_path.cmp(&b.source_path))
    });
    shadowed.sort();
    Ok(LoadedArtifacts {
        artifacts,
        shadowed,
        hook_advisories,
    })
}

/// Load every `*.md` file in one kind-folder into [`Artifact`]s tagged with `folder_kind`,
/// honoring a per-file `kind:` override. A missing folder yields an empty list — a project
/// need not populate every kind.
fn load_kind_dir(
    plugin_root: &Path,
    dir: &Path,
    folder_kind: ArtifactKind,
    containment: Option<(&str, &Path)>,
    observe: &mut ArtifactObserver<'_>,
) -> Result<Vec<Artifact>, WeftError> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let paths = markdown_paths(dir)?;
    paths
        .into_iter()
        .map(|path| read_artifact(&path, folder_kind, (plugin_root, containment), observe))
        .collect()
}

fn read_artifact(
    path: &Path,
    kind: ArtifactKind,
    (plugin_root, containment): (&Path, Option<(&str, &Path)>),
    observe: &mut ArtifactObserver<'_>,
) -> Result<Artifact, WeftError> {
    let source = if let Some((plugin, canonical_root)) = containment {
        let contained = crate::fs::check_contained_path(plugin, plugin_root, path, canonical_root)?;
        read(&contained)?
    } else {
        read(path)?
    };
    let artifact = parse_artifact(path, &source, kind)?;
    observe(&artifact, &source);
    Ok(artifact)
}

/// Load Skill-kind artifacts from `skills_dir` in both supported forms (ADR-0007): the flat
/// `skills/<name>.md` file and the directory `skills/<name>/SKILL.md`. Descent is exactly one
/// level — files deeper than a skill's own `SKILL.md` (e.g. `phases/*.md`) are never collected.
/// When both forms resolve to the same stem the directory form wins and the flat file is silently
/// excluded here and returned as shadowed (the `duplicate_skill` lint surfaces the coexistence in
/// flat projects). A missing `skills/`
/// directory yields an empty list — a project need not have skills. Both forms go through the same
/// [`parse_artifact`] path, so a `kind:` frontmatter override still reclassifies either form.
fn load_skill_dir(
    plugin_root: &Path,
    skills_dir: &Path,
    containment: Option<(&str, &Path)>,
    observe: &mut ArtifactObserver<'_>,
) -> Result<(Vec<Artifact>, Vec<PathBuf>), WeftError> {
    if !skills_dir.is_dir() {
        return Ok((Vec::new(), Vec::new()));
    }

    // Directory form: each immediate subdirectory's `SKILL.md`, iff it exists as a file. The
    // subdirectory name is the skill's stem; collect those stems so the flat branch can drop any
    // file the directory form shadows.
    let mut artifacts: Vec<Artifact> = Vec::new();
    let mut dir_stems: BTreeSet<String> = BTreeSet::new();
    let mut shadowed: Vec<PathBuf> = Vec::new();
    for subdir in subdirectories(skills_dir)? {
        let skill_md = subdir.join("SKILL.md");
        if !skill_md.is_file() {
            continue;
        }
        if let Some(stem) = subdir.file_name().and_then(|s| s.to_str()) {
            dir_stems.insert(stem.to_string());
        }
        artifacts.push(read_artifact(
            &skill_md,
            ArtifactKind::Skill,
            (plugin_root, containment),
            observe,
        )?);
    }

    // Flat form: every `*.md` directly inside `skills_dir`, minus a stray top-level `SKILL.md`
    // (not a directory skill) and minus any file whose stem the directory form already claims.
    for path in markdown_paths(skills_dir)? {
        if path.file_name() == Some(std::ffi::OsStr::new("SKILL.md")) {
            continue;
        }
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            if dir_stems.contains(stem) {
                shadowed.push(path);
                continue;
            }
        }
        artifacts.push(read_artifact(
            &path,
            ArtifactKind::Skill,
            (plugin_root, containment),
            observe,
        )?);
    }

    Ok((artifacts, shadowed))
}

/// Collect every `*.md` path directly inside `dir`. Order is irrelevant here — the caller
/// sorts the merged artifact list deterministically — but errors on an unreadable directory.
fn markdown_paths(dir: &Path) -> Result<Vec<PathBuf>, WeftError> {
    Ok(std::fs::read_dir(dir)
        .map_err(|source| WeftError::Read {
            path: dir.to_path_buf(),
            source,
        })?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("md"))
        .collect())
}

/// Parse one source file into a kind-tagged [`Artifact`]. The artifact's kind defaults to the
/// containing folder's `folder_kind`; a `kind:` frontmatter override (a closed [`ArtifactKind`]
/// value, so an out-of-set value is a parse error) reclassifies it (C-SOURCE-LAYOUT).
fn parse_artifact(
    path: &Path,
    src: &str,
    folder_kind: ArtifactKind,
) -> Result<Artifact, WeftError> {
    let (fm_src, body) = split_frontmatter(path, src)?;
    let frontmatter: ArtifactMeta = parse_yaml(fm_src).map_err(|e| WeftError::Frontmatter {
        path: path.to_path_buf(),
        label: yaml_label(&e),
        span: yaml_span(&e, fm_src),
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
            span: yaml_span(&e, fm_src),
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
#[path = "parse_skill_dir_layout_tests.rs"]
mod skill_dir_layout_tests;

#[cfg(test)]
#[path = "parse_hook_loader_tests.rs"]
mod hook_loader_tests;

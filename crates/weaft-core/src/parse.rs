//! Parse a weaft project from disk into the [`Project`] IR.

use crate::diag::WeftError;
use crate::hooks::{HookAdvisory, HookSourceError};
use crate::ir::{AgentMeta, Artifact, ArtifactMeta, Project, ProjectInfo};
use serde::de::value::{MapAccessDeserializer, StringDeserializer};
use serde::de::{DeserializeOwned, DeserializeSeed, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use weaft_hosts::kind::ArtifactKind;

// v1 per-kind frontmatter types, used only by the test-only `parse_skill`/`parse_agent`.
#[cfg(test)]
use crate::ir::{Agent, Skill, SkillMeta};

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
        let contained = crate::plugin::discover::check_contained_path(
            plugin,
            plugin_root,
            path,
            canonical_root,
        )?;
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

/// Collect every immediate subdirectory of `dir` as an absolute, sorted path list. A missing
/// directory yields an empty vec (mirrors [`load_kind_dir`] / [`markdown_paths`] for an absent
/// folder); an unreadable existing directory is a [`WeftError::Read`].
pub(crate) fn subdirectories(dir: &Path) -> Result<Vec<PathBuf>, WeftError> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut subdirs: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|source| WeftError::Read {
            path: dir.to_path_buf(),
            source,
        })?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    subdirs.sort();
    Ok(subdirs)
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

/// A `yaml_serde` error span inside `fm_src`, shifted to its position in the whole file `src`.
fn frontmatter_span(err: &yaml_serde::Error, src: &str, fm_src: &str) -> miette::SourceSpan {
    // `fm_src` is always a subslice of `src` (see `leading_frontmatter`).
    let base = fm_src.as_ptr() as usize - src.as_ptr() as usize;
    let span = yaml_span(err, fm_src);
    (base + span.offset(), span.len()).into()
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

// `parse_skill` / `parse_agent` are the v1 per-kind parsers, retained only for the unit tests
// that pin frontmatter parsing of the rich `SkillMeta`/`AgentMeta` shapes. The production path
// (`load_project`) now parses the generic `ArtifactMeta` via `parse_artifact`, so these are
// test-only.
#[cfg(test)]
fn parse_skill(path: &Path, src: &str) -> Result<Skill, WeftError> {
    let (fm_src, body) = split_frontmatter(path, src)?;
    let frontmatter: SkillMeta = parse_yaml(fm_src).map_err(|e| WeftError::Frontmatter {
        path: path.to_path_buf(),
        label: yaml_label(&e),
        span: yaml_span(&e, fm_src),
        src: src.to_string(),
    })?;
    Ok(Skill {
        frontmatter,
        body,
        source_path: path.to_path_buf(),
    })
}

#[cfg(test)]
fn parse_agent(path: &Path, src: &str) -> Result<Agent, WeftError> {
    let (fm_src, body) = split_frontmatter(path, src)?;
    let frontmatter: AgentMeta = parse_yaml(fm_src).map_err(|e| WeftError::Frontmatter {
        path: path.to_path_buf(),
        label: yaml_label(&e),
        span: yaml_span(&e, fm_src),
        src: src.to_string(),
    })?;
    Ok(Agent {
        frontmatter,
        body,
        source_path: path.to_path_buf(),
    })
}

/// Split a Markdown source into its leading `---`-fenced YAML frontmatter and the
/// remaining body. Returns `(frontmatter_yaml, body)`.
fn split_frontmatter<'a>(path: &Path, src: &'a str) -> Result<(&'a str, String), WeftError> {
    let (fm, mut body) = leading_frontmatter(src).ok_or_else(|| WeftError::NoFrontmatter {
        path: path.to_path_buf(),
    })?;
    while let Some(after_blank) = body
        .strip_prefix('\n')
        .or_else(|| body.strip_prefix("\r\n"))
    {
        body = after_blank;
    }
    Ok((fm, body.to_owned()))
}

pub(crate) fn leading_frontmatter(src: &str) -> Option<(&str, &str)> {
    // Editors on Windows often save a UTF-8 BOM; it must not hide the `---` opener.
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let rest = src
        .strip_prefix("---\n")
        .or_else(|| src.strip_prefix("---\r\n"))?;

    // Find the closing fence on its own line.
    let close = find_closing_fence(rest)?;
    Some((&rest[..close.start], &rest[close.end..]))
}

struct Fence {
    start: usize,
    end: usize,
}

/// Locate a closing `---` line within `s`.
fn find_closing_fence(s: &str) -> Option<Fence> {
    let mut offset = 0;
    for line in s.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\n', '\r']);
        if trimmed == "---" {
            return Some(Fence {
                start: offset,
                end: offset + line.len(),
            });
        }
        offset += line.len();
    }
    None
}

// Boundaries for the default MiniJinja block syntax. The engine still parses expressions.
pub(crate) mod template_tags {
    use minijinja::Environment;
    use std::borrow::Cow;
    use std::collections::BTreeMap;
    use std::ops::Range;

    pub(crate) const INCLUDE_GUARD: &str = "__weaft_include_guard";

    pub(crate) fn guard_includes(source: &str) -> Cow<'_, str> {
        let mut rendered = String::new();
        let mut copied = 0;
        // The VM shares its Include instruction with imports, so guard just the include operand.
        let expressions = Environment::new();
        for block in Blocks::new(source) {
            let body = &source[block.clone()];
            let (tag, argument) = split_tag(body);
            if tag != "include" {
                continue;
            }
            let Some(operand) = include_operand(&expressions, argument) else {
                // The original template parser owns the error for a malformed statement.
                continue;
            };
            let start = block.end - argument.len();
            let end = start + operand.len();
            rendered.push_str(&source[copied..start]);
            rendered.push('(');
            rendered.push_str(&source[start..end]);
            rendered.push_str(") | ");
            rendered.push_str(INCLUDE_GUARD);
            rendered.push(' ');
            copied = end;
        }
        if copied == 0 {
            Cow::Borrowed(source)
        } else {
            rendered.push_str(&source[copied..]);
            Cow::Owned(rendered)
        }
    }

    pub(crate) fn split_tag(body: &str) -> (&str, &str) {
        let body = body.trim_start_matches(|ch: char| ch.is_ascii_whitespace());
        let end = body
            .bytes()
            .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == b'_')
            .count();
        (
            &body[..end],
            body[end..].trim_start_matches(|ch: char| ch.is_ascii_whitespace()),
        )
    }

    fn include_operand<'s>(env: &Environment<'s>, argument: &'s str) -> Option<&'s str> {
        if env.compile_expression(argument).is_ok() {
            return Some(argument.trim_end_matches(|ch: char| ch.is_ascii_whitespace()));
        }
        for (end, ch) in argument.char_indices().rev() {
            if !matches!(ch, 'i' | 'w') || end == 0 || !include_modifiers(&argument[end..]) {
                continue;
            }
            let operand = argument[..end].trim_end_matches(|ch: char| ch.is_ascii_whitespace());
            // MiniJinja accepts `1ignore` as two tokens but keeps `name1ignore` as one.
            if env.compile_expression(operand).is_ok()
                && Environment::new()
                    .template_from_str(&format!("{{% include {argument} %}}"))
                    .is_ok()
            {
                return Some(operand);
            }
        }
        None
    }

    fn include_modifiers(suffix: &str) -> bool {
        let words: Vec<_> = suffix.split_ascii_whitespace().collect();
        matches!(
            words.as_slice(),
            [] | ["ignore", "missing"]
                | ["with" | "without", "context"]
                | ["ignore", "missing", "with" | "without", "context"]
                | ["with" | "without", "context", "ignore", "missing"]
        )
    }

    pub(crate) fn literal_name<'s>(
        env: &Environment<'s>,
        tag: &str,
        argument: &'s str,
    ) -> Option<String> {
        let bytes = argument.as_bytes();
        let first = bytes
            .iter()
            .position(|&ch| ch != b'(' && !ch.is_ascii_whitespace())?;
        if !matches!(bytes[first], b'\'' | b'"') {
            return None;
        }
        let mut end = quoted_end(bytes, first)?;
        let mut rest = argument[end..].trim_start();
        // MiniJinja treats consecutive quoted tokens as one string literal.
        while rest.starts_with(['\'', '"']) {
            end = quoted_end(bytes, argument.len() - rest.len())?;
            rest = argument[end..].trim_start();
        }
        for _ in argument[..first].matches('(') {
            rest = rest.strip_prefix(')')?.trim_start();
        }
        let valid = match tag {
            "include" => include_modifiers(rest),
            "import" => split_tag(rest).0 == "as",
            "from" => split_tag(rest).0 == "import",
            "extends" => rest.is_empty(),
            _ => false,
        };
        if !valid {
            return None;
        }
        // Let MiniJinja decode quoted escapes exactly as it does for the real template.
        env.compile_expression(&argument[first..end])
            .ok()?
            .eval(())
            .ok()?
            .as_str()
            .map(str::to_owned)
    }

    pub(crate) struct Blocks<'a> {
        source: &'a str,
        cursor: usize,
        recover_inventory: bool,
        variables: bool,
        recovery: Option<RecoveryIndex>,
    }

    impl<'a> Blocks<'a> {
        fn new(source: &'a str) -> Self {
            Self {
                source,
                cursor: 0,
                recover_inventory: false,
                variables: false,
                recovery: None,
            }
        }

        /// Also yield `{{ … }}` tags.
        pub(crate) fn with_variables(source: &'a str) -> Self {
            Self {
                variables: true,
                ..Self::new(source)
            }
        }

        pub(crate) fn for_inventory(source: &'a str) -> Self {
            Self {
                recover_inventory: true,
                ..Self::new(source)
            }
        }
    }

    impl Iterator for Blocks<'_> {
        type Item = Range<usize>;

        fn next(&mut self) -> Option<Self::Item> {
            while let Some(offset) = self.source[self.cursor..].find('{') {
                let start = self.cursor + offset;
                self.cursor = start + 1;
                let tail = &self.source[self.cursor..];
                if let Some(comment) = tail.strip_prefix('#') {
                    self.cursor += 1 + comment.find("#}")? + 2;
                } else if tail.starts_with('%') || tail.starts_with('{') {
                    let variable = tail.starts_with('{');
                    let body = tag_body(self.source, start);
                    let mut framing = match &self.recovery {
                        Some(index) => index.tag_end(start),
                        None => tag_end(self.source, body, variable),
                    };
                    if self.recover_inventory && !matches!(framing, Some(TagEnd::Closed(..))) {
                        let limit = match framing {
                            Some(TagEnd::Resume(at)) => at,
                            _ => self.source.len(),
                        };
                        let index = self
                            .recovery
                            .get_or_insert_with(|| RecoveryIndex::new(self.source));
                        if let Some(at) = index.resume(self.source, body, limit) {
                            framing = Some(TagEnd::Resume(at));
                        }
                    }
                    let (end, after) = match framing? {
                        TagEnd::Closed(end, after) => (end, after),
                        TagEnd::Resume(next) => {
                            self.cursor = next;
                            continue;
                        },
                    };
                    self.cursor = after;
                    if variable && self.variables {
                        return Some(body..end);
                    }
                    if !variable {
                        let statement = &self.source[body..end];
                        if is_raw_tag(statement) {
                            self.cursor = raw_end(self.source, after)?;
                        } else {
                            return Some(body..end);
                        }
                    }
                }
            }
            None
        }
    }

    fn is_raw_tag(statement: &str) -> bool {
        statement.trim_matches(|ch: char| ch.is_ascii_whitespace()) == "raw"
    }

    fn tag_body(source: &str, start: usize) -> usize {
        let after = start + 2;
        after + usize::from(source[after..].starts_with(['-', '+']))
    }

    fn raw_end(source: &str, from: usize) -> Option<usize> {
        for (offset, _) in source[from..].match_indices("{%") {
            if let Some(after) = raw_closer(&source[from + offset + 2..]) {
                return Some(source.len() - after.len());
            }
        }
        None
    }

    fn raw_closer(tail: &str) -> Option<&str> {
        let tail = tail.strip_prefix(['-', '+']).unwrap_or(tail);
        let tail = tail.trim_start_matches(|ch: char| ch.is_ascii_whitespace());
        let rest = tail.strip_prefix("endraw")?;
        let rest = rest.trim_start_matches(|ch: char| ch.is_ascii_whitespace());
        rest.strip_prefix(['-', '+'])
            .unwrap_or(rest)
            .strip_prefix("%}")
    }

    #[derive(Clone, Copy)]
    enum TagEnd {
        Closed(usize, usize),
        Resume(usize),
    }

    fn tag_end(source: &str, start: usize, variable: bool) -> Option<TagEnd> {
        let bytes = source.as_bytes();
        let closing = if variable { b"}}" } else { b"%}" };
        let mut depth = 0isize;
        let mut cursor = start;
        while let Some(&ch) = bytes.get(cursor) {
            if depth == 0 {
                if bytes[cursor..].starts_with(closing) {
                    return Some(TagEnd::Closed(cursor, cursor + 2));
                }
                if matches!(ch, b'-' | b'+') && bytes[cursor + 1..].starts_with(closing) {
                    return Some(TagEnd::Closed(cursor, cursor + 3));
                }
            }
            if bytes[cursor..].starts_with(b"{%") {
                // A statement cannot start inside an expression outside quotes.
                return Some(TagEnd::Resume(cursor));
            }
            match ch {
                b'\'' | b'"' => {
                    let Some(end) = quoted_end(bytes, cursor) else {
                        // A malformed omitted body can still declare later include targets.
                        return Some(TagEnd::Resume(cursor + 1));
                    };
                    cursor = end;
                    continue;
                },
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => depth -= 1,
                _ => {},
            }
            cursor += 1;
        }
        None
    }

    struct RecoveryIndex {
        quotes: Vec<(usize, Option<usize>)>,
        tags: Vec<(usize, Option<TagEnd>)>,
        newlines: Vec<usize>,
        regions: Vec<FramedRegion>,
        paths: RegionPaths,
    }

    impl RecoveryIndex {
        fn new(source: &str) -> Self {
            let LexicalFrames {
                quotes,
                tag_openers,
                newlines,
                mut regions,
                raw_closers,
                mut sites,
            } = LexicalFrames::new(source);
            resolve_tag_ends(&mut sites);
            let tags = tag_openers
                .into_iter()
                .map(|(start, variable)| {
                    let body = tag_body(source, start);
                    let site = sites.partition_point(|site| site.offset >= body) - 1;
                    let framing = sites[site].tags[usize::from(variable)];
                    if let Some(TagEnd::Closed(end, after)) = framing {
                        regions.extend(tag_region(
                            &source[body..end],
                            variable,
                            start..after,
                            &raw_closers,
                        ));
                    }
                    (start, framing)
                })
                .collect();
            regions.sort_unstable_by_key(|region| region.start);
            let paths = RegionPaths::new(&regions);
            Self {
                quotes,
                tags,
                newlines,
                regions,
                paths,
            }
        }

        fn tag_end(&self, start: usize) -> Option<TagEnd> {
            let index = self
                .tags
                .binary_search_by_key(&start, |&(opener, _)| opener)
                .ok()?;
            self.tags[index].1
        }

        fn resume(&self, source: &str, mut cursor: usize, limit: usize) -> Option<usize> {
            let primary_region = self.regions.partition_point(|region| region.start < limit);
            let primary_raw = self
                .regions
                .get(primary_region)
                .filter(|region| region.start == limit && region.kind == RegionKind::Raw);
            while cursor < limit {
                let quote = self.quotes.partition_point(|&(start, _)| start < cursor);
                let next_quote = self.quotes.get(quote).filter(|&&(start, _)| start < limit);
                let gap_end = next_quote.map_or(limit, |&(start, _)| start);
                let region = self.regions.partition_point(|region| region.start < cursor);
                if let Some(comment) = self.regions[region..]
                    .iter()
                    .take_while(|region| region.start < gap_end)
                    .find(|region| region.kind == RegionKind::Comment)
                {
                    // A comment opening outside a quote owns its contents, including any resume.
                    if comment.end > limit {
                        return Some(comment.start);
                    }
                    cursor = comment.end;
                    continue;
                }
                let &(start, end) = next_quote?;
                let end = end.filter(|&end| end <= limit)?;
                let quote_end = end - 1;
                let mut index = self.regions.partition_point(|region| region.start <= start);
                while let Some(region) = self
                    .regions
                    .get(index)
                    .filter(|region| region.start < quote_end)
                {
                    if region.end > quote_end {
                        let raw_owns_closer = primary_raw.is_some_and(|raw| {
                            raw.start < region.end
                                && raw.end >= region.end
                                && !self.has_newline(start..raw.end)
                                && continues_quoted_expression(&source[end..raw.start])
                        });
                        if !raw_owns_closer && !self.closer_has_owner(primary_region, end, region) {
                            return Some(region.start);
                        }
                        break;
                    }
                    index = self.paths.next[index];
                }
                cursor = end;
            }
            None
        }

        fn closer_has_owner(
            &self,
            first: usize,
            quote_after: usize,
            candidate: &FramedRegion,
        ) -> bool {
            let Some(owner) = self
                .paths
                .first_reaching(&self.regions, first, candidate.end)
            else {
                return false;
            };
            let region = &self.regions[owner];
            if region.start >= candidate.end {
                return false;
            }
            (region.end == candidate.end && region.kind == candidate.kind)
                || owner != first
                || self.has_newline(quote_after..region.start)
        }

        fn has_newline(&self, range: Range<usize>) -> bool {
            let first = self
                .newlines
                .partition_point(|&offset| offset < range.start);
            self.newlines
                .get(first)
                .is_some_and(|&offset| offset < range.end)
        }
    }

    fn continues_quoted_expression(gap: &str) -> bool {
        let gap = gap.trim_ascii_start();
        // A bare opening parenthesis suggests interruption; its contents may be comment prose.
        gap.starts_with(['+', '-', '*', '/', '%', '~', '|'])
            || ["and", "or", "in", "==", "!=", "<=", ">=", "<", ">"]
                .into_iter()
                .any(|operator| {
                    gap.strip_prefix(operator)
                        .and_then(|rest| rest.trim_ascii_start().strip_prefix('('))
                        .is_some_and(|rest| rest.trim_ascii_start().is_empty())
                })
    }

    #[derive(Default)]
    struct LexicalFrames {
        quotes: Vec<(usize, Option<usize>)>,
        tag_openers: Vec<(usize, bool)>,
        newlines: Vec<usize>,
        regions: Vec<FramedRegion>,
        raw_closers: Vec<(usize, usize)>,
        sites: Vec<FrameSite>,
    }

    impl LexicalFrames {
        fn new(source: &str) -> Self {
            let bytes = source.as_bytes();
            let mut index = Self::default();
            index.sites.push(FrameSite {
                offset: bytes.len(),
                ..FrameSite::default()
            });
            let mut next_quote = [None; 2];
            let mut comment_closers = [None; 2];
            for (offset, &byte) in bytes.iter().enumerate().rev() {
                let mut parent = index.sites.len() - 1;
                let mut site = FrameSite {
                    offset,
                    ..FrameSite::default()
                };
                site.depth = match bytes[offset..] {
                    [b'{', ..] => {
                        if index.record_opener(source, offset, comment_closers) {
                            parent = 0;
                            site.resume = Some(offset);
                            0
                        } else {
                            1
                        }
                    },
                    [b'#', b'}', ..] => {
                        comment_closers = [Some(offset + 2), comment_closers[0]];
                        continue;
                    },
                    [b'\n', ..] => {
                        index.newlines.push(offset);
                        continue;
                    },
                    [b'\'' | b'"', ..] => {
                        if let Some(end) = index.record_quote(bytes, offset, &mut next_quote) {
                            parent = index.sites.partition_point(|site| site.offset >= end) - 1;
                        } else {
                            parent = 0;
                            site.resume = Some(offset + 1);
                        }
                        0
                    },
                    [b'(' | b'[', ..] => 1,
                    [b')' | b']' | b'}', ..] => -1,
                    _ => 0,
                };
                let close = offset + usize::from(matches!(byte, b'-' | b'+'));
                site.closer = match bytes[close..] {
                    [b'%', b'}', ..] => Some((0, TagEnd::Closed(offset, close + 2))),
                    [b'}', b'}', ..] => Some((1, TagEnd::Closed(offset, close + 2))),
                    _ => None,
                };
                index.record_site(parent, site);
            }
            index.quotes.reverse();
            index.tag_openers.reverse();
            index.newlines.reverse();
            index.raw_closers.reverse();
            index
        }

        fn record_site(&mut self, parent: usize, mut site: FrameSite) {
            let node = self.sites.len();
            if site.depth == 0
                && site.closer.is_none()
                && site.resume.is_none()
                && parent == node - 1
            {
                return;
            }
            site.depth += self.sites[parent].depth;
            site.sibling = self.sites[parent].child.replace(node);
            self.sites.push(site);
        }

        fn record_opener(
            &mut self,
            source: &str,
            offset: usize,
            comment_closers: [Option<usize>; 2],
        ) -> bool {
            match source.as_bytes().get(offset + 1) {
                Some(b'%') => {
                    self.tag_openers.push((offset, false));
                    if let Some(after) = raw_closer(&source[offset + 2..]) {
                        self.raw_closers.push((offset, source.len() - after.len()));
                    }
                    return true;
                },
                Some(b'{') => self.tag_openers.push((offset, true)),
                Some(b'#') => {
                    // In `{#}`, the opener's own hash cannot close the comment.
                    if let Some(end) = comment_closers
                        .into_iter()
                        .flatten()
                        .find(|&end| end >= offset + 4)
                    {
                        self.regions.push(FramedRegion {
                            start: offset,
                            end,
                            kind: RegionKind::Comment,
                        });
                    }
                },
                _ => {},
            }
            false
        }

        fn record_quote(
            &mut self,
            bytes: &[u8],
            offset: usize,
            next_quote: &mut [Option<usize>; 2],
        ) -> Option<usize> {
            let delimiter = usize::from(bytes[offset] == b'"');
            let end = next_quote[delimiter];
            self.quotes.push((offset, end));
            let escapes = bytes[..offset]
                .iter()
                .rev()
                .take_while(|&&ch| ch == b'\\')
                .count();
            if escapes % 2 == 0 {
                next_quote[delimiter] = Some(offset + 1);
            }
            end
        }
    }

    #[derive(Default)]
    struct FrameSite {
        offset: usize,
        depth: isize,
        child: Option<usize>,
        sibling: Option<usize>,
        resume: Option<usize>,
        closer: Option<(usize, TagEnd)>,
        tags: [Option<TagEnd>; 2],
    }

    enum Visit {
        Enter,
        Leave(Option<TagEnd>),
    }

    fn resolve_tag_ends(sites: &mut [FrameSite]) {
        // Lexical advances point toward EOF or an interruption. Along that path,
        // equal remaining depth identifies the closest delimiter at the starting depth.
        let mut nearest = [BTreeMap::new(), BTreeMap::new()];
        let mut visits = vec![(0, None, Visit::Enter)];
        while let Some((node, inherited_resume, visit)) = visits.pop() {
            let site = &mut sites[node];
            match visit {
                Visit::Enter => {
                    let resume = site.resume.or(inherited_resume);
                    let replaced = site
                        .closer
                        .and_then(|(kind, tag)| nearest[kind].insert(site.depth, tag));
                    site.tags = std::array::from_fn(|kind| {
                        nearest[kind]
                            .get(&site.depth)
                            .copied()
                            .or_else(|| resume.map(TagEnd::Resume))
                    });
                    visits.push((node, inherited_resume, Visit::Leave(replaced)));
                    if let Some(child) = site.child {
                        visits.push((child, resume, Visit::Enter));
                    }
                },
                Visit::Leave(replaced) => {
                    if let Some((kind, _)) = site.closer {
                        if let Some(previous) = replaced {
                            nearest[kind].insert(site.depth, previous);
                        } else {
                            nearest[kind].remove(&site.depth);
                        }
                    }
                    if let Some(sibling) = site.sibling {
                        visits.push((sibling, inherited_resume, Visit::Enter));
                    }
                },
            }
        }
    }

    struct FramedRegion {
        start: usize,
        end: usize,
        kind: RegionKind,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum RegionKind {
        Comment,
        Raw,
        Tag,
    }

    fn tag_region(
        body: &str,
        variable: bool,
        range: Range<usize>,
        raw_closers: &[(usize, usize)],
    ) -> Option<FramedRegion> {
        let keyword = body.trim_start_matches(|ch: char| ch.is_ascii_whitespace());
        let is_keyword = |name| {
            keyword
                .strip_prefix(name)
                .is_some_and(|tail| tail.bytes().all(|byte| byte.is_ascii_whitespace()))
        };
        let (end, kind) = if !variable && is_keyword("raw") {
            let closer = raw_closers.partition_point(|&(offset, _)| offset < range.end);
            (raw_closers.get(closer)?.1, RegionKind::Raw)
        } else if !variable && is_keyword("endraw") {
            return None;
        } else {
            (range.end, RegionKind::Tag)
        };
        Some(FramedRegion {
            start: range.start,
            end,
            kind,
        })
    }

    struct RegionPaths {
        next: Vec<usize>,
        chains: Vec<Range<usize>>,
        order: Vec<usize>,
    }

    impl RegionPaths {
        fn new(regions: &[FramedRegion]) -> Self {
            let count = regions.len();
            let next: Vec<_> = regions
                .iter()
                .map(|region| regions.partition_point(|next| next.start < region.end))
                .collect();
            let mut sizes = vec![1; count];
            let mut largest = vec![count; count];
            for (node, &parent) in next
                .iter()
                .enumerate()
                .filter(|&(_, &parent)| parent < count)
            {
                sizes[parent] += sizes[node];
                let sibling = largest[parent];
                if sibling == count || sizes[node] > sizes[sibling] {
                    largest[parent] = node;
                }
            }
            let mut chains = vec![0..0; count];
            let mut order = Vec::with_capacity(count);
            for node in (0..count).rev() {
                if !chains[node].is_empty() {
                    continue;
                }
                let start = order.len();
                let mut link = node;
                while link < count {
                    order.push(link);
                    chains[link] = start..order.len();
                    link = largest[link];
                }
            }
            Self {
                next,
                chains,
                order,
            }
        }

        fn first_reaching(
            &self,
            regions: &[FramedRegion],
            mut node: usize,
            end: usize,
        ) -> Option<usize> {
            // Following the largest subtree keeps a chain contiguous in the index.
            // Stepping out of a chain at least doubles the subtree size.
            while let Some(chain) = self.chains.get(node) {
                let ancestors = &self.order[chain.clone()];
                let head = ancestors[0];
                if regions[head].end >= end {
                    let matching = ancestors.partition_point(|&index| regions[index].end >= end);
                    return Some(ancestors[matching - 1]);
                }
                node = self.next[head];
            }
            None
        }
    }

    pub(crate) fn quoted_end(bytes: &[u8], start: usize) -> Option<usize> {
        let mut cursor = start + 1;
        while let Some(&ch) = bytes.get(cursor) {
            if ch == bytes[start] {
                return Some(cursor + 1);
            }
            cursor += if ch == b'\\' { 2 } else { 1 };
        }
        None
    }
}

pub(crate) fn parse_yaml<T: DeserializeOwned>(src: &str) -> Result<T, yaml_serde::Error> {
    yaml_serde::from_str(src)
}

pub(crate) fn read(path: &Path) -> Result<String, WeftError> {
    std::fs::read_to_string(path).map_err(|source| WeftError::Read {
        path: path.to_path_buf(),
        source,
    })
}

/// Build a `miette` source span from a `yaml_serde` error location.
pub(crate) fn yaml_span(err: &yaml_serde::Error, src: &str) -> miette::SourceSpan {
    match err.location() {
        Some(loc) => {
            let start = loc.index().min(src.len().saturating_sub(1));
            (start, 1).into()
        },
        None => (0usize, src.len().min(1)).into(),
    }
}

pub(crate) fn yaml_label(err: &yaml_serde::Error) -> String {
    err.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn load_project_accepts_collections_and_flat_projects() {
        let root = std::env::temp_dir().join(format!("weaft-gate-flag-{}", std::process::id()));
        drop(std::fs::remove_dir_all(&root));
        std::fs::create_dir_all(root.join("plugins/a/skills")).unwrap();
        let manifest = root.join("weaft.yaml");

        std::fs::write(&manifest, "name: g\nversion: 0.1.0\nplugins_dir: plugins\n").unwrap();
        let collection = load_project(&root).unwrap();
        assert!(collection.is_collection());

        std::fs::write(&manifest, "name: g\nversion: 0.1.0\n").unwrap();
        let flat = load_project(&root).unwrap();
        assert!(!flat.is_collection());
        drop(std::fs::remove_dir_all(&root));
    }

    #[test]
    fn plugin_keys_record_presence_including_null() {
        use yaml_serde::Value;
        let base = "name: demo\nversion: 0.1.0\n";

        let absent = parse_project_info(base).unwrap();
        assert!(absent.plugins_dir.is_none());
        assert!(absent.marketplace.is_none());

        let null = parse_project_info(&format!("{base}plugins_dir:\nmarketplace:\n")).unwrap();
        assert_eq!(null.plugins_dir, Some(Value::Null));
        assert_eq!(null.marketplace, Some(Value::Null));
        let tilde = parse_project_info(&format!("{base}plugins_dir: ~\n")).unwrap();
        assert_eq!(tilde.plugins_dir, Some(Value::Null));

        let set = parse_project_info(&format!(
            "{base}plugins_dir: plugins\nmarketplace:\n  name: m\n  owner:\n    name: o\n"
        ))
        .unwrap();
        assert_eq!(set.plugins_dir, Some(Value::String("plugins".into())));
        assert!(matches!(set.marketplace, Some(Value::Mapping(_))));

        // Raw values: a wrong type parses here and is rejected later, in collection mode only.
        let raw = parse_project_info(&format!("{base}plugins_dir: 3\n")).unwrap();
        assert_eq!(raw.plugins_dir, Some(Value::Number(3.into())));
    }

    fn kinds_and_names(project: &Project) -> Vec<(ArtifactKind, String)> {
        project
            .artifacts
            .iter()
            .map(|a| (a.kind, a.frontmatter.name.clone()))
            .collect()
    }

    #[test]
    fn settings_and_ignore_are_project_level_in_collections() {
        use crate::plugin::test_support::Tree;
        let tree = Tree::collection(
            "project-level",
            "settings: {a: 1}\nignore: [x]\nmcp_servers:\n  fs: {command: npx}\nplugin: {name: id}\n",
        );
        tree.prose("plugins/alpha/skills/a.md");
        let project = tree.load().unwrap();
        assert_eq!(
            kinds_and_names(&project),
            [
                (ArtifactKind::Settings, "settings".to_owned()),
                (ArtifactKind::Ignore, "ignore".to_owned()),
            ]
        );
        let alpha = &project.collection.as_ref().unwrap().plugins[0];
        assert!(alpha.artifacts.iter().all(|a| !matches!(
            a.kind,
            ArtifactKind::Settings | ArtifactKind::Ignore | ArtifactKind::Plugin
        )));
    }

    #[test]
    fn flat_singletons_byte_identical() {
        let quickstart = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/quickstart");
        let expected = [
            (ArtifactKind::Instruction, "overview"),
            (ArtifactKind::Skill, "hello"),
            (ArtifactKind::Skill, "safe-deleter"),
            (ArtifactKind::Subagent, "code-reviewer"),
            (ArtifactKind::McpServer, "mcp"),
            (ArtifactKind::Settings, "settings"),
        ]
        .map(|(kind, name)| (kind, name.to_owned()));
        let project = load_project(&quickstart).unwrap();
        assert_eq!(kinds_and_names(&project), expected);
        assert!(project.collection.is_none() && project.warnings.is_empty());

        let tree = crate::plugin::test_support::Tree::new(
            "flat-singletons",
            "settings: {a: 1}\nignore: [x]\nmcp_servers:\n  fs: {command: npx}\nplugin: {name: id}\n",
        );
        let project = tree.load().unwrap();
        assert_eq!(
            kinds_and_names(&project),
            [
                (ArtifactKind::McpServer, "mcp".to_owned()),
                (ArtifactKind::Settings, "settings".to_owned()),
                (ArtifactKind::Plugin, "id".to_owned()),
                (ArtifactKind::Ignore, "ignore".to_owned()),
            ]
        );
    }

    #[test]
    fn splits_frontmatter_and_body() {
        let src = "---\nname: x\ndescription: y\n---\n# Body\nhello\n";
        let (fm, body) = split_frontmatter(Path::new("x.md"), src).unwrap();
        assert_eq!(fm, "name: x\ndescription: y\n");
        assert_eq!(body, "# Body\nhello\n");
    }

    #[test]
    fn tolerates_leading_bom() {
        let src = "\u{feff}---\nname: x\n---\nbody\n";
        let (fm, body) = split_frontmatter(Path::new("x.md"), src).unwrap();
        assert_eq!(fm, "name: x\n");
        assert_eq!(body, "body\n");
    }

    #[test]
    fn missing_frontmatter_errors() {
        let src = "# just a body\n";
        let err = split_frontmatter(Path::new("x.md"), src).unwrap_err();
        assert!(matches!(err, WeftError::NoFrontmatter { .. }));
    }

    #[test]
    fn parses_skill_meta() {
        let src = "---\nname: demo\ndescription: A demo skill.\n---\nBody {{ skill.name }}\n";
        let skill = parse_skill(Path::new("demo.md"), src).unwrap();
        assert_eq!(skill.frontmatter.name, "demo");
        assert_eq!(skill.body, "Body {{ skill.name }}\n");
    }

    #[test]
    fn parses_agent_meta_with_tools() {
        let src = "---\nname: rev\ndescription: Reviewer.\ntools: [Read, Grep]\nmodel: inherit\n---\nYou review code.\n";
        let agent = parse_agent(Path::new("rev.md"), src).unwrap();
        assert_eq!(agent.frontmatter.name, "rev");
        assert_eq!(agent.frontmatter.tools, vec!["Read", "Grep"]);
        assert_eq!(agent.frontmatter.model.as_deref(), Some("inherit"));
    }

    #[test]
    fn subagent_with_mistyped_tools_is_a_frontmatter_error() {
        // `tools` must be a sequence; a scalar is a type error. Validation moved to parse time, so
        // this surfaces as a span-bearing frontmatter error here rather than panicking later in
        // `ArtifactMeta::to_agent_meta` during compile.
        let src = "---\nname: rev\ndescription: Reviewer.\ntools: Read\n---\nBody.\n";
        let err =
            parse_artifact(Path::new("agents/rev.md"), src, ArtifactKind::Subagent).unwrap_err();
        assert!(
            matches!(err, WeftError::Frontmatter { .. }),
            "a mistyped subagent `tools` must be a frontmatter parse error, not a panic; got: {err:?}",
        );
    }

    #[test]
    fn valid_subagent_parses_through_parse_artifact() {
        // The added Subagent validation must not reject a well-formed agent: the happy path still
        // yields a Subagent artifact whose body is preserved.
        let src = "---\nname: rev\ndescription: Reviewer.\ntools: [Read, Grep]\n---\nYou review.\n";
        let artifact =
            parse_artifact(Path::new("agents/rev.md"), src, ArtifactKind::Subagent).unwrap();
        assert!(matches!(artifact.kind, ArtifactKind::Subagent));
        assert_eq!(artifact.frontmatter.name, "rev");
        assert_eq!(artifact.body, "You review.\n");
    }
}

/// Folder-by-kind parsing + per-file `kind:` frontmatter override.
///
/// These tests drive the whole [`load_project`] path against a real on-disk project tree built
/// in a temp dir:
/// - kind-folders beyond `skills/`/`agents/` (here `instructions/`) load via
///   [`weaft_hosts::kind::ArtifactKind::from_folder`];
/// - a `kind:` frontmatter override reclassifies a file regardless of its folder;
/// - the final `artifacts` vec is sorted deterministically by `(kind.index(), source_path)`;
/// - an unknown top-level folder is ignored, not an error;
/// - a malformed `kind:` value is a parse error (closed-set serde rejection or the new
///   `InvalidKindOverride` diagnostic).
///
/// They are integration-style (build a project dir, call the public `load_project`) so they
/// assert observable behavior rather than internal loader shape. The temp-dir scaffolding follows
/// the existing project convention (`std::env::temp_dir()` + a process-id tag; see
/// `crates/weaft-cli/tests/cli_tests.rs` / `fs.rs`), with a per-test sub-tag because several
/// tests in this binary share one PID.
#[cfg(test)]
mod v2_folder_kind_tests {
    use super::*;
    use crate::ir::Artifact;
    use std::fs;
    use std::path::PathBuf;
    use weaft_hosts::kind::ArtifactKind;

    /// A fresh, empty project directory unique to `(tag, pid)`. Removed first so a re-run after a
    /// crash starts clean; the caller writes `weaft.yaml` + kind-folders into it.
    fn fresh_project(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("weaft-parse-{}-{}", tag, std::process::id()));
        drop(fs::remove_dir_all(&dir));
        fs::create_dir_all(&dir).expect("create temp project dir");
        fs::write(dir.join(MANIFEST_NAME), "name: demo\nversion: 0.1.0\n")
            .expect("write weaft.yaml");
        dir
    }

    /// Write `relative/path.md` under `root`, creating parent folders as needed.
    fn write_file(root: &Path, relative: &str, contents: &str) {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create kind folder");
        }
        fs::write(&path, contents).expect("write artifact file");
    }

    /// The single artifact named `name`, panicking if absent — keeps assertions terse.
    fn artifact_named<'a>(project: &'a Project, name: &str) -> &'a Artifact {
        project
            .artifacts
            .iter()
            .find(|a| a.frontmatter.name == name)
            .unwrap_or_else(|| panic!("no artifact named {name:?} in parsed project"))
    }

    #[test]
    fn instructions_folder_yields_instruction_kind_artifact() {
        // C-SOURCE-LAYOUT: a file under instructions/ must load as an Instruction-kind artifact,
        // not be ignored.
        let root = fresh_project("instructions");
        write_file(
            &root,
            "instructions/overview.md",
            "---\nname: overview\ndescription: House rules.\n---\nAlways be careful.\n",
        );

        let project = load_project(&root).expect("project with instructions/ must load");
        let overview = artifact_named(&project, "overview");
        assert_eq!(
            overview.kind,
            ArtifactKind::Instruction,
            "a file under instructions/ must be classified Instruction (folder-by-kind)",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn kind_override_reclassifies_a_file_against_its_folder() {
        // C-SOURCE-LAYOUT: a `kind:` frontmatter override wins over the containing folder. A file
        // in skills/ declaring `kind: subagent` must end up Subagent-kind.
        let root = fresh_project("override");
        write_file(
            &root,
            "skills/actually-an-agent.md",
            "---\nname: actually-an-agent\ndescription: Lives in skills/ but is a subagent.\nkind: subagent\n---\nReview code.\n",
        );

        let project = load_project(&root).expect("project must load");
        let artifact = artifact_named(&project, "actually-an-agent");
        assert_eq!(
            artifact.kind,
            ArtifactKind::Subagent,
            "a `kind: subagent` override must reclassify a file living under skills/",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn artifacts_are_sorted_by_kind_index_then_path_deterministically() {
        // C-DETERMINISM: regardless of read_dir order, the artifacts vec is sorted by
        // (kind.index(), source_path). Instruction (index 0) precedes Skill (index 1); within a
        // kind, source paths sort lexically. Two skills authored with names that sort opposite to
        // their would-be insertion order pin the path-level tiebreak.
        let root = fresh_project("ordering");
        // Create in an order that is NOT the expected output order:
        // a later-sorting skill first, an instruction last.
        write_file(
            &root,
            "skills/zeta.md",
            "---\nname: zeta\ndescription: z.\n---\nZ body.\n",
        );
        write_file(
            &root,
            "skills/alpha.md",
            "---\nname: alpha\ndescription: a.\n---\nA body.\n",
        );
        write_file(
            &root,
            "instructions/house-rules.md",
            "---\nname: house-rules\ndescription: rules.\n---\nBe careful.\n",
        );

        let project = load_project(&root).expect("project must load");
        let order: Vec<(ArtifactKind, &str)> = project
            .artifacts
            .iter()
            .map(|a| (a.kind, a.frontmatter.name.as_str()))
            .collect();

        assert_eq!(
            order,
            [
                (ArtifactKind::Instruction, "house-rules"),
                (ArtifactKind::Skill, "alpha"),
                (ArtifactKind::Skill, "zeta"),
            ],
            "artifacts must be sorted by (kind.index(), source_path), not by read_dir order",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn unknown_top_level_folder_is_ignored_while_known_kind_folders_load() {
        // Two-part contract: (a) a folder that maps to no kind (e.g. random/) is silently skipped,
        // and (b) the v2 prose folders beyond skills/agents (here instructions/) DO load. Binding
        // both into one expected-set assertion means the test only passes when the loader
        // loads instructions/ AND ignores random/.
        let root = fresh_project("unknown-folder");
        write_file(
            &root,
            "skills/real.md",
            "---\nname: real\ndescription: a real skill.\n---\nReal body.\n",
        );
        write_file(
            &root,
            "instructions/house-rules.md",
            "---\nname: house-rules\ndescription: must load.\n---\nRules.\n",
        );
        write_file(
            &root,
            "random/stray.md",
            "---\nname: stray\ndescription: should be ignored.\n---\nIgnored.\n",
        );

        let project = load_project(&root)
            .expect("an unknown top-level folder must be ignored, not fail the load");
        let mut names: Vec<&str> = project
            .artifacts
            .iter()
            .map(|a| a.frontmatter.name.as_str())
            .collect();
        names.sort_unstable();
        assert_eq!(
            names,
            ["house-rules", "real"],
            "instructions/ and skills/ must load; random/ must be ignored entirely",
        );
        assert!(
            !names.contains(&"stray"),
            "a file under an unknown folder (random/) must never be loaded",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn malformed_kind_override_is_a_parse_error() {
        // A `kind:` value outside the closed ArtifactKind set must fail the load (serde closed-set
        // rejection or the dedicated InvalidKindOverride diagnostic) — never silently default.
        let root = fresh_project("bad-kind");
        write_file(
            &root,
            "skills/broken.md",
            "---\nname: broken\ndescription: bad kind value.\nkind: wizard\n---\nBody.\n",
        );

        let result = load_project(&root);
        assert!(
            result.is_err(),
            "a malformed `kind: wizard` override must be a parse error, not a silent default",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn when_on_a_kind_without_conditions_is_a_frontmatter_error() {
        use miette::Diagnostic;
        let cases = [
            ("ignore", "`when` is not supported for ignore"),
            ("settings", "`when` is not supported for settings"),
            ("mcp_server", "`when` is not supported for mcp_server"),
            ("plugin", "`when` is not supported for plugin"),
        ];
        for (kind, label) in cases {
            let root = fresh_project(&format!("when-{kind}"));
            write_file(
                &root,
                "skills/cond.md",
                &format!(
                    "---\nname: cond\ndescription: d.\nkind: {kind}\nwhen: host.ok\n---\nBody.\n"
                ),
            );

            let err = load_project(&root).expect_err(kind);
            assert_eq!(
                err.to_string(),
                format!(
                    "invalid frontmatter in {}",
                    root.join("skills").join("cond.md").display()
                ),
                "{kind}",
            );
            let labels: Vec<_> = err
                .labels()
                .expect("frontmatter errors carry a label")
                .map(|l| l.label().map(str::to_owned))
                .collect();
            assert_eq!(labels, [Some(label.to_owned())], "{kind}");

            drop(fs::remove_dir_all(&root));
        }
    }

    #[test]
    fn missing_manifest_names_the_resolved_manifest_path() {
        let dir = fresh_project("no-manifest");
        fs::remove_file(dir.join(MANIFEST_NAME)).unwrap();

        for given in [dir.clone(), dir.join(MANIFEST_NAME)] {
            let err = load_project(&given).expect_err("no manifest on disk");
            assert_eq!(
                err.to_string(),
                format!(
                    "could not find weaft.yaml at {}",
                    dir.join(MANIFEST_NAME).display()
                ),
            );
        }

        drop(fs::remove_dir_all(&dir));
    }
}

/// Manifest singleton synthesis — settings / mcp_servers / ignore / plugin.
///
/// After parsing `weaft.yaml` info, [`load_project`] must synthesize singleton config artifacts
/// and append them to `project.artifacts` — but **only when the manifest actually declares them**
/// (absence means no synthetic artifact, so no later drop-warning flood):
/// - one `McpServer`-kind artifact aggregating every `mcp_servers` entry under one `mcpServers`
///   envelope (the host `.mcp.json` shape — every server nested under its name key);
/// - one `Settings` artifact iff `info.settings.is_some()`;
/// - one `Plugin` artifact iff `info.plugin.is_some()`;
/// - one `Ignore` artifact iff `!info.ignore.is_empty()`.
///
/// Each synthetic artifact packs its opaque value via `Artifact::from_singleton`, which stores it
/// in `frontmatter.fields["__singleton"]` (the JSON serializer's read site).
///
/// These are integration-style: they author a real `weaft.yaml` (with at least one skill so the
/// project is valid) in a temp dir and call the public [`load_project`], asserting observable
/// behavior. The "absent" case pins that undeclared singletons never yield a synthetic artifact.
/// Temp-dir scaffolding follows the project convention
/// (`std::env::temp_dir()` + a process-id tag) used by `v2_folder_kind_tests` above, with a
/// per-test sub-tag since this binary's tests share one PID.
#[cfg(test)]
mod v2_singleton_tests {
    use super::*;
    use crate::ir::Artifact;
    use std::fs;
    use std::path::PathBuf;
    use weaft_hosts::kind::ArtifactKind;

    /// The documented `frontmatter.fields` key under which `Artifact::from_singleton` packs the
    /// opaque singleton value. Kept in lockstep with the IR-level test in `ir.rs`.
    const SINGLETON_KEY: &str = "__singleton";

    /// A fresh, empty project directory unique to `(tag, pid)`. Unlike `v2_folder_kind_tests`'
    /// `fresh_project`, this does NOT write a `weaft.yaml` — the singleton tests own the full
    /// manifest contents (they vary the `mcp_servers`/`settings`/… declarations). Removed first so
    /// a re-run after a crash starts clean.
    fn fresh_project_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("weaft-singleton-{}-{}", tag, std::process::id()));
        drop(fs::remove_dir_all(&dir));
        fs::create_dir_all(&dir).expect("create temp project dir");
        dir
    }

    /// Write `relative/path` under `root`, creating parent folders as needed.
    fn write_file(root: &Path, relative: &str, contents: &str) {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent folder");
        }
        fs::write(&path, contents).expect("write file");
    }

    /// Write a full `weaft.yaml` plus one valid skill so the project loads (a project needs at
    /// least one artifact to be meaningful, and several tests assert "no *singleton* artifacts" —
    /// the skill keeps that distinct from "empty project").
    fn project_with_manifest(tag: &str, manifest_yaml: &str) -> PathBuf {
        let root = fresh_project_dir(tag);
        write_file(&root, MANIFEST_NAME, manifest_yaml);
        write_file(
            &root,
            "skills/keep.md",
            "---\nname: keep\ndescription: keeps the project non-empty.\n---\nBody.\n",
        );
        root
    }

    /// Every artifact of a given kind, in `project.artifacts` order.
    fn of_kind(project: &Project, kind: ArtifactKind) -> Vec<&Artifact> {
        project
            .artifacts
            .iter()
            .filter(|a| a.kind == kind)
            .collect()
    }

    #[test]
    fn mcp_servers_aggregate_into_one_artifact_under_the_mcp_servers_envelope() {
        // Correctness pin (was the per-entry bug): Claude Code's `.mcp.json` is ONE document with a
        // top-level `mcpServers` object nesting every server under its name key. So ALL declared
        // `mcp_servers` entries must aggregate into a SINGLE McpServer artifact whose `__singleton`
        // value is `{ mcpServers: { <name>: <decl>, ... } }` — never one artifact per entry (that
        // dropped the server name and concatenated invalid JSON). Two entries → one artifact whose
        // envelope carries both server keys (BTreeMap order: "fs" before "search").
        let manifest = "\
name: demo
version: 0.1.0
mcp_servers:
  fs:
    command: fs-server
  search:
    command: search-server
";
        let root = project_with_manifest("two-mcp", manifest);

        let project = load_project(&root).expect("manifest with mcp_servers must load");
        let mcp = of_kind(&project, ArtifactKind::McpServer);
        assert_eq!(
            mcp.len(),
            1,
            "all mcp_servers entries must aggregate into exactly ONE McpServer artifact",
        );

        let singleton = mcp[0].frontmatter.fields.get(SINGLETON_KEY).expect(
            "the aggregated McpServer artifact must carry its document under `__singleton`",
        );
        let servers = singleton
            .as_mapping()
            .and_then(|m| m.get(yaml_serde::Value::String("mcpServers".to_string())))
            .and_then(yaml_serde::Value::as_mapping)
            .expect("the singleton value must wrap the servers under a top-level `mcpServers` key");

        let names: Vec<&str> = servers
            .keys()
            .filter_map(yaml_serde::Value::as_str)
            .collect();
        assert_eq!(
            names,
            ["fs", "search"],
            "the `mcpServers` envelope must contain every declared server keyed by its name",
        );

        // Each server's declaration must survive verbatim under its name (the value the JSON
        // serializer later frames as `{"mcpServers":{"fs":{...},"search":{...}}}`).
        let fs_decl = servers
            .get(yaml_serde::Value::String("fs".to_string()))
            .and_then(yaml_serde::Value::as_mapping)
            .expect("the `fs` server's declaration must be nested under its name key");
        assert_eq!(
            fs_decl
                .get(yaml_serde::Value::String("command".to_string()))
                .and_then(yaml_serde::Value::as_str),
            Some("fs-server"),
            "each server's declared fields must be preserved verbatim under its name key",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn flat_ignores_malformed_marketplace() {
        let summary = |p: &Project| -> Vec<(ArtifactKind, String)> {
            p.artifacts
                .iter()
                .map(|a| (a.kind, a.frontmatter.name.clone()))
                .collect()
        };
        let bare = project_with_manifest("mkt-bare", "name: demo\nversion: 0.1.0\n");
        let expected = summary(&load_project(&bare).unwrap());
        for (tag, value) in [("mkt-num", "7"), ("mkt-map", "{foo: 1}")] {
            let root = project_with_manifest(
                tag,
                &format!("name: demo\nversion: 0.1.0\nmarketplace: {value}\n"),
            );
            let project = load_project(&root).expect("a flat project ignores marketplace:");
            assert_eq!(summary(&project), expected, "marketplace: {value}");
            drop(fs::remove_dir_all(&root));
        }
        drop(fs::remove_dir_all(&bare));
    }

    #[test]
    fn absent_singletons_synthesize_no_artifacts() {
        // Pin: a manifest declaring NONE of settings/mcp_servers/ignore/plugin must produce
        // ZERO synthetic artifacts of those four kinds — absence means no artifact, hence no later
        // drop-warning flood. Only the file-backed skill remains.
        let manifest = "name: demo\nversion: 0.1.0\n";
        let root = project_with_manifest("no-singletons", manifest);

        let project = load_project(&root).expect("bare manifest must load");
        for kind in [
            ArtifactKind::McpServer,
            ArtifactKind::Settings,
            ArtifactKind::Plugin,
            ArtifactKind::Ignore,
        ] {
            assert!(
                of_kind(&project, kind).is_empty(),
                "no {kind:?} artifact may be synthesized when the manifest does not declare it",
            );
        }
        // Sanity: the file-backed skill is still there, so "no singletons" is not "no artifacts".
        assert_eq!(
            of_kind(&project, ArtifactKind::Skill).len(),
            1,
            "the file-backed skill must still load alongside the (absent) singletons",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn settings_singleton_round_trips_into_one_artifact_under_documented_key() {
        // A `settings:` block synthesizes exactly one Settings artifact, and its packed value
        // (via from_singleton's `__singleton` storage key) equals the declared YAML mapping
        // byte-for-byte — the value the JSON serializer emits as the document.
        let manifest = "\
name: demo
version: 0.1.0
settings:
  theme: dark
  telemetry: false
";
        let root = project_with_manifest("settings", manifest);

        let project = load_project(&root).expect("manifest with settings must load");
        let settings = of_kind(&project, ArtifactKind::Settings);
        assert_eq!(
            settings.len(),
            1,
            "a single `settings:` block must synthesize exactly one Settings artifact",
        );

        let packed = settings[0]
            .frontmatter
            .fields
            .get(SINGLETON_KEY)
            .expect("the Settings artifact must carry its value under the `__singleton` key");
        let expected: yaml_serde::Value = yaml_serde::from_str("theme: dark\ntelemetry: false\n")
            .expect("expected settings YAML must parse");
        assert_eq!(
            packed, &expected,
            "the packed settings value must round-trip the declared YAML mapping exactly",
        );

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn declared_plugin_and_ignore_each_synthesize_exactly_one_artifact() {
        // The remaining two conditional singletons: a `plugin:` block → exactly one Plugin
        // artifact; a non-empty `ignore:` list → exactly one Ignore artifact. Pinning both in one
        // test guards the `is_some()` / `!is_empty()` synthesis conditions together.
        let manifest = "\
name: demo
version: 0.1.0
ignore:
  - target/
  - .git/
plugin:
  name: demo-plugin
  version: 1.0.0
";
        let root = project_with_manifest("plugin-ignore", manifest);

        let project = load_project(&root).expect("manifest with plugin + ignore must load");
        assert_eq!(
            of_kind(&project, ArtifactKind::Plugin).len(),
            1,
            "a declared `plugin:` block must synthesize exactly one Plugin artifact",
        );
        assert_eq!(
            of_kind(&project, ArtifactKind::Ignore).len(),
            1,
            "a non-empty `ignore:` list must synthesize exactly one Ignore artifact",
        );

        drop(fs::remove_dir_all(&root));
    }
}

/// ADR-0007: two-mode Skill source collection (flat `skills/<name>.md` PLUS directory
/// `skills/<name>/SKILL.md`).
///
/// These tests drive `load_skill_dir(skills_dir)` — the Skill-only collector — directly against an on-disk `skills/` tree built in a temp dir. The
/// contract (ADR §1, §6, §8, §13):
/// - a `skills/<name>/SKILL.md` becomes one Skill-kind artifact whose `source_path` ends in
///   `SKILL.md`;
/// - a flat `skills/<name>.md` still loads (regression);
/// - when both forms resolve to the same stem the directory form wins and the flat file is
///   silently excluded (one artifact; the `duplicate_skill` lint surfaces the coexistence);
/// - descent is exactly one level — `skills/<name>/phases/*.md` are never collected;
/// - flat and directory skills with distinct stems coexist;
/// - a `kind:` frontmatter override still reclassifies a directory skill (shared `parse_artifact`).
///
/// The temp-dir scaffolding follows the existing `v2_folder_kind_tests` convention (`std::env::temp_dir()` +
/// `process::id()` + a per-test sub-tag, since this binary's tests share one PID).
#[cfg(test)]
mod skill_dir_layout_tests {
    use super::*;
    use crate::ir::Artifact;
    use std::ffi::OsStr;
    use std::fs;
    use std::path::PathBuf;
    use weaft_hosts::kind::ArtifactKind;

    /// A fresh, empty `skills/` directory unique to `(tag, pid)`. The whole project dir is removed
    /// first so a re-run after a crash starts clean; the caller writes the skill sources into the
    /// returned `skills/` path. Returns the `skills/` dir itself (the `load_skill_dir` argument).
    fn fresh_skills_dir(tag: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("weaft-skilldir-{}-{}", tag, std::process::id()));
        drop(fs::remove_dir_all(&root));
        let skills = root.join("skills");
        fs::create_dir_all(&skills).expect("create temp skills dir");
        skills
    }

    /// Write `relative` under `skills_dir`, creating parent folders as needed.
    fn write_under(skills_dir: &Path, relative: &str, contents: &str) {
        let path = skills_dir.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create skill subfolder");
        }
        fs::write(&path, contents).expect("write skill source file");
    }

    /// Remove the whole temp project root (the parent of `skills_dir`).
    fn cleanup(skills_dir: &Path) {
        if let Some(root) = skills_dir.parent() {
            drop(fs::remove_dir_all(root));
        }
    }

    /// The single artifact named `name`, panicking if absent — keeps assertions terse.
    fn artifact_named<'a>(artifacts: &'a [Artifact], name: &str) -> &'a Artifact {
        artifacts
            .iter()
            .find(|a| a.frontmatter.name == name)
            .unwrap_or_else(|| panic!("no artifact named {name:?} in collected skills"))
    }

    #[test]
    fn directory_skill_loads_from_skill_md() {
        // ADR §1: a `skills/<name>/SKILL.md` must collect as exactly one Skill-kind artifact whose
        // `source_path` ends in `SKILL.md` and whose name comes from the SKILL.md frontmatter.
        let skills = fresh_skills_dir("dir-loads");
        write_under(
            &skills,
            "greeter/SKILL.md",
            "---\nname: greeter\ndescription: Says hello.\n---\nHello there.\n",
        );

        let artifacts = load_skill_dir(&skills, &skills, None, &mut |_, _| {})
            .map(|(skills, _)| skills)
            .expect("a directory skill must load");
        assert_eq!(
            artifacts.len(),
            1,
            "exactly one artifact for one directory skill; got: {artifacts:?}",
        );
        let greeter = artifact_named(&artifacts, "greeter");
        assert_eq!(
            greeter.kind,
            ArtifactKind::Skill,
            "a directory skill must be Skill-kind",
        );
        assert_eq!(
            greeter.source_path.file_name(),
            Some(OsStr::new("SKILL.md")),
            "a directory skill's source_path must point at its SKILL.md",
        );

        cleanup(&skills);
    }

    #[test]
    fn flat_skill_still_loads() {
        // Regression (ADR §1): the existing flat form `skills/<name>.md` must still collect as a
        // Skill-kind artifact under the new two-mode collector.
        let skills = fresh_skills_dir("flat-loads");
        write_under(
            &skills,
            "safe.md",
            "---\nname: safe\ndescription: A flat skill.\n---\nBe careful.\n",
        );

        let artifacts = load_skill_dir(&skills, &skills, None, &mut |_, _| {})
            .map(|(skills, _)| skills)
            .expect("a flat skill must still load");
        assert_eq!(
            artifacts.len(),
            1,
            "exactly one artifact for one flat skill; got: {artifacts:?}",
        );
        let safe = artifact_named(&artifacts, "safe");
        assert_eq!(
            safe.kind,
            ArtifactKind::Skill,
            "a flat skill must be Skill-kind",
        );

        cleanup(&skills);
    }

    #[test]
    fn directory_form_shadows_flat_form() {
        // ADR §6: when both `skills/dup.md` and `skills/dup/SKILL.md` exist, the directory form
        // wins — exactly one `dup` artifact, and its source_path is the SKILL.md (the flat file is
        // silently excluded here; the `duplicate_skill` lint surfaces the coexistence separately).
        let skills = fresh_skills_dir("shadow");
        write_under(
            &skills,
            "dup.md",
            "---\nname: dup\ndescription: the FLAT form.\n---\nFlat body.\n",
        );
        write_under(
            &skills,
            "dup/SKILL.md",
            "---\nname: dup\ndescription: the DIRECTORY form.\n---\nDirectory body.\n",
        );

        let artifacts = load_skill_dir(&skills, &skills, None, &mut |_, _| {})
            .map(|(skills, _)| skills)
            .expect("coexisting forms must load");
        let dups: Vec<&Artifact> = artifacts
            .iter()
            .filter(|a| a.frontmatter.name == "dup")
            .collect();
        assert_eq!(
            dups.len(),
            1,
            "the directory form must shadow the flat form — exactly one `dup` artifact; got: {artifacts:?}",
        );
        assert_eq!(
            dups[0].source_path.file_name(),
            Some(OsStr::new("SKILL.md")),
            "the surviving `dup` artifact must be the directory form (source_path = SKILL.md)",
        );

        cleanup(&skills);
    }

    #[test]
    fn non_skill_md_files_in_skill_dir_are_not_artifacts() {
        // ADR §8: descent is one level only. A `skills/greeter/phases/research.md` (and any other
        // non-SKILL.md file inside the skill dir) must NOT be collected as an artifact — only the
        // skill's own SKILL.md is.
        let skills = fresh_skills_dir("one-level");
        write_under(
            &skills,
            "greeter/SKILL.md",
            "---\nname: greeter\ndescription: Says hello.\n---\n{% include \"phases/research.md\" %}\n",
        );
        write_under(
            &skills,
            "greeter/phases/research.md",
            "Phase research content.\n",
        );

        let artifacts = load_skill_dir(&skills, &skills, None, &mut |_, _| {})
            .map(|(skills, _)| skills)
            .expect("a directory skill with phases must load");
        assert_eq!(
            artifacts.len(),
            1,
            "only the SKILL.md is an artifact; the phase file must not be collected; got: {artifacts:?}",
        );

        cleanup(&skills);
    }

    #[test]
    fn mixed_flat_and_directory_skills_coexist() {
        // A project may freely mix forms (ADR §2): a flat `skills/flat.md` and a directory
        // `skills/dir/SKILL.md` with distinct stems must both load — two artifacts.
        let skills = fresh_skills_dir("mixed");
        write_under(
            &skills,
            "flat.md",
            "---\nname: flat\ndescription: a flat skill.\n---\nFlat body.\n",
        );
        write_under(
            &skills,
            "dir/SKILL.md",
            "---\nname: dir\ndescription: a directory skill.\n---\nDir body.\n",
        );

        let artifacts = load_skill_dir(&skills, &skills, None, &mut |_, _| {})
            .map(|(skills, _)| skills)
            .expect("mixed forms must load");
        assert_eq!(
            artifacts.len(),
            2,
            "a flat and a directory skill with distinct stems must both load; got: {artifacts:?}",
        );
        // Both forms must be present and Skill-kind.
        assert_eq!(artifact_named(&artifacts, "flat").kind, ArtifactKind::Skill);
        assert_eq!(artifact_named(&artifacts, "dir").kind, ArtifactKind::Skill);

        cleanup(&skills);
    }

    #[test]
    fn kind_override_still_applies_to_directory_skill() {
        // ADR §1: the directory form is parsed through the same `parse_artifact` path, so a `kind:`
        // frontmatter override must still reclassify it. A `skills/rev/SKILL.md` declaring
        // `kind: subagent` must end up Subagent-kind.
        let skills = fresh_skills_dir("dir-kind-override");
        write_under(
            &skills,
            "rev/SKILL.md",
            "---\nname: rev\ndescription: lives in skills/ but is a subagent.\nkind: subagent\n---\nReview code.\n",
        );

        let artifacts = load_skill_dir(&skills, &skills, None, &mut |_, _| {})
            .map(|(skills, _)| skills)
            .expect("a directory skill with kind override must load");
        let rev = artifact_named(&artifacts, "rev");
        assert_eq!(
            rev.kind,
            ArtifactKind::Subagent,
            "a `kind: subagent` override on a directory SKILL.md must reclassify it to Subagent",
        );

        cleanup(&skills);
    }

    #[test]
    fn stray_top_level_skill_md_is_excluded_from_flat_set() {
        // A `SKILL.md` placed directly under `skills/` (not inside a `skills/<name>/` subdir) is
        // neither a valid flat skill nor a valid directory skill: there is no parent subdir named
        // like a skill, and the flat collector filters out paths whose file_name == "SKILL.md".
        // So it produces zero artifacts.
        let skills = fresh_skills_dir("stray-skill-md");
        write_under(
            &skills,
            "SKILL.md",
            "---\nname: stray\ndescription: a top-level SKILL.md, not a directory skill.\n---\nBody.\n",
        );

        let artifacts = load_skill_dir(&skills, &skills, None, &mut |_, _| {})
            .map(|(skills, _)| skills)
            .expect("a stray top-level SKILL.md must load cleanly");
        assert_eq!(
            artifacts.len(),
            0,
            "a stray skills/SKILL.md is neither a flat nor a directory skill — zero artifacts; got: {artifacts:?}",
        );

        cleanup(&skills);
    }

    #[test]
    fn dot_named_skill_directory_does_not_crash() {
        // Regression: a skills/ subdirectory whose name ends in `.md` (e.g. `skills/v0.1/`,
        // `skills/foo.md/`) is a valid directory-skill layout. Before the file-type guard was
        // added to `markdown_paths`, the flat collector would try to `read` the directory and
        // crash with "Is a directory" (os error 21). With the fix it is filtered out from the
        // flat branch and collected correctly as a directory skill instead.
        let skills = fresh_skills_dir("dot-named-dir");
        let subdir = skills.join("foo.md");
        fs::create_dir_all(&subdir).unwrap();
        fs::write(
            subdir.join("SKILL.md"),
            "---\nname: foo-dotmd\ndescription: directory skill with a dot in the folder name.\n---\nBody.\n",
        )
        .unwrap();

        let artifacts = load_skill_dir(&skills, &skills, None, &mut |_, _| {})
            .map(|(skills, _)| skills)
            .expect("a skills/foo.md/SKILL.md directory skill must load without crashing");
        assert_eq!(
            artifacts.len(),
            1,
            "expected exactly one artifact; got: {artifacts:?}"
        );
        assert_eq!(
            artifacts[0]
                .source_path
                .file_name()
                .and_then(|n| n.to_str()),
            Some("SKILL.md"),
            "source_path must be the SKILL.md file, not the directory",
        );

        cleanup(&skills);
    }
}

#[cfg(test)]
mod hook_loader_tests {
    use crate::diag::Diagnostic;
    use crate::hooks::HookDocument;
    use crate::ir::{Artifact, Project};
    use crate::plugin::test_support::Tree;
    use std::path::Path;
    use weaft_hosts::kind::ArtifactKind;

    const VALID: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../weaft-cli/tests/fixtures/port_structured_hooks/mz-handoff.json"
    ));
    // A handler without `type`: the error pointer is the handler or its missing member.
    const INVALID: &str = r#"{"hooks": {"Stop": [{"hooks": [{"command": "x.sh"}]}]}}"#;

    fn hooks(artifacts: &[Artifact]) -> Vec<&Artifact> {
        artifacts
            .iter()
            .filter(|a| a.kind == ArtifactKind::Hook)
            .collect()
    }

    fn same_file(a: &Path, b: &Path) -> bool {
        std::fs::canonicalize(a).unwrap() == std::fs::canonicalize(b).unwrap()
    }

    fn unrelated_file_warnings<'a>(project: &'a Project, name: &str) -> Vec<&'a Diagnostic> {
        project
            .warnings
            .iter()
            .filter(|w| w.rule().code() == "WLP022" && w.message.contains(name))
            .collect()
    }

    /// Load must fail with an error naming `offender` and pointing to `hooks/hooks.json`.
    fn assert_load_error(tree: &Tree, offender: &str) {
        let err = tree
            .load()
            .expect_err("hook declaration must fail the load");
        let shown = err.to_string();
        assert!(
            shown.contains(offender),
            "`{shown}` does not name {offender}"
        );
        assert!(
            shown.contains("hooks/hooks.json"),
            "`{shown}` does not point to hooks/hooks.json"
        );
    }

    #[test]
    fn flat_hooks_json_yields_one_hook_artifact() {
        let tree = Tree::new("hooks-flat", "");
        tree.prose("skills/a.md").file("hooks/hooks.json", VALID);
        let project = tree.load().unwrap();
        let found = hooks(&project.artifacts);
        assert_eq!(found.len(), 1);
        let hook = found[0];
        assert_eq!(hook.frontmatter.name, "hooks");
        assert_eq!(hook.frontmatter.description, "");
        assert_eq!(hook.body, "");
        assert!(hook.source_path.ends_with("hooks/hooks.json"));
        assert!(same_file(
            &hook.source_path,
            &tree.root().join("hooks/hooks.json")
        ));
        let doc = HookDocument::from_artifact(hook).expect("packed hook document");
        let events: Vec<_> = doc.events.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(events, ["SessionStart", "Stop"]);
        assert!(project.warnings.is_empty(), "{:?}", project.warnings);
    }

    // Preservation: a project without hooks/ loads no Hook artifact.
    #[test]
    fn project_without_hooks_dir_has_no_hook_artifact() {
        let tree = Tree::new("hooks-absent", "");
        tree.prose("skills/a.md");
        assert!(hooks(&tree.load().unwrap().artifacts).is_empty());
    }

    #[test]
    fn invalid_hooks_json_fails_the_load() {
        let tree = Tree::new("hooks-invalid", "");
        tree.file("hooks/hooks.json", INVALID);
        let shown = tree.load().unwrap_err().to_string();
        assert!(shown.contains("hooks.json"), "{shown}");
        assert!(shown.contains("/hooks/Stop/0/hooks/0"), "{shown}");
    }

    #[test]
    fn hooks_json_directory_is_an_error() {
        let tree = Tree::new("hooks-json-dir", "");
        tree.dir("hooks/hooks.json/inner");
        let shown = tree.load().unwrap_err().to_string();
        assert!(shown.contains("hooks.json"), "{shown}");
    }

    #[test]
    fn markdown_under_hooks_is_an_error() {
        let tree = Tree::new("hooks-md", "");
        tree.file("hooks/hooks.json", VALID)
            .prose("hooks/ticket-ready.md");
        assert_load_error(&tree, "ticket-ready.md");

        let alone = Tree::new("hooks-md-alone", "");
        alone.prose("hooks/ticket-ready.md");
        assert_load_error(&alone, "ticket-ready.md");
    }

    #[test]
    fn nested_markdown_under_hooks_is_an_error() {
        let tree = Tree::new("hooks-md-nested", "");
        tree.file("hooks/hooks.json", VALID)
            .prose("hooks/sub/stray-hook.md");
        assert_load_error(&tree, "stray-hook.md");
    }

    #[test]
    fn markdown_reclassified_as_hook_is_an_error() {
        let tree = Tree::new("hooks-kind-override", "");
        tree.file(
            "instructions/sneaky.md",
            "---\nname: sneaky\ndescription: A hook in disguise.\nkind: hook\n---\nBody.\n",
        );
        assert_load_error(&tree, "sneaky.md");
    }

    #[test]
    fn unrelated_files_under_hooks_warn_and_load_nothing() {
        let tree = Tree::new("hooks-unrelated", "");
        tree.file("hooks/hooks.json", VALID)
            .file("hooks/notes.txt", "n\n")
            .file("hooks/helper-scripts/helper.sh", "#!/bin/sh\n");
        let project = tree.load().unwrap();
        assert_eq!(hooks(&project.artifacts).len(), 1);
        assert!(project.artifacts.iter().all(|a| {
            !a.source_path.ends_with("notes.txt")
                && !a
                    .source_path
                    .starts_with(tree.root().join("hooks/helper-scripts"))
        }));
        assert_eq!(unrelated_file_warnings(&project, "notes.txt").len(), 1);
        assert!(!unrelated_file_warnings(&project, "helper-scripts").is_empty());
        assert!(project.warnings.iter().all(|w| !w.is_error()));
    }

    #[test]
    fn unrelated_file_without_hooks_json_warns_only() {
        let tree = Tree::new("hooks-unrelated-alone", "");
        tree.file("hooks/readme.txt", "r\n");
        let project = tree.load().unwrap();
        assert!(hooks(&project.artifacts).is_empty());
        assert_eq!(unrelated_file_warnings(&project, "readme.txt").len(), 1);
    }

    #[test]
    fn unknown_event_and_handler_key_reach_project_warnings() {
        let tree = Tree::new("hooks-unknown-advisory", "");
        tree.file(
            "hooks/hooks.json",
            r#"{"hooks": {"MadeUpEvent": [{"hooks": [{"type": "command", "command": "a.sh", "accent": "red"}]}]}}"#,
        );
        let project = tree.load().unwrap();
        assert_eq!(hooks(&project.artifacts).len(), 1);
        let advisories: Vec<_> = project
            .warnings
            .iter()
            .filter(|w| w.rule().code() == "WLC005")
            .collect();
        assert_eq!(advisories.len(), 2, "{:?}", project.warnings);
        assert!(advisories.iter().all(|w| !w.is_error()));
        assert!(advisories.iter().any(|w| w.message.contains("MadeUpEvent")));
        assert!(advisories.iter().any(|w| w.message.contains("accent")));
    }

    #[cfg(unix)]
    mod links {
        use super::*;
        use std::os::unix::fs::symlink;

        #[test]
        fn symlinked_hooks_dir_is_an_error() {
            let tree = Tree::new("hooks-link-dir", "");
            tree.file("real-hooks/hooks.json", VALID);
            symlink(tree.root().join("real-hooks"), tree.root().join("hooks")).unwrap();
            let shown = tree.load().unwrap_err().to_string();
            let linked = tree.root().join("hooks").display().to_string();
            assert!(shown.contains(&linked), "`{shown}` does not name {linked}");
        }

        #[test]
        fn symlinked_hooks_json_is_an_error() {
            let tree = Tree::new("hooks-link-leaf", "");
            tree.file("elsewhere.json", VALID).dir("hooks");
            symlink(
                tree.root().join("elsewhere.json"),
                tree.root().join("hooks/hooks.json"),
            )
            .unwrap();
            let shown = tree.load().unwrap_err().to_string();
            assert!(shown.contains("hooks.json"), "{shown}");
        }

        #[test]
        fn sibling_symlink_inside_hooks_is_an_error() {
            let tree = Tree::new("hooks-link-sibling", "");
            tree.file("hooks/hooks.json", VALID)
                .file("other.txt", "o\n");
            symlink(
                tree.root().join("other.txt"),
                tree.root().join("hooks/linked.txt"),
            )
            .unwrap();
            let shown = tree.load().unwrap_err().to_string();
            assert!(shown.contains("linked.txt"), "{shown}");
        }

        /// A collection whose plugin `alpha` has a skill; `link` runs before loading.
        fn plugin_link_error(tag: &str, link: impl FnOnce(&Path)) -> String {
            let tree = Tree::collection(tag, "");
            tree.prose("plugins/alpha/skills/a.md")
                .prose("plugins/beta/skills/b.md");
            let alpha = tree.root().join("plugins").join("alpha");
            link(&alpha);
            tree.load()
                .expect_err("a linked plugin hook declaration must fail the load")
                .to_string()
        }

        #[test]
        fn plugin_symlinked_hooks_dir_is_an_error() {
            let mut linked = String::new();
            let shown = plugin_link_error("coll-link-dir", |alpha| {
                std::fs::create_dir_all(alpha.join("real-hooks")).unwrap();
                std::fs::write(alpha.join("real-hooks").join("hooks.json"), VALID).unwrap();
                symlink(alpha.join("real-hooks"), alpha.join("hooks")).unwrap();
                linked = alpha.join("hooks").display().to_string();
            });
            assert!(shown.contains(&linked), "`{shown}` does not name {linked}");
        }

        #[test]
        fn plugin_hooks_json_linked_outside_the_project_is_an_error() {
            let outside = Tree::new("coll-link-outside-target", "");
            outside.file("leak.json", VALID);
            let shown = plugin_link_error("coll-link-out", |alpha| {
                std::fs::create_dir_all(alpha.join("hooks")).unwrap();
                let target = outside.root().join("leak.json");
                symlink(target, alpha.join("hooks").join("hooks.json")).unwrap();
            });
            assert!(shown.contains("alpha"), "{shown}");
            assert!(shown.contains("hooks.json"), "{shown}");
        }

        #[test]
        fn plugin_hooks_json_linked_inside_the_plugin_is_an_error() {
            let shown = plugin_link_error("coll-link-in", |alpha| {
                std::fs::create_dir_all(alpha.join("hooks")).unwrap();
                std::fs::write(alpha.join("real.json"), VALID).unwrap();
                symlink(
                    alpha.join("real.json"),
                    alpha.join("hooks").join("hooks.json"),
                )
                .unwrap();
            });
            assert!(shown.contains("alpha"), "{shown}");
            assert!(shown.contains("hooks.json"), "{shown}");
        }

        #[test]
        fn plugin_sibling_symlink_inside_hooks_is_an_error() {
            let shown = plugin_link_error("coll-link-sibling", |alpha| {
                std::fs::create_dir_all(alpha.join("hooks")).unwrap();
                std::fs::write(alpha.join("hooks").join("hooks.json"), VALID).unwrap();
                std::fs::write(alpha.join("other.txt"), "o\n").unwrap();
                symlink(
                    alpha.join("other.txt"),
                    alpha.join("hooks").join("linked.txt"),
                )
                .unwrap();
            });
            assert!(shown.contains("alpha"), "{shown}");
            assert!(shown.contains("linked.txt"), "{shown}");
        }
    }

    mod collections {
        use super::*;

        #[test]
        fn invalid_plugin_hooks_fail_the_whole_load() {
            let tree = Tree::collection("hooks-coll-invalid", "");
            tree.prose("plugins/alpha/skills/a.md")
                .file("plugins/alpha/hooks/hooks.json", VALID)
                .prose("plugins/beta/skills/b.md")
                .file("plugins/beta/hooks/hooks.json", INVALID);
            let shown = tree.load().unwrap_err().to_string();
            assert!(shown.contains("beta"), "{shown}");
            assert!(shown.contains("hooks.json"), "{shown}");
        }

        #[test]
        fn plugin_hooks_json_becomes_that_plugins_hook_artifact() {
            let tree = Tree::collection("hooks-coll-valid", "");
            tree.prose("plugins/alpha/skills/a.md")
                .file("plugins/alpha/hooks/hooks.json", VALID)
                .prose("plugins/beta/skills/b.md");
            let project = tree.load().unwrap();
            assert!(
                hooks(&project.artifacts).is_empty(),
                "no project-level hook"
            );
            let plugins = &project.collection.as_ref().unwrap().plugins;
            let alpha = plugins.iter().find(|p| p.name == "alpha").unwrap();
            let beta = plugins.iter().find(|p| p.name == "beta").unwrap();
            let found = hooks(&alpha.artifacts);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].frontmatter.name, "hooks");
            assert!(same_file(
                &found[0].source_path,
                &tree.root().join("plugins/alpha/hooks/hooks.json")
            ));
            assert!(HookDocument::from_artifact(found[0]).is_some());
            assert!(hooks(&beta.artifacts).is_empty());
            assert!(project.warnings.is_empty(), "{:?}", project.warnings);
        }

        #[test]
        fn plugin_markdown_hook_is_an_error() {
            let tree = Tree::collection("hooks-coll-md", "");
            tree.prose("plugins/alpha/skills/a.md")
                .prose("plugins/alpha/hooks/old.md");
            assert_load_error(&tree, "old.md");
        }

        #[test]
        fn plugin_unrelated_file_warning_reaches_project_warnings() {
            let tree = Tree::collection("hooks-coll-unrelated", "");
            tree.prose("plugins/alpha/skills/a.md")
                .file("plugins/alpha/hooks/hooks.json", VALID)
                .file("plugins/alpha/hooks/notes.txt", "n\n");
            let project = tree.load().unwrap();
            assert_eq!(unrelated_file_warnings(&project, "notes.txt").len(), 1);
            let alpha = &project.collection.as_ref().unwrap().plugins[0];
            assert_eq!(hooks(&alpha.artifacts).len(), 1);
        }
    }
}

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

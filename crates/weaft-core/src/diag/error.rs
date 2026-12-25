use super::field_path::FieldPath;
use miette::SourceSpan;
use std::path::PathBuf;
use thiserror::Error;
use weaft_hosts::kind::ArtifactKind;

/// A hard error that aborts the current operation.
#[derive(Error, Debug, miette::Diagnostic)]
pub enum WeftError {
    #[error("failed to read {path}")]
    #[diagnostic(code(weaft::io::read))]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to write {path}")]
    #[diagnostic(code(weaft::io::write))]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("could not find weaft.yaml at {0}")]
    #[diagnostic(
        code(weaft::project::missing_manifest),
        help("run `weaft init <name>` to scaffold a new project, or pass --manifest-path")
    )]
    MissingManifest(PathBuf),

    #[error("invalid weaft.yaml")]
    #[diagnostic(code(weaft::project::manifest))]
    Manifest {
        #[source_code]
        src: String,
        #[label("{label}")]
        span: SourceSpan,
        label: String,
    },

    #[error("template_imports[{entry}]: {message}")]
    #[diagnostic(code(weaft::project::template_imports))]
    TemplateImport { entry: usize, message: String },

    #[error("shared_resources entry `{from}`: {message}")]
    #[diagnostic(code(weaft::shared_resources))]
    SharedResource { from: String, message: String },

    #[error("invalid frontmatter in {path}")]
    #[diagnostic(code(weaft::parse::frontmatter))]
    Frontmatter {
        path: PathBuf,
        #[source_code]
        src: String,
        #[label("{label}")]
        span: SourceSpan,
        label: String,
    },

    #[error("{path} is missing its `+++`/`---` frontmatter block")]
    #[diagnostic(
        code(weaft::parse::no_frontmatter),
        help("skill and agent files must start with a YAML frontmatter block delimited by `---`")
    )]
    NoFrontmatter { path: PathBuf },

    #[error("template render failed for {host}: {artifact}")]
    #[diagnostic(code(weaft::compile::render))]
    Render {
        host: &'static str,
        artifact: String,
        #[source]
        source: Box<minijinja::Error>,
    },

    #[error("{host} subagent `{artifact}`: {reason}")]
    #[diagnostic(code(weaft::target::subagent))]
    SubagentRestriction {
        host: &'static str,
        artifact: String,
        reason: String,
    },

    /// A subagent restriction at one authored position, kept typed so lint can match its leaf.
    #[error("{host} subagent `{artifact}`: {reason}")]
    #[diagnostic(code(weaft::target::subagent))]
    AgentOverride {
        host: &'static str,
        artifact: String,
        path: FieldPath,
        reason: String,
    },

    #[error("unknown target: {id}")]
    #[diagnostic(code(weaft::target::unknown), help("{help}"))]
    UnknownTarget {
        /// The unrecognized target id the caller passed.
        id: String,
        /// Built from the registry at construction (ADR-0003), so it never omits a later host;
        /// miette interpolates it through `help("{help}")`.
        help: String,
    },

    #[error("unknown target: {id} ({kind} `{name}`)")]
    #[diagnostic(code(weaft::target::unknown), help("{help}"))]
    UnknownArtifactTarget {
        id: String,
        kind: &'static str,
        name: String,
        help: String,
    },

    #[error("invalid --param `{raw}`")]
    #[diagnostic(code(weaft::param::invalid), help("expected key=value"))]
    BadParam { raw: String },

    #[error("parameter `{name}` expects a {expected} value, got `{got}`")]
    #[diagnostic(code(weaft::param::type_mismatch))]
    ParamType {
        name: String,
        expected: &'static str,
        got: String,
    },

    #[error("invalid plugins_dir `{value}`: {reason}")]
    #[diagnostic(code(weaft::plugin::plugins_dir))]
    PluginsDir { value: String, reason: &'static str },

    #[error("invalid plugin name `{name}`: {reason}")]
    #[diagnostic(code(weaft::plugin::name))]
    PluginName { name: String, reason: &'static str },

    #[error("unknown plugin `{name}`")]
    #[diagnostic(code(weaft::plugin::unknown), help("known plugins: {known}"))]
    UnknownPlugin { name: String, known: String },

    #[error("invalid plugin.yaml for plugin `{plugin}`")]
    #[diagnostic(code(weaft::plugin::manifest))]
    PluginManifest {
        plugin: String,
        #[source_code]
        src: String,
        #[label("{label}")]
        span: SourceSpan,
        label: String,
    },

    #[error("`{folder}/` at the project root is not allowed when `plugins_dir:` is set")]
    #[diagnostic(
        code(weaft::plugin::root_sources),
        help("move sources into a plugin directory under `plugins_dir`")
    )]
    RootSources { folder: String },

    #[error("invalid `marketplace:` in weaft.yaml: {message}")]
    #[diagnostic(code(weaft::plugin::marketplace))]
    Marketplace { message: String },

    #[error("plugin `{plugin}`: {message}")]
    #[diagnostic(code(weaft::plugin::config))]
    PluginConfig { plugin: String, message: String },

    #[error(transparent)]
    #[diagnostic(transparent)]
    HookSource(#[from] HookSourceError),
}

impl WeftError {
    /// Build an [`WeftError::UnknownTarget`] whose help lists every registered host id.
    #[must_use]
    pub fn unknown_target(id: impl Into<String>) -> Self {
        WeftError::UnknownTarget {
            id: id.into(),
            help: known_targets_help(),
        }
    }

    /// Like [`Self::unknown_target`], for an id declared in an artifact's own `targets.supported`.
    #[must_use]
    pub fn unknown_artifact_target(id: impl Into<String>, kind: ArtifactKind, name: &str) -> Self {
        WeftError::UnknownArtifactTarget {
            id: id.into(),
            kind: kind.serde_name(),
            name: name.to_owned(),
            help: known_targets_help(),
        }
    }
}

/// Derived from the registry so the list can't drift from the matrix (ADR-0003).
fn known_targets_help() -> String {
    format!(
        "known targets: {}",
        weaft_hosts::capability::known_ids().join(", ")
    )
}

/// A hook declaration that cannot load. Names the file and the JSON pointer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, miette::Diagnostic)]
#[error("invalid hook declaration {}{}: {message}", .path.display(), pointer_suffix(.pointer))]
#[diagnostic(code(weaft::hooks::source))]
pub struct HookSourceError {
    pub path: PathBuf,
    pub pointer: String,
    pub message: String,
}

fn pointer_suffix(pointer: &str) -> String {
    if pointer.is_empty() {
        String::new()
    } else {
        format!(" at {pointer}")
    }
}

//! Shared plugin-placement diagnostic builders used by both `compile_target` and `lint/targets`.

use crate::diag::Diagnostic;
use crate::ir::Artifact;
use std::path::Path;
use weaft_hosts::rules;

/// Warning emitted when a collection artifact lands at project scope on a host with packages.
#[must_use]
pub fn outside_package(
    artifact: &Artifact,
    host_id: &str,
    path: &Path,
    plugin: Option<&str>,
) -> Diagnostic {
    let kind = artifact.kind.serde_name();
    let name = &artifact.frontmatter.name;
    let path = path.to_string_lossy().replace('\\', "/");
    let message = match plugin {
        Some(p) => {
            format!(
                "{kind} `{name}` of plugin `{p}` is written outside its `{host_id}` package, at `{path}`"
            )
        },
        None => {
            format!(
                "{kind} `{name}` from weaft.yaml is written outside every `{host_id}` package, at `{path}`"
            )
        },
    };
    Diagnostic::warning(&rules::WLP001, message)
        .with_artifact(artifact.kind, name)
        .with_plugin(plugin)
        .with_help("a marketplace install of the package alone lacks this file; ship it separately")
}

/// Warning emitted when a collection artifact is held back because opencode's plugin API is
/// unshipped (ADR-0013 item 8).
#[must_use]
pub fn opencode_pending(artifact: &Artifact, plugin: Option<&str>) -> Diagnostic {
    let kind = artifact.kind.serde_name();
    let name = &artifact.frontmatter.name;
    let message = match plugin {
        Some(p) => format!(
            "{kind} `{name}` of plugin `{p}` is not emitted for `opencode` until opencode \
             releases its plugin API (ADR-0013 item 8)"
        ),
        None => format!(
            "{kind} `{name}` is not emitted for `opencode` until opencode releases its plugin \
             API (ADR-0013 item 8)"
        ),
    };
    Diagnostic::warning(&rules::WLP004, message)
        .with_artifact(artifact.kind, name)
        .with_plugin(plugin)
}

/// Warning emitted when an inlined skill belongs to a plugin with a non-empty `assets/` folder.
#[must_use]
pub fn inline_assets(artifact: &Artifact, host_id: &str, plugin: &str) -> Diagnostic {
    let name = &artifact.frontmatter.name;
    Diagnostic::warning(
        &rules::WLP014,
        format!(
            "skill `{name}` of plugin `{plugin}` is inlined into the `{host_id}` code plugin, \
             which carries no assets; its `assets/` files are not shipped"
        ),
    )
    .with_artifact(artifact.kind, name)
    .with_plugin(Some(plugin))
}

pub fn malformed_variant(
    host: Option<&'static str>,
    plugin: Option<&str>,
    source: &Path,
    reason: &str,
) -> Diagnostic {
    let message = format!("malformed variant `{}`: {reason}", posix(source));
    let diag = match host {
        Some(host) => {
            Diagnostic::error(&rules::WLP019, format!("`{host}`: {message}")).with_host(host)
        },
        None => Diagnostic::error(&rules::WLP019, message),
    };
    diag.with_plugin(plugin)
}

pub fn missing_variant(host: &'static str, plugin: Option<&str>, logical: &Path) -> Diagnostic {
    Diagnostic::warning(
        &rules::WLP020,
        format!("`{host}`: no variant or fallback for `{}`", posix(logical)),
    )
    .with_host(host)
    .with_plugin(plugin)
}

pub fn plugin_files_skipped(host: &'static str, plugin: &str, mut paths: Vec<&Path>) -> Diagnostic {
    paths.sort_by_cached_key(|path| posix(path));
    let names = paths
        .iter()
        .map(|path| format!("`{}`", posix(path)))
        .collect::<Vec<_>>();
    Diagnostic::warning(
        &rules::WLP022,
        format!("plugin `{plugin}`: `{host}` skips {}", names.join(", ")),
    )
    .with_host(host)
    .with_plugin(Some(plugin))
}

fn posix(path: &Path) -> String {
    crate::compile::relative_display(Path::new(""), path)
}

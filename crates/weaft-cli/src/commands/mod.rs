//! CLI subcommands and the small helpers they share.

pub mod antigravity_back_translator;
pub mod antigravity_handoff;
pub mod antigravity_hook_packages;
mod antigravity_private;
pub mod antigravity_workspace;
mod archive;
pub mod build;
pub mod bundle_source;
mod fence;
mod gate;
pub mod init;
pub mod lint;
mod lint_embedded;
mod package;
pub mod pipeline;
pub mod plugin_filter;
pub mod preview;
pub mod targets;
pub mod tokens;

use miette::IntoDiagnostic;
#[cfg(unix)]
use miette::WrapErr;
use std::path::Path;
use weaft_core::diag::{Diagnostic, Severity};
use weaft_core::ir::Project;
use weaft_core::parse;

/// Load a project from a `--manifest-path` (file or containing directory).
pub fn load(manifest: &Path) -> miette::Result<Project> {
    Ok(parse::load_project(manifest)?)
}

/// Tally of reported diagnostics.
#[derive(Debug, Default, Clone, Copy)]
pub struct DiagTally {
    pub errors: usize,
    pub warnings: usize,
}

impl DiagTally {
    pub fn has_errors(self) -> bool {
        self.errors > 0
    }
}

/// Print collected lint/emit diagnostics to stderr and return their tally.
pub fn report(diags: &[Diagnostic]) -> DiagTally {
    let mut tally = DiagTally::default();
    for d in diags {
        match d.severity {
            Severity::Error => tally.errors += 1,
            Severity::Warning => tally.warnings += 1,
        }
        eprintln!("{}", render_line(d));
        if let Some(help) = &d.help {
            eprintln!("  help: {help}");
        }
    }
    tally
}

/// One diagnostic as printed: `severity[rule]: [plugin] message (context)`. The `[plugin] `
/// prefix appears only on plugin-tagged findings, so flat output is unchanged.
pub(crate) fn render_line(d: &Diagnostic) -> String {
    let plugin = d
        .plugin
        .as_deref()
        .map_or_else(String::new, |p| format!("[{p}] "));
    format!(
        "{}[{}]: {plugin}{}{}",
        d.severity.label(),
        d.rule(),
        d.message,
        d.display_context()
    )
}

/// Write `contents` to `base/relative`, creating parent directories as needed.
///
/// Refuses any `relative` path that is absolute or contains a `..` component — backends should
/// never produce such paths, but this guards against a capability-matrix or backend bug that
/// would otherwise silently write files outside the dist directory.
pub fn write_file(base: &Path, relative: &Path, contents: &[u8]) -> miette::Result<()> {
    check_relative(relative)?;
    let path = base.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).into_diagnostic()?;
    }
    std::fs::write(&path, contents).into_diagnostic()
}

/// Refuse an output path that is absolute or climbs out of its base with `..`.
fn check_relative(relative: &Path) -> miette::Result<()> {
    use std::path::Component;
    for c in relative.components() {
        match c {
            Component::ParentDir => {
                return Err(miette::miette!(
                    "refusing to write `{}`: path contains a `..` component",
                    relative.display()
                ));
            },
            Component::RootDir | Component::Prefix(_) => {
                return Err(miette::miette!(
                    "refusing to write `{}`: path must be relative",
                    relative.display()
                ));
            },
            Component::CurDir | Component::Normal(_) => {},
        }
    }
    Ok(())
}

pub(super) fn write_member(
    base: &Path,
    relative: &Path,
    contents: &[u8],
    mode: u32,
) -> miette::Result<()> {
    write_file(base, relative, contents)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = base.join(relative);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode))
            .into_diagnostic()
            .wrap_err_with(|| format!("setting mode {mode:o} on {}", path.display()))?;
    }
    #[cfg(not(unix))]
    let _ = mode;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::write_file;
    use std::path::Path;

    #[test]
    fn write_file_rejects_parent_dir_component() {
        // The path never touches the filesystem — the guard fires before `base.join()`.
        let tmp = std::env::temp_dir();
        let result = write_file(tmp.as_path(), Path::new("subdir/../../../etc/passwd"), b"x");
        assert!(result.is_err(), "write_file must refuse a path with `..`");
        let msg = format!("{result:?}");
        assert!(
            msg.contains(".."),
            "the error message must mention the `..` component; got: {msg}",
        );
    }

    #[test]
    fn write_file_rejects_absolute_path() {
        let tmp = std::env::temp_dir();
        let result = write_file(tmp.as_path(), Path::new("/etc/passwd"), b"x");
        assert!(result.is_err(), "write_file must refuse an absolute path");
        let msg = format!("{result:?}");
        assert!(
            msg.contains("relative"),
            "the error message must state the path must be relative; got: {msg}",
        );
    }
}

#[cfg(test)]
mod render_tests {
    use super::render_line;
    use weaft_core::diag::Diagnostic;
    use weaft_hosts::kind::ArtifactKind;
    use weaft_hosts::rules::WLC001;

    fn diag() -> Diagnostic {
        Diagnostic::warning(&WLC001, "msg").with_artifact(ArtifactKind::Skill, "art")
    }

    #[test]
    fn render_line_prefixes_plugin() {
        let d = diag().with_plugin(Some("alpha"));
        assert_eq!(
            render_line(&d),
            "warning[WLC001 dropped]: [alpha] msg (art)"
        );
    }

    #[test]
    fn render_line_flat_unchanged() {
        assert_eq!(render_line(&diag()), "warning[WLC001 dropped]: msg (art)");
        assert_eq!(
            render_line(&diag().with_plugin(None)),
            "warning[WLC001 dropped]: msg (art)"
        );
    }
}

//! Discover files by the compiler's root-relative output layout.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use crate::config::path_prefix_matches;
use crate::context::{CheckedFile, entry_reads};
use crate::discovery::{Entry, FileKind, TABLE};
use crate::hosts::{ArtifactKind, SerFormat, emitted_layouts};
use crate::run::ToolError;
use crate::walk::{self, FileFailure};

/// Directories eligible for Codex chains and unsupported files to report.
#[derive(Default)]
pub struct Scope {
    pub directories: Vec<PathBuf>,
    pub skipped: Vec<(String, &'static str)>,
}

/// The outcome of walking a single host's output directory.
pub struct Collection {
    pub inventory: walk::Collection,
    pub scope: Scope,
}

/// Walk the output tree independently of the installed discovery layouts.
pub fn collect(root: &Path, host: &str, exclude: &[String]) -> Result<Collection, ToolError> {
    let mut scan = Collection {
        inventory: walk::Collection {
            files: Vec::new(),
            failures: Vec::new(),
        },
        scope: Scope::default(),
    };
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        let relative = walk::relative_path(root, &directory)?;
        if !relative.starts_with("plugins") {
            scan.scope.directories.push(directory.clone());
        }
        let children = fs::read_dir(&directory)
            .map_err(|error| ToolError::io("open directory", &directory, &error))?;
        let mut children = children
            .collect::<io::Result<Vec<_>>>()
            .map_err(|error| ToolError::io("list directory", &directory, &error))?;
        children.sort_by_cached_key(fs::DirEntry::file_name);
        for child in children {
            let path = child.path();
            let relative = walk::relative_path(root, &path)?;
            let kind = child
                .file_type()
                .map_err(|error| ToolError::io("inspect directory entry", &path, &error))?;
            if !exclude.is_empty() && excluded(&relative, kind.is_dir(), exclude) {
                continue;
            }
            if kind.is_dir() && child.file_name() != ".git" {
                pending.push(path);
            } else if kind.is_file() || kind.is_symlink() {
                scan.add_file(path, &relative, host, kind.is_symlink())?;
            }
        }
    }
    scan.scope.skipped.sort_unstable();
    Ok(scan)
}

/// A directory prefix excludes the emitted files below it.
fn excluded(relative: &Path, directory: bool, exclude: &[String]) -> bool {
    let mut prefix = walk::slash_path(relative);
    if directory {
        prefix.push('/');
    }
    exclude
        .iter()
        .any(|pattern| path_prefix_matches(&prefix, pattern))
}

impl Collection {
    /// Resolve regular file links without changing their installed or reported names.
    fn add_file(
        &mut self,
        abs: PathBuf,
        relative: &Path,
        host: &str,
        link: bool,
    ) -> Result<(), ToolError> {
        let rel = walk::slash_path(relative);
        let Some(classification) = classify(host, &rel) else {
            return Ok(());
        };
        if relative.to_str().is_none() {
            return Err(ToolError::new(format!(
                "file path {} is not valid UTF-8",
                abs.display()
            )));
        }
        let entry = classification.ok().and_then(|kind| {
            TABLE
                .iter()
                .find(|entry| entry.kind == kind && entry_reads(host, entry))
        });
        if link {
            match fs::metadata(&abs) {
                Ok(metadata) if metadata.is_file() => {},
                Ok(_) => return Ok(()),
                Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
                Err(error) => {
                    let error = ToolError::io("inspect file link", &abs, &error);
                    self.inventory.failures.push(FileFailure {
                        abs,
                        rel,
                        entry,
                        regular: false,
                        error,
                    });
                    return Ok(());
                },
            }
        }
        let kind = match classification {
            Ok(kind) => kind,
            Err(reason) => {
                self.scope.skipped.push((rel, reason));
                return Ok(());
            },
        };
        self.read_file(abs, rel, kind, entry)
    }

    /// Defer read errors to the same host-specific handling as native files.
    fn read_file(
        &mut self,
        abs: PathBuf,
        rel: String,
        kind: FileKind,
        entry: Option<&'static Entry>,
    ) -> Result<(), ToolError> {
        match fs::read_to_string(&abs) {
            Ok(contents) => self.inventory.files.push(CheckedFile {
                abs,
                rel,
                kind,
                entry,
                contents,
                frontmatter: None,
            }),
            Err(error) => {
                let diagnostic = ToolError::io("read file", &abs, &error);
                if error.kind() == ErrorKind::InvalidData {
                    return Err(diagnostic);
                }
                self.inventory.failures.push(FileFailure {
                    abs,
                    rel,
                    entry,
                    regular: true,
                    error: diagnostic,
                });
            },
        }
        Ok(())
    }
}

/// Read only output paths from the matrix. The instruction cell comes before folded skills.
fn classify(host: &str, rel: &str) -> Option<Result<FileKind, &'static str>> {
    if rel
        .strip_prefix("plugins/")
        .is_some_and(|path| path.contains('/'))
    {
        return Some(Err("plugin collection files are not checked"));
    }
    emitted_layouts(host).find_map(|layout| {
        matches_path(layout.path_template, rel)
            .then(|| classify_format(host, layout.kind, layout.format))
            .flatten()
    })
}

/// A placeholder can replace a whole component or the name within an extension.
fn matches_path(template: &str, path: &str) -> bool {
    let mut segments = path.split('/');
    template.split('/').all(|pattern| {
        segments.next().is_some_and(|segment| {
            pattern
                .split_once("{name}")
                .map_or(segment == pattern, |(prefix, suffix)| {
                    segment
                        .strip_prefix(prefix)
                        .and_then(|name| name.strip_suffix(suffix))
                        .is_some_and(|name| !name.is_empty())
                })
        })
    }) && segments.next().is_none()
}

/// Map formats to the existing rules for the host's installed file kind.
fn classify_format(
    host: &str,
    kind: ArtifactKind,
    format: SerFormat,
) -> Option<Result<FileKind, &'static str>> {
    use ArtifactKind::{Instruction, Skill, Subagent};
    use FileKind::{
        AgentSkill, AgentsMd, ClaudeMemory, ClaudeSkill, ClaudeSubagent, CursorAgent, CursorRule,
        OpencodeAgent, OpencodeSkill,
    };
    use SerFormat::{Json, Mdc, PlainMarkdown, Toml, YamlFrontmatterMarkdown};

    Some(Ok(match (host, kind, format) {
        (_, _, Toml) => return Some(Err("TOML agent lint is unsupported")),
        (_, _, Json) => return Some(Err("JSON configuration lint is unsupported")),
        ("claude-code", Instruction, PlainMarkdown) => ClaudeMemory,
        ("agents-md" | "codex", Instruction, PlainMarkdown) => AgentsMd,
        ("claude-code", Skill, YamlFrontmatterMarkdown) => ClaudeSkill,
        ("codex", Skill, YamlFrontmatterMarkdown) => AgentSkill,
        ("opencode", Skill, YamlFrontmatterMarkdown) => OpencodeSkill,
        ("cursor", Skill, Mdc) => CursorRule,
        ("claude-code", Subagent, YamlFrontmatterMarkdown) => ClaudeSubagent,
        ("cursor", Subagent, YamlFrontmatterMarkdown) => CursorAgent,
        ("opencode", Subagent, YamlFrontmatterMarkdown) => OpencodeAgent,
        _ => return None,
    }))
}

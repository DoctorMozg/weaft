//! Authoring guideline checks on skill size, headings and companion files.

use crate::finding::Finding;
use crate::hosts::rules::WLG005;
use crate::markdown::blocks::{Markdown, markdown_heading};
use crate::rules::content::Content;
use crate::rules::content::fields::reported;
use crate::rules::references::parent_path;
use std::path::Path;

const SKILL_LINE_LIMIT: usize = 500;

const SKILL_CHARACTER_LIMIT: usize = 20_000;

const PHASE_LINE_LIMIT: usize = 400;

const REFERENCE_LINE_LIMIT: usize = 100;

impl Content<'_> {
    pub(crate) fn skill_structure(&self, host: Option<&'static str>, out: &mut Vec<Finding>) {
        let path = &self.file.rel;
        let contents = &self.file.contents;
        if contents.lines().count() > SKILL_LINE_LIMIT
            || contents.chars().count() > SKILL_CHARACTER_LIMIT
        {
            out.push(reported(&WLG005, path, host, None,
                format!("Keep the skill at or below {SKILL_LINE_LIMIT} lines and {SKILL_CHARACTER_LIMIT} characters")));
        }
        if let Some((line, heading)) = placeholder_heading(&self.markdown, contents.lines().count())
        {
            out.push(reported(
                &WLG005,
                path,
                host,
                Some(line),
                format!("Skill section `{heading}` has only placeholder content"),
            ));
        }

        let assets = self.companion_markdown();
        companion_findings(path, contents, host, &assets, out);
    }

    fn companion_markdown(&self) -> Vec<Companion> {
        let directory = parent_path(&self.file.rel);
        let prefix = if directory.is_empty() {
            String::new()
        } else {
            format!("{directory}/")
        };
        if let Some(compiled) = self.ctx.evidence.compiled() {
            return compiled
                .assets
                .iter()
                .filter_map(|(path, evidence)| {
                    let relative = path.strip_prefix(&prefix)?;
                    is_companion(relative).then(|| Companion {
                        relative: relative.to_owned(),
                        contents: evidence.contents.clone(),
                    })
                })
                .collect();
        }
        disk_companions(&self.ctx.root, &self.ctx.root.join(directory))
    }
}

fn disk_companions(scan_root: &Path, directory: &Path) -> Vec<Companion> {
    let scan_root = if scan_root.as_os_str().is_empty() {
        Path::new(".")
    } else {
        scan_root
    };
    let mut files = Vec::new();
    let Ok(scan_root) = scan_root.canonicalize() else {
        return files;
    };
    let Ok(root) = directory.canonicalize() else {
        return files;
    };
    if !root.starts_with(scan_root) {
        return files;
    }
    for name in ["phases", "references"] {
        read_companions(&root, &root.join(name), &mut files);
    }
    files.sort_by(|left, right| left.relative.cmp(&right.relative));
    files
}

fn companion_findings(
    path: &str,
    skill: &str,
    host: Option<&'static str>,
    assets: &[Companion],
    out: &mut Vec<Finding>,
) {
    let directory = parent_path(path);
    for item in assets {
        let Some(contents) = &item.contents else {
            continue;
        };
        let member = if directory.is_empty() {
            item.relative.clone()
        } else {
            format!("{directory}/{}", item.relative)
        };
        if item.relative.starts_with("phases/") && contents.lines().count() > PHASE_LINE_LIMIT {
            out.push(reported(
                &WLG005,
                &member,
                host,
                None,
                format!("Phase `{}` exceeds {PHASE_LINE_LIMIT} lines", item.relative),
            ));
        }
        if !item.relative.starts_with("references/") {
            continue;
        }
        if contents.lines().count() > REFERENCE_LINE_LIMIT && !opens_with_contents(contents) {
            out.push(reported(&WLG005, &member, host, None, format!("Reference `{}` exceeds {REFERENCE_LINE_LIMIT} lines and needs a contents list near the top", item.relative)));
        }
        if !reference_is_used(skill, &item.relative, assets) {
            out.push(reported(
                &WLG005,
                &member,
                host,
                None,
                format!(
                    "Reference `{}` is unreferenced by the skill and its companion files",
                    item.relative
                ),
            ));
        }
    }
}

fn reference_is_used(skill: &str, relative: &str, assets: &[Companion]) -> bool {
    let logical = crate::hosts::variant_path(Path::new(relative))
        .ok()
        .flatten()
        .map(|(path, _)| {
            path.to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/")
        });
    let reference = logical.as_deref().unwrap_or(relative);
    references_companion(skill, reference)
        || assets
            .iter()
            .filter(|other| other.relative != relative)
            .any(|other| {
                other
                    .contents
                    .as_ref()
                    .is_none_or(|contents| references_companion(contents, reference))
            })
}

pub(crate) fn authored_companions(root: &Path, path: &Path, body: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    if path.file_name().is_some_and(|name| name == "SKILL.md") {
        let companions = disk_companions(root, path.parent().unwrap_or(root));
        companion_findings(
            &path
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/"),
            body,
            None,
            &companions,
            &mut out,
        );
    }
    out
}

fn placeholder_heading<'a>(
    markdown: &'a Markdown<'_>,
    file_lines: usize,
) -> Option<(usize, &'a str)> {
    let mut headings = markdown
        .prose
        .iter()
        .enumerate()
        .filter_map(|(index, line)| {
            markdown_heading(&line.text).map(|(_, heading)| (index, heading))
        })
        .peekable();
    while let Some((index, heading)) = headings.next() {
        let (end, end_line) = headings
            .peek()
            .map_or((markdown.prose.len(), file_lines + 1), |(next, _)| {
                (*next, markdown.prose[*next].number)
            });
        let start_line = markdown.prose[index].number;
        let visible = &markdown.prose[index + 1..end];
        if visible.len() < end_line.saturating_sub(start_line + 1) {
            continue;
        }
        let mut content = visible
            .iter()
            .map(|line| line.text.trim())
            .filter(|text| !text.is_empty());
        let placeholder = match content.next() {
            Some(line) => matches!(
                line.trim_matches(['*', '_', '.', '(', ')'])
                    .to_ascii_lowercase()
                    .as_str(),
                "n/a" | "not applicable" | "todo" | "tbd"
            ),
            None => matches!(
                heading,
                "Overview"
                    | "When to Use"
                    | "When NOT to Use"
                    | "Arguments"
                    | "Constants"
                    | "Core Process"
                    | "Techniques"
                    | "Common Rationalizations"
                    | "Red Flags"
                    | "Verification"
                    | "References"
                    | "Error Handling"
                    | "State Management"
            ),
        };
        if placeholder && content.next().is_none() {
            return Some((start_line, heading));
        }
    }
    None
}

struct Companion {
    pub(crate) relative: String,
    pub(crate) contents: Option<String>,
}

fn is_companion(path: &str) -> bool {
    (path.starts_with("phases/") || path.starts_with("references/"))
        && Path::new(path)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
}

fn read_companions(root: &Path, directory: &Path, files: &mut Vec<Companion>) {
    if !directory
        .symlink_metadata()
        .is_ok_and(|metadata| metadata.is_dir())
    {
        return;
    }
    let Ok(entries) = directory.read_dir() else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            read_companions(root, &path, files);
        } else if let Some(relative) = path.strip_prefix(root).ok().and_then(Path::to_str) {
            let relative = relative.replace(std::path::MAIN_SEPARATOR, "/");
            if is_companion(&relative) {
                let contents = entry
                    .file_type()
                    .ok()
                    .filter(std::fs::FileType::is_file)
                    .and_then(|_| std::fs::read_to_string(&path).ok());
                files.push(Companion { relative, contents });
            }
        }
    }
}

fn references_companion(contents: &str, relative: &str) -> bool {
    let basename = relative.rsplit('/').next().unwrap_or(relative);
    contents.contains(relative)
        || contents.contains(&format!("]({basename})"))
        || contents.contains(&format!("]({basename}#"))
        || contents.contains("references/$")
        || contents.contains("references/{")
        || contents.contains("references/<")
}

fn opens_with_contents(contents: &str) -> bool {
    contents.lines().take(20).any(|line| {
        markdown_heading(line).is_some_and(|(_, heading)| {
            matches!(
                heading.to_ascii_lowercase().as_str(),
                "contents" | "table of contents" | "on this page"
            )
        }) || (line.trim_start().starts_with("- [") && line.contains("](#"))
    })
}

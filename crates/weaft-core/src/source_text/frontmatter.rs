use super::yaml::{parse_yaml, yaml_span};
use crate::diag::WeftError;
use std::path::Path;

/// A `yaml_serde` error span inside `fm_src`, shifted to its position in the whole file `src`.
pub(crate) fn frontmatter_span(
    err: &yaml_serde::Error,
    src: &str,
    fm_src: &str,
) -> miette::SourceSpan {
    // `fm_src` is always a subslice of `src` (see `leading_frontmatter`).
    let base = fm_src.as_ptr() as usize - src.as_ptr() as usize;
    let span = yaml_span(err, fm_src);
    (base + span.offset(), span.len()).into()
}

/// Split a Markdown source into its leading `---`-fenced YAML frontmatter and the
/// remaining body. Returns `(frontmatter_yaml, body)`.
pub(crate) fn split_frontmatter<'a>(
    path: &Path,
    src: &'a str,
) -> Result<(&'a str, String), WeftError> {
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

pub(crate) fn declares_when(src: &str) -> bool {
    leading_frontmatter(src)
        .and_then(|(header, _)| parse_yaml::<yaml_serde::Mapping>(header).ok())
        .is_some_and(|header| header.contains_key("when"))
}

#[cfg(test)]
#[path = "frontmatter_tests.rs"]
mod tests;

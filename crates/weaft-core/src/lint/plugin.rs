//! Plugin-collection lint advisories (`WLP010`, `WLP011`) and sibling bare-reference checks
//! (`WLP003`).

use crate::diag::Diagnostic;
use crate::ir::{Artifact, Project, Unit};
use crate::plugin::{PLUGIN_PACKAGES, discover::is_plugin_dir};
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{WLP003, WLP010, WLP011};

/// Run plugin-collection lint advisories and per-plugin bare-reference checks.
pub fn check(project: &Project) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    if project.is_collection() && project.info.plugin.is_some() {
        // Q3 ADR-0010: severity is Warning by policy; bump to Error requires a new ADR
        diags.push(Diagnostic::warning(
            &WLP010,
            "weaft.yaml declares `plugin:` alongside `plugins_dir:`; collection plugins ignore \
             the root `plugin:` identity",
        ));
    }
    diags.extend(missing_plugins_dir(project, PLUGIN_PACKAGES));
    for unit in project.units() {
        diags.extend(bare_references(unit));
    }
    diags
}

/// Hint for flat projects that have no root kind folders yet contain a `<d>/<p>/` plugin layout
/// (feature builds only, ADR-0012 item 1).
pub(crate) fn missing_plugins_dir(project: &Project, enabled: bool) -> Vec<Diagnostic> {
    if !enabled || project.is_collection() || has_root_kind_folder(&project.root) {
        return Vec::new();
    }
    let mut diags = Vec::new();
    for dir in direct_subdirs(&project.root) {
        let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') || name == "fragments" || name == "assets" {
            continue;
        }
        if direct_subdirs(&dir)
            .iter()
            .any(|child| is_plugin_dir(child))
        {
            diags.push(
                Diagnostic::warning(
                    &WLP011,
                    format!(
                        "`{name}/` contains plugin directories, but `weaft.yaml` does not set \
                         `plugins_dir:`"
                    ),
                )
                .with_help(format!("set `plugins_dir: {name}`")),
            );
        }
    }
    diags
}

fn has_root_kind_folder(root: &std::path::Path) -> bool {
    ArtifactKind::all().iter().any(|kind| {
        ArtifactKind::from_folder(kind.as_str()) == Some(*kind) && root.join(kind.as_str()).is_dir()
    })
}

fn direct_subdirs(dir: &std::path::Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    dirs.sort();
    dirs
}

/// Scan prose artifacts of a plugin unit for bare references (`/n`, `@n`, `subagent_type: n`) to
/// sibling artifacts of the same plugin.
fn bare_references(unit: Unit<'_>) -> Vec<Diagnostic> {
    let Some(plugin) = unit.plugin_name() else {
        return Vec::new();
    };
    let prose: Vec<(usize, &Artifact)> = unit
        .artifacts()
        .iter()
        .enumerate()
        .filter(|(_, a)| ArtifactKind::from_folder(a.kind.as_str()) == Some(a.kind))
        .collect();
    let mut diags = Vec::new();
    for &(idx, artifact) in &prose {
        let siblings: BTreeSet<&str> = prose
            .iter()
            .filter(|&&(other_idx, _)| other_idx != idx)
            .map(|(_, other)| other.frontmatter.name.as_str())
            .filter(|name| !name.is_empty())
            .collect();
        for name in siblings {
            for form in find_bare_forms(&artifact.body, name) {
                diags.push(
                    Diagnostic::warning(
                        &WLP003,
                        format!(
                            "{} `{}` in plugin `{plugin}` references `{name}` as `{form}`; inside \
                             a namespaced package it needs a qualified name",
                            artifact.kind.serde_name(),
                            artifact.frontmatter.name,
                        ),
                    )
                    .with_help(format!(
                        "qualify it per host, e.g. `/{plugin}:{name}` on Claude Code"
                    ))
                    .with_artifact(artifact.kind, &artifact.frontmatter.name)
                    .with_plugin(Some(plugin)),
                );
            }
        }
    }
    diags
}

const SUBAGENT_PREFIX: &str = "subagent_type:";

/// Find all bare-reference forms (`/n`, `@n`, `subagent_type: [quote]n`) for `name` in `body`,
/// returned in source-position order.
fn find_bare_forms<'a>(body: &'a str, name: &str) -> Vec<&'a str> {
    let mut hits: Vec<(usize, &'a str)> = Vec::new();
    let bytes = body.as_bytes();

    for (idx, ch) in body.char_indices() {
        if ch != '/' && ch != '@' {
            continue;
        }
        if idx > 0 {
            let prev = body[..idx].chars().next_back().unwrap();
            if !is_sigil_left_boundary(prev) {
                continue;
            }
        }
        let rest = &body[idx + 1..];
        if rest.starts_with(name) && is_right_boundary(&rest[name.len()..]) {
            hits.push((idx, &body[idx..idx + 1 + name.len()]));
        }
    }

    for (idx, _) in body.match_indices(SUBAGENT_PREFIX) {
        if idx > 0 {
            let prev = body[..idx].chars().next_back().unwrap();
            if prev.is_ascii_alphanumeric() || prev == '_' {
                continue;
            }
        }
        let mut cursor = idx + SUBAGENT_PREFIX.len();
        let ws = bytes[cursor..]
            .iter()
            .take_while(|b| **b == b' ' || **b == b'\t')
            .count();
        cursor += ws;
        let quote = match bytes.get(cursor).copied() {
            Some(q @ (b'"' | b'\'')) => {
                cursor += 1;
                Some(q)
            },
            _ => None,
        };
        if !body[cursor..].starts_with(name) {
            continue;
        }
        cursor += name.len();
        if let Some(q) = quote {
            if bytes.get(cursor).copied() != Some(q) {
                continue;
            }
            cursor += 1;
            if !is_right_boundary(&body[cursor..]) {
                continue;
            }
        } else if !is_right_boundary(&body[cursor..]) {
            continue;
        }
        hits.push((idx, &body[idx..cursor]));
    }

    hits.sort_by_key(|&(pos, _)| pos);
    hits.into_iter().map(|(_, form)| form).collect()
}

fn is_sigil_left_boundary(c: char) -> bool {
    c.is_whitespace() || matches!(c, '(' | '`' | '"' | '\'')
}

/// The character after `n` must not be in `[A-Za-z0-9_:/-]`, and `.` counts as a boundary only
/// when not followed by `[A-Za-z0-9]`.
fn is_right_boundary(after: &str) -> bool {
    let mut chars = after.chars();
    match chars.next() {
        Some('a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-' | ':' | '/') => false,
        Some('.') => !matches!(chars.next(), Some('a'..='z' | 'A'..='Z' | '0'..='9')),
        None | Some(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::{check, missing_plugins_dir};
    use crate::ir::{Meta, PluginIdentity, Project, ProjectInfo, Targets};
    use crate::lint;
    use crate::plugin::test_support::{collection_project, prose};
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use weaft_hosts::kind::ArtifactKind;
    use weaft_hosts::rules::{WLP003, WLP010, WLP011};

    fn fresh_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("weaft-lint-plugin-{tag}-{}", std::process::id()));
        drop(fs::remove_dir_all(&dir));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn flat_project(root: PathBuf, artifacts: Vec<crate::ir::Artifact>) -> Project {
        Project {
            info: ProjectInfo {
                name: "flat".into(),
                version: "0.1.0".into(),
                description: String::new(),
                meta: Meta::default(),
                targets: Targets::default(),
                parameters: BTreeMap::new(),
                settings: None,
                mcp_servers: BTreeMap::new(),
                ignore: Vec::new(),
                plugin: None,
                lint: None,
                plugins_dir: None,
                marketplace: None,
            },
            artifacts,
            root,
            collection: None,
            warnings: Vec::new(),
        }
    }

    #[test]
    fn unused_identity_advisory() {
        let root = PathBuf::from("/tmp/weaft-unused-id");
        let mut project = collection_project(&root, &[("alpha", Vec::new())]);
        assert!(
            check(&project).iter().all(|d| d.rule() != &WLP010),
            "no plugin: key must not warn WLP010"
        );

        project.info.plugin = Some(PluginIdentity {
            name: "legacy".into(),
            version: None,
            extra: BTreeMap::new(),
        });
        let diags = check(&project);
        let hits: Vec<_> = diags.iter().filter(|d| d.rule() == &WLP010).collect();
        assert_eq!(hits.len(), 1, "expected one WLP010; got: {diags:#?}");
        assert!(!hits[0].is_error(), "WLP010 must be a warning");
        assert!(hits[0].plugin.is_none());
    }

    #[test]
    fn missing_plugins_dir_hint() {
        let root = fresh_dir("missing-plugins-dir");
        fs::create_dir_all(root.join("my-plugins/alpha/skills")).unwrap();
        let project = flat_project(root.clone(), Vec::new());

        assert!(
            missing_plugins_dir(&project, false).is_empty(),
            "hint must not fire when disabled"
        );

        let diags = missing_plugins_dir(&project, true);
        assert_eq!(diags.len(), 1, "expected one WLP011; got: {diags:#?}");
        assert_eq!(diags[0].rule(), &WLP011);
        assert!(!diags[0].is_error());
        assert_eq!(
            diags[0].help.as_deref(),
            Some("set `plugins_dir: my-plugins`")
        );

        // Once a root kind folder exists, it is a normal flat project: no hint.
        fs::create_dir_all(root.join("skills")).unwrap();
        assert!(missing_plugins_dir(&project, true).is_empty());

        // Never fires on the quickstart example.
        let quickstart = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/quickstart");
        let qs_project = crate::parse::load_project(&quickstart).unwrap();
        assert!(missing_plugins_dir(&qs_project, true).is_empty());

        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn bare_reference_forms() {
        let root = PathBuf::from("/tmp/weaft-bare-forms");
        let project = collection_project(
            &root,
            &[(
                "alpha",
                vec![
                    prose(
                        ArtifactKind::Skill,
                        "ask",
                        "",
                        "Use @rev.\nRun /rev now.\nsubagent_type: \"rev\"\n",
                    ),
                    prose(ArtifactKind::Subagent, "rev", "", "Review code.\n"),
                ],
            )],
        );
        let diags: Vec<_> = check(&project)
            .into_iter()
            .filter(|d| d.rule() == &WLP003)
            .collect();
        assert_eq!(
            diags.len(),
            3,
            "expected 3 WLP003 warnings; got: {diags:#?}"
        );
        for d in &diags {
            assert!(!d.is_error());
            assert_eq!(d.plugin.as_deref(), Some("alpha"));
            assert_eq!(
                d.help.as_deref(),
                Some("qualify it per host, e.g. `/alpha:rev` on Claude Code")
            );
        }
        assert!(diags.iter().any(|d| d.message.contains("as `@rev`")));
        assert!(diags.iter().any(|d| d.message.contains("as `/rev`")));
        assert!(
            diags
                .iter()
                .any(|d| d.message.contains("as `subagent_type: \"rev\"`"))
        );

        // Verify `lint::run` registers `plugin::check` and filters tagged WLP003 via `include`.
        let filtered = lint::run(&project, false, &|p| p.is_none());
        assert!(
            filtered.iter().all(|d| d.rule() != &WLP003),
            "excluded plugin's WLP003 must be filtered out; got: {filtered:#?}"
        );
        let all = lint::run(&project, false, &|_| true);
        assert_eq!(
            all.iter().filter(|d| d.rule() == &WLP003).count(),
            3,
            "unfiltered lint::run must surface all 3 WLP003 warnings"
        );
    }

    #[test]
    fn bare_reference_negatives() {
        let root = PathBuf::from("/tmp/weaft-bare-neg");
        let body = "\
            Qualified /alpha:rev is fine.\n\
            Path `/docs/guide.md` is fine.\n\
            URL https://x/rev is fine.\n\
            Prefix @revs and /revFoo are fine.\n\
            Filename rev.md, @rev.md and @rev.MD are fine.\n\
            Mismatched subagent_type: \"rev and subagent_type: \"rev' are fine.\n\
            Bare rev in prose is fine.\n\
            Other plugin /other and @other are fine.\n";
        let project = collection_project(
            &root,
            &[
                (
                    "alpha",
                    vec![
                        prose(ArtifactKind::Skill, "ask", "", body),
                        prose(ArtifactKind::Skill, "alpha", "", "Self-named skill.\n"),
                        prose(ArtifactKind::Skill, "docs", "", "Docs skill.\n"),
                        prose(ArtifactKind::Subagent, "rev", "", "Review.\n"),
                    ],
                ),
                (
                    "beta",
                    vec![prose(ArtifactKind::Skill, "other", "", "Other.\n")],
                ),
            ],
        );
        let diags: Vec<_> = check(&project)
            .into_iter()
            .filter(|d| d.rule() == &WLP003)
            .collect();
        assert!(diags.is_empty(), "expected no WLP003; got: {diags:#?}");

        // Flat projects never emit bare_reference.
        let flat = flat_project(
            root,
            vec![
                prose(ArtifactKind::Skill, "ask", "", "Use @rev and /rev.\n"),
                prose(ArtifactKind::Subagent, "rev", "", "Review.\n"),
            ],
        );
        assert!(
            check(&flat).iter().all(|d| d.rule() != &WLP003),
            "flat project must never emit WLP003"
        );
    }
}

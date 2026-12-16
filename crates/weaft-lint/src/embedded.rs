//! Workspace adapter for compiler output that has not been written to disk.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::config::{self, Config};
use crate::context::{CheckedFile, Context};
use crate::discovery::Discovery;
use crate::finding::Finding;
use crate::hosts::ArtifactKind;
use crate::{frontmatter, hosts, rules};

/// One surviving file and its UTF-8 text when available.
pub struct CompiledFile {
    pub path: String,
    pub contents: Option<String>,
}

/// Evidence available for a planned asset. Its presence is distinct from readable text.
pub struct AssetEvidence {
    pub contents: Option<String>,
    pub executable: Option<bool>,
}

/// Inputs for linting one host's compilation result.
pub struct CompilerInput<'a> {
    pub host: &'a str,
    pub profiles: &'a [&'static str],
    pub files: Vec<CompiledFile>,
    pub assets: BTreeMap<String, AssetEvidence>,
    pub marketplace: Option<String>,
    /// A known collection sibling and its actual or statically proven package eligibility.
    pub plugins: BTreeMap<String, Option<bool>>,
}

impl CompilerInput<'_> {
    /// Suppress missing-reference findings where companion discovery was incomplete.
    pub fn lint_with_incomplete_companions(self, roots: &[String]) -> Vec<Finding> {
        let mut findings = lint_compiled(self);
        findings.retain(|finding| {
            finding.missing_reference.as_ref().is_none_or(|path| {
                !roots
                    .iter()
                    .any(|root| config::path_prefix_matches(path, root))
            })
        });
        findings
    }
}

/// Run the reusable checks on the bytes the compiler would write.
pub fn lint_compiled(input: CompilerInput<'_>) -> Vec<Finding> {
    let Some(host) = hosts::resolve_host(input.host) else {
        return Vec::new();
    };
    let discovery = Discovery::new(
        input
            .files
            .iter()
            .map(|file| (file.path.as_str(), file.contents.as_deref())),
        Some(host),
    );
    let virtual_paths = input.files.iter().map(|file| file.path.clone()).collect();
    let files = input
        .files
        .into_iter()
        .filter_map(|file| checked_file(&discovery, file))
        .collect();
    let profiles = input
        .profiles
        .iter()
        .copied()
        .filter(|profile| matches!(*profile, config::PORTABLE | config::AUTHORING))
        .collect();
    let context = Context {
        cwd: PathBuf::new(),
        root: PathBuf::new(),
        hosts: BTreeSet::from([host]),
        profiles,
        discovery,
        files,
        virtual_paths,
        virtual_assets: Some(input.assets),
        skipped: Vec::new(),
        compiler_marketplace: input.marketplace,
        compiler_plugins: input.plugins,
        unreadable_candidates: Default::default(),
        emitted: None,
        config: Config::default(),
        config_notices: Vec::new(),
    };
    rules::run_embedded(&context)
        .into_iter()
        .map(|finding| {
            let responsible_host = finding.host.unwrap_or(host);
            finding.for_host(responsible_host)
        })
        .collect()
}

fn checked_file(discovery: &Discovery, file: CompiledFile) -> Option<CheckedFile> {
    let entry = discovery.classify(&file.path)?.entry;
    let contents = file.contents?;
    let frontmatter = if entry.kind.is_json() {
        None
    } else {
        frontmatter::parse(&contents)
    };
    Some(CheckedFile {
        abs: PathBuf::from(&file.path),
        rel: file.path,
        kind: entry.kind,
        reported_kind: entry.kind,
        entry: Some(entry),
        contents,
        frontmatter,
    })
}

/// Check source facts that serialization can erase.
pub fn check_authored(
    path: &str,
    source: &str,
    kind: ArtifactKind,
    authoring: bool,
) -> Vec<Finding> {
    rules::authored(path, source, kind, authoring)
}

/// Check companions of one authored directory skill inside its project.
pub fn check_authored_companions(
    root: &std::path::Path,
    path: &std::path::Path,
    body: &str,
) -> Vec<Finding> {
    rules::authored_companions(root, path, body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hosts::rules::WLX006;

    const DOCUMENTS: [(&str, &str); 5] = [
        (
            "plugins/review/shared/nested/guide.md",
            "[helper](../../scripts/run.sh)\n[missing](missing.md)\n```\n",
        ),
        (
            "plugins/review/references/guide.md",
            "[missing](../scripts/missing.sh)\n```\n",
        ),
        ("plugins/review/scripts/guide.md", "[ignored](missing.md)"),
        ("plugins/review/README.md", "[ignored](missing.md)"),
        ("shared/guide.md", "[ignored](missing.md)"),
    ];

    #[test]
    fn plugin_root_markdown_gets_only_the_link_check() {
        let mut files = vec![
            CompiledFile {
                path: "plugins/review/.claude-plugin/plugin.json".into(),
                contents: Some(r#"{"name":"review"}"#.into()),
            },
            CompiledFile {
                path: "plugins/review/scripts/run.sh".into(),
                contents: None,
            },
        ];
        let assets = DOCUMENTS
            .into_iter()
            .map(|(path, text)| {
                files.push(CompiledFile {
                    path: path.into(),
                    contents: Some(text.into()),
                });
                (
                    path.into(),
                    AssetEvidence {
                        contents: Some(text.into()),
                        executable: Some(false),
                    },
                )
            })
            .collect();

        let findings = lint_compiled(CompilerInput {
            host: "claude-code",
            profiles: &[config::AUTHORING],
            files,
            assets,
            marketplace: None,
            plugins: BTreeMap::new(),
        });
        let root_findings: Vec<_> = findings
            .iter()
            .filter(|finding| DOCUMENTS.iter().any(|(path, _)| finding.path == *path))
            .map(|finding| {
                assert_eq!(finding.rule(), &WLX006);
                (finding.path.as_str(), finding.line)
            })
            .collect();
        assert_eq!(
            root_findings,
            [
                ("plugins/review/references/guide.md", Some(1)),
                ("plugins/review/shared/nested/guide.md", Some(2)),
            ]
        );
    }
}

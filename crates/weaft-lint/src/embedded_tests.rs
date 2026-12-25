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

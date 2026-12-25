use super::matching::classify;
use super::{Discovery, TABLE};
use crate::file_kind::FileKind;
use std::collections::BTreeSet;

/// The approved read-side rows, in report order for this fixture tree.
pub(crate) const FIXTURES: &[(&str, FileKind, &str, &[&str])] = &[
    (
        ".agents/skills/x/SKILL.md",
        FileKind::AgentSkill,
        "agents-md",
        &["antigravity", "codex", "cursor", "opencode", "pi"],
    ),
    (
        ".claude/CLAUDE.md",
        FileKind::ClaudeMemory,
        "claude-code",
        &[],
    ),
    (
        ".claude/agents/nested/review.md",
        FileKind::ClaudeSubagent,
        "claude-code",
        &["cursor"],
    ),
    (
        ".claude/commands/a.md",
        FileKind::ClaudeCommand,
        "claude-code",
        &[],
    ),
    (
        ".claude/rules/nested/a.md",
        FileKind::ClaudeRule,
        "claude-code",
        &[],
    ),
    (
        ".claude/skills/dist/SKILL.md",
        FileKind::ClaudeSkill,
        "claude-code",
        &[],
    ),
    (".cursor/agents/a.md", FileKind::CursorAgent, "cursor", &[]),
    (
        ".opencode/agent/a.md",
        FileKind::OpencodeAgent,
        "opencode",
        &[],
    ),
    (
        ".opencode/skills/a/SKILL.md",
        FileKind::OpencodeSkill,
        "opencode",
        &[],
    ),
    (
        "AGENTS.md",
        FileKind::AgentsMd,
        "agents-md",
        &[
            "antigravity",
            "claude-code",
            "codex",
            "cursor",
            "opencode",
            "pi",
        ],
    ),
    (
        "CLAUDE.local.md",
        FileKind::ClaudeMemory,
        "claude-code",
        &[],
    ),
    (
        "CLAUDE.md",
        FileKind::ClaudeMemory,
        "claude-code",
        &["opencode"],
    ),
    (
        "pkg/AGENTS.md",
        FileKind::AgentsMd,
        "agents-md",
        &[
            "antigravity",
            "claude-code",
            "codex",
            "cursor",
            "opencode",
            "pi",
        ],
    ),
    (
        "pkg/CLAUDE.md",
        FileKind::ClaudeMemory,
        "claude-code",
        &["opencode"],
    ),
    (
        "some/dir/.cursor/rules/nested/a.mdc",
        FileKind::CursorRule,
        "cursor",
        &[],
    ),
    (
        "some/dir/AGENTS.override.md",
        FileKind::AgentsOverride,
        "codex",
        &[],
    ),
];

#[test]
fn discovery_rows_identify_their_primary_and_readers() {
    let mut covered_patterns = BTreeSet::new();
    for (path, kind, primary, readers) in FIXTURES {
        let entry = classify(path).unwrap_or_else(|| panic!("unrecognized path {path}"));
        covered_patterns.insert(entry.pattern);
        let mut actual_readers: Vec<_> = entry.readers.iter().map(|reader| reader.host).collect();
        actual_readers.sort_unstable();

        assert_eq!(entry.kind, *kind, "{path}");
        assert_eq!(entry.primary, Some(*primary), "{path}");
        assert_eq!(actual_readers.as_slice(), *readers, "{path}");
    }
    assert_eq!(covered_patterns.len(), TABLE.len());
}

#[test]
fn discovery_matches_suffixes_at_component_boundaries() {
    for path in [".claude/agents/a.md", "pkg/.claude/agents/team/a.md"] {
        assert_eq!(
            classify(path).map(|entry| entry.kind),
            Some(FileKind::ClaudeSubagent)
        );
    }
    for path in [
        "pkg/not.claude/agents/a.md",
        ".claude/skills/team/a/SKILL.md",
        ".cursor/agents/team/a.md",
        ".cursor/rules/a.md",
        ".opencode/agent/team/a.md",
        ".claude/agents/a.md/README.txt",
    ] {
        assert!(classify(path).is_none(), "matched {path}");
    }
}

#[test]
fn codex_legacy_marketplace_does_not_imply_claude_hooks() {
    let market = r#"{"plugins":[{"name":"review","source":{"source":"local","path":"./plugins/review"},"policy":{}}]}"#;
    let discovery = Discovery::new([(".claude-plugin/marketplace.json", Some(market))], None);
    let path = "plugins/review/hooks/hooks.json";

    let index = discovery
        .classify(".claude-plugin/marketplace.json")
        .unwrap();
    assert_eq!(index.entry.kind, FileKind::MarketplaceManifest);
    assert_eq!(index.entry.primary, Some("codex"));
    assert_eq!(
        discovery.classify(path).unwrap().entry.primary,
        Some("codex")
    );
    assert_eq!(discovery.plugin_root("codex", path), Some("plugins/review"));
    assert_eq!(discovery.plugin_root("claude-code", path), None);
}

#[test]
fn custom_hook_paths_respect_host_overrides_and_package_boundaries() {
    let discovery = Discovery::new(
        [
            (
                "outer/.claude-plugin/plugin.json",
                Some(r#"{"hooks":["./hooks/../extra.json","../unrelated.json"]}"#),
            ),
            (
                "outer/.cursor-plugin/plugin.json",
                Some(r#"{"hooks":"./extra.json"}"#),
            ),
            (
                "outer/nested/.codex-plugin/plugin.json",
                Some(r#"{"hooks":"./codex.json"}"#),
            ),
        ],
        None,
    );
    let hooks = |path| {
        discovery.classify(path).map(|found| {
            (
                found.entry.primary,
                found
                    .entry
                    .readers
                    .iter()
                    .map(|reader| reader.host)
                    .collect::<Vec<_>>(),
            )
        })
    };

    assert_eq!(
        hooks("outer/extra.json"),
        Some((Some("claude-code"), vec!["cursor"]))
    );
    assert_eq!(
        hooks("outer/hooks/hooks.json"),
        Some((Some("claude-code"), vec![]))
    );
    assert_eq!(
        hooks("outer/nested/codex.json"),
        Some((Some("codex"), vec![]))
    );
    assert_eq!(hooks("outer/nested/hooks/hooks.json"), None);
    assert_eq!(hooks("unrelated.json"), None);
}

#[test]
fn cursor_marketplace_sources_stay_below_the_index_and_prefix() {
    let market = r#"{
            "metadata":{"pluginRoot":"./packages"},
            "plugins":[
                {"source":"review"},
                {"source":{"path":"./lint"}},
                {"source":{"path":"../outside"}},
                {"source":"https://example.test/repo"}
            ]
        }"#;
    let discovery = Discovery::new(
        [("nested/.cursor-plugin/marketplace.json", Some(market))],
        None,
    );
    assert_eq!(
        discovery
            .classify("nested/packages/review/rules/format.mdc")
            .unwrap()
            .entry
            .kind,
        FileKind::CursorRule
    );
    assert_eq!(
        discovery
            .classify("nested/packages/lint/agents/check.markdown")
            .unwrap()
            .entry
            .kind,
        FileKind::CursorAgent
    );
    assert!(
        discovery
            .classify("nested/outside/hooks/hooks.json")
            .is_none()
    );
}

#[test]
fn compiler_source_manifests_cannot_enable_package_discovery() {
    let files = [("plugins/example/plugin.yaml", Some("name: example"))];
    let root = "plugins/example";
    let discovery = Discovery::new(files, None);

    assert_eq!(
        discovery.plugin_root("claude-code", &format!("{root}/agents/check.md")),
        None
    );
    assert!(
        discovery
            .classify(&format!("{root}/hooks/hooks.json"))
            .is_none()
    );
    let plural = discovery
        .classify("module/.opencode/agents/check.md")
        .unwrap();
    assert!(plural.automatic);
    assert_eq!(plural.entry.kind, FileKind::OpencodeAgent);
}

#[test]
fn kinds_have_kebab_case_report_names() {
    assert_eq!(FileKind::AgentsOverride.as_str(), "agents-override");
    assert_eq!(FileKind::Prompt.as_str(), "prompt");
}

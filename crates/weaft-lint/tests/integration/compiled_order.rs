//! Order of the findings returned for compiler output, which nothing sorts afterwards.

#![allow(clippy::unwrap_used)]

use weaft_lint::{CompiledFile, CompilerInput, lint_compiled};

fn file(path: &str, contents: &str) -> CompiledFile {
    CompiledFile {
        path: path.to_owned(),
        contents: Some(contents.to_owned()),
    }
}

#[test]
fn compiled_findings_follow_rule_family_order_not_path_order() {
    let findings = lint_compiled(CompilerInput {
        host: "claude-code",
        profiles: &["portable", "authoring"],
        files: vec![
            file(
                "agents/review.md",
                "---\nname: other\ndescription: Reviews.\ntools: Bash\nmemory: nowhere\nbogus: 1\n---\nUse the Edit tool. [gone](gone.md)\n",
            ),
            file(
                "skills/s/SKILL.md",
                "---\nname: Bad Name\ndescription: Checks.\nbogus: 1\n---\n[gone](gone.md)\n",
            ),
            file(
                ".claude/settings.json",
                r#"{"hooks": {"Bogus": [], "PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "echo $CLAUDE_PLUGIN_ROOT"}]}]}}"#,
            ),
            file(
                "plugins/caller/.claude-plugin/plugin.json",
                r#"{"name": "caller", "version": "1.0.0", "description": "Calls."}"#,
            ),
            file(
                "plugins/caller/agents/dispatch.md",
                "---\nname: dispatch\ndescription: Dispatches.\ntools: [Read, 'Agent(audit:check)']\n---\nBody.\n",
            ),
        ],
        assets: Default::default(),
        marketplace: None,
        plugins: [("audit".to_owned(), Some(true))].into(),
    });
    let order: Vec<_> = findings
        .iter()
        .map(|finding| (finding.rule().code(), finding.path.as_str(), finding.line))
        .collect();
    assert_eq!(
        order,
        [
            // schema
            ("WLS008", "agents/review.md", Some(5)),
            // host keys
            ("WLC008", "agents/review.md", Some(6)),
            ("WLC008", "skills/s/SKILL.md", Some(4)),
            // portable
            ("WLA001", "skills/s/SKILL.md", Some(4)),
            ("WLA003", "skills/s/SKILL.md", Some(2)),
            ("WLA004", "skills/s/SKILL.md", Some(2)),
            // content
            ("WLX006", "agents/review.md", Some(8)),
            ("WLS012", "agents/review.md", Some(2)),
            ("WLG002", "agents/review.md", None),
            ("WLC014", "agents/review.md", Some(4)),
            ("WLC013", "agents/review.md", Some(8)),
            ("WLX006", "skills/s/SKILL.md", Some(6)),
            ("WLG002", "plugins/caller/agents/dispatch.md", None),
            // hooks
            ("WLH001", ".claude/settings.json", None),
            // plugins
            ("WLP016", "plugins/caller/agents/dispatch.md", Some(4)),
        ]
    );
}

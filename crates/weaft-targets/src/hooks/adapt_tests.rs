use crate::hooks::test_support::*;
use crate::hooks::*;
use std::path::Path;
use weaft_hosts::capability;

#[test]
fn antigravity_adapted_patch_is_gated_until_package_evidence() {
    let src = MZ_KNOWLEDGE.replace(
        r#""type": "command""#,
        r#""type": "command", "targets": {"antigravity": {"adapt": true}}"#,
    );
    let errors = errors("antigravity", Some("knowledge"), &src);
    assert_eq!(errors.len(), 3);
    assert!(
        errors
            .iter()
            .all(|error| error.reason.contains("pinned host evidence"))
    );
    let caps = capability::by_id("antigravity").unwrap();
    let ctx = HookContext {
        host: caps.id,
        plugin: Some("knowledge"),
        source_path: Path::new(SRC),
    };
    let output = translate_candidate(&doc(&src), caps.hook_dialect.unwrap(), &ctx)
        .unwrap()
        .output
        .unwrap();
    let native: serde_json::Value = serde_json::from_str(&output.to_json()).unwrap();
    let patch = native["knowledge"]["PostToolUse"].as_array().unwrap();
    assert_eq!(patch.len(), 2);
    assert_eq!(patch[0]["matcher"], "write_file");
    assert_eq!(patch[1]["matcher"], "edit_file");
    assert_eq!(patch[1]["hooks"][0]["timeout"], 601);
}

fn candidate(src: &str) -> Result<HookTranslation, Vec<HookTranslationError>> {
    let caps = capability::by_id("codex").unwrap();
    let ctx = HookContext {
        host: caps.id,
        plugin: Some("knowledge"),
        source_path: Path::new(SRC),
    };
    translate_candidate(&doc(src), caps.hook_dialect.unwrap(), &ctx)
}

#[test]
fn candidate_coalesces_edit_and_write_and_preserves_claude_controls() {
    let src = MZ_KNOWLEDGE.replace(
        r#""type": "command""#,
        r#""type": "command", "timeout": 15, "targets": {"codex": {"adapt": true}}"#,
    );
    let output = candidate(&src).unwrap().output.unwrap();
    assert_eq!(
        ok("codex", Some("knowledge"), &src).output.as_ref(),
        Some(&output)
    );
    assert!(output.needs_adapter());
    assert_eq!(
        output.adapter_scripts(),
        [
            "scripts/frontmatter-normalize.sh",
            "scripts/vault-context.sh",
        ]
    );
    let native: serde_json::Value = serde_json::from_str(&output.to_json()).unwrap();
    let patch = native["hooks"]["PostToolUse"].as_array().unwrap();
    assert_eq!(patch.len(), 1);
    assert_eq!(patch[0]["matcher"], "apply_patch");
    assert_eq!(patch[0]["hooks"][0]["timeout"], 16);
    assert_eq!(
        patch[0]["hooks"][0]["command"],
        r#"python3 "${CLAUDE_PLUGIN_ROOT}/scripts/weaft-adapter.py" codex 'PostToolUse' 'Edit|Write' 'scripts/frontmatter-normalize.sh' 15"#
    );
    let claude = ok("claude-code", Some("knowledge"), &src).output.unwrap();
    assert!(!claude.needs_adapter());
    assert!(claude.to_json().contains("Write(//**/*.md)"));
    assert!(!claude.to_json().contains("adapt"));
}

#[test]
fn candidate_rejects_unsupported_events_and_shell_commands() {
    for (event, matcher, script, message) in [
        (
            "PostToolUse",
            "AskUserQuestion",
            "ok.sh",
            "no candidate adapter",
        ),
        ("Stop", "", "ok.sh", "no candidate adapter"),
        ("SessionEnd", "", "ok.sh", "no candidate adapter"),
        (
            "PostToolUse",
            "Edit",
            "../escape.sh",
            "direct plugin script",
        ),
        (
            "PostToolUse",
            "Edit",
            "ok.sh; other.sh",
            "direct plugin script",
        ),
    ] {
        let doc = serde_json::json!({"hooks": {event: [{
            "matcher": matcher,
            "hooks": [{
                "type": "command",
                "command": format!(r#""${{CLAUDE_PLUGIN_ROOT}}"/scripts/{script}"#),
                "timeout": 10,
                "targets": {"codex": {"adapt": true}},
            }]
        }]}});
        let errors = candidate(&doc.to_string()).unwrap_err();
        assert!(errors[0].reason.contains(message), "{}", errors[0]);
    }
}

#[test]
fn candidate_rejects_conflicting_patch_timeouts() {
    let src = MZ_KNOWLEDGE
        .replacen(
            r#""type": "command""#,
            r#""type": "command", "timeout": 1, "targets": {"codex": {"adapt": true}}"#,
            1,
        )
        .replace(
            r#""type": "command"
"#,
            r#""type": "command", "targets": {"codex": {"adapt": true}}"#,
        );
    let errors = candidate(&src).unwrap_err();
    assert_eq!(
        errors[0].reason,
        "overlapping adapter registrations for PostToolUse and \"scripts/frontmatter-normalize.sh\" differ in matcher or timeout"
    );
}

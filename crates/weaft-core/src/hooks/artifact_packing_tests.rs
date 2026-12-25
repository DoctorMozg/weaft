//! Packing a hook document into an artifact and back.

use super::fixtures::*;
use super::*;
use crate::ir::Artifact;
use crate::test_support::Tree;
use weaft_hosts::kind::ArtifactKind;

const RICH: &str = r#"{
        "zeta": {"b": 1, "a": [2.50, -0, 1e3]},
        "description": "Ünïcode \"quoted\"",
        "hooks": {
            "Stop": [
                {"hooks": [{"type": "command", "command": "\"${CLAUDE_PLUGIN_ROOT}\"/s.sh {{ x }}", "timeout": 10}], "note": {"y": null, "x": true}},
                {"hooks": [{"type": "command", "command": "\"${CLAUDE_PLUGIN_ROOT}\"/s.sh {{ x }}", "timeout": 10}], "note": {"y": null, "x": true}}
            ],
            "PreToolUse": [
                {"matcher": "Write|Edit", "hooks": [
                    {"type": "mcp_tool", "server": "s", "tool": "t", "input": {"z": [1, {"k": "v"}], "a": 0.10}},
                    {"command": "y.sh", "type": "command", "targets": {
                        "codex": {"replace": {"event": "PreToolUse", "matcher": "apply_patch", "handler": {"type": "command", "command": "n.sh", "timeout": 30}}},
                        "antigravity": {"drop": true},
                        "claude-code": {"event": "PreToolUse"}
                    }}
                ]}
            ]
        }
    }"#;

fn load_hook_artifact(tag: &str, src: &str) -> (Tree, Artifact) {
    let tree = Tree::new(tag, "");
    tree.file("hooks/hooks.json", src);
    let project = tree.load().unwrap();
    let hook = project
        .artifacts
        .iter()
        .find(|a| a.kind == ArtifactKind::Hook)
        .expect("hooks.json yields a Hook artifact")
        .clone();
    (tree, hook)
}

#[test]
fn from_artifact_reverses_the_packed_document_exactly() {
    let (_tree, artifact) = load_hook_artifact("hook-pack-rich", RICH);
    let unpacked = HookDocument::from_artifact(&artifact).expect("Hook artifact unpacks");
    let (parsed, _) = parse(RICH);
    assert_eq!(summary(&unpacked), summary(&parsed));
}

#[test]
fn from_artifact_round_trips_port_fixtures() {
    for (tag, src) in [
        ("hook-pack-memory", MZ_MEMORY),
        ("hook-pack-knowledge", MZ_KNOWLEDGE),
        ("hook-pack-handoff", MZ_HANDOFF),
    ] {
        let (_tree, artifact) = load_hook_artifact(tag, src);
        let unpacked = HookDocument::from_artifact(&artifact).unwrap();
        assert_eq!(summary(&unpacked), summary(&parse(src).0), "{tag}");
    }
}

/// Document extra before `hooks`, `description` after it; a group with `hooks`
/// before `matcher` and an extra member in between.
const INTERLEAVED: &str = r#"{
        "zeta": 1,
        "hooks": {"PreToolUse": [
            {"hooks": [{"type": "command", "command": "a.sh"}], "note": "n", "matcher": "Bash"}
        ]},
        "description": "d"
    }"#;

#[test]
fn from_artifact_keeps_document_and_group_member_order() {
    let (_tree, artifact) = load_hook_artifact("hook-pack-order", INTERLEAVED);
    let (parsed, _) = parse(INTERLEAVED);
    assert_eq!(HookDocument::from_artifact(&artifact), Some(parsed));
}

// Guards the test above: IR equality must see a member-order change.
#[test]
fn document_equality_covers_member_order() {
    let (interleaved, _) = parse(INTERLEAVED);
    let (document_only, _) = parse(
        r#"{"description": "d", "zeta": 1, "hooks": {"PreToolUse": [
                {"hooks": [{"type": "command", "command": "a.sh"}], "note": "n", "matcher": "Bash"}
            ]}}"#,
    );
    assert_eq!(summary(&interleaved), summary(&document_only));
    assert_ne!(interleaved, document_only);
    let (group_only, _) = parse(
        r#"{"zeta": 1, "hooks": {"PreToolUse": [
                {"matcher": "Bash", "hooks": [{"type": "command", "command": "a.sh"}], "note": "n"}
            ]}, "description": "d"}"#,
    );
    assert_eq!(summary(&interleaved), summary(&group_only));
    assert_ne!(interleaved, group_only);
}

#[test]
fn from_artifact_is_none_for_other_kinds() {
    let tree = Tree::new("hook-pack-other", "settings: {a: 1}\n");
    tree.prose("skills/a.md");
    let project = tree.load().unwrap();
    assert!(!project.artifacts.is_empty());
    for artifact in &project.artifacts {
        assert!(
            HookDocument::from_artifact(artifact).is_none(),
            "{:?}",
            artifact.kind
        );
    }
}

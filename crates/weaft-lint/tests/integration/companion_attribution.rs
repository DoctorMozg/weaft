//! Emitted hook and skill diagnostics keep primary and related provenance distinct.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support::Project;

use serde_json::{Value, json};

use weaft_hosts::sourcemap::fnv1a64_hex;

const SETTINGS: &str = ".claude/settings.json";

const SIDECAR: &str = "out/.weaft/claude-code.sourcemap.json";

const SKILL: &str = "skills/review/SKILL.md";

const AUTHORED_SKILL: &str = "skills/authored/SKILL.md";

const EXEC: &str = "skills/review/scripts/check";

#[cfg(unix)]
const NON_EXEC: &str = "skills/review/helpers/check";

const MISSING: &str = "skills/review/helpers/launch";

const SCRIPT: &str = "#!/bin/sh\nexit 0\n";

fn file(tree: &Project, member: &str, body: &str) {
    tree.file(&format!("out/claude-code/{member}"), body);
}

fn fixture() -> Project {
    let tree = Project::new();
    tree.git_dir("out/claude-code");
    file(
        &tree,
        SKILL,
        "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n",
    );
    tree
}

fn mapped(member: &str, artifact: &str, kind: &str, origin: &str, body: &str) -> Value {
    json!({
        "path": member,
        "fnv1a64": fnv1a64_hex(body.as_bytes()),
        "sources": [{"artifact": artifact, "kind": kind, "source_path": origin}],
    })
}

fn map(tree: &Project, files: &[Value]) {
    tree.file(SIDECAR, json!({"version": 1, "files": files}).to_string());
}

fn hooks(tree: &Project, member: &str) -> String {
    let settings = json!({
        "hooks": {"PreToolUse": [{
            "matcher": "Bash",
            "hooks": [{"type": "command", "shell": "bash", "command": format!("\"${{CLAUDE_PROJECT_DIR}}/{member}\"")}]
        }]}
    }).to_string();
    file(tree, SETTINGS, &settings);
    settings
}

fn scan(tree: &Project, format: &str, sidecar: bool) -> String {
    let mut command = tree.cmd();
    command.args([
        "--root",
        ".",
        "--profile",
        "authoring",
        "--format",
        format,
        "--emitted",
        "claude-code",
        "out/claude-code",
    ]);
    if sidecar {
        command.args(["--sourcemap", SIDECAR]);
    }
    let result = command.assert().success();
    String::from_utf8(result.get_output().stdout.clone()).unwrap()
}

fn findings(tree: &Project, rule: &str, sidecar: bool) -> Vec<Value> {
    let result = scan(tree, "json", sidecar);
    let parsed: Value = serde_json::from_str(&result).unwrap();
    parsed["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|finding| finding["rule"] == rule)
        .cloned()
        .collect()
}

#[cfg(unix)]
fn mode(tree: &Project, member: &str, mode: u32) {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    let path = tree.path().join("out/claude-code").join(member);
    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        mode
    );
}

#[test]
fn directly_invoked_executable_companion_has_no_emitted_hook_warning() {
    let tree = fixture();
    hooks(&tree, EXEC);
    file(&tree, EXEC, SCRIPT);
    #[cfg(unix)]
    mode(&tree, EXEC, 0o755);
    let parsed: Value = serde_json::from_str(&scan(&tree, "json", false)).unwrap();
    assert!(
        parsed["files_checked"]
            .as_array()
            .unwrap()
            .contains(&json!({"path": SETTINGS, "kind": "host-settings"})),
        "{parsed}"
    );
    assert!(findings(&tree, "WLH002", false).is_empty());
}

#[cfg(unix)]
#[test]
fn non_executable_hook_keeps_settings_origin_and_related_companion_locations() {
    let tree = fixture();
    let settings = hooks(&tree, NON_EXEC);
    file(&tree, NON_EXEC, SCRIPT);
    mode(&tree, NON_EXEC, 0o644);
    let authored = "skills/authored/helpers/check";
    map(
        &tree,
        &[
            mapped(SETTINGS, "settings", "settings", "weaft.yaml", &settings),
            mapped(NON_EXEC, "review", "companion", authored, SCRIPT),
        ],
    );

    let result = findings(&tree, "WLH002", true);
    let [finding] = result.as_slice() else {
        panic!("expected one execute-bit finding: {result:?}")
    };
    assert_eq!(finding["path"], SETTINGS);
    assert_eq!(
        finding["sources"],
        json!([{"artifact": "settings", "source_path": "weaft.yaml"}])
    );
    assert!(
        finding["message"]
            .as_str()
            .unwrap()
            .contains("has no Unix execute bit"),
        "{finding}"
    );
    assert!(
        !finding["message"].as_str().unwrap().contains(authored),
        "{finding}"
    );
    assert_json_v1_finding_fields(finding);
    for path in [NON_EXEC, authored] {
        assert!(
            finding["help"].as_str().unwrap().contains(path),
            "{finding}"
        );
    }
    let text = scan(&tree, "text", true);
    assert!(
        text.lines()
            .any(|line| line.contains("--> .claude/settings.json")
                && line.contains("from weaft.yaml")
                && !line.contains(authored)),
        "{text}"
    );
    assert!(
        text.lines().any(|line| !line.contains("WLH002")
            && line.contains(NON_EXEC)
            && line.contains(authored)),
        "{text}"
    );
}

#[cfg(unix)]
fn assert_json_v1_finding_fields(finding: &Value) {
    assert_eq!(
        finding
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<std::collections::BTreeSet<_>>(),
        [
            "rule", "name", "severity", "path", "message", "help", "host", "sources", "line",
            "column"
        ]
        .into_iter()
        .filter(|key| !matches!(*key, "line" | "column") || finding.get(key).is_some())
        .collect(),
        "{finding}"
    );
}

#[cfg(unix)]
#[test]
fn related_companion_stays_explicit_without_a_matching_sidecar_hash() {
    let tree = fixture();
    let settings = hooks(&tree, NON_EXEC);
    let authored = "skills/authored/helpers/check";
    map(
        &tree,
        &[
            mapped(SETTINGS, "settings", "settings", "weaft.yaml", &settings),
            mapped(NON_EXEC, "review", "companion", authored, SCRIPT),
        ],
    );
    file(&tree, NON_EXEC, "#!/bin/sh\nexit 1\n");
    mode(&tree, NON_EXEC, 0o644);
    for sidecar in [false, true] {
        let result = findings(&tree, "WLH002", sidecar);
        let [finding] = result.as_slice() else {
            panic!("{result:?}")
        };
        let help = finding["help"].as_str().unwrap();
        assert!(
            help.contains(NON_EXEC) && !help.contains(authored),
            "{finding}"
        );
        let text = scan(&tree, "text", sidecar);
        assert!(
            text.lines()
                .any(|line| !line.contains("WLH002") && line.contains(NON_EXEC)),
            "{text}"
        );
    }
}

#[test]
fn missing_script_finding_has_settings_origin_without_a_related_file() {
    let tree = fixture();
    let settings = hooks(&tree, MISSING);
    let authored_missing = "skills/authored/helpers/launch";
    map(
        &tree,
        &[
            mapped(SETTINGS, "settings", "settings", "weaft.yaml", &settings),
            mapped(MISSING, "review", "companion", authored_missing, SCRIPT),
        ],
    );

    let result = findings(&tree, "WLH002", true);
    let [finding] = result.as_slice() else {
        panic!("expected one missing-script finding: {result:?}")
    };
    assert_eq!(finding["path"], SETTINGS);
    assert_eq!(
        finding["sources"],
        json!([{"artifact": "settings", "source_path": "weaft.yaml"}])
    );
    let message = finding["message"].as_str().unwrap();
    assert!(
        message.contains(MISSING) && message.ends_with(" is missing"),
        "{finding}"
    );
    let help = finding["help"].as_str().unwrap_or_default();
    assert!(
        !help.contains(MISSING) && !help.contains(authored_missing),
        "{finding}"
    );
    let text = scan(&tree, "text", true);
    assert!(
        !text.lines().any(|line| !line.contains("WLH002")
            && (line.contains(MISSING) || line.contains(authored_missing))),
        "{text}"
    );
}

#[test]
fn prose_findings_map_each_companion_and_keep_parent_skill_provenance() {
    let tree = fixture();
    let parent = format!(
        "---\nname: review\ndescription: Reviews files.\n---\n{}",
        "Review one file.\n".repeat(501)
    );
    let phase = "skills/review/phases/long.md";
    let authored_phase = "skills/authored/phases/long.md";
    let phase_body = "Review one file.\n".repeat(401);
    let reference = "skills/review/references/long.md";
    let authored_reference = "skills/authored/references/long.md";
    let ref_body = "Review one file.\n".repeat(101);
    for (member, body) in [
        (SKILL, &parent),
        (phase, &phase_body),
        (reference, &ref_body),
    ] {
        file(&tree, member, body);
    }
    map(
        &tree,
        &[
            mapped(SKILL, "review", "skill", AUTHORED_SKILL, &parent),
            mapped(phase, "review", "companion", authored_phase, &phase_body),
            mapped(
                reference,
                "review",
                "companion",
                authored_reference,
                &ref_body,
            ),
        ],
    );

    let result = findings(&tree, "WLG005", true);
    for (reason, member, authored) in [
        ("Keep the skill", SKILL, AUTHORED_SKILL),
        ("400 lines", phase, authored_phase),
        ("needs a contents list", reference, authored_reference),
        ("is unreferenced", reference, authored_reference),
    ] {
        let finding = result
            .iter()
            .find(|finding| finding["message"].as_str().unwrap().contains(reason))
            .unwrap_or_else(|| panic!("missing {reason}: {result:?}"));
        assert_eq!(finding["path"], member, "{finding}");
        assert_eq!(
            finding["sources"],
            json!([{"artifact": "review", "source_path": authored}]),
            "{finding}"
        );
    }
}

#[cfg(unix)]
#[test]
fn companion_sourcemap_matches_the_literal_unix_filename() {
    let tree = fixture();
    let member = "skills/review/references/team\\guide.md";
    let authored = "skills/authored/references/team\\guide.md";
    let original = "Reference.\n";
    file(&tree, member, original);
    map(
        &tree,
        &[mapped(member, "review", "companion", authored, original)],
    );

    let expected = json!([{"artifact": "review", "source_path": authored}]);
    let matched = findings(&tree, "WLG005", true);
    assert_eq!(matched.len(), 1, "{matched:?}");
    assert_eq!(matched[0]["path"], member);
    assert_eq!(matched[0]["sources"], expected);

    file(&tree, member, "Hand edited.\n");
    let stale = findings(&tree, "WLG005", true);
    assert_eq!(stale.len(), 1, "{stale:?}");
    assert_eq!(stale[0]["path"], member);
    assert!(stale[0].get("sources").is_none(), "{stale:?}");
}

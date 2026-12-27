use super::*;
use crate::support::shared_resources::zip_members;
use serde_json::Value;

const SOURCE: &str = "plugins/checks/workflows/check.workflow.js";
const SCRIPT: &str = "export const meta = { name: 'check', description: '{{ literal }}' };\r\n";

#[test]
fn workflow_only_plugin_has_a_claude_package_and_index() {
    let helper = "plugins/checks/tools/check.sh";
    let fx = Fixture::new("workflow-package", &["claude-code"])
        .plugin_yaml(
            "checks",
            "description: Checks files.\nversion: 1.0.0\nauthor: {name: Fixture}\npackage_files:\n  - path: tools/check.sh\n    targets: [claude-code]\n    executable: true\n",
        )
        .file(helper, "#!/bin/sh\ntrue\n")
        .file(SOURCE, SCRIPT)
        .file("plugins/checks/workflows/nested/check.js", SCRIPT)
        .file("plugins/checks/workflows/check.ts", SCRIPT)
        .file("plugins/checks/workflows/.hidden.js", SCRIPT);

    fx.cmd("build")
        .assert()
        .success()
        .stderr(predicate::str::contains("WLP021").not());
    let dir = fx.out().join("claude-code");
    let files = tree(&dir);
    assert_eq!(files[SOURCE], SCRIPT.as_bytes());
    assert_eq!(files[helper], b"#!/bin/sh\ntrue\n");
    assert_eq!(files.len(), 4, "unexpected files: {:?}", files.keys());

    let manifest: Value =
        serde_json::from_slice(&files["plugins/checks/.claude-plugin/plugin.json"]).unwrap();
    assert_eq!(manifest["name"], "checks");
    assert!(manifest.get("workflows").is_none());
    let index: Value = serde_json::from_slice(&files[".claude-plugin/marketplace.json"]).unwrap();
    assert_eq!(index["plugins"].as_array().unwrap().len(), 1);
    assert_eq!(index["plugins"][0]["name"], "checks");
    assert_eq!(index["plugins"][0]["source"], "./plugins/checks");

    fx.cmd("build")
        .args(["--zip", "--target", "claude-code"])
        .assert()
        .success();
    let members = zip_members(&fx.out().join("claude-code.zip"));
    assert_eq!(members.len(), files.len());
    for (path, member) in members {
        assert_eq!(member.payload.as_bytes(), files[&path], "{path}");
        assert_eq!(member.mode, if path == helper { 0o755 } else { 0o644 });
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join(&path)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, member.mode, "{path}");
        }
    }
}

#[test]
fn unsupported_hosts_report_workflows_without_a_package_anchor() {
    let hosts = [
        "codex",
        "cursor",
        "opencode",
        "agents-md",
        "antigravity",
        "pi",
    ];
    let fx = Fixture::new("workflow-skips", &hosts)
        .plugin("checks")
        .file(SOURCE, SCRIPT);

    for sub in ["build", "lint"] {
        let out = fx.cmd(sub).output().unwrap();
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(out.status.success(), "{sub}: {stderr}");
        for host in hosts {
            let expected = format!("plugin `checks`: `{host}` skips `workflows/check.workflow.js`");
            assert_eq!(
                stderr
                    .lines()
                    .filter(|line| line.contains("WLP022") && line.contains(&expected))
                    .count(),
                1,
                "{sub}: {stderr}"
            );
        }
    }
    for host in hosts {
        assert!(!fx.out().join(host).join("plugins/checks").exists());
        let expected = format!("plugin `checks`: `{host}` skips `workflows/check.workflow.js`");
        fx.cmd("build")
            .args(["--zip", "--target", host])
            .assert()
            .success()
            .stderr(predicate::str::contains("WLP022"))
            .stderr(predicate::str::contains(expected));
        assert!(zip_members(&fx.out().join(format!("{host}.zip"))).is_empty());
    }
}

#[test]
fn claude_package_shape_notices_follow_emitted_commands_and_workflows() {
    let fx = Fixture::new("shape-notice", &["claude-code", "codex"])
        .plugin("checks")
        .file(SOURCE, SCRIPT)
        .file("plugins/checks/commands/check.md", "Review the patch.\n")
        .file("plugins/checks/commands/scan.md", "Summarize the change.\n")
        .skill("ordinary", "read", "Read the files.\n")
        .file(
            "plugins/ordinary/commands/disabled.md",
            "---\nwhen: 'false'\n---\nNever emit this.\n",
        );
    for sub in ["build", "preview", "lint"] {
        let mut command = fx.cmd(sub);
        if sub != "lint" {
            command.args(["--target", "claude-code"]);
        }
        let result = command.output().unwrap();
        let stderr = String::from_utf8(result.stderr).unwrap();
        assert!(result.status.success(), "{sub}: {stderr}");
        let notices: Vec<_> = stderr
            .lines()
            .filter(|line| line.contains("WLP008"))
            .collect();
        assert_eq!(notices.len(), 2, "{sub}: {stderr}");
        assert!(
            notices
                .iter()
                .all(|line| line.contains("`checks`") && line.contains("`claude-code`")),
            "{sub}: {stderr}"
        );
        assert!(
            notices.iter().any(|line| line.contains("slash commands")),
            "{sub}: {stderr}"
        );
        assert!(
            notices.iter().any(|line| line.contains("workflows")),
            "{sub}: {stderr}"
        );
    }
    fx.cmd("build")
        .args(["--zip", "--target", "claude-code"])
        .assert()
        .success()
        .stderr(predicate::str::contains("WLP008"));
    for args in [
        &["--target", "claude-code", "--plugin", "ordinary"][..],
        &["--target", "codex"][..],
    ] {
        fx.cmd("build")
            .args(args)
            .assert()
            .success()
            .stderr(predicate::str::contains("WLP008").not());
    }

    let fx = fx.manifest_extra("lint:\n  rules:\n    WLP008: off\n");
    fx.cmd("lint")
        .assert()
        .success()
        .stderr(predicate::str::contains("WLP008").not());
}

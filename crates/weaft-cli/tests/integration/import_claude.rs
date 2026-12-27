use crate::support::{Scratch, weaft};
use predicates::prelude::*;
use serde_json::Value;
use std::fs;

const MANIFEST: &str = r#"{
  "name": "fixture", "version": "1.0.0", "description": "Fixture plugin.",
  "author": {"name":"Example"}, "skills":["./extra/skills/review"]
}"#;

fn write_import_case(inputs: &Scratch) {
    inputs.write(".claude-plugin/plugin.json", MANIFEST);
    inputs.write("extra/skills/review/SKILL.md",
        "---\nname: review\ndescription: Review code.\ndisable-model-invocation: true\n---\n{{ raw }} [Read](./details.md)\n");
    inputs.write(
        "extra/skills/review/details.md",
        "---\r\nupstream: yaml\r\n---\r\n{{ raw }}\r\n",
    );
    inputs.write(
        "other/not-selected/SKILL.md",
        "---\nname: ignored\ndescription: Unselected.\n---\nNo.\n",
    );
    inputs.write("package.json", r#"{"name":"fixture"}"#);
    inputs.write("extra/skills/review/scripts/data.sh", "literal data\n");
}

#[test]
fn imports_selected_skills_with_literal_markdown_and_root_files() {
    let inputs = Scratch::new();
    let output = Scratch::new();
    write_import_case(&inputs);
    let source = output.join("source");
    let report = weaft()
        .arg("import-claude")
        .arg(&inputs)
        .arg("--out")
        .arg(&source)
        .args(["--target", "codex"])
        .assert()
        .success();
    let report: Value = serde_json::from_slice(&report.get_output().stdout).unwrap();
    let entries = report["entries"].as_array().unwrap();
    assert!(
        entries
            .iter()
            .any(|row| row["source"] == "other/not-selected/SKILL.md"
                && row["component"] == "omitted")
    );
    let dest = output.join("compiled");
    weaft()
        .args(["build", "--target", "claude-code", "--manifest-path"])
        .arg(&source)
        .arg("--out")
        .arg(&dest)
        .assert()
        .success();
    let plugin = dest.join("claude-code/plugins/fixture");
    let body = fs::read_to_string(plugin.join("skills/review/SKILL.md")).unwrap();
    assert!(body.contains("{{ raw }} [Read](./details.md)"));
    assert!(body.contains("disable-model-invocation: true"));
    assert_eq!(
        fs::read(plugin.join("skills/review/details.md")).unwrap(),
        b"---\r\nupstream: yaml\r\n---\r\n{{ raw }}\r\n"
    );
    assert!(plugin.join("package.json").is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file = fs::metadata(plugin.join("skills/review/scripts/data.sh")).unwrap();
        assert_eq!(file.permissions().mode() & 0o777, 0o644);
    }
    weaft()
        .args([
            "build",
            "--strict-migration",
            "--target",
            "codex",
            "--manifest-path",
        ])
        .arg(&source)
        .arg("--out")
        .arg(&dest)
        .assert()
        .failure()
        .stderr(predicate::str::contains("WLC019"));
}

#[test]
fn omits_literal_credentials_and_reports_only_field_paths() {
    let inputs = Scratch::new();
    inputs.write(".claude-plugin/plugin.json", r#"{"name":"fixture","userConfig":{"api_token":{"type":"string","sensitive":true,"default":"fixture-sensitive-value","title":"Token","description":"Token"}}}"#);
    inputs.write(".mcp.json", r#"{"blocked":{"url":"https://example.invalid","headers":{"Authorization":"fixture-sensitive-value"}},"allowed":{"url":"https://example.invalid","headers":{"Authorization":"Bearer ${TOKEN}"}}}"#);
    let output = Scratch::new();
    let source = output.join("source");
    let report = weaft()
        .arg("import-claude")
        .arg(&inputs)
        .arg("--out")
        .arg(&source)
        .assert()
        .success();
    let stdout = &report.get_output().stdout;
    let text = std::str::from_utf8(stdout).unwrap();
    assert!(text.contains("mcpServers.blocked.headers.Authorization"));
    assert!(text.contains("userConfig.api_token.default"));
    assert!(!text.contains("fixture-sensitive-value"));
    let plugin = fs::read_to_string(source.join("plugins/fixture/plugin.yaml")).unwrap();
    assert!(!plugin.contains("fixture-sensitive-value"));
    assert!(plugin.contains("Bearer ${TOKEN}"));
}

#[test]
fn refuses_a_nonempty_destination_without_changing_it() {
    let inputs = Scratch::new();
    let output = Scratch::new();
    output.write("keep.txt", "existing output");
    weaft()
        .arg("import-claude")
        .arg(&inputs)
        .arg("--out")
        .arg(&output)
        .assert()
        .failure()
        .stderr(predicate::str::contains("new or empty"));
    assert_eq!(
        fs::read(output.join("keep.txt")).unwrap(),
        b"existing output"
    );
}

#[test]
fn retains_native_hook_helpers_and_reports_unsupported_registrations() {
    let inputs = Scratch::new();
    inputs.write(
        ".claude-plugin/plugin.json",
        r#"{"name":"fixture","hooks":["./hooks/modules.json"]}"#,
    );
    inputs.write(
        "hooks/hooks.json",
        r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"true","powershell":"foreign hook"}]}]}}"#,
    );
    inputs.write("hooks/modules.json", r#"{"hooks":{},"modules":[]}"#);
    inputs.write("hooks/entry.cmd", "rem inert fixture\n");
    let output = Scratch::new();
    let source = output.join("source");
    weaft()
        .arg("import-claude")
        .arg(&inputs)
        .arg("--out")
        .arg(&source)
        .assert()
        .success()
        .stdout(
            predicate::str::contains("hooks.modules")
                .and(predicate::str::contains("Copilot-specific powershell")),
        );
    let compiled = output.join("compiled");
    weaft()
        .args(["build", "--manifest-path"])
        .arg(&source)
        .arg("--out")
        .arg(&compiled)
        .assert()
        .success();
    let package = compiled.join("claude-code/plugins/fixture");
    assert!(package.join("hooks/entry.cmd").is_file());
    assert!(!package.join("hooks/modules.json").exists());
    let hook = fs::read_to_string(package.join("hooks/hooks.json")).unwrap();
    assert!(!hook.contains("powershell"));
}

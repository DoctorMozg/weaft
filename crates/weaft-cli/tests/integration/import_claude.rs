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
        r#"{"name":"fixture","hooks":["./hooks/empty.json","./hooks/modules.json"],"types":"./hooks/band/types.d.ts"}"#,
    );
    inputs.write(
        "hooks/hooks.json",
        r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"true","powershell":"foreign hook"}]}]}}"#,
    );
    inputs.write("hooks/empty.json", r#"{"hooks":{},"modules":[]}"#);
    let modules = r#"{"hooks":{},"modules":["./band/register.tsx"]}"#;
    inputs.write("hooks/modules.json", modules);
    inputs.write("hooks/band/register.tsx", "export function register() {}\n");
    inputs.write("hooks/band/types.d.ts", "export type Note = string\n");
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
    assert!(!package.join("hooks/empty.json").exists());
    assert_eq!(
        fs::read(package.join("hooks/modules.json")).unwrap(),
        modules.as_bytes()
    );
    assert!(package.join("hooks/band/register.tsx").is_file());
    assert!(package.join("hooks/band/types.d.ts").is_file());
    let manifest: Value =
        serde_json::from_slice(&fs::read(package.join(".claude-plugin/plugin.json")).unwrap())
            .unwrap();
    assert_eq!(
        manifest["hooks"],
        serde_json::json!(["./hooks/modules.json"])
    );
    assert_eq!(manifest["types"], "./hooks/band/types.d.ts");
    let hook = fs::read_to_string(package.join("hooks/hooks.json")).unwrap();
    assert!(!hook.contains("powershell"));
}

const README_ORIGINAL: &str = concat!(
    "# Review\r\n\r\n",
    "- [Réview](./extra/skills/review/SKILL.md#usage) ",
    "[`review`](<./%65xtra/skills/review/SKILL.md?raw=1#usage> \"details\")\r\n",
    "- [Review again](./extra/skills/review/SKILL.md#usage)\r\n",
);
const README_REWRITTEN: &str = concat!(
    "# Review\r\n\r\n",
    "- [Réview](./skills/review/SKILL.md#usage) ",
    "[`review`](<./skills/review/SKILL.md?raw=1#usage> \"details\")\r\n",
    "- [Review again](./skills/review/SKILL.md#usage)\r\n",
);
const README_UNTOUCHED: &str = concat!(
    "\r\n",
    "[Unselected](./other/not-selected/SKILL.md) ",
    "[External](https://example.invalid/extra/skills/review/SKILL.md)\r\n",
    "[Companion](./extra/skills/review/details.md)\r\n",
    "![Image](./extra/skills/review/SKILL.md)\r\n",
    "\\[Escape](./extra/skills/review/SKILL.md)\r\n",
    "`[Example](./extra/skills/review/SKILL.md)`\r\n",
    "Text <span title=\" >[Attribute](./extra/skills/review/SKILL.md)\">HTML</span>\r\n",
    "\r\n    [Indented](./extra/skills/review/SKILL.md)\r\n",
    "\r\n````markdown\r\n```\r\n[Fenced](./extra/skills/review/SKILL.md)\r\n````\r\n",
    "<!--\r\n[Comment](./extra/skills/review/SKILL.md)\r\n-->\r\n",
    "<pre>\r\n\r\n[Pre](./extra/skills/review/SKILL.md)\r\n</pre>\r\n",
    "{{ raw }} ./extra/skills/review/SKILL.md\r\n",
);

#[test]
fn rewrites_only_opted_in_readme_links_to_selected_skills() {
    let inputs = Scratch::new();
    let output = Scratch::new();
    write_import_case(&inputs);
    let readme = format!("{README_ORIGINAL}{README_UNTOUCHED}");
    inputs.write("README.md", &readme);
    inputs.write("extra/skills/review/README.md", README_ORIGINAL);
    for opt_in in [false, true] {
        let mode = if opt_in { "rewritten" } else { "default" };
        let source = output.join(format!("{mode}-source"));
        let mut import = weaft();
        import
            .arg("import-claude")
            .arg(&inputs)
            .arg("--out")
            .arg(&source);
        if opt_in {
            import.arg("--rewrite-readme-links");
        }
        let result = import.assert().success();
        let report: Value = serde_json::from_slice(&result.get_output().stdout).unwrap();
        assert_eq!(
            report["readme_link_rewrites"],
            if opt_in {
                serde_json::json!([
                    {"from": "./extra/skills/review/SKILL.md#usage", "to": "./skills/review/SKILL.md#usage"},
                    {"from": "./%65xtra/skills/review/SKILL.md?raw=1#usage", "to": "./skills/review/SKILL.md?raw=1#usage"},
                    {"from": "./extra/skills/review/SKILL.md#usage", "to": "./skills/review/SKILL.md#usage"}
                ])
            } else {
                Value::Null
            },
        );
        let compiled = output.join(format!("{mode}-compiled"));
        weaft()
            .args(["build", "--target", "claude-code", "--manifest-path"])
            .arg(&source)
            .arg("--out")
            .arg(&compiled)
            .assert()
            .success();
        let package = compiled.join("claude-code/plugins/fixture");
        let expected = if opt_in {
            format!("{README_REWRITTEN}{README_UNTOUCHED}")
        } else {
            readme.clone()
        };
        assert_eq!(
            fs::read(package.join("README.md")).unwrap(),
            expected.as_bytes()
        );
        assert!(package.join("skills/review/SKILL.md").is_file());
        assert_eq!(
            fs::read(package.join("skills/review/README.md")).unwrap(),
            README_ORIGINAL.as_bytes(),
        );
    }
    assert_eq!(
        fs::read(inputs.join("README.md")).unwrap(),
        readme.as_bytes()
    );
}

#[test]
fn rewrites_readme_link_to_the_selected_root_skill() {
    let inputs = Scratch::new();
    let output = Scratch::new();
    inputs.write(".claude-plugin/plugin.json", r#"{"name":"fixture"}"#);
    inputs.write(
        "SKILL.md",
        "---\nname: review\ndescription: Review.\n---\nReview.\n",
    );
    inputs.write("README.md", "[Review](SKILL.md)\n");
    let source = output.join("source");
    weaft()
        .arg("import-claude")
        .arg(&inputs)
        .arg("--out")
        .arg(&source)
        .arg("--rewrite-readme-links")
        .assert()
        .success();
    let package = source.join("plugins/fixture");
    assert_eq!(
        fs::read(package.join("README.md")).unwrap(),
        b"[Review](./skills/review/SKILL.md)\n",
    );
    assert!(package.join("skills/review/SKILL.md").is_file());
}

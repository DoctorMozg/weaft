use super::*;
use crate::support::weaft;

fn collection_agent(fields: &str) -> String {
    format!("---\nname: alpha\ndescription: Agent alpha.\n{fields}---\nA.\n")
}

#[test]
fn targets_prints_plugin_scope_column() {
    let output = weaft()
        .arg("targets")
        .output()
        .expect("run `weaft targets`");
    assert!(output.status.success(), "`weaft targets` failed");

    let stdout = String::from_utf8(output.stdout).expect("valid utf-8 stdout");
    let mut lines = stdout.lines();
    let _heading = lines
        .find(|l| l.starts_with("plugin-scope disposition"))
        .unwrap_or_else(|| panic!("missing plugin-scope table heading:\n{stdout}"));
    let header_line = lines
        .next()
        .unwrap_or_else(|| panic!("missing plugin-scope table header:\n{stdout}"));
    let headers: Vec<&str> = header_line.split_whitespace().collect();
    let opencode_col = headers
        .iter()
        .position(|&col| col == "opencode")
        .unwrap_or_else(|| {
            panic!("missing `opencode` column in header `{header_line}`:\n{stdout}")
        });

    let mut skill_cell = None;
    let mut subagent_cell = None;
    for row in lines {
        if row.trim().is_empty() {
            break;
        }
        let cols: Vec<&str> = row.split_whitespace().collect();
        if cols.len() <= opencode_col {
            continue;
        }
        match cols[0] {
            "skill" => skill_cell = Some(cols[opencode_col]),
            "subagent" => subagent_cell = Some(cols[opencode_col]),
            _ => {},
        }
    }

    assert_eq!(
        skill_cell,
        Some("inline"),
        "expected opencode skill cell to be `inline`:\n{stdout}"
    );
    assert_eq!(
        subagent_cell,
        Some("inline"),
        "expected opencode subagent cell to be `inline`:\n{stdout}"
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "checks the same warning across CLI surfaces and lint settings"
)]
fn readme_and_icon_placement_advisories_are_grouped_and_can_be_muted_only_in_lint() {
    let fixture = Fixture::new("package-root-advisories", &["cursor", "opencode", "codex"])
        .skill("alpha", "s", "Review changes.\n")
        .file("plugins/alpha/README.md", "# Raw {{ never_rendered }}\n")
        .file("plugins/alpha/icon.jpg", "test image")
        .file("plugins/alpha/docs/x.md", "Private notes.\n");

    let check = |log: &str, host: &str| {
        let lines: Vec<_> = log
            .lines()
            .filter(|line| {
                line.contains("plugin-files-skipped")
                    && line.contains(host)
                    && line.contains("alpha")
            })
            .collect();
        assert_eq!(lines.len(), 1, "{host}: {log}");
        let line = lines[0];
        assert!(
            line.starts_with("warning[") && line.contains("icon.jpg"),
            "{line}"
        );
        if host == "codex" {
            assert!(!line.contains("README.md"), "{line}");
        } else {
            assert!(
                line.find("README.md").unwrap() < line.find("icon.jpg").unwrap(),
                "{line}"
            );
        }
    };
    let first = fixture.cmd("lint").arg("--strict").assert().success();
    let log = String::from_utf8_lossy(&first.get_output().stderr);
    for host in ["cursor", "opencode", "codex"] {
        check(&log, host);
    }
    let rule = log
        .lines()
        .find_map(|line| {
            if line.contains("plugin-files-skipped") {
                line.strip_prefix("warning[")?.split_whitespace().next()
            } else {
                None
            }
        })
        .expect("registered plugin-files-skipped rule");
    let fixture = fixture.manifest_extra(&format!("lint:\n  rules:\n    {rule}: off\n"));
    let muted = fixture.cmd("lint").arg("--strict").assert().success();
    let muted = String::from_utf8_lossy(&muted.get_output().stderr);
    assert!(
        !muted.contains("plugin-files-skipped") && muted.contains("plugin-entry-skipped"),
        "{muted}"
    );

    for host in ["cursor", "opencode", "codex"] {
        for (sub, flags) in [
            ("build", &[][..]),
            ("build", &["--zip"][..]),
            ("preview", &[][..]),
        ] {
            let run = fixture
                .cmd(sub)
                .args(["--target", host])
                .args(flags)
                .assert()
                .success();
            check(&String::from_utf8_lossy(&run.get_output().stderr), host);
        }
        let root = fixture.out().join(host).join("plugins/alpha");
        assert_eq!(root.join("README.md").exists(), host == "codex", "{host}");
        assert!(!root.join("icon.jpg").exists(), "{host}");
    }
}

#[test]
fn dropped_collection_agent_keeps_its_drop_and_one_scoped_main_agent_finding() {
    let source = ["plugins", "demo", "agents", "alpha.md"]
        .iter()
        .collect::<PathBuf>();
    for value in ["true", "false"] {
        let fx = Fixture::new(
            &format!("main-agent-drop-{value}"),
            &["claude-code", "antigravity"],
        )
        .plugin("demo")
        .file(
            "plugins/demo/agents/alpha.md",
            &collection_agent(&format!("main_agent: {value}\n")),
        );
        let output = fx.cmd("lint").output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{value}: {stderr}");
        assert!(
            stderr
                .lines()
                .any(|line| line.starts_with("warning[WLC001 ")
                    && line.contains("[demo] ")
                    && line.contains("alpha")
                    && line.contains("antigravity")),
            "{stderr}"
        );
        let findings: Vec<_> = stderr
            .lines()
            .filter(|line| {
                (line.contains("[WLC003 ") || line.contains("[WLC005 "))
                    && line.contains("main_agent")
            })
            .collect();
        assert_eq!(findings.len(), 1, "{value}: {stderr}");
        let finding = findings[0];
        assert!(
            finding.starts_with("warning[WLC003 ")
                && finding.contains("[demo] ")
                && finding.contains("alpha")
                && finding.contains("antigravity")
                && finding.contains(source.to_str().unwrap()),
            "{value}: {stderr}"
        );
    }
}

#[test]
fn dropped_collection_agent_reports_no_antigravity_guard_errors() {
    let fx = Fixture::new("antigravity-guard-drop", &["claude-code", "antigravity"])
        .plugin("demo")
        .file(
            "plugins/demo/agents/alpha.md",
            &collection_agent(
                "main_agent: \"true\"\ntools: [Read]\ntargets:\n  antigravity:\n    inherit_mcp: false\n",
            ),
        );
    let lint = fx.cmd("lint").output().unwrap();
    let stderr = String::from_utf8_lossy(&lint.stderr);
    assert!(
        !stderr.contains("WLS015") && !stderr.contains("WLC018"),
        "{stderr}"
    );
    assert!(stderr.contains("WLC001"), "{stderr}");
    fx.cmd("build")
        .args(["--target", "antigravity"])
        .assert()
        .success()
        .stderr(predicate::str::contains("WLC001"))
        .stderr(predicate::str::contains("built 0 file(s)"));
}

#[test]
fn fr4_inline_skill_does_not_validate_or_emit_unread_overrides() {
    let fixture = Fixture::new("fr4-inline-reader", &["opencode"])
        .manifest_extra("parameters:\n  fast: {type: bool, default: true}\n")
        .skill("alpha", "s", "Skill body.\n");
    fixture.cmd("build").assert().success();
    let emitted = fixture.out().join("opencode/plugins/alpha/index.ts");
    let baseline = fs::read(&emitted).unwrap();
    fixture.write(
        "plugins/alpha/skills/s/SKILL.md",
        "---\nname: s\ndescription: Skill s.\ntargets:\n  opencode:\n    allowed-tools: Read\n    model: direct\n    when:\n      fast: {model: false, allowed_tools: 42}\n---\nSkill body.\n",
    );
    fixture.cmd("build").assert().success();
    assert_eq!(fs::read(emitted).unwrap(), baseline);
    let lint = fixture.cmd("lint").output().unwrap();
    let stderr = String::from_utf8(lint.stderr).unwrap();
    assert!(lint.status.success(), "{stderr}");
    for path in ["model", "when.fast.model", "when.fast.allowed_tools"] {
        assert!(
            stderr.lines().any(|line| line.contains("WLC003")
                && line.contains(&format!("targets.opencode.{path}`"))),
            "{stderr}"
        );
    }
    assert!(
        stderr.contains("unknown field `targets.opencode.allowed-tools`"),
        "{stderr}"
    );
    assert!(
        !stderr.contains("reads `allowed_tools`") && !stderr.contains("WLT002"),
        "{stderr}"
    );
}

#[test]
fn portable_inline_skill_embeds_source_asset_without_publishing_a_path() {
    let fx = Fixture::new("portable-inline", &["opencode"])
        .skill(
            "alpha",
            "triage",
            r#"{% from "weaft/ops.j2" import read_asset, available %}
{% if available("asset","notes.txt") %}Unexpected path{% endif %}
{{ read_asset("notes.txt",fallback="embed") }}"#,
        )
        .file("plugins/alpha/assets/notes.txt", "Inline rubric");
    fx.cmd("preview")
        .assert()
        .success()
        .stdout(predicate::str::contains("Inline rubric"))
        .stdout(predicate::str::contains("Unexpected path").not());
}

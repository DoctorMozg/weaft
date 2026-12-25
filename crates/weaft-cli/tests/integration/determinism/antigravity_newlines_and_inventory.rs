use super::*;

fn assert_antigravity_newline_boundary(size: usize) {
    const FRAME: &str = "---\ntrigger: always_on\n---\n\n";
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    std::fs::create_dir(root.join("instructions")).unwrap();
    let padding = "x".repeat(size - FRAME.len() - "é\n".len());
    let body = format!("é{padding}");
    write_instruction(root, "boundary", &body);

    let expected = format!("{FRAME}{body}\n");
    assert_eq!(expected.len(), size);
    assert_newline_boundary(
        root,
        "antigravity",
        ".agents/rules/boundary.md",
        &expected,
        24_000,
    );
}

fn write_companion_project(source: &Path) {
    std::fs::write(source.join("weaft.yaml"), "name: fixture\nversion: 0.1.0\ntargets: {supported: [claude-code]}\nparameters:\n  flag: {type: bool, default: false}\n").unwrap();
    let skill = source.join("skills/review");
    std::fs::create_dir_all(skill.join("references")).unwrap();
    std::fs::create_dir_all(skill.join("scripts")).unwrap();
    std::fs::write(
        skill.join("SKILL.md"),
        "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n",
    )
    .unwrap();
    for (member, body) in [
        (
            "references/z-absent.md",
            "---\nwhen: params.flag\n---\nLast.\n",
        ),
        (
            "references/a-absent.md",
            "---\nwhen: params.flag\n---\nFirst.\n",
        ),
        (
            "references/present.md",
            "---\nwhen: not params.flag\n---\nFor {{ host.id }}.\n",
        ),
        ("scripts/check", "#!/bin/sh\r\nexit 0\r\n"),
    ] {
        std::fs::write(skill.join(member), body).unwrap();
    }
}

fn build_companion_project(source: &Path, out: &Path, flag: &str) {
    weaft()
        .args(["build", "--manifest-path"])
        .arg(source)
        .arg("--out")
        .arg(out)
        .args(["--sourcemap", "--param", flag])
        .assert()
        .success();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for (member, expected) in [("SKILL.md", 0o644), ("scripts/check", 0o755)] {
            let mode = out
                .join("claude-code/skills/review")
                .join(member)
                .metadata()
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, expected);
        }
    }
}

fn assert_companion_selection(source: &Path, flag: &str, tree: &BTreeMap<String, Vec<u8>>) {
    let map_key = ".weaft/claude-code.sourcemap.json";
    let map_bytes = &tree[map_key];
    let map: serde_json::Value = serde_json::from_slice(map_bytes).unwrap();
    assert!(
        !String::from_utf8_lossy(map_bytes).contains(&source.to_string_lossy().replace('\\', "/"))
    );
    assert_eq!(
        tree["claude-code/skills/review/scripts/check"],
        b"#!/bin/sh\r\nexit 0\r\n"
    );
    let (present, omitted): (&[&str], &[&str]) = if flag == "flag=true" {
        (&["a-absent.md", "z-absent.md"], &["present.md"])
    } else {
        (&["present.md"], &["a-absent.md", "z-absent.md"])
    };
    for name in present {
        assert!(
            tree.contains_key(&format!("claude-code/skills/review/references/{name}")),
            "{flag}: missing {name}"
        );
    }
    let expected: Vec<_> = omitted
        .iter()
        .map(|name| {
            let path = format!("skills/review/references/{name}");
            assert!(
                !tree.contains_key(&format!("claude-code/{path}")),
                "{flag}: unexpected {name}"
            );
            serde_json::json!({
                "path": path,
                "source_path": path,
                "when": if flag == "flag=true" { "not params.flag" } else { "params.flag" },
            })
        })
        .collect();
    assert_eq!(map["omitted"], serde_json::json!(expected), "{flag}");
    if flag == "flag=false" {
        assert_eq!(
            tree["claude-code/skills/review/references/present.md"],
            b"For claude-code.\n"
        );
    }
}

#[path = "../../fixtures/port_inventory/support.rs"]
mod port_inventory;

#[path = "../../fixtures/port_inventory/metadata.rs"]
mod port_metadata;

fn assert_port_package_content(
    fixture: &port_inventory::Fixture,
    host: &str,
    map: &weaft_hosts::sourcemap::SourceMap,
) {
    use std::fs::read;

    let output = fixture.out.join(host);
    let selected_script = if host == "codex" {
        "plugins/alpha/scripts/session##codex.sh"
    } else {
        "plugins/alpha/scripts/session.sh"
    };
    for (emitted, authored) in [
        ("plugins/alpha/scripts/session.sh", selected_script),
        ("plugins/alpha/README.md", "plugins/alpha/README.md"),
        (
            "plugins/alpha/skills/check/tools/literal.bin",
            "plugins/alpha/skills/check/tools/literal.bin",
        ),
    ] {
        assert_eq!(
            read(output.join(emitted)).unwrap(),
            read(fixture.project.join(authored)).unwrap()
        );
    }

    assert_port_omissions(&output, map);
    assert_port_hooks(&output);
    assert_port_sources(
        map,
        &[
            (
                "plugins/alpha/scripts/session.sh",
                "alpha",
                "plugin-file",
                selected_script,
            ),
            (
                "plugins/alpha/shared/guide.md",
                "alpha",
                "plugin-file",
                "plugins/alpha/shared/guide.md",
            ),
            (
                "plugins/alpha/skills/check/references/guide.md",
                "check",
                "companion",
                "plugins/alpha/skills/check/references/guide.md",
            ),
            (
                "plugins/alpha/hooks/hooks.json",
                "hooks",
                "hook",
                "plugins/alpha/hooks/hooks.json",
            ),
        ],
    );
    if host == "codex" {
        assert_codex_port_roles(&output, map);
    }
}

fn assert_port_omissions(output: &Path, map: &weaft_hosts::sourcemap::SourceMap) {
    use weaft_hosts::sourcemap::SourceMapOmitted;

    let omitted = [
        "plugins/alpha/references/hidden.md",
        "plugins/alpha/skills/check/references/hidden.md",
    ];
    assert_eq!(
        map.omitted,
        omitted.map(|path| SourceMapOmitted {
            path: path.to_owned(),
            source_path: path.to_owned(),
            when: "false".to_owned(),
        })
    );
    for path in omitted {
        assert!(
            !output.join(path).exists(),
            "{} emitted {path}",
            output.display()
        );
    }
}

fn assert_codex_port_roles(output: &Path, map: &weaft_hosts::sourcemap::SourceMap) {
    assert_port_sources(
        map,
        &[
            (
                "plugins/alpha/roles/auditor.md",
                "auditor",
                "subagent",
                "plugins/alpha/agents/auditor.md",
            ),
            (
                "plugins/alpha/roles/reviewer.md",
                "reviewer",
                "subagent",
                "plugins/beta/agents/reviewer.md",
            ),
            (
                "plugins/beta/roles/reviewer.md",
                "reviewer",
                "subagent",
                "plugins/beta/agents/reviewer.md",
            ),
        ],
    );
    assert_eq!(
        std::fs::read(output.join("plugins/alpha/roles/reviewer.md")).unwrap(),
        b"Prepare releases for beta.\n",
    );
}

fn assert_port_sources(
    map: &weaft_hosts::sourcemap::SourceMap,
    expected: &[(&str, &str, &str, &str)],
) {
    for &(path, artifact, kind, source_path) in expected {
        let entry = map.files.iter().find(|entry| entry.path == path).unwrap();
        assert_eq!(
            entry.sources,
            [weaft_hosts::sourcemap::SourceEntry {
                artifact: artifact.to_owned(),
                kind: kind.to_owned(),
                source_path: source_path.to_owned(),
            }],
            "{path}"
        );
    }
}

fn assert_port_hooks(output: &Path) {
    use serde_json::{Value, json};

    let handler = |script, timeout| {
        json!({
            "command": format!(r#""${{CLAUDE_PLUGIN_ROOT}}"/scripts/{script}.sh"#),
            "type": "command",
            "timeout": timeout,
        })
    };
    let session = handler("session", 5);
    for (plugin, handlers) in [
        (
            "alpha",
            vec![session.clone(), handler("record", 7), session.clone()],
        ),
        ("beta", vec![session]),
    ] {
        let path = output.join(format!("plugins/{plugin}/hooks/hooks.json"));
        let native: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            native,
            json!({"hooks": {"SessionStart": [{"hooks": handlers}]}}),
            "{}",
            path.display()
        );
    }
}

#[test]
fn codex_merged_sections_with_newlines_fail_one_byte_over_cap() {
    assert_codex_newline_boundary(32_769);
}

#[test]
fn antigravity_framed_rule_with_newline_passes_one_byte_below_cap() {
    assert_antigravity_newline_boundary(23_999);
}

#[test]
fn antigravity_framed_rule_with_newline_passes_at_cap() {
    assert_antigravity_newline_boundary(24_000);
}

#[test]
fn antigravity_framed_rule_with_newline_fails_one_byte_over_cap() {
    assert_antigravity_newline_boundary(24_001);
}

#[test]
fn build_preserves_json_singleton_and_raw_asset_bytes() {
    use std::fs;

    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    fs::write(
        root.join("weaft.yaml"),
        "name: untouched-bytes\nversion: 0.1.0\ntargets:\n  supported: [claude-code]\nsettings:\n  permissions:\n    defaultMode: acceptEdits\n",
    )
    .unwrap();
    fs::create_dir(root.join("skills")).unwrap();
    fs::write(
        root.join("skills/demo.md"),
        "---\nname: demo\ndescription: Byte fixture.\n---\nHello {{ project.name }}\n",
    )
    .unwrap();
    let asset = b"Raw {{ project.name }}\r\n\0\xff";
    fs::create_dir(root.join("assets")).unwrap();
    fs::write(root.join("assets/raw.md"), asset).unwrap();

    build_newline_fixture(root, "claude-code")
        .assert()
        .success();

    let output = root.join("dist/claude-code");
    assert_eq!(
        fs::read(output.join(".claude/settings.json")).unwrap(),
        b"{\n  \"permissions\": {\n    \"defaultMode\": \"acceptEdits\"\n  }\n}"
    );
    assert_eq!(fs::read(output.join("skills/demo/raw.md")).unwrap(), asset);
}

#[test]
fn companion_selection_and_sorted_omissions_are_repeatable() {
    let project = tempfile::tempdir().unwrap();
    let source = project.path();
    write_companion_project(source);

    for flag in ["flag=false", "flag=true"] {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        for out in [first.path(), second.path()] {
            build_companion_project(source, out, flag);
        }
        let tree = collect_tree(first.path());
        assert_eq!(tree, collect_tree(second.path()), "{flag}");
        assert_companion_selection(source, flag, &tree);
    }
}

#[test]
fn two_plugin_port_inventory_matches_the_cross_platform_baseline() {
    const HOSTS: [&str; 7] = [
        "claude-code",
        "codex",
        "cursor",
        "opencode",
        "agents-md",
        "antigravity",
        "pi",
    ];

    let baseline = port_inventory::fixture_root().join("expected/public");
    for reverse_copy_order in [false, true] {
        let fixture = port_inventory::Fixture::new(reverse_copy_order);
        let build = || {
            let mut command = weaft();
            command
                .args(["build", "--manifest-path"])
                .arg(&fixture.project)
                .arg("--out")
                .arg(&fixture.out);
            command
        };
        let directory = build().arg("--sourcemap").assert().success();
        let stderr = String::from_utf8_lossy(&directory.get_output().stderr);
        for host in HOSTS {
            build().args(["--target", host, "--zip"]).assert().success();
            let map = fixture.assert_inventory(host, &baseline.join(host));
            match host {
                "claude-code" | "codex" => {
                    assert_port_package_content(&fixture, host, &map.unwrap());
                },
                _ => {
                    for plugin in ["alpha", "beta"] {
                        assert!(
                            stderr.lines().any(|line| {
                                line.contains(&format!("[{plugin}] hook"))
                                    && line.contains(&format!("host `{host}`"))
                                    && line.contains("WLC001 dropped")
                            }),
                            "{host} must report dropping the hook from {plugin}"
                        );
                    }
                },
            }
        }
        port_metadata::assert_native_metadata(&fixture);
    }
}

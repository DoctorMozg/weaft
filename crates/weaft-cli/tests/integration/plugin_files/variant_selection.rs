use super::*;

const HOSTS: &str = "claude-code, codex, cursor, opencode, antigravity";

const MISSING_VARIANT_FALLBACK: &str = "missing-variant-fallback";

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "keeps the signed two-host byte and provenance matrix in one fixture"
)]
fn variants_select_raw_bytes_and_canonical_paths_with_authored_provenance() {
    let project = Collection::new(HOSTS);
    let files: &[(&str, &[u8])] = &[
        ("scripts/a.sh", b"base\n"),
        ("scripts/a##codex.sh", b"codex\r\n"),
        ("scripts/only##antigravity.sh", b"antigravity"),
        (
            "scripts/b.sh",
            b"#!/bin/bash\narr=(a b)\nprintf '%s\\n' \"${#arr[@]} ${CLAUDE_PLUGIN_ROOT}\"\n",
        ),
        ("scripts/codex.sh", b"ordinary dotted name"),
        ("scripts/data.codex.json", b"ordinary dotted data"),
        ("scripts/bin/tool.codex", b"ordinary dotted program"),
        ("references/x.tar##codex.gz", &[0, 255, b'\r', b'\n']),
        (
            "skills/review/tools/c##codex.py",
            b"#!/usr/bin/env python\r\n",
        ),
        ("skills/review/tools/d##codex.png", ICON),
        ("assets/literal##unknown.bin", b"legacy asset"),
        ("scripts/tool", b"base extensionless"),
        ("scripts/tool##codex", b"codex extensionless"),
    ];
    for (path, data) in files {
        project.root_file(path, data);
    }

    for (host, index, extensionless) in [
        ("claude-code", 0, b"base extensionless".as_slice()),
        ("codex", 1, b"codex extensionless".as_slice()),
    ] {
        let run = project
            .cmd("build", host)
            .arg("--sourcemap")
            .assert()
            .success();
        let diagnostics = stderr(run.get_output());
        let prefix = format!("out/{host}/plugins/review");
        for (path, bytes) in &files[3..7] {
            assert_eq!(
                project.file(&format!("{prefix}/{path}")),
                *bytes,
                "{host}/{path}"
            );
        }
        assert_eq!(
            project.file(&format!("{prefix}/scripts/a.sh")),
            files[index].1
        );
        assert_eq!(
            project.file(&format!("{prefix}/scripts/tool")),
            extensionless
        );
        assert_eq!(
            project.file(&format!("{prefix}/skills/review/literal##unknown.bin")),
            b"legacy asset"
        );
        assert!(!project.0.join(&prefix).join("scripts/only.sh").exists());
        assert!(
            diagnostics
                .lines()
                .any(|line| has_rule(line, "warning", MISSING_VARIANT_FALLBACK)
                    && line.contains("scripts/only.sh")
                    && line.contains(host)),
            "{diagnostics}"
        );
        let map = project.sidecar(host);
        let entry = map["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["path"] == "plugins/review/scripts/a.sh")
            .unwrap();
        assert_eq!(entry["fnv1a64"], fnv1a64_hex(files[index].1));
        assert_eq!(
            entry["sources"][0]["source_path"],
            format!("plugins/review/{}", files[index].0)
        );
        assert_eq!(entry["sources"][0]["kind"], "plugin-file");
        let members = project.zip(host);
        assert_eq!(
            members["plugins/review/scripts/a.sh"].as_deref(),
            Some(files[index].1)
        );
        assert!(
            !members
                .keys()
                .any(|path| path.contains("##codex") || path.contains("##antigravity"))
        );
        let codex = host == "codex";
        for (path, bytes) in [
            ("references/x.tar.gz", files[7].1),
            ("skills/review/tools/c.py", files[8].1),
            ("skills/review/tools/d.png", files[9].1),
        ] {
            assert_eq!(
                members
                    .get(&format!("plugins/review/{path}"))
                    .and_then(Option::as_deref),
                codex.then_some(bytes),
                "{host}/{path}"
            );
        }
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "compares the same package across four output surfaces"
)]
fn package_root_markdown_and_raw_members_match_the_directory_zip_preview_and_sidecar() {
    let project = Collection::new("claude-code, codex");
    project.write("fragments/footer.j2", "Fragment for {{ host.id }}.");
    let readme = b"Read me with {{ literal }}.\r\n";
    let raw_md = b"---\r\nwhen: false\r\n---\r\n{{ literal }}\r\n";
    let script = b"print(f'{{x}}')\r\n";
    project.root_file("README.md", readme);
    project.root_file("scripts/n.md", raw_md);
    project.root_file("scripts/x.py", script);
    project.root_file("shared/journal-artifact.sh", b"#!/bin/sh\r\nexit 0\r\n");
    project.root_file("shared/guide.md", "Guide for {{ host.id }}.\n");
    project.root_file(
        "shared/scripts/guide.md",
        "Script guide for {{ host.id }}.\n",
    );
    project.root_file(
        "references/outer.md",
        "{% include 'shared/guide.md' %}\n{% include 'fragments/footer.j2' %}\n",
    );
    project.root_file("icon.PNG", ICON);
    for host in ["claude-code", "codex"] {
        project
            .cmd("build", host)
            .arg("--sourcemap")
            .assert()
            .success();
        let members = project.zip(host);
        let base = format!("out/{host}");
        let mut directory = inventory(&project.0.join(&base));
        directory.retain(|_, contents| contents.is_some());
        assert_eq!(members, directory, "{host}");
        for (path, data) in [
            ("README.md", readme.as_slice()),
            ("scripts/n.md", raw_md.as_slice()),
            ("scripts/x.py", script.as_slice()),
        ] {
            assert_eq!(
                members[&format!("plugins/review/{path}")].as_deref(),
                Some(data),
                "{path}"
            );
        }
        for (path, expected) in [
            ("shared/guide.md", format!("Guide for {host}.\n")),
            (
                "shared/scripts/guide.md",
                format!("Script guide for {host}.\n"),
            ),
            (
                "references/outer.md",
                format!("Guide for {host}.\n\nFragment for {host}.\n"),
            ),
        ] {
            let key = format!("plugins/review/{path}");
            assert_eq!(members[&key].as_deref(), Some(expected.as_bytes()), "{key}");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = fs::metadata(project.0.join(&base).join(key))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777;
                assert_eq!(
                    mode,
                    if path == "shared/scripts/guide.md" {
                        0o755
                    } else {
                        0o644
                    },
                    "{path}"
                );
            }
        }
        let icon_path = "plugins/review/.claude-plugin/icon.png";
        assert_eq!(
            members.get(icon_path).and_then(Option::as_deref),
            (host == "claude-code").then_some(ICON)
        );
        if host == "claude-code" {
            let preview = project.cmd("preview", host).assert().success();
            assert!(
                stdout(preview.get_output())
                    .lines()
                    .any(|line| line.contains(icon_path) && line.contains("9 bytes"))
            );
            let map = project.sidecar(host);
            assert!(map["files"].as_array().unwrap().contains(&json!({
                "path": icon_path,
                "fnv1a64": fnv1a64_hex(ICON),
                "sources": [{"artifact": "review", "kind": "plugin-file", "source_path": "plugins/review/icon.PNG"}],
            })), "{map}");
        }
    }
}

#[test]
fn malformed_variant_names_are_host_attributed_before_selection() {
    for (path, hint) in [
        ("scripts/x##antigravty.sh", Some("antigravity")),
        ("scripts/x##codex##pi.sh", None),
        ("scripts/##codex.sh", None),
        ("scripts/x##.sh", None),
        ("scripts/tools##codex/run.sh", None),
        ("scripts/x##codex.tar.gz", None),
        ("references/r##codx.md", Some("unknown variant host")),
        ("scripts/r##codex.md", None),
        ("skills/review/extra/SKILL##codex.md", None),
    ] {
        let project = Collection::new("claude-code");
        project.root_file(path, "Source.\n");
        let run = project.cmd("build", "claude-code").assert().code(1);
        let log = stderr(run.get_output());
        assert!(
            log.lines()
                .any(|line| has_rule(line, "error", MALFORMED_VARIANT)
                    && line.contains(path)
                    && line.contains("claude-code")),
            "{path}: {log}"
        );
        if let Some(hint) = hint {
            assert!(log.contains(hint), "{path}: {log}");
        }
        if path == "scripts/x##antigravty.sh" {
            for host in [
                "claude-code",
                "cursor",
                "agents-md",
                "opencode",
                "codex",
                "antigravity",
                "pi",
            ] {
                assert!(
                    log.split(
                        |character: char| !(character.is_ascii_alphanumeric() || character == '-')
                    )
                    .any(|word| word == host),
                    "{host}: {log}"
                );
            }
        }
        if path == "scripts/r##codex.md" {
            assert!(!log.contains("{{ host.id }}"), "{log}");
        }
    }
}

#[test]
fn alternative_spellings_cannot_add_a_second_claim_to_a_canonical_family() {
    let project = Collection::new("codex");
    project.root_file("scripts/x.tar##codex.gz", "canonical");
    project.root_file("scripts/x##codex.tar.gz", "noncanonical");
    let run = project.cmd("build", "codex").assert().code(1);
    let log = stderr(run.get_output());
    assert!(
        log.lines().any(|line| line
            == "error[WLP019 malformed-variant-name]: [review] `codex`: malformed variant `plugins/review/scripts/x##codex.tar.gz`: noncanonical variant spelling; use `x.tar##codex.gz`"),
        "{log}"
    );
}

#[test]
fn raw_variant_families_cannot_use_literal_include_members() {
    let project = Collection::new("codex");
    project.root_file(
        "skills/review/SKILL.md",
        format!("{SKILL}{{% include 'tools/message.txt' %}}\n"),
    );
    let plain = "skills/review/tools/message.txt";
    let alternate = "skills/review/tools/message##codex.txt";
    project.root_file(plain, b"Included text.\n");
    project.cmd("build", "codex").assert().success();
    assert!(
        String::from_utf8(project.file("out/codex/plugins/review/skills/review/SKILL.md"))
            .unwrap()
            .contains("Included text.")
    );
    assert!(
        !project
            .0
            .join("out/codex/plugins/review")
            .join(plain)
            .exists()
    );

    project.root_file(alternate, b"Variant text.\n");
    let run = project.cmd("build", "codex").assert().code(1);
    let log = stderr(run.get_output());
    assert!(
        log.lines().any(|line| line
            == "error[WLP019 malformed-variant-name]: [review] `codex`: malformed variant `plugins/review/skills/review/tools/message##codex.txt`: variant family for `tools/message.txt` uses include-only file `skills/review/tools/message.txt`; use a separate include path"),
        "{log}"
    );
}

#[test]
fn filtered_commands_ignore_malformed_names_but_keep_valid_excluded_collision_claims() {
    let project = Collection::new("claude-code");
    project.plugin("excluded", true);
    let malformed = "plugins/excluded/skills/review/scripts/x##typo.sh";
    let variant = "plugins/excluded/skills/review/scripts/x##claude-code.sh";
    let raw = b"{{ intentionally_raw\r\n";
    project.root_file("skills/review/scripts/x##claude-code.sh", raw);
    project.write(malformed, "Invalid name.\n");
    project.write(variant, "{{ excluded_raw");
    for cmd in ["build", "preview", "lint"] {
        let run = project.cmd(cmd, "claude-code").assert().code(1);
        assert!(stderr(run.get_output()).contains(malformed));
        let run = project
            .cmd(cmd, "claude-code")
            .args(["--plugin", "review"])
            .assert()
            .success();
        assert!(!stderr(run.get_output()).contains(malformed));
    }

    let output = inventory(&project.0.join("out/claude-code"));
    assert_eq!(
        output
            .get("plugins/review/skills/review/scripts/x.sh")
            .and_then(Option::as_deref),
        Some(raw.as_slice())
    );
    assert!(!output.contains_key("plugins/review/skills/review/scripts/x##claude-code.sh"));
    assert!(
        !output
            .keys()
            .any(|path| path.starts_with("plugins/excluded/"))
    );

    let legacy_asset = "plugins/excluded/assets/scripts/x.sh";
    project.write(legacy_asset, "Asset.\n");
    let run = project
        .cmd("build", "claude-code")
        .args(["--plugin", "review"])
        .assert()
        .code(1);
    let log = stderr(run.get_output());
    assert!(
        log.lines().any(|line| line.contains("WLP015")
            && line.contains(variant)
            && line.contains(legacy_asset)),
        "{log}"
    );
    assert!(
        !log.contains(malformed) && !log.contains("undefined"),
        "{log}"
    );
}

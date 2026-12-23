//! Plugin-root file planning through the public compiler and archive commands.

#[expect(dead_code, reason = "this suite uses only part of the shared fixture")]
mod zip_support;

use assert_cmd::Command;
use serde_json::{Value, json};
use std::fs;
use std::process::Output;
use weaft_hosts::sourcemap::fnv1a64_hex;
use zip_support::files::{Scratch, inventory, write};
use zip_support::{read_stored_zip, weaft};

const HOSTS: &str = "claude-code, codex, cursor, opencode, antigravity";
const META: &str = "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\n";
const SKILL: &str = "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n";
const ICON: &[u8] = &[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', 0xff];
const MALFORMED_VARIANT: &str = "malformed-variant-name";
const MISSING_VARIANT_FALLBACK: &str = "missing-variant-fallback";

struct Collection(Scratch);

impl Collection {
    fn new(hosts: &str) -> Self {
        let project = Self(Scratch::new());
        project.write(
            "weaft.yaml",
            format!("name: root-files-fixture\nversion: 0.1.0\ntargets: {{supported: [{hosts}]}}\nplugins_dir: plugins\nmarketplace: {{name: fixture-market, owner: {{name: Fixture}}}}\n"),
        );
        project.plugin("review", true);
        project
    }

    fn plugin(&self, plugin: &str, artifact: bool) {
        self.write(&format!("plugins/{plugin}/plugin.yaml"), META);
        if artifact {
            self.write(&format!("plugins/{plugin}/skills/review/SKILL.md"), SKILL);
        }
    }

    fn write(&self, path: &str, content: impl AsRef<[u8]>) {
        write(&self.0.0.join(path), content);
    }

    fn root_file(&self, path: &str, content: impl AsRef<[u8]>) {
        self.write(&format!("plugins/review/{path}"), content);
    }

    fn cmd(&self, subcommand: &str, host: &str) -> Command {
        let mut command = weaft();
        command
            .current_dir(&self.0.0)
            .args([subcommand, "--manifest-path", "weaft.yaml"]);
        if subcommand != "lint" {
            command.args(["--target", host]);
        }
        if subcommand == "build" {
            command.args(["--out", "out"]);
        }
        command
    }

    fn zip(&self, host: &str) -> zip_support::files::Inventory {
        self.cmd("build", host).arg("--zip").assert().success();
        read_stored_zip(&self.0.0.join(format!("out/{host}.zip")))
    }

    fn file(&self, path: &str) -> Vec<u8> {
        fs::read(self.0.0.join(path)).unwrap_or_else(|error| panic!("read {path}: {error}"))
    }

    fn sidecar(&self, host: &str) -> Value {
        serde_json::from_slice(&self.file(&format!("out/.weaft/{host}.sourcemap.json"))).unwrap()
    }
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).replace('\\', "/")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).replace('\\', "/")
}

fn has_rule(line: &str, severity: &str, name: &str) -> bool {
    let Some((label, _)) = line
        .strip_prefix(severity)
        .and_then(|line| line.strip_prefix('['))
        .and_then(|line| line.split_once("]: "))
    else {
        return false;
    };
    let Some((code, printed_name)) = label.split_once(' ') else {
        return false;
    };
    printed_name == name
        && weaft_hosts::rules::by_code(code).is_some_and(|rule| rule.name() == name)
}

fn assert_list(line: &str, paths: &[&str]) {
    let mut tail = line;
    for path in paths {
        let (_, after) = tail
            .split_once(path)
            .unwrap_or_else(|| panic!("missing or unsorted {path:?} in {line}"));
        tail = after;
    }
}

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
        assert!(!project.0.0.join(&prefix).join("scripts/only.sh").exists());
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
        let mut directory = inventory(&project.0.0.join(&base));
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
                let mode = fs::metadata(project.0.0.join(&base).join(key))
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
        log.contains("scripts/x##codex.tar.gz") && log.contains("error[WL"),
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
            .0
            .join("out/codex/plugins/review")
            .join(plain)
            .exists()
    );

    project.root_file(alternate, b"Variant text.\n");
    let run = project.cmd("build", "codex").assert().code(1);
    let log = stderr(run.get_output());
    assert!(
        log.contains(plain) && log.contains(alternate) && log.contains("include"),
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

    let output = inventory(&project.0.0.join("out/claude-code"));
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

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "captures every output surface before and after one failed build"
)]
fn variant_collisions_preserve_failed_host_and_publish_the_later_host() {
    let project = Collection::new("claude-code, codex");
    project.root_file("skills/review/scripts/run.sh", "Initial script.\n");
    project
        .cmd("build", "claude-code")
        .arg("--sourcemap")
        .assert()
        .success();
    project.zip("claude-code");
    let previous = inventory(&project.0.0.join("out/claude-code"));
    let sidecar = project.file("out/.weaft/claude-code.sourcemap.json");
    let archive = project.file("out/claude-code.zip");
    fs::remove_file(
        project
            .0
            .0
            .join("plugins/review/skills/review/scripts/run.sh"),
    )
    .unwrap();
    let variant = "skills/review/scripts/run##claude-code.sh";
    let asset = "assets/scripts/run.sh";
    project.root_file(variant, "Claude variant.\n");
    project.root_file(asset, "Legacy asset.\n");

    let run = weaft()
        .current_dir(&project.0.0)
        .args(["build", "--out", "out", "--sourcemap"])
        .assert()
        .code(1);
    let log = stderr(run.get_output());
    assert!(
        log.lines().any(|line| line.contains("WLP015")
            && line.contains(variant)
            && line.contains(asset)
            && line.contains("claude-code")),
        "{log}"
    );
    assert_eq!(inventory(&project.0.0.join("out/claude-code")), previous);
    assert_eq!(
        project.file("out/.weaft/claude-code.sourcemap.json"),
        sidecar
    );
    assert_eq!(
        project.file("out/codex/plugins/review/skills/review/scripts/run.sh"),
        b"Legacy asset.\n"
    );
    assert!(
        project
            .0
            .0
            .join("out/codex/.agents/plugins/marketplace.json")
            .is_file()
    );
    assert!(
        project
            .0
            .0
            .join("out/.weaft/codex.sourcemap.json")
            .is_file()
    );
    project
        .cmd("build", "claude-code")
        .arg("--zip")
        .assert()
        .code(1);
    assert_eq!(project.file("out/claude-code.zip"), archive);
    let preview = project.cmd("preview", "claude-code").assert().code(1);
    assert!(!stdout(preview.get_output()).contains("Review files."));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "shares one fixture across advisory and eligible hosts"
)]
fn unsupported_root_placement_reports_only_selected_names_without_processing_markdown() {
    let project = Collection::new("cursor, codex");
    for (path, body) in [
        ("scripts/run.sh", "Base script.\n"),
        ("scripts/run##codex.sh", "Codex script.\n"),
        ("scripts/only##codex.sh", "Codex-only script.\n"),
        ("shared/outer.md", "{% include 'shared/text.md' %}\n"),
        ("shared/text.md", "Included and standalone.\n"),
        (
            "references/optional.md",
            "---\nwhen: \"false\"\n---\n{{ undefined_body }}",
        ),
        (
            "references/host-check.md",
            "---\nwhen: host_is(\"codex\") or params.undefined\n---\nCodex condition.\n",
        ),
    ] {
        project.root_file(path, body);
    }
    let paths = [
        "references/host-check.md",
        "references/optional.md",
        "scripts/run.sh",
        "shared/outer.md",
        "shared/text.md",
    ];
    for (sub, flags) in [
        ("build", &["--sourcemap"][..]),
        ("build", &["--zip"][..]),
        ("preview", &[][..]),
        ("lint", &["--strict"][..]),
    ] {
        let run = project.cmd(sub, "cursor").args(flags).assert().success();
        let log = stderr(run.get_output());
        let warnings: Vec<_> = log
            .lines()
            .filter(|line| line.contains("plugin-files-skipped"))
            .collect();
        assert_eq!(warnings.len(), 1, "{sub}: {log}");
        let line = warnings[0];
        assert!(
            line.starts_with("warning[") && line.contains("review") && line.contains("cursor"),
            "{line}"
        );
        assert_list(line, &paths);
        assert!(
            !line.contains("##") && !line.contains("only") && !log.contains("missing-fallback"),
            "{log}"
        );
        assert!(!stdout(run.get_output()).contains("omitted:"), "{sub}");
    }
    assert!(project.sidecar("cursor").get("omitted").is_none());
    let cursor_dir = inventory(&project.0.0.join("out/cursor"));
    let cursor_zip = read_stored_zip(&project.0.0.join("out/cursor.zip"));
    for members in [cursor_dir, cursor_zip] {
        assert!(
            !members
                .keys()
                .any(|path| paths.iter().any(|member| path.ends_with(member)))
        );
    }

    project
        .cmd("build", "codex")
        .arg("--sourcemap")
        .assert()
        .success();
    for (path, expected) in [
        ("scripts/run.sh", b"Codex script.\n".as_slice()),
        ("scripts/only.sh", b"Codex-only script.\n"),
        ("shared/text.md", b"Included and standalone.\n"),
        ("references/host-check.md", b"Codex condition.\n"),
    ] {
        assert_eq!(
            project.file(&format!("out/codex/plugins/review/{path}")),
            expected
        );
    }
    let outer = project.file("out/codex/plugins/review/shared/outer.md");
    assert!(
        String::from_utf8(outer)
            .unwrap()
            .contains("Included and standalone.")
    );
    assert!(
        !project
            .0
            .0
            .join("out/codex/plugins/review/references/optional.md")
            .exists()
    );
    assert_eq!(
        project.sidecar("codex")["omitted"],
        json!([{
            "path": "plugins/review/references/optional.md",
            "source_path": "plugins/review/references/optional.md",
            "when": "false",
        }])
    );

    project.root_file(
        "references/bad.md",
        "---\nwhen: [unclosed\n---\n{{ undefined_body }}",
    );
    let cursor = project.cmd("build", "cursor").assert().success();
    let log = stderr(cursor.get_output());
    let line = log
        .lines()
        .find(|line| line.contains("plugin-files-skipped"))
        .unwrap();
    assert_list(line, &["references/bad.md", paths[0]]);
    let codex = project.cmd("build", "codex").assert().code(1);
    let log = stderr(codex.get_output());
    assert!(
        log.contains("references/bad.md") && log.contains("codex") && log.contains("error"),
        "{log}"
    );
}

#[test]
fn visible_unrecognized_entries_warn_in_each_loading_command() {
    let project = Collection::new("claude-code");
    project.root_file("docs/x.md", "Private documentation.\n");
    project.root_file(".private/x.md", "Hidden documentation.\n");
    project.root_file("partials/x.md", "Plugin partial.\n");
    project.root_file(
        "agents/reporter.md",
        "---\nname: reporter\ndescription: Reports changes.\n---\n{% include 'partials/x.md' %}\n",
    );
    for sub in ["build", "preview", "lint", "tokens"] {
        let mut cmd = project.cmd(sub, "claude-code");
        if sub == "lint" {
            cmd.arg("--strict");
        }
        let run = cmd.assert().success();
        let log = stderr(run.get_output());
        let lines: Vec<_> = log
            .lines()
            .filter(|line| line.contains("plugin-entry-skipped"))
            .collect();
        assert_eq!(lines.len(), 1, "{sub}: {log}");
        assert!(
            lines[0].contains("review") && lines[0].contains("docs"),
            "{sub}: {log}"
        );
        assert!(
            !log.contains(".private") && !log.contains("partials"),
            "{sub}: {log}"
        );
    }
    let dir = project.0.0.join("out/claude-code/plugins/review");
    assert!(!dir.join("docs").exists() && !dir.join("partials").exists());
    assert!(
        String::from_utf8(project.file("out/claude-code/plugins/review/agents/reporter.md"))
            .unwrap()
            .contains("Plugin partial.")
    );
}

#[test]
fn filtered_token_reports_still_reject_icons_before_host_placement() {
    let project = Collection::new("codex");
    project.plugin("excluded", true);
    project.write("plugins/excluded/icon.png", ICON);
    project.write("plugins/excluded/icon.svg", "<svg/>");
    let run = project
        .cmd("tokens", "codex")
        .args(["--plugin", "review"])
        .assert()
        .code(1);
    let log = stderr(run.get_output());
    assert!(
        log.contains("excluded") && log.contains("icon.png") && log.contains("icon.svg"),
        "{log}"
    );
    fs::remove_file(project.0.0.join("plugins/excluded/icon.svg")).unwrap();
    fs::remove_file(project.0.0.join("plugins/excluded/icon.png")).unwrap();
    project.write("plugins/excluded/icon.gif", ICON);
    let run = project
        .cmd("tokens", "codex")
        .args(["--plugin", "review"])
        .assert()
        .code(1);
    let log = stderr(run.get_output());
    assert!(
        log.contains("excluded") && log.contains("icon.gif"),
        "{log}"
    );
    for ext in ["png", "svg", "jpg", "jpeg", "webp"] {
        assert!(log.contains(ext), "{log}");
    }
}

#[test]
fn package_icon_requires_a_surviving_primary_artifact() {
    let project = Collection::new("claude-code");
    project.plugin("icon-only", false);
    project.write("plugins/icon-only/icon.PNG", ICON);
    project.root_file("icon.PNG", ICON);

    project.cmd("build", "claude-code").assert().success();
    let mut directory = inventory(&project.0.0.join("out/claude-code"));
    let zip = project.zip("claude-code");
    for members in [&directory, &zip] {
        assert_eq!(
            members
                .get("plugins/review/.claude-plugin/icon.png")
                .and_then(Option::as_deref),
            Some(ICON)
        );
        assert!(
            !members
                .keys()
                .any(|path| path == "plugins/icon-only" || path.starts_with("plugins/icon-only/")),
            "{members:?}"
        );
        let index: Value =
            serde_json::from_slice(members[".claude-plugin/marketplace.json"].as_ref().unwrap())
                .unwrap();
        let plugins = index["plugins"].as_array().unwrap();
        assert_eq!(plugins.len(), 1, "{index}");
        assert_eq!(plugins[0]["name"], "review", "{index}");
    }
    directory.retain(|_, contents| contents.is_some());
    assert_eq!(directory, zip);
}

#[test]
fn standalone_root_markdown_uses_only_the_plugin_template_context() {
    for expr in [
        "host.kind.layout",
        "skill.name",
        "ask('question')",
        "missing_value",
    ] {
        let project = Collection::new("claude-code");
        project.root_file("shared/context.md", format!("{{{{ {expr} }}}}\n"));
        let result = project.cmd("build", "claude-code").assert().code(1);
        let log = stderr(result.get_output());
        assert!(
            log.contains("claude-code")
                && log.contains("review/shared/context.md")
                && log.contains("undefined"),
            "{expr}: {log}"
        );
    }
}

#[test]
fn role_only_unit_root_markdown_leaves_parameters_unused() {
    let project = Collection::new("codex");
    project.plugin("role-only", false);
    project.write(
        "plugins/role-only/plugin.yaml",
        format!("{META}parameters:\n  root_only: {{type: string, default: root}}\n  role_body: {{type: string, default: role}}\n"),
    );
    project.write(
        "plugins/role-only/agents/reviewer.md",
        "---\nname: reviewer\ndescription: Reviews files.\n---\n{{ params.role_body }}\n",
    );
    project.write(
        "plugins/role-only/shared/guide.md",
        "{{ params.root_only }}\n",
    );

    for has_anchor in [false, true] {
        if has_anchor {
            project.write("plugins/role-only/skills/review/SKILL.md", SKILL);
        }
        let run = project.cmd("lint", "codex").assert().success();
        let log = stderr(run.get_output());
        let warnings: Vec<_> = log.lines().filter(|line| line.contains("WLT002")).collect();
        assert_eq!(warnings.len(), usize::from(!has_anchor), "{log}");
        if !has_anchor {
            assert!(warnings[0].contains("`root_only`"), "{log}");
        }
    }
}

#[test]
fn eligible_root_markdown_counts_its_condition_and_body_parameters_as_used() {
    let project = Collection::new("codex");
    project.root_file("plugin.yaml", format!(
        "{META}parameters:\n  flag: {{type: bool, default: true}}\n  greeting: {{type: string, default: hello}}\n  idle: {{type: string, default: idle}}\n"
    ));
    project.root_file(
        "shared/guide.md",
        "---\nwhen: params.flag\n---\nSay {{ params.greeting }}.\n",
    );
    project.root_file("scripts/raw.sh", "echo '{{ params.idle }}'\n");
    let run = project.cmd("lint", "codex").assert().success();
    let log = stderr(run.get_output());
    let warnings: Vec<_> = log.lines().filter(|line| line.contains("WLT002")).collect();
    assert_eq!(warnings.len(), 1, "{log}");
    assert!(warnings[0].contains("idle"), "{log}");
}

#[test]
fn package_root_variants_require_a_primary_artifact_on_matching_and_nonmatching_hosts() {
    let project = Collection::new("claude-code, codex");
    project.plugin("support-only", false);
    let raw = b"{{ raw variant }}\r\n";
    project.root_file("scripts/run##claude-code.sh", raw);
    project.write("plugins/support-only/scripts/run##claude-code.sh", raw);

    for (host, manifest, marketplace, expected) in [
        (
            "claude-code",
            "plugins/review/.claude-plugin/plugin.json",
            ".claude-plugin/marketplace.json",
            Some(raw.as_slice()),
        ),
        (
            "codex",
            "plugins/review/.codex-plugin/plugin.json",
            ".agents/plugins/marketplace.json",
            None,
        ),
    ] {
        project.cmd("build", host).assert().success();
        let dir = inventory(&project.0.0.join(format!("out/{host}")));
        let zip = project.zip(host);
        for members in [dir, zip] {
            assert_eq!(
                members
                    .get("plugins/review/scripts/run.sh")
                    .and_then(Option::as_deref),
                expected,
                "{host}"
            );
            assert!(!members.contains_key("plugins/review/scripts/run##claude-code.sh"));
            assert!(members[manifest].is_some(), "{host}: {members:?}");
            assert!(
                !members.keys().any(|path| path == "plugins/support-only"
                    || path.starts_with("plugins/support-only/")),
                "{host}: {members:?}"
            );
            let index: Value =
                serde_json::from_slice(members[marketplace].as_ref().unwrap()).unwrap();
            assert_eq!(
                index["plugins"].as_array().unwrap().len(),
                1,
                "{host}: {index}"
            );
            assert_eq!(index["plugins"][0]["name"], "review", "{host}: {index}");
        }
    }
}

#[test]
fn ineligible_root_markdown_does_not_resolve_plugin_local_parameters() {
    let project = Collection::new("cursor, codex");
    project.write(
        "plugins/guide/plugin.yaml",
        format!("{META}parameters:\n  ship_guide: {{type: bool, default: true}}\n"),
    );
    project.write(
        "plugins/guide/shared/guide.md",
        "---\nwhen: params.ship_guide\n---\nRendered for {{ host.id }}.\n",
    );
    let invalid = ["--param", "ship_guide=maybe"];
    for host in ["cursor", "codex"] {
        let run = project.cmd("build", host).args(invalid).assert().success();
        let log = stderr(run.get_output());
        assert!(!log.contains("type_mismatch"), "{host}: {log}");
        assert!(
            project
                .0
                .0
                .join(format!("out/{host}/plugins/review"))
                .is_dir()
        );
        assert!(
            !project
                .0
                .0
                .join(format!("out/{host}/plugins/guide"))
                .exists()
        );
    }

    project.write("plugins/guide/skills/review/SKILL.md", SKILL);
    let run = project.cmd("build", "codex").args(invalid).assert().code(1);
    let log = stderr(run.get_output());
    assert!(
        log.contains("weaft::param::type_mismatch")
            && log.contains("parameter `ship_guide` expects a bool value, got `maybe`"),
        "{log}"
    );
    project
        .cmd("build", "codex")
        .args(["--param", "ship_guide=true"])
        .assert()
        .success();
    assert_eq!(
        project.file("out/codex/plugins/guide/shared/guide.md"),
        b"Rendered for codex.\n"
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "checks the same package contract for both parameter values"
)]
fn last_root_companion_changes_presence_without_changing_package_eligibility() {
    let project = Collection::new("claude-code");
    let parameters = format!("{META}parameters:\n  ship_guide: {{type: bool, default: true}}\n");
    let guide = "---\nwhen: params.ship_guide\n---\nRendered for {{ host.id }}.\n";
    project.root_file("plugin.yaml", &parameters);
    project.root_file("shared/guide.md", guide);
    project.write("plugins/empty/plugin.yaml", parameters);
    project.write("plugins/empty/shared/guide.md", guide);
    let package_manifest = "plugins/review/.claude-plugin/plugin.json";
    let marketplace = ".claude-plugin/marketplace.json";
    let emitted = "plugins/review/shared/guide.md";
    for state in [true, false] {
        let out = format!("fresh-{state}");
        let param = format!("ship_guide={state}");
        let command = |flag: &str| {
            let mut command = weaft();
            command.current_dir(&project.0.0).args([
                "build",
                "--target",
                "claude-code",
                "--out",
                &out,
                "--param",
                &param,
                flag,
            ]);
            command
        };
        command("--sourcemap").assert().success();
        command("--zip").assert().success();
        let zip = read_stored_zip(&project.0.0.join(format!("{out}/claude-code.zip")));
        let dir = inventory(&project.0.0.join(format!("{out}/claude-code")));
        let expected = state.then_some(b"Rendered for claude-code.\n".as_slice());
        for files in [dir, zip] {
            assert_eq!(files.get(emitted).and_then(Option::as_deref), expected);
            assert!(files[package_manifest].is_some(), "{files:?}");
            assert!(
                !files.keys().any(|path| path.starts_with("plugins/empty/")),
                "{files:?}"
            );
            let index: Value =
                serde_json::from_slice(files[marketplace].as_ref().unwrap()).unwrap();
            assert_eq!(index["plugins"].as_array().unwrap().len(), 1, "{index}");
            assert_eq!(index["plugins"][0]["name"], "review");
        }
        let preview = project
            .cmd("preview", "claude-code")
            .args(["--param", &param])
            .assert()
            .success();
        let output = stdout(preview.get_output());
        assert!(
            output.contains(package_manifest) && output.contains(marketplace),
            "{output}"
        );
        assert!(!output.contains("plugins/empty"), "{output}");
        if state {
            assert!(output.contains("Rendered for claude-code."), "{output}");
        } else {
            assert!(
                output.lines().any(|line| line.contains(emitted)
                    && line.contains("omitted: when params.ship_guide is false")),
                "{output}"
            );
        }
    }
}

#[test]
fn plugin_root_link_targets_are_checked_from_rendered_selected_files() {
    let project = Collection::new("claude-code, codex");
    project.root_file(
        "shared/guide.md",
        "Read [the helper](../scripts/{{ 'only.sh' }}).\n",
    );
    project.root_file("scripts/only##codex.sh", "#!/bin/sh\n");
    let run = project.cmd("lint", "codex").assert().success();
    let log = stderr(run.get_output());
    let findings: Vec<_> = log.lines().filter(|line| line.contains("WLX006")).collect();
    assert_eq!(findings.len(), 1, "{log}");
    assert!(
        findings[0].contains("only.sh")
            && findings[0].contains("claude-code")
            && findings[0].contains("plugins/review/shared/guide.md"),
        "{log}"
    );

    project.root_file(
        "shared/guide.md",
        "{% if host.id == 'codex' %}Read [the helper](../scripts/{{ 'only.sh' }}).{% endif %}\n",
    );
    let run = project.cmd("lint", "codex").assert().success();
    let log = stderr(run.get_output());
    assert!(!log.contains("WLX006"), "{log}");
}

#[test]
fn hook_lint_reads_planned_root_script_bytes_permissions_and_source_path() {
    let project = Collection::new("claude-code");
    let manifest = String::from_utf8(project.file("weaft.yaml")).unwrap();
    project.write("weaft.yaml", format!("{manifest}settings:\n  hooks:\n    PreToolUse:\n      - matcher: Bash\n        hooks:\n          - type: command\n            shell: bash\n            command: '\"${{CLAUDE_PROJECT_DIR}}/plugins/review/scripts/run.sh\"'\n          - type: command\n            shell: bash\n            command: '\"${{CLAUDE_PROJECT_DIR}}/plugins/review/shared/no-execute\"'\n          - type: command\n            shell: bash\n            command: '\"${{CLAUDE_PROJECT_DIR}}/plugins/review/bin/run\"'\n"));
    project.root_file("scripts/run.sh", "#!/bin/bash\nexit 0\n");
    project.root_file(
        "scripts/run##claude-code.sh",
        "#!/bin/bash\necho ${CLAUDE_PLUGIN_ROOT}\n",
    );
    project.root_file("shared/no-execute##claude-code", "#!/bin/bash\nexit 0\n");
    project.root_file("bin/run", "#!/bin/bash\nexit 0\n");

    let run = project.cmd("lint", "claude-code").assert().success();
    let log = stderr(run.get_output());
    assert!(
        log.lines().any(|line| line.contains("WLH003")
            && line.contains("scripts/run.sh")
            && line.contains("unquoted hook root")),
        "{log}"
    );
    let paths: Vec<_> = log.lines().filter(|line| line.contains("WLH002")).collect();
    assert_eq!(paths.len(), 1, "{log}");
    assert!(
        paths
            .iter()
            .any(|line| line.contains("shared/no-execute") && line.contains("execute bit")),
        "{log}"
    );
    assert!(
        log.lines()
            .any(|line| line.contains("plugin-entry-skipped") && line.contains("bin")),
        "{log}"
    );
    assert!(log.contains("shared/no-execute##claude-code"), "{log}");
}

#[test]
fn hook_lint_reads_rendered_root_markdown_bytes_and_planned_execute_bits() {
    let project = Collection::new("claude-code");
    let manifest = String::from_utf8(project.file("weaft.yaml")).unwrap();
    let hooks = r#"settings:
  hooks:
    PreToolUse:
      - matcher: Bash
        hooks:
          - type: command
            shell: bash
            command: '"${CLAUDE_PROJECT_DIR}/plugins/review/shared/guide.md"'
          - type: command
            shell: bash
            command: '"${CLAUDE_PROJECT_DIR}/plugins/review/shared/scripts/guide.md"'
"#;
    project.write("weaft.yaml", format!("{manifest}{hooks}"));
    // Only rendering makes the shebang recognizable by the hook linter.
    let script = "#!/bin/{{ 'bash' if host.id == 'claude-code' else 'false' }}\necho ${CLAUDE_PLUGIN_ROOT}\n";
    project.root_file("shared/guide.md", script);
    project.root_file("shared/scripts/guide.md", script);

    let run = project.cmd("lint", "claude-code").assert().success();
    let log = stderr(run.get_output());
    let executable = "plugins/review/shared/scripts/guide.md";
    for path in ["plugins/review/shared/guide.md", executable] {
        assert!(
            log.lines().any(|line| line.starts_with("warning[WLH003 ")
                && line.contains(&format!("`{path}` line 2 expands an unquoted hook root"))),
            "{path}: {log}"
        );
    }
    assert!(
        log.lines().any(|line| line.starts_with("warning[WLH002 ")
            && line.contains(
                "direct hook script `plugins/review/shared/guide.md` has no Unix execute bit"
            )),
        "{log}"
    );
    assert!(
        !log.lines()
            .any(|line| line.starts_with("warning[WLH002 ") && line.contains(executable)),
        "{log}"
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "compares four documents across the two host and parameter dimensions"
)]
fn pinned_port_root_markdown_keeps_legacy_workflow_content_per_host_and_parameter() {
    const HOST: &str = "mz-base/shared/host-t3.md";
    const GATE: &str = "mz-gov/shared/approval-gate.md";
    const REPORT: &str = "mz-dev-git/references/branch_review_report.md";
    const WAVE: &str = "mz-dev-git/references/branch_review_wave_b.md";
    let fixtures =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/port_plugin_files");
    let project = Collection::new("claude-code, codex");
    let manifest = String::from_utf8(project.file("weaft.yaml")).unwrap();
    project.write(
        "weaft.yaml",
        format!("{manifest}parameters:\n  t3: {{type: bool, default: false}}\n"),
    );
    for plugin in ["mz-base", "mz-gov", "mz-dev-git"] {
        project.plugin(plugin, true);
    }
    for path in [HOST, GATE, REPORT, WAVE] {
        project.write(
            &format!("plugins/{path}"),
            fs::read(fixtures.join("authored").join(path)).unwrap(),
        );
    }
    project.write(
        "fragments/h.j2",
        fs::read(fixtures.join("authored/fragments/h.j2")).unwrap(),
    );

    for host in ["claude-code", "codex"] {
        let host_expectations = fixtures.join("expected").join(host);
        let gate = fs::read_to_string(host_expectations.join("approval-gate.md")).unwrap();
        let host_notes = fs::read_to_string(host_expectations.join("host-t3.md")).unwrap();
        let report = fs::read_to_string(fixtures.join("expected/branch_review_report.md")).unwrap();
        let mut wave =
            fs::read_to_string(fixtures.join("expected/branch_review_wave_b.md")).unwrap();
        if host == "codex" {
            wave = wave
                .replace("${CLAUDE_PLUGIN_ROOT}", "${PLUGIN_ROOT}")
                .replace("model **opus**", "model **gpt-6.2-sol**");
        }
        for enabled in [false, true] {
            let out = format!("parity-{host}-{enabled}");
            let mut command = weaft();
            command
                .current_dir(&project.0.0)
                .args(["build", "--target", host, "--out", &out]);
            if enabled {
                command.args(["--param", "t3=true"]);
            }
            command.assert().success();
            let package = project.0.0.join(out).join(host).join("plugins");
            let expected_gate = if enabled {
                gate.clone()
            } else {
                default_approval_gate(&gate)
            };
            for (path, expected) in [(GATE, &expected_gate), (REPORT, &report), (WAVE, &wave)] {
                let actual = fs::read_to_string(package.join(path))
                    .unwrap_or_else(|error| panic!("{host}/{enabled}/{path}: {error}"));
                assert_legacy_content(&actual, expected, &format!("{host}/{enabled}/{path}"));
            }
            if enabled {
                let actual = fs::read_to_string(package.join(HOST)).unwrap();
                assert_legacy_content(&actual, &host_notes, host);
            } else {
                assert!(
                    !package.join(HOST).exists(),
                    "{host}: {HOST} must be physically absent"
                );
            }
        }
    }
}

fn default_approval_gate(t3: &str) -> String {
    t3.lines()
        .map(|line| {
            if let Some((common, _)) = line.split_once(" **Under T3 Code**") {
                common.to_owned()
            } else {
                line.replace("; through `send_to_user` on T3 Code, see below", "")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn assert_legacy_content(actual: &str, expected: &str, context: &str) {
    assert!(
        !actual.contains("{%") && !actual.contains("{{") && !actual.contains("fragments/h.j2"),
        "{context}"
    );
    let actual: Vec<_> = actual.trim().lines().map(str::trim_end).collect();
    let expected: Vec<_> = expected.trim().lines().map(str::trim_end).collect();
    for (i, (actual_line, expected_line)) in actual.iter().zip(&expected).enumerate() {
        assert_eq!(actual_line, expected_line, "{context} line {}", i + 1);
    }
    assert_eq!(
        actual.len(),
        expected.len(),
        "{context}: expected complete content"
    );
}

#[cfg(unix)]
#[test]
fn root_files_dereference_only_contained_symlinks_in_shipping_and_template_loading() {
    use std::os::unix::fs::symlink;

    let project = Collection::new("claude-code");
    let review = project.0.0.join("plugins/review");
    project.root_file("partials/local.md", "Local notes for {{ host.id }}.\n");
    project.root_file("shared/guide.md", "{% include 'partials/alias.md' %}\n");
    project.root_file("shared/raw.txt", b"Raw notes.\r\n");
    symlink("local.md", review.join("partials/alias.md")).unwrap();
    symlink("raw.txt", review.join("shared/alias.txt")).unwrap();
    project.cmd("build", "claude-code").assert().success();
    let output = project.0.0.join("out/claude-code/plugins/review/shared");
    assert!(
        fs::symlink_metadata(output.join("alias.txt"))
            .unwrap()
            .file_type()
            .is_file()
    );
    assert_eq!(
        fs::read(output.join("alias.txt")).unwrap(),
        b"Raw notes.\r\n"
    );
    let guide = fs::read_to_string(output.join("guide.md")).unwrap();
    assert!(guide.contains("Local notes for claude-code."), "{guide}");

    project.plugin("sibling", true);
    project.write(
        "plugins/sibling/private/foreign.j2",
        "{% set secret = 'foreign' %}\n",
    );
    fs::create_dir(review.join("private")).unwrap();
    symlink(
        "../../sibling/private/foreign.j2",
        review.join("private/alias.j2"),
    )
    .unwrap();
    project.root_file(
        "shared/guide.md",
        "{% import 'private/alias.j2' as foreign %}{{ foreign.secret }}\n",
    );
    let run = project.cmd("build", "claude-code").assert().code(1);
    let log = stderr(run.get_output());
    for path in [
        "shared/guide.md",
        "private/alias.j2",
        "sibling/private/foreign.j2",
    ] {
        assert!(log.contains(path), "{path}: {log}");
    }
}

#[cfg(unix)]
#[test]
fn root_file_walk_rejects_sibling_links_external_links_and_directory_cycles() {
    use std::os::unix::fs::symlink;

    for (link, source) in [
        ("shared/sibling.txt", "../../sibling/shared/foreign.txt"),
        ("shared/external.txt", "../../../outside.txt"),
        ("shared/cycle", "."),
    ] {
        let project = Collection::new("claude-code");
        project.plugin("sibling", true);
        project.write("plugins/sibling/shared/foreign.txt", "Outside owner.");
        project.write("plugins/review/shared/local.txt", "Inside owner.");
        let outside = Scratch::new();
        let target = outside.0.join("outside.txt");
        write(&target, "Outside project.");
        let source = if source == "../../../outside.txt" {
            target.as_path()
        } else {
            std::path::Path::new(source)
        };
        symlink(source, project.0.0.join("plugins/review").join(link)).unwrap();
        let run = project
            .cmd("build", "claude-code")
            .timeout(std::time::Duration::from_secs(15))
            .assert()
            .code(1);
        let log = stderr(run.get_output());
        assert!(log.contains(link) || log.contains("cycle"), "{link}: {log}");
        assert!(!project.0.0.join("out/claude-code").exists());
    }
}

#[test]
fn removed_host_only_variant_leaves_stale_files_out_of_fresh_output_and_sidecars() {
    let project = Collection::new("codex");
    let authored = "scripts/only##codex.sh";
    let emitted = "plugins/review/scripts/only.sh";
    project.root_file(authored, b"#!/bin/sh\n");
    project
        .cmd("build", "codex")
        .arg("--sourcemap")
        .assert()
        .success();
    assert_eq!(
        project.file(&format!("out/codex/{emitted}")),
        b"#!/bin/sh\n"
    );
    fs::remove_file(project.0.0.join("plugins/review").join(authored)).unwrap();
    project
        .cmd("build", "codex")
        .arg("--sourcemap")
        .assert()
        .success();
    assert_eq!(
        project.file(&format!("out/codex/{emitted}")),
        b"#!/bin/sh\n"
    );
    assert!(
        !project.sidecar("codex")["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["path"] == emitted)
    );
    weaft()
        .current_dir(&project.0.0)
        .args(["build", "--target", "codex", "--out", "fresh"])
        .assert()
        .success();
    assert!(!project.0.0.join("fresh/codex").join(emitted).exists());
}

#[test]
fn invalid_variant_and_independent_budgeted_render_error_share_a_lint_report() {
    let project = Collection::new("claude-code");
    project.root_file(
        "skills/review/SKILL.md",
        format!("{SKILL}{{{{ missing_artifact }}}}\n"),
    );
    project.root_file("scripts/x##typo.sh", "Invalid variant.");
    let run = project.cmd("lint", "claude-code").assert().code(1);
    let log = stderr(run.get_output());
    assert!(
        log.lines()
            .any(|line| line.contains("WLT001") && line.contains("missing_artifact")),
        "{log}"
    );
    assert!(
        log.lines()
            .any(|line| has_rule(line, "error", MALFORMED_VARIANT)
                && line.contains("scripts/x##typo.sh")
                && line.contains("claude-code")),
        "{log}"
    );
}

#[test]
fn repeated_multi_host_builds_preserve_root_file_bytes_and_relative_sourcemaps() {
    let project = Collection::new("claude-code, codex");
    project.root_file("scripts/prepare.sh", "#!/bin/sh\n");
    project.root_file("scripts/prepare##codex.sh", "#!/bin/bash\r\n");
    project.root_file("shared/guide.md", "Guide for {{ host.id }}.\n");
    project.root_file("icon.WebP", ICON);
    for name in ["one", "two"] {
        project.root_file(
            &format!("instructions/{name}.md"),
            format!(
                "---\nname: {name}\ndescription: Workspace guidelines.\n---\nInstructions {name}.\n"
            ),
        );
    }
    for out in ["one", "two"] {
        weaft()
            .current_dir(&project.0.0)
            .args(["build", "--sourcemap", "--out", out])
            .assert()
            .success();
    }
    let first = inventory(&project.0.0.join("one"));
    assert_eq!(first, inventory(&project.0.0.join("two")));
    assert_eq!(
        first["claude-code/plugins/review/.claude-plugin/icon.webp"].as_deref(),
        Some(ICON)
    );
    let agents = std::str::from_utf8(first["codex/AGENTS.md"].as_deref().unwrap()).unwrap();
    assert!(
        agents.contains("Instructions one.") && agents.contains("Instructions two."),
        "{agents}"
    );
    let scratch_path = project.0.0.to_str().unwrap();
    for host in ["claude-code", "codex"] {
        let path = format!(".weaft/{host}.sourcemap.json");
        let map = std::str::from_utf8(first[&path].as_deref().unwrap()).unwrap();
        assert!(!map.contains(scratch_path), "{map}");
        assert!(map.contains("plugins/review/shared/guide.md"), "{map}");
    }
}

#[test]
fn flat_project_root_files_keep_their_preexisting_scope() {
    let project = Scratch::new();
    write(
        &project.0.join("weaft.yaml"),
        "name: flat-root\nversion: 1.0.0\ntargets: {supported: [claude-code]}\n",
    );
    write(&project.0.join("skills/review/SKILL.md"), SKILL);
    let compile = |out: &str| {
        zip_support::build(&project.0, &project.0.join(out), "claude-code")
            .assert()
            .success();
        inventory(&project.0.join(out).join("claude-code"))
    };
    let before = compile("before");
    for path in [
        "scripts/x##unknown.sh",
        "shared/invalid.md",
        "README.md",
        "icon.gif",
    ] {
        write(&project.0.join(path), "{{ invalid_template");
    }
    assert_eq!(before, compile("after"));
}

#[test]
fn templated_readme_uses_the_host_and_tracks_its_source() {
    let project = Collection::new("codex");
    project.root_file("README.md.j2", "Guide for {{ host.id }}.\n");
    project
        .cmd("build", "codex")
        .arg("--sourcemap")
        .assert()
        .success();
    let key = "plugins/review/README.md";
    let expected = b"Guide for codex.\n";
    assert_eq!(project.file(&format!("out/codex/{key}")), expected);
    assert!(
        project
            .sidecar("codex")
            .to_string()
            .contains("README.md.j2")
    );
    assert_eq!(
        project.zip("codex")[key].as_deref(),
        Some(expected.as_slice())
    );
    let preview = project.cmd("preview", "codex").assert().success();
    assert!(stdout(preview.get_output()).contains("Guide for codex."));
}

#[test]
fn templated_readme_rejects_a_literal_sibling() {
    let project = Collection::new("codex");
    project.root_file("README.md", "Literal");
    project.root_file("README.md.j2", "Template");
    let out = project.cmd("build", "codex").assert().failure();
    assert!(stderr(out.get_output()).contains("README.md.j2"));
}

use super::*;

use crate::support::template_imports::flat_stderr;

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
fn variant_collisions_preserve_failed_host_and_publish_the_later_host() {
    let project = Collection::new("claude-code, codex");
    project.root_file("skills/review/scripts/run.sh", "Initial script.\n");
    project
        .cmd("build", "claude-code")
        .arg("--sourcemap")
        .assert()
        .success();
    project.zip("claude-code");
    let previous = inventory(&project.0.join("out/claude-code"));
    let sidecar = project.file("out/.weaft/claude-code.sourcemap.json");
    let archive = project.file("out/claude-code.zip");
    fs::remove_file(
        project
            .0
            .join("plugins/review/skills/review/scripts/run.sh"),
    )
    .unwrap();
    let variant = "skills/review/scripts/run##claude-code.sh";
    let asset = "assets/scripts/run.sh";
    project.root_file(variant, "Claude variant.\n");
    project.root_file(asset, "Legacy asset.\n");

    let run = weaft()
        .current_dir(&project.0)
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
    assert_eq!(inventory(&project.0.join("out/claude-code")), previous);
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
            .join("out/codex/.agents/plugins/marketplace.json")
            .is_file()
    );
    assert!(project.0.join("out/.weaft/codex.sourcemap.json").is_file());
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
    let cursor_dir = inventory(&project.0.join("out/cursor"));
    let cursor_zip = read_stored_zip(&project.0.join("out/cursor.zip"));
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
    let log = flat_stderr(codex.get_output()).replace('\\', "/");
    assert!(
        log.contains("codex: render error in `plugins/review/references/bad.md` invalid frontmatter in plugins/review/references/bad.md"),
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
    let dir = project.0.join("out/claude-code/plugins/review");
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
    let log = flat_stderr(run.get_output());
    assert!(
        log.contains("plugin `excluded`: multiple icon files: `icon.png` and `icon.svg`"),
        "{log}"
    );
    fs::remove_file(project.0.join("plugins/excluded/icon.svg")).unwrap();
    fs::remove_file(project.0.join("plugins/excluded/icon.png")).unwrap();
    project.write("plugins/excluded/icon.gif", ICON);
    let run = project
        .cmd("tokens", "codex")
        .args(["--plugin", "review"])
        .assert()
        .code(1);
    let log = flat_stderr(run.get_output());
    assert!(
        log.contains(
            "plugin `excluded`: `icon.gif` must be a regular icon file with one of: \
             png, svg, jpg, jpeg, webp"
        ),
        "{log}"
    );
}

#[test]
fn package_icon_requires_a_surviving_primary_artifact() {
    let project = Collection::new("claude-code");
    project.plugin("icon-only", false);
    project.write("plugins/icon-only/icon.PNG", ICON);
    project.root_file("icon.PNG", ICON);

    project.cmd("build", "claude-code").assert().success();
    let mut directory = inventory(&project.0.join("out/claude-code"));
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
    for expr in ["host.kind.layout", "skill.name", "missing_value"] {
        let project = Collection::new("claude-code");
        project.root_file("shared/context.md", format!("{{{{ {expr} }}}}\n"));
        let result = project.cmd("build", "claude-code").assert().code(1);
        let log = stderr(result.get_output());
        assert!(
            log.contains("claude-code")
                && log.contains("review/shared/context.md")
                && log.contains("undefined value"),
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
        let dir = inventory(&project.0.join(format!("out/{host}")));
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

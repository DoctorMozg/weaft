use super::*;

const MERGED_GUIDE: &str = "plugins/sibling/instructions/guide.md";

const MERGED_SKILL: &str = "plugins/sibling/skills/merged/SKILL.md";

const CLAUDE_GUIDE: &str = "plugins/sibling/instructions/other-host.md";

const UNRELATED_HELPER: &str = "plugins/sibling/agents/helper.md";

const DISABLED_HOST_GUIDE: &str = "plugins/sibling/instructions/disabled-host.md";

fn merged_sibling_fixture() -> Collection {
    let project = Collection::new();
    let root = &project.0;
    let manifest = root.join("weaft.yaml");
    let settings = std::fs::read_to_string(&manifest).unwrap();
    write(
        &manifest,
        format!("{settings}lint: {{rules: {{WLC003: error, WLC005: error}}}}\n"),
    );
    write(&root.join("plugins/sibling/plugin.yaml"), META);
    write(
        &root.join(MERGED_GUIDE),
        "---\nname: guide\ndescription: Guides reviews.\ntargets: {supported: [codex], codex: {review_typo: true}}\n---\nMERGED-GUIDE\n",
    );
    write(
        &root.join(MERGED_SKILL),
        "---\nname: merged\ndescription: Reviews files.\nmerged_typo: true\ntargets: {supported: [agents-md], agents-md: {description: Unread description.}}\n---\nMERGED-SKILL\n",
    );
    write(
        &root.join(UNRELATED_HELPER),
        "---\nname: helper\ndescription: Helps reviewers.\ntargets: {supported: [codex], codex: {sibling_typo: true}}\n---\nUNRELATED-HELPER\n",
    );
    write(
        &root.join(CLAUDE_GUIDE),
        "---\nname: other-host\ndescription: Guides Claude reviews.\ntargets: {supported: [claude-code], codex: {claude_guide_typo: true}}\n---\nCLAUDE-GUIDE\n",
    );
    write(
        &root.join(DISABLED_HOST_GUIDE),
        "---\nname: disabled-host\ndescription: Guides Antigravity reviews.\ntargets: {supported: [antigravity], codex: {disabled_host_typo: true}}\n---\nDISABLED-HOST-GUIDE\n",
    );
    project
}

fn assert_filtered_preview_contains_contributors(project: &Collection) {
    for (host, path, marker) in [
        ("codex", "AGENTS.md", "MERGED-GUIDE"),
        ("agents-md", "AGENTS.md", "MERGED-SKILL"),
        ("claude-code", "CLAUDE.md", "CLAUDE-GUIDE"),
    ] {
        let preview = project
            .cmd("preview", host)
            .args(["--plugin", "review"])
            .output()
            .unwrap();
        assert!(preview.status.success(), "{host}: {}", stderr(&preview));
        let body = String::from_utf8(preview.stdout).unwrap();
        let section_header = format!("{path} ===\n");
        let section = body
            .split("\n# === ")
            .find_map(|section| section.strip_prefix(&section_header))
            .unwrap_or_else(|| panic!("{host} missing {path}:\n{body}"));
        assert!(
            section.contains(marker)
                && !body.contains("UNRELATED-HELPER")
                && !body.contains("DISABLED-HOST-GUIDE"),
            "{host}: {body}"
        );
        assert_eq!(
            body.contains("CLAUDE-GUIDE"),
            host == "claude-code",
            "{host}: {body}"
        );
    }
}

fn full_lint_sibling_findings(full_log: &str) -> Vec<&str> {
    let expected = [
        ("error[WLC005 ", "targets.codex.review_typo", MERGED_GUIDE),
        (
            "error[WLC003 ",
            "targets.agents-md.description",
            MERGED_SKILL,
        ),
        ("error[WLC005 ", "unknown field `merged_typo`", "(merged)"),
        (
            "error[WLC005 ",
            "targets.codex.claude_guide_typo",
            CLAUDE_GUIDE,
        ),
        (
            "error[WLC005 ",
            "targets.codex.sibling_typo",
            UNRELATED_HELPER,
        ),
        (
            "error[WLC005 ",
            "targets.codex.disabled_host_typo",
            DISABLED_HOST_GUIDE,
        ),
    ];
    expected
        .iter()
        .map(|(rule, field, attribution)| {
            let lines: Vec<_> = full_log
                .lines()
                .filter(|line| {
                    line.starts_with(rule)
                        && line.contains("]: [sibling] ")
                        && line.contains(field)
                        && line.contains(attribution)
                })
                .collect();
            assert_eq!(lines.len(), 1, "{field}: {full_log}");
            lines[0]
        })
        .collect()
}

fn assert_skill_variant_include_rejected(template: &str, alias: bool, literal: bool) {
    let mut unexpected = Vec::new();
    for collection in [false, true] {
        let (project, skill) = skill_fixture(collection);
        let dir = project.0.join(skill);
        write(&dir.join("SKILL.md"), format!("{SKILL}{template}"));
        write(
            &dir.join("scripts/run##codex.sh"),
            if literal && !alias {
                "Codex-only {{ params.undefined }}"
            } else {
                "Codex-only {{ host.id }}"
            },
        );
        #[cfg(unix)]
        if alias {
            std::os::unix::fs::symlink("run##codex.sh", dir.join("scripts/helper.sh")).unwrap();
        }
        for host in ["claude-code", "codex"] {
            for subcommand in ["preview", "build"] {
                let output = project.cmd(subcommand, host).output().unwrap();
                let log = stderr(&output);
                let stdout = String::from_utf8_lossy(&output.stdout);
                if output.status.code() != Some(1)
                    || !log.contains("separate include path")
                    || !log
                        .replace(char::is_whitespace, "")
                        .contains("scripts/run##codex.sh")
                    || (literal && !alias && !log.contains("WLP019"))
                    || stdout.contains("Codex-only")
                {
                    unexpected.push(format!("{skill} {host} {subcommand}: {log}\n{stdout}"));
                }
            }
        }
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}

fn assert_host_excluded_variant_rejected(project: &Collection, malformed: &str) {
    let mut unexpected = Vec::new();
    for subcommand in ["build", "preview"] {
        let output = project.cmd(subcommand, "claude-code").output().unwrap();
        let log = stderr(&output);
        if output.status.code() != Some(1)
            || !log.lines().any(|line| {
                line.contains("WLP019") && line.contains(malformed) && line.contains("claude-code")
            })
        {
            unexpected.push(format!("{subcommand}: {log}"));
        }
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}

#[test]
fn filtered_lint_retains_field_findings_for_merged_sibling_artifacts() {
    let project = merged_sibling_fixture();
    assert_filtered_preview_contains_contributors(&project);
    let full = project.cmd("lint", "").output().unwrap();
    let full_log = stderr(&full);
    assert_eq!(full.status.code(), Some(1), "{full_log}");
    let sibling_findings = full_lint_sibling_findings(&full_log);
    let selected = project
        .cmd("lint", "")
        .args(["--plugin", "review"])
        .output()
        .unwrap();
    let selected_log = stderr(&selected);
    let fields: Vec<_> = selected_log
        .lines()
        .filter(|line| line.starts_with("error[WLC003 ") || line.starts_with("error[WLC005 "))
        .collect();
    assert_eq!(selected.status.code(), Some(1), "{selected_log}");
    for line in &sibling_findings[..4] {
        assert!(fields.contains(line), "missing {line}\n{selected_log}");
    }
    assert_eq!(fields.len(), 4, "{selected_log}");
    for excluded_typo in ["sibling_typo", "disabled_host_typo"] {
        assert!(!selected_log.contains(excluded_typo), "{selected_log}");
    }
}

#[test]
fn plugin_markdown_cannot_render_an_authored_variant() {
    let project = Collection::new();
    project.root_file("shared/guide.md", "{% include 'scripts/run##codex.sh' %}");
    project.root_file("scripts/run##codex.sh", "Codex-only script bytes.");
    for host in ["claude-code", "codex"] {
        for subcommand in ["preview", "build"] {
            let output = project.cmd(subcommand, host).output().unwrap();
            let log = stderr(&output);
            assert!(
                output.status.code() == Some(1)
                    && log.contains("shared/guide.md")
                    && log.contains("scripts/run##codex.sh")
                    && log.contains("separate include path"),
                "{host} {subcommand}: {log}\n{}",
                String::from_utf8_lossy(&output.stdout)
            );
        }
    }
    assert!(
        !project
            .0
            .join("out/claude-code/plugins/review/shared/guide.md")
            .exists()
    );
}

#[test]
fn skill_allowance_does_not_hide_a_plugin_root_link_finding() {
    let project = Collection::new();
    let manifest = project.0.join("weaft.yaml");
    let original = std::fs::read_to_string(&manifest).unwrap();
    write(
        &manifest,
        format!(
            "{original}lint: {{rules: {{WLX006: error}}, allow: {{WLX006: ['skill:review']}}}}\n"
        ),
    );
    project.root_file("shared/guide.md", "[helper](../scripts/missing.sh)\n");
    let output = project.cmd("lint", "").output().unwrap();
    let log = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        stderr(&output)
    );
    assert!(
        output.status.code() == Some(1)
            && log.lines().any(|line| {
                line.contains("error[WLX006")
                    && line.contains("]: [review]")
                    && line.contains("(plugins/review/shared/guide.md → claude-code)")
            }),
        "{log}"
    );
}

#[test]
fn single_host_commands_validate_skills_without_placement_on_that_host() {
    let project = Collection::new();
    project.root_file(
        "skills/review/SKILL.md",
        SKILL.replace(
            "---\nReview",
            "targets: {supported: [codex, agents-md]}\n---\nReview",
        ),
    );
    let malformed = "skills/review/scripts/run##cdoex.sh";
    project.root_file(malformed, "Malformed variant.");
    let mut unexpected = Vec::new();
    for host in ["claude-code", "agents-md"] {
        for subcommand in ["build", "preview"] {
            let output = project.cmd(subcommand, host).output().unwrap();
            let log = stderr(&output);
            if output.status.code() != Some(1)
                || !log.lines().any(|line| {
                    line.contains("WLP019") && line.contains(malformed) && line.contains(host)
                })
            {
                unexpected.push(format!(
                    "{host} {subcommand}: {log}\n{}",
                    String::from_utf8_lossy(&output.stdout)
                ));
            }
        }
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}

#[test]
#[cfg(unix)]
fn non_utf8_marked_plugin_basename_is_malformed() {
    use std::ffi::OsStr;
    use std::fs;
    use std::os::unix::ffi::OsStrExt;

    let project = Collection::new();
    let basename = OsStr::from_bytes(b"run\xff##codex.sh");
    let scripts = project.0.join("plugins/review/scripts");
    let authored = scripts.join(basename);
    assert_eq!(
        weaft_hosts::variants::variant_path(&authored),
        Err("variant file name is not UTF-8".into())
    );
    fs::create_dir_all(scripts).unwrap();
    if let Err(error) = fs::write(&authored, "Codex-only script bytes.") {
        // APFS can reject these bytes before they reach the directory walk.
        if cfg!(target_os = "macos") && error.raw_os_error() == Some(92) {
            return;
        }
        panic!("could not create variant fixture {authored:?}: {error}");
    }
    let output = project.cmd("build", "claude-code").output().unwrap();
    let log = stderr(&output);
    assert!(
        output.status.code() == Some(1)
            && log.lines().any(|line| {
                line.contains("WLP019") && line.contains("##codex.sh") && line.contains("UTF-8")
            }),
        "{log}\n{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        !project
            .0
            .join("out/claude-code/plugins/review/scripts")
            .join(basename)
            .exists()
    );
}

#[test]
fn skill_literal_variant_include_reports_wlp019() {
    assert_skill_variant_include_rejected("{% include 'scripts/run##codex.sh' %}", false, true);
}

#[test]
fn skill_computed_variant_include_cannot_render() {
    assert_skill_variant_include_rejected(
        "{% set helper = 'scripts/run##codex.sh' %}{% include helper %}",
        false,
        false,
    );
}

#[test]
#[cfg(unix)]
fn skill_literal_alias_of_variant_cannot_render() {
    assert_skill_variant_include_rejected("{% include 'scripts/helper.sh' %}", true, true);
}

#[test]
fn ordinary_includes_keep_working() {
    for collection in [false, true] {
        let (project, skill) = skill_fixture(collection);
        let dir = project.0.join(skill);
        write(
            &dir.join("SKILL.md"),
            format!("{SKILL}{{% include 'scripts/helper.sh' %}}"),
        );
        write(&dir.join("scripts/helper.sh"), "Unmarked {{ host.id }}");
        let root = if collection { "plugins/review" } else { "" };
        let root = project.0.join(root);
        write(
            &root.join("skills/ordinary.md"),
            "---\nname: ordinary\ndescription: Ordinary skill.\n---\n{% include 'partial##codex.txt' %}",
        );
        write(&root.join("partial##codex.txt"), "Ordinary {{ host.id }}");

        let output = project.cmd("preview", "claude-code").output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success()
                && stdout.contains("Unmarked claude-code")
                && stdout.contains("Ordinary claude-code"),
            "{}\n{stdout}",
            stderr(&output)
        );
    }
}

#[test]
fn host_excluded_flat_skill_still_validates_variant_names() {
    let (project, skill) = skill_fixture(false);
    let dir = project.0.join(skill);
    write(
        &dir.join("SKILL.md"),
        SKILL.replace("---\nReview", "targets: {supported: [codex]}\n---\nReview"),
    );
    let malformed = format!("{skill}/scripts/run##cdoex.sh");
    write(&project.0.join(&malformed), "Malformed variant.");
    assert_host_excluded_variant_rejected(&project, &malformed);
}

#[test]
fn host_excluded_included_plugin_still_validates_root_variant_names() {
    let project = Collection::new();
    project.root_file(
        "plugin.yaml",
        format!("{META}targets: {{supported: [codex]}}\n"),
    );
    let malformed = "scripts/run##cdoex.sh";
    project.root_file(malformed, "Malformed variant.");
    assert_host_excluded_variant_rejected(&project, malformed);
}

#[test]
fn preview_summarizes_svg_icon_without_printing_its_body() {
    let project = Collection::new();
    let svg = "<svg xmlns='http://www.w3.org/2000/svg'></svg>";
    project.root_file("icon.SVG", svg);

    let output = project.cmd("preview", "claude-code").output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let icon_summary = format!(
        "# === plugins/review/.claude-plugin/icon.svg ({} bytes) ===",
        svg.len()
    );
    assert!(
        output.status.success()
            && stdout.lines().filter(|line| *line == icon_summary).count() == 1
            && stdout.matches(".claude-plugin/icon.svg").count() == 2
            && stdout
                .lines()
                .any(|line| line == r#"  "icon": "./.claude-plugin/icon.svg","#)
            && !stdout.contains(svg),
        "{}\n{stdout}",
        stderr(&output)
    );
}

#[test]
#[cfg(unix)]
fn plugin_root_walk_prunes_hidden_alias_before_visiting_children() {
    let project = Collection::new();
    project.root_file("shared/guide.md", "Visible guide.");
    project.root_file(".internal/hidden.md", "Hidden guide.");
    let root = project.0.join("plugins/review");
    std::os::unix::fs::symlink("../.internal", root.join("shared/alias")).unwrap();
    std::os::unix::fs::symlink("missing", root.join(".internal/dangling")).unwrap();
    write(&project.0.join("plugins/other/plugin.yaml"), META);
    write(
        &project.0.join("plugins/other/skills/other/SKILL.md"),
        SKILL.replace("name: review", "name: other"),
    );

    let mut unexpected = Vec::new();
    for (subcommand, filter, shown) in [
        ("preview", &[][..], "Visible guide."),
        (
            "preview",
            &["--plugin", "other"][..],
            "skills/other/SKILL.md",
        ),
        ("tokens", &[][..], "other:"),
        ("tokens", &["--plugin", "other"][..], "other:"),
    ] {
        let output = project
            .cmd(subcommand, "claude-code")
            .args(filter)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        if !output.status.success() || stdout.contains("Hidden guide.") || !stdout.contains(shown) {
            unexpected.push(format!(
                "{subcommand} {filter:?}: {}\n{stdout}",
                stderr(&output)
            ));
        }
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}

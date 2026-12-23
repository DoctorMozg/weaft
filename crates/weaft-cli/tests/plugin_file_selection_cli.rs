//! Regression coverage for plugin-root file planning and attribution.

#[expect(dead_code, reason = "this suite uses only part of the shared fixture")]
mod zip_support;

use assert_cmd::Command;
use std::process::Output;
use zip_support::files::{Scratch, write};
use zip_support::weaft;

const META: &str = "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\n";
const SKILL: &str = "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n";

struct Collection(Scratch);

impl Collection {
    fn new() -> Self {
        let project = Self(Scratch::new());
        write(
            &project.0.0.join("weaft.yaml"),
            "name: root-files-fixture\nversion: 0.1.0\ntargets: {supported: [claude-code, codex, agents-md]}\nplugins_dir: plugins\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n",
        );
        project.root_file("plugin.yaml", META);
        project.root_file("skills/review/SKILL.md", SKILL);
        project
    }

    fn root_file(&self, path: &str, content: impl AsRef<[u8]>) {
        write(&self.0.0.join("plugins/review").join(path), content);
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
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).replace('\\', "/")
}

const MERGED_GUIDE: &str = "plugins/sibling/instructions/guide.md";
const MERGED_SKILL: &str = "plugins/sibling/skills/merged/SKILL.md";
const CLAUDE_GUIDE: &str = "plugins/sibling/instructions/other-host.md";
const UNRELATED_HELPER: &str = "plugins/sibling/agents/helper.md";
const DISABLED_HOST_GUIDE: &str = "plugins/sibling/instructions/disabled-host.md";

fn merged_sibling_fixture() -> Collection {
    let project = Collection::new();
    let root = &project.0.0;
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
                !output.status.success()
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
            .0
            .join("out/claude-code/plugins/review/shared/guide.md")
            .exists()
    );
}

#[test]
fn skill_allowance_does_not_hide_a_plugin_root_link_finding() {
    let project = Collection::new();
    let manifest = project.0.0.join("weaft.yaml");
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
        !output.status.success()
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
            if output.status.success()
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
    let scripts = project.0.0.join("plugins/review/scripts");
    let authored = scripts.join(basename);
    assert_eq!(
        weaft_core::companions::variant_path(&authored),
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
        !output.status.success()
            && log.lines().any(|line| {
                line.contains("WLP019") && line.contains("##codex.sh") && line.contains("UTF-8")
            }),
        "{log}\n{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        !project
            .0
            .0
            .join("out/claude-code/plugins/review/scripts")
            .join(basename)
            .exists()
    );
}

fn skill_fixture(collection: bool) -> (Collection, &'static str) {
    let project = Collection::new();
    if collection {
        (project, "plugins/review/skills/review")
    } else {
        write(
            &project.0.0.join("weaft.yaml"),
            "name: flat-fixture\nversion: 0.1.0\ntargets: {supported: [claude-code, codex]}\n",
        );
        (project, "skills/review")
    }
}

fn assert_skill_variant_include_rejected(template: &str, alias: bool, literal: bool) {
    let mut unexpected = Vec::new();
    for collection in [false, true] {
        let (project, skill) = skill_fixture(collection);
        let dir = project.0.0.join(skill);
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
                if output.status.success()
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
        let dir = project.0.0.join(skill);
        write(
            &dir.join("SKILL.md"),
            format!("{SKILL}{{% include 'scripts/helper.sh' %}}"),
        );
        write(&dir.join("scripts/helper.sh"), "Unmarked {{ host.id }}");
        let root = if collection { "plugins/review" } else { "" };
        let root = project.0.0.join(root);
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
    let dir = project.0.0.join(skill);
    write(
        &dir.join("SKILL.md"),
        SKILL.replace("---\nReview", "targets: {supported: [codex]}\n---\nReview"),
    );
    let malformed = format!("{skill}/scripts/run##cdoex.sh");
    write(&project.0.0.join(&malformed), "Malformed variant.");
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

fn assert_host_excluded_variant_rejected(project: &Collection, malformed: &str) {
    let mut unexpected = Vec::new();
    for subcommand in ["build", "preview"] {
        let output = project.cmd(subcommand, "claude-code").output().unwrap();
        let log = stderr(&output);
        if output.status.success()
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
    let root = project.0.0.join("plugins/review");
    std::os::unix::fs::symlink("../.internal", root.join("shared/alias")).unwrap();
    std::os::unix::fs::symlink("missing", root.join(".internal/dangling")).unwrap();
    write(&project.0.0.join("plugins/other/plugin.yaml"), META);
    write(
        &project.0.0.join("plugins/other/skills/other/SKILL.md"),
        SKILL.replace("name: review", "name: other"),
    );

    let mut unexpected = Vec::new();
    for (subcommand, filter) in [
        ("preview", &[][..]),
        ("preview", &["--plugin", "other"][..]),
        ("tokens", &[][..]),
        ("tokens", &["--plugin", "other"][..]),
    ] {
        let output = project
            .cmd(subcommand, "claude-code")
            .args(filter)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        if !output.status.success()
            || stdout.contains("Hidden guide.")
            || (subcommand == "preview" && filter.is_empty() && !stdout.contains("Visible guide."))
        {
            unexpected.push(format!(
                "{subcommand} {filter:?}: {}\n{stdout}",
                stderr(&output)
            ));
        }
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}

#[test]
#[cfg(unix)]
fn collection_artifacts_reject_plugin_variants_and_aliases() {
    let mut unexpected = Vec::new();
    for artifact in ["skills/flat.md", "agents/worker.md"] {
        for include in ["scripts/show##codex.sh", "scripts/show-alias.sh"] {
            let project = Collection::new();
            project.root_file("scripts/show##codex.sh", "Codex-only {{ host.id }}");
            std::os::unix::fs::symlink(
                "show##codex.sh",
                project.0.0.join("plugins/review/scripts/show-alias.sh"),
            )
            .unwrap();
            project.root_file(
                artifact,
                format!(
                    "---\nname: worker\ndescription: Reviews files.\n---\n{{% include '{include}' %}}"
                ),
            );
            for host in ["claude-code", "codex"] {
                for subcommand in ["build", "preview"] {
                    let output = project.cmd(subcommand, host).output().unwrap();
                    let log = stderr(&output);
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    if output.status.success()
                        || !log.contains("WLP019")
                        || !log.contains("separate include path")
                        || !log.contains("show##codex.sh")
                        || stdout.contains("Codex-only")
                    {
                        unexpected.push(format!(
                            "{artifact} {include} {host} {subcommand}: {log}\n{stdout}"
                        ));
                    }
                }
            }
        }
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}

#[test]
#[cfg(unix)]
fn aliased_fragment_directory_does_not_register_raw_variants() {
    let project = Collection::new();
    project.root_file("scripts/show##codex.sh", "Codex-only {{ host.id }}");
    project.root_file("scripts/plain.txt", "Ordinary {{ host.id }}");
    project.root_file("shared/guide.md", "{% include 'fragments/plain.txt' %}");
    std::os::unix::fs::symlink("plugins/review/scripts", project.0.0.join("fragments")).unwrap();

    let output = project.cmd("preview", "claude-code").output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(String::from_utf8_lossy(&output.stdout).contains("Ordinary claude-code"));

    project.root_file(
        "shared/guide.md",
        "{% include 'fragments/show##codex.sh' %}",
    );
    for subcommand in ["build", "preview"] {
        let output = project.cmd(subcommand, "claude-code").output().unwrap();
        let log = stderr(&output);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            !output.status.success()
                && log.contains("WLP019")
                && log.contains("separate include path")
                && log.contains("show##codex.sh")
                && !stdout.contains("Codex-only"),
            "{subcommand}: {log}\n{stdout}"
        );
    }
}

#[test]
#[cfg(unix)]
fn flat_skill_can_include_an_alias_to_an_ordinary_marked_file() {
    let (project, skill) = skill_fixture(false);
    let dir = project.0.0.join(skill);
    write(
        &dir.join("SKILL.md"),
        format!("{SKILL}{{% include 'snippet.txt' %}}"),
    );
    write(
        &project.0.0.join("scripts/example##codex.txt"),
        "Literal fragment.",
    );
    std::os::unix::fs::symlink("../../scripts/example##codex.txt", dir.join("snippet.txt"))
        .unwrap();

    for subcommand in ["preview", "build"] {
        let output = project.cmd(subcommand, "claude-code").output().unwrap();
        assert!(output.status.success(), "{subcommand}: {}", stderr(&output));
        let body = if subcommand == "preview" {
            String::from_utf8(output.stdout).unwrap()
        } else {
            std::fs::read_to_string(project.0.0.join("out/claude-code/skills/review/SKILL.md"))
                .unwrap()
        };
        assert!(body.contains("Literal fragment."), "{body}");
    }
}

#[cfg(unix)]
fn remove_read_permissions(path: &std::path::Path) -> bool {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    // The fixture file was just created by this process.
    if path.metadata().unwrap().uid() == 0 {
        return false;
    }
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000)).unwrap();
    assert_eq!(
        std::fs::read(path).unwrap_err().kind(),
        std::io::ErrorKind::PermissionDenied
    );
    true
}

#[test]
#[cfg(unix)]
fn unreadable_unselected_skill_variant_does_not_block_fallback() {
    let (project, skill) = skill_fixture(false);
    let dir = project.0.0.join(skill);
    write(&dir.join("SKILL.md"), SKILL);
    write(&dir.join("scripts/show.sh"), "Readable fallback.");
    let variant = dir.join("scripts/show##codex.sh");
    write(&variant, "Codex only.");
    if !remove_read_permissions(&variant) {
        return;
    }

    let mut unexpected = Vec::new();
    for subcommand in ["preview", "build"] {
        let output = project.cmd(subcommand, "claude-code").output().unwrap();
        if !output.status.success() {
            unexpected.push(format!("{subcommand}: {}", stderr(&output)));
        } else if subcommand == "preview" {
            assert!(String::from_utf8_lossy(&output.stdout).contains("Readable fallback."));
        } else {
            let output_path = project
                .0
                .0
                .join("out/claude-code/skills/review/scripts/show.sh");
            assert_eq!(
                std::fs::read_to_string(output_path).unwrap(),
                "Readable fallback."
            );
        }
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}

#[test]
#[cfg(unix)]
fn excluded_plugin_reserves_unreadable_skill_variant_by_path() {
    let project = Collection::new();
    write(&project.0.0.join("plugins/selected/plugin.yaml"), META);
    write(
        &project.0.0.join("plugins/selected/skills/review/SKILL.md"),
        SKILL.replace("Review files.", "Selected skill body."),
    );
    let relative = "skills/review/other##claude-code.bin";
    project.root_file(relative, "Excluded bytes.");
    let variant = project.0.0.join("plugins/review").join(relative);
    if !remove_read_permissions(&variant) {
        return;
    }

    let output = project
        .cmd("preview", "claude-code")
        .args(["--plugin", "selected"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success()
            && stdout.contains("Selected skill body.")
            && !stdout.contains("Excluded bytes."),
        "{}\n{stdout}",
        stderr(&output)
    );
}

#[test]
#[cfg(unix)]
fn standalone_markdown_cannot_render_alias_to_raw_variant() {
    let mut unexpected = Vec::new();
    for prefix in ["", "skills/review/"] {
        let project = Collection::new();
        project.root_file(&format!("{prefix}scripts/run.sh"), "Fallback.");
        project.root_file(
            &format!("{prefix}scripts/run##codex.sh"),
            "Codex-only {{ host.id }}",
        );
        let guide = project
            .0
            .0
            .join(format!("plugins/review/{prefix}shared/guide.md"));
        std::fs::create_dir_all(guide.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink("../scripts/run##codex.sh", guide).unwrap();

        for host in ["claude-code", "codex"] {
            let output = project.cmd("preview", host).output().unwrap();
            let log = stderr(&output);
            let stdout = String::from_utf8_lossy(&output.stdout);
            if output.status.success() || !log.contains("WLP019") || stdout.contains("Codex-only") {
                unexpected.push(format!("{prefix:?} {host}: {log}\n{stdout}"));
            }
        }
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}

#[test]
#[cfg(unix)]
fn template_alias_cannot_load_variant_from_symlinked_class_directory() {
    let project = Collection::new();
    project.root_file("tools/run.sh", "Fallback.");
    project.root_file("tools/run##codex.sh", "Codex-only {{ host.id }}");
    project.root_file("shared/guide.md", "{% include 'partials/runner.j2' %}");
    let root = project.0.0.join("plugins/review");
    std::fs::create_dir(root.join("partials")).unwrap();
    std::os::unix::fs::symlink("tools", root.join("scripts")).unwrap();
    std::os::unix::fs::symlink("../tools/run##codex.sh", root.join("partials/runner.j2")).unwrap();

    let output = project.cmd("preview", "claude-code").output().unwrap();
    let log = stderr(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !output.status.success() && log.contains("WLP019") && !stdout.contains("Codex-only"),
        "{log}\n{stdout}"
    );
}

#[test]
fn flat_skill_can_include_marked_file_outside_directory_skill() {
    let project = Collection::new();
    project.root_file(
        "skills/flat.md",
        SKILL.replace("name: review", "name: flat")
            + "{% include 'skills/helpers/snippet##codex.txt' %}{% include 'skills/helpers/parts/leaf##codex.txt' %}",
    );
    project.root_file("skills/helpers/snippet##codex.txt", "Ordinary snippet.");
    project.root_file("skills/helpers/parts/leaf##codex.txt", "Ordinary leaf.");
    let output = project.cmd("build", "claude-code").output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let body = std::fs::read_to_string(
        project
            .0
            .0
            .join("out/claude-code/plugins/review/skills/flat/SKILL.md"),
    )
    .unwrap();
    assert!(body.contains("Ordinary snippet.Ordinary leaf."), "{body}");
}

#[test]
fn directory_skill_owner_can_have_marker_in_its_name() {
    let (project, _) = skill_fixture(false);
    let owner = project.0.0.join("skills/review##notes");
    write(
        &owner.join("SKILL.md"),
        format!("{SKILL}{{% include 'parts/intro.md' %}}"),
    );
    write(&owner.join("parts/intro.md"), "Ordinary intro.");
    let output = project.cmd("build", "claude-code").output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let body = std::fs::read_to_string(project.0.0.join("out/claude-code/skills/review/SKILL.md"))
        .unwrap();
    assert!(body.contains("Ordinary intro."), "{body}");
}

fn assert_excluded_transitive_include_does_not_reserve(variant: bool) {
    let project = Collection::new();
    write(&project.0.0.join("plugins/selected/plugin.yaml"), META);
    write(
        &project.0.0.join("plugins/selected/skills/review/SKILL.md"),
        SKILL,
    );
    project.root_file(
        "skills/review/SKILL.md",
        format!("{SKILL}{{% include 'parts/intro.md' %}}"),
    );
    project.root_file(
        "skills/review/parts/intro.md",
        "{% include 'parts/leaf.txt' %}",
    );
    project.root_file("skills/review/parts/leaf.txt", "Inline text.");
    project.root_file("assets/parts/leaf.txt", "Separate staged asset.");
    if variant {
        project.root_file(
            "skills/review/parts/leaf##claude-code.txt",
            "Invalid family.",
        );
    }

    let output = project
        .cmd("build", "claude-code")
        .args(["--plugin", "selected"])
        .output()
        .unwrap();
    let log = stderr(&output);
    assert!(output.status.success() && !log.contains("WLP019"), "{log}");
    let plugins = project.0.0.join("out/claude-code/plugins");
    assert!(plugins.join("selected/skills/review/SKILL.md").is_file());
    assert!(!plugins.join("review").exists());
}

#[test]
fn excluded_transitive_include_does_not_reserve_ordinary_file() {
    assert_excluded_transitive_include_does_not_reserve(false);
}

#[test]
fn excluded_transitive_include_does_not_reserve_variant_family() {
    assert_excluded_transitive_include_does_not_reserve(true);
}

#[test]
#[cfg(unix)]
fn plugin_root_singletons_skip_hidden_targets() {
    let project = Collection::new();
    project.root_file(".private/note.md", "Hidden guide.");
    project.root_file(".private/image.png", "Hidden icon.");
    let root = project.0.0.join("plugins/review");
    std::os::unix::fs::symlink(".private/note.md", root.join("README.md")).unwrap();
    std::os::unix::fs::symlink(".private/image.png", root.join("icon.png")).unwrap();

    let output = project.cmd("build", "claude-code").output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let installed = project.0.0.join("out/claude-code/plugins/review");
    assert!(!installed.join("README.md").exists());
    assert!(!installed.join(".claude-plugin/icon.png").exists());
}

#[test]
#[cfg(unix)]
fn hidden_icon_target_does_not_participate_in_icon_validation() {
    let project = Collection::new();
    project.root_file(".private/image.png", "Hidden icon.");
    project.root_file("icon.svg", "<svg/>");
    let root = project.0.0.join("plugins/review");
    std::os::unix::fs::symlink(".private/image.png", root.join("icon.png")).unwrap();

    let output = project.cmd("build", "claude-code").output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    std::fs::rename(root.join("icon.png"), root.join("icon.unsupported")).unwrap();
    let output = project.cmd("build", "claude-code").output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let icon = project
        .0
        .0
        .join("out/claude-code/plugins/review/.claude-plugin/icon.svg");
    assert_eq!(std::fs::read_to_string(icon).unwrap(), "<svg/>");
}

#[test]
fn source_bundle_rejects_malformed_families_before_replacing_zip() {
    let project = Collection::new();
    let output = Scratch::new();
    let zip = output.0.join("source.zip");
    let bundle = || {
        weaft()
            .arg("bundle-source")
            .arg(&project.0.0)
            .arg("--out")
            .arg(&zip)
            .output()
            .unwrap()
    };
    let initial = bundle();
    assert!(initial.status.success(), "{}", stderr(&initial));
    let original = std::fs::read(&zip).unwrap();
    for path in ["scripts/run##wrong.sh", "skills/review/run##wrong.sh"] {
        project.root_file(path, "Invalid variant.");
        let result = bundle();
        let log = stderr(&result);
        let preserved = std::fs::read(&zip).unwrap() == original;
        assert!(
            !result.status.success()
                && log.contains(&format!("plugins/review/{path}"))
                && preserved,
            "{path}: status {}, ZIP preserved: {preserved}\n{log}",
            result.status
        );
        std::fs::remove_file(project.0.0.join("plugins/review").join(path)).unwrap();
    }
}

#[test]
#[cfg(unix)]
fn nested_directory_alias_cannot_load_admitted_variant() {
    let project = Collection::new();
    project.root_file(
        "partials/library/demo##codex.sh",
        "Variant sees {{ host.id }}",
    );
    project.root_file("shared/guide.md", "{% include 'partials/alias.txt' %}");
    let root = project.0.0.join("plugins/review");
    std::fs::create_dir(root.join("scripts")).unwrap();
    std::os::unix::fs::symlink("../partials/library", root.join("scripts/library")).unwrap();
    std::os::unix::fs::symlink(
        "../scripts/library/demo##codex.sh",
        root.join("partials/alias.txt"),
    )
    .unwrap();

    let output = project.cmd("build", "codex").output().unwrap();
    let log = stderr(&output);
    assert!(!output.status.success() && log.contains("WLP019"), "{log}");
    assert!(
        !project
            .0
            .0
            .join("out/codex/plugins/review/shared/guide.md")
            .exists()
    );
}

#[test]
#[cfg(unix)]
fn hidden_class_directory_does_not_claim_compile_only_alias() {
    let project = Collection::new();
    project.root_file(
        ".private/run##codex.sh",
        "Ordinary template sees {{ host.id }}.",
    );
    project.root_file("shared/guide.md", "{% include 'partials/alias.txt' %}");
    let root = project.0.0.join("plugins/review");
    std::fs::create_dir(root.join("partials")).unwrap();
    std::os::unix::fs::symlink(".private", root.join("scripts")).unwrap();
    std::os::unix::fs::symlink("../.private/run##codex.sh", root.join("partials/alias.txt"))
        .unwrap();

    let output = project.cmd("build", "codex").output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let installed = project.0.0.join("out/codex/plugins/review");
    let guide = std::fs::read_to_string(installed.join("shared/guide.md")).unwrap();
    assert!(guide.contains("Ordinary template sees codex."), "{guide}");
    assert!(!installed.join("scripts/run.sh").exists());
}

#[test]
#[cfg(unix)]
fn excluded_malformed_alias_does_not_claim_a_selected_fragment() {
    let scratch = Scratch::new();
    let root = &scratch.0;
    write(
        &root.join("weaft.yaml"),
        "name: fixture\nversion: 1.0.0\ntargets: {supported: [codex]}\nplugins_dir: plugins\nmarketplace: {name: fixture, owner: {name: Fixture}}\n",
    );
    for plugin in ["selected", "excluded"] {
        write(&root.join(format!("plugins/{plugin}/plugin.yaml")), META);
    }
    write(
        &root.join("plugins/selected/skills/demo/SKILL.md"),
        "---\nname: demo\ndescription: Fixture skill.\n---\n{% include 'fragments/shared.j2' %}\n",
    );
    write(
        &root.join("plugins/excluded/partials/shared.j2"),
        "Shared template for {{ host.id }}.\n",
    );
    std::fs::create_dir_all(root.join("plugins/excluded/scripts")).unwrap();
    std::os::unix::fs::symlink("plugins/excluded/partials", root.join("fragments")).unwrap();
    std::os::unix::fs::symlink(
        "../partials/shared.j2",
        root.join("plugins/excluded/scripts/unused##typo.sh"),
    )
    .unwrap();

    let run = |args: &[&str]| {
        weaft()
            .current_dir(root)
            .args(args)
            .args(["--manifest-path", "weaft.yaml"])
            .output()
            .unwrap()
    };
    let filtered = ["--plugin", "selected"];
    for args in [
        &["build", "--target", "codex", "--out", "out"][..],
        &["preview", "--target", "codex"],
        &["lint"],
    ] {
        let output = run(&[args, &filtered[..]].concat());
        let log = stderr(&output);
        assert!(
            output.status.success() && !log.contains("WLP019"),
            "{args:?}: {log}"
        );
    }
    let skill =
        std::fs::read_to_string(root.join("out/codex/plugins/selected/skills/demo/SKILL.md"))
            .unwrap();
    assert!(skill.contains("Shared template for codex."), "{skill}");

    let unfiltered = run(&["build", "--target", "codex", "--out", "all"]);
    let log = stderr(&unfiltered);
    assert!(
        !unfiltered.status.success()
            && log.contains("WLP019")
            && log.contains("scripts/unused##typo.sh"),
        "{log}"
    );
}

#[test]
#[cfg(unix)]
fn excluded_invalid_markdown_variant_alias_does_not_claim_a_selected_fragment() {
    assert_excluded_alias_makes_no_claim("shared/unused##codx.md", "../partials/shared.j2");
    assert_excluded_alias_makes_no_claim(
        "skills/other/extra/SKILL##codex.md",
        "../../../partials/shared.j2",
    );
}

#[cfg(unix)]
fn assert_excluded_alias_makes_no_claim(alias: &str, target: &str) {
    let scratch = Scratch::new();
    let root = &scratch.0;
    write(
        &root.join("weaft.yaml"),
        "name: fixture\nversion: 1.0.0\ntargets: {supported: [codex]}\nplugins_dir: plugins\nmarketplace: {name: fixture, owner: {name: Fixture}}\n",
    );
    for plugin in ["selected", "excluded"] {
        write(&root.join(format!("plugins/{plugin}/plugin.yaml")), META);
    }
    write(
        &root.join("plugins/selected/skills/demo/SKILL.md"),
        "---\nname: demo\ndescription: Fixture skill.\n---\n{% include 'fragments/shared.j2' %}\n",
    );
    write(
        &root.join("plugins/excluded/skills/other/SKILL.md"),
        "---\nname: other\ndescription: Excluded skill.\n---\nOther.\n",
    );
    write(
        &root.join("plugins/excluded/partials/shared.j2"),
        "Shared template for {{ host.id }}.\n",
    );
    let alias_path = root.join("plugins/excluded").join(alias);
    std::fs::create_dir_all(alias_path.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink("plugins/excluded/partials", root.join("fragments")).unwrap();
    std::os::unix::fs::symlink(target, &alias_path).unwrap();

    let run = |args: &[&str]| {
        weaft()
            .current_dir(root)
            .args(args)
            .args(["--manifest-path", "weaft.yaml"])
            .output()
            .unwrap()
    };
    let filtered = ["--plugin", "selected"];
    for args in [
        &["build", "--target", "codex", "--out", "out"][..],
        &["preview", "--target", "codex"],
        &["lint"],
    ] {
        let output = run(&[args, &filtered[..]].concat());
        let log = stderr(&output);
        assert!(
            output.status.success() && !log.contains("WLP019"),
            "{alias} {args:?}: {log}"
        );
    }
    let skill =
        std::fs::read_to_string(root.join("out/codex/plugins/selected/skills/demo/SKILL.md"))
            .unwrap();
    assert!(
        skill.contains("Shared template for codex."),
        "{alias}: {skill}"
    );

    let unfiltered = run(&["build", "--target", "codex", "--out", "all"]);
    let log = stderr(&unfiltered);
    assert!(
        !unfiltered.status.success() && log.contains("WLP019") && log.contains(alias),
        "{alias}: {log}"
    );
}

#[test]
fn root_family_error_survives_a_root_markdown_render_error() {
    let project = Collection::new();
    let zip_out = Scratch::new();
    let zip = || {
        weaft()
            .current_dir(&project.0.0)
            .args(["build", "--zip", "--target", "codex", "--manifest-path"])
            .arg("weaft.yaml")
            .arg("--out")
            .arg(&zip_out.0)
            .output()
            .unwrap()
    };
    let initial = zip();
    assert!(initial.status.success(), "{}", stderr(&initial));
    let archive = zip_out.0.join("codex.zip");
    let original = std::fs::read(&archive).unwrap();

    project.root_file("scripts/run##typo.sh", "echo fixture\n");
    project.root_file("shared/guide.md", "{{ missing_value }}\n");
    for (name, output) in [
        ("build", project.cmd("build", "codex").output().unwrap()),
        ("preview", project.cmd("preview", "codex").output().unwrap()),
        ("zip", zip()),
        ("lint", project.cmd("lint", "").output().unwrap()),
    ] {
        let log = stderr(&output);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            !output.status.success()
                && log.contains("WLP019")
                && log.contains("plugins/review/scripts/run##typo.sh")
                && !stdout.contains("# ==="),
            "{name}: {log}\n{stdout}"
        );
    }
    assert!(!project.0.0.join("out/codex").exists());
    assert_eq!(std::fs::read(&archive).unwrap(), original);
}

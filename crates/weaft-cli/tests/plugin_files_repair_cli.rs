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
    use std::os::unix::ffi::OsStrExt;

    let project = Collection::new();
    let basename = OsStr::from_bytes(b"run\xff##codex.sh");
    write(
        &project.0.0.join("plugins/review/scripts").join(basename),
        "Codex-only script bytes.",
    );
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
    let icon_lines: Vec<_> = stdout
        .lines()
        .filter(|line| line.contains(".claude-plugin/icon.svg"))
        .collect();
    assert!(
        output.status.success()
            && icon_lines.len() == 1
            && icon_lines[0].contains(&format!("{} bytes", svg.len()))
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

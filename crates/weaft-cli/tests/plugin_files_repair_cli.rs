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

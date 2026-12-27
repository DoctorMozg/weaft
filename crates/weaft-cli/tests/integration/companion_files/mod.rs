//! Companion discovery, transport and failures through weaft's public commands.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod excluded_plugin_claims;
mod lint_reports;
mod path_collisions;
mod rejected_skill_names;
mod rendered_skill_paths;
mod rendering_and_conditions;

use crate::support::weaft;
use assert_cmd::Command;

use serde_json::{Value, json};

use std::fs;

use std::process::Output;

use unicode_normalization::UnicodeNormalization;

use weaft_hosts::sourcemap::fnv1a64_hex;

use crate::support::Scratch;
use crate::support::zip::files::{inventory, write};

const ROOT: &str = "name: companion-fixture\nversion: 0.1.0\n";

const CLAUDE: &str = "targets: {supported: [claude-code]}\n";

const TWO_HOSTS: &str = "targets: {supported: [claude-code, codex]}\n";

const SKILL: &str = "skills/review/SKILL.md";

const COMPANION: &str = "skills/review/references/guide.md";

struct Project {
    scratch: Scratch,
}

impl Project {
    fn new(manifest: &str) -> Self {
        let project = Self {
            scratch: Scratch::new(),
        };
        project.write("weaft.yaml", format!("{ROOT}{manifest}"));
        project.skill(SKILL, "review", "Review the files.");
        project
    }

    fn write(&self, path: &str, bytes: impl AsRef<[u8]>) {
        write(&self.scratch.join(path), bytes);
    }

    fn skill(&self, path: &str, name: &str, body: &str) {
        self.write(
            path,
            format!("---\nname: {name}\ndescription: Reviews files.\n---\n{body}\n"),
        );
    }

    fn cmd(&self, subcommand: &str) -> Command {
        let mut cmd = weaft();
        cmd.current_dir(&self.scratch)
            .args([subcommand, "--manifest-path", "weaft.yaml"]);
        if subcommand == "build" {
            cmd.args(["--out", "out"]);
        }
        cmd
    }

    fn read(&self, path: &str) -> Vec<u8> {
        fs::read(self.scratch.join(path)).unwrap_or_else(|error| panic!("read {path}: {error}"))
    }

    fn exists(&self, path: &str) -> bool {
        self.scratch.join(path).exists()
    }

    fn sidecar(&self, host: &str) -> Value {
        serde_json::from_slice(&self.read(&format!("out/.weaft/{host}.sourcemap.json"))).unwrap()
    }
}

fn stderr(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}

fn when(expr: &str, body: &str) -> String {
    format!("---\nwhen: {expr}\n---\n{body}")
}

const COLLECTION: &str = "targets: {supported: [claude-code]}\nplugins_dir: plugins\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n";

fn collection() -> Project {
    let project = Project {
        scratch: Scratch::new(),
    };
    project.write("weaft.yaml", format!("{ROOT}{COLLECTION}"));
    for name in ["chosen", "other"] {
        project.write(
            &format!("plugins/{name}/plugin.yaml"),
            "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\n",
        );
        let source = if name == "other" {
            "authored-other"
        } else {
            name
        };
        project.skill(
            &format!("plugins/{name}/skills/{source}/SKILL.md"),
            name,
            "Review files.",
        );
    }
    project
}

const BAD_FAST_PARAM: &str = "parameter `fast` expects a bool value, got `maybe`";

fn collection_with_bool_parameter() -> Project {
    let project = collection();
    project.write(
        "weaft.yaml",
        format!(
            "{ROOT}{}",
            COLLECTION.replace("[claude-code]", "[codex, claude-code]")
        ),
    );
    project.write(
        "plugins/chosen/plugin.yaml",
        "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\nparameters:\n  fast: {type: bool, default: false}\n",
    );
    project
}

fn missing_companion_names(
    result: &Output,
    host: &str,
    plugin: &str,
    paths: &[&str],
) -> Option<String> {
    let log = stderr(result).replace('\\', "/");
    assert_eq!(result.status.code(), Some(1), "{log}");
    assert!(result.stdout.is_empty(), "{result:?}");
    assert!(log.contains(BAD_FAST_PARAM), "{log}");
    let names: Vec<_> = log
        .lines()
        .filter(|line| line.starts_with("error[WLP019 "))
        .collect();
    let context = format!("[{plugin}] `{host}`");
    let matches = names.len() == paths.len()
        && paths.iter().all(|path| {
            names
                .iter()
                .any(|line| line.contains(&context) && line.contains(path))
        });
    (!matches).then_some(log)
}

fn collection_with_merged_sibling() -> Project {
    let project = collection_with_bool_parameter();
    project.write(
        "weaft.yaml",
        format!(
            "{ROOT}{}",
            COLLECTION.replace("[claude-code]", "[agents-md, claude-code]")
        ),
    );
    let chosen = "plugins/chosen/plugin.yaml";
    let other = "plugins/other/plugin.yaml";
    let bool_meta = project.read(chosen);
    project.write(chosen, project.read(other));
    project.write(other, bool_meta);
    project.write(
        "plugins/other/skills/authored-other/SKILL.md",
        "---\nname: other\ndescription: Reviews files.\ntargets: {supported: [agents-md]}\n---\nMERGED SIBLING\n",
    );
    project.write(
        "plugins/other/skills/z-native/SKILL.md",
        "---\nname: native\ndescription: Reviews files.\ntargets: {supported: [claude-code]}\n---\nReview files.\n",
    );
    let preview = project
        .cmd("preview")
        .args(["--plugin", "chosen", "--target", "agents-md"])
        .assert()
        .success();
    assert!(String::from_utf8_lossy(&preview.get_output().stdout).contains("MERGED SIBLING"));
    project
}

fn with_bad_parameter(project: &Project, command: &str, flags: &[&str]) -> Output {
    project
        .cmd(command)
        .args(flags)
        .args(["--param", "fast=maybe"])
        .output()
        .unwrap()
}

fn assert_companion_names_only(command: &mut Command, owner: &str, paths: &[&str]) {
    let names_only = command.output().unwrap();
    assert_eq!(names_only.status.code(), Some(1), "{names_only:?}");
    let log = stderr(&names_only);
    assert!(!log.contains(BAD_FAST_PARAM), "{log}");
    let names = companion_name_lines(log);
    assert_eq!(names.len(), paths.len(), "{log}");
    for path in paths {
        assert!(
            names
                .iter()
                .any(|line| line.contains(owner) && line.contains(*path)),
            "{log}"
        );
    }
}

fn companion_name_lines(log: &str) -> Vec<&str> {
    log.lines()
        .filter(|line| line.starts_with("error[WLP019 "))
        .collect()
}

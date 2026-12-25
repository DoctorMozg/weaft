//! Plugin-root file planning through the public compiler and archive commands.

mod root_file_links;
mod root_file_rebuilds_and_readme;
mod root_markdown;
mod variant_selection;

use assert_cmd::Command;

use serde_json::{Value, json};

use std::fs;

use std::process::Output;

use weaft_hosts::sourcemap::fnv1a64_hex;

use crate::support::Scratch;
use crate::support::zip::files::{inventory, write};

use crate::support::weaft;
use crate::support::zip::read_stored_zip;

const META: &str = "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\n";

const SKILL: &str = "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n";

const ICON: &[u8] = &[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', 0xff];

const MALFORMED_VARIANT: &str = "malformed-variant-name";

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
        write(&self.0.join(path), content);
    }

    fn root_file(&self, path: &str, content: impl AsRef<[u8]>) {
        self.write(&format!("plugins/review/{path}"), content);
    }

    fn cmd(&self, subcommand: &str, host: &str) -> Command {
        let mut command = weaft();
        command
            .current_dir(&self.0)
            .args([subcommand, "--manifest-path", "weaft.yaml"]);
        if subcommand != "lint" {
            command.args(["--target", host]);
        }
        if subcommand == "build" {
            command.args(["--out", "out"]);
        }
        command
    }

    fn zip(&self, host: &str) -> crate::support::zip::files::Inventory {
        self.cmd("build", host).arg("--zip").assert().success();
        read_stored_zip(&self.0.join(format!("out/{host}.zip")))
    }

    fn file(&self, path: &str) -> Vec<u8> {
        fs::read(self.0.join(path)).unwrap_or_else(|error| panic!("read {path}: {error}"))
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

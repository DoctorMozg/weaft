//! Regression coverage for plugin-root file planning and attribution.

mod alias_and_hidden_targets;
mod excluded_variant_claims;
mod variant_includes_and_aliases;

use assert_cmd::Command;

use std::process::Output;

use crate::support::Scratch;
use crate::support::zip::files::write;

use crate::support::weaft;

const META: &str = "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\n";

const SKILL: &str = "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n";

struct Collection(Scratch);

impl Collection {
    fn new() -> Self {
        let project = Self(Scratch::new());
        write(
            &project.0.join("weaft.yaml"),
            "name: root-files-fixture\nversion: 0.1.0\ntargets: {supported: [claude-code, codex, agents-md]}\nplugins_dir: plugins\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n",
        );
        project.root_file("plugin.yaml", META);
        project.root_file("skills/review/SKILL.md", SKILL);
        project
    }

    fn root_file(&self, path: &str, content: impl AsRef<[u8]>) {
        write(&self.0.join("plugins/review").join(path), content);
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
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).replace('\\', "/")
}

fn skill_fixture(collection: bool) -> (Collection, &'static str) {
    let project = Collection::new();
    if collection {
        (project, "plugins/review/skills/review")
    } else {
        write(
            &project.0.join("weaft.yaml"),
            "name: flat-fixture\nversion: 0.1.0\ntargets: {supported: [claude-code, codex]}\n",
        );
        (project, "skills/review")
    }
}

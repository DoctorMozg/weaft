//! Antigravity and Pi behavior through the public compiler commands.

#![allow(clippy::unwrap_used)]

mod host_override_blocks;
mod main_agent_and_restrictions;
mod main_agent_lint;
mod pi_selection_and_rejections;
mod restricted_agents_and_guards;

use crate::support::weaft;
use assert_cmd::Command;

use predicates::prelude::*;

use serde_json::Value;

use crate::support::Scratch;
use std::collections::BTreeMap;

use std::fs;

use std::path::{Path, PathBuf};

use weaft_hosts::sourcemap::fnv1a64_hex;

const ROOT: &str = "name: fixture\nversion: 0.1.0\n";

const ANTIGRAVITY: &str = "targets: {supported: [antigravity]}\n";

const PI_EXT: &str = "targets: {supported: [pi], pi: {subagents: pi-subagents-0.90.0}}\n";

const REVIEWER: &str = "agents/reviewer.md";

const SKILL: &str = "skills/review/SKILL.md";

const PI_SKILL: &str = "pi/.pi/skills/review/SKILL.md";

const PI_AGENT: &str = "pi/.pi/agents/reviewer.md";

const ANTIGRAVITY_AGENT: &str = "antigravity/.agents/agents/reviewer.md";

const DISPATCH: &str = "{% if host.supports.subagent %}Use {{ host.subagent_tool }} for review.{% else %}Review in this session.{% endif %}";

struct Fixture(Scratch);

impl Fixture {
    fn new(tag: &str, settings: &str) -> Self {
        let fixture = Self(Scratch::tagged(tag));
        fixture.manifest(settings);
        fixture
    }

    fn manifest(&self, settings: &str) {
        self.write("weaft.yaml", format!("{ROOT}{settings}"));
    }

    fn write(&self, relative: &str, contents: impl AsRef<[u8]>) {
        self.0.write(relative, contents);
    }

    fn prompt(&self, relative: &str, name: &str, fields: &str, body: &str) {
        self.write(
            relative,
            format!("---\nname: {name}\ndescription: Reviews files.\n{fields}---\n{body}\n"),
        );
    }

    fn cmd(&self, subcommand: &str) -> Command {
        let mut command = weaft();
        command
            .current_dir(&self.0)
            .args([subcommand, "--manifest-path", "weaft.yaml"]);
        command
    }

    fn build(&self, out: &str) -> Command {
        let mut command = self.cmd("build");
        command.args(["--out", out]);
        command
    }

    fn read(&self, out: &str, relative: &str) -> String {
        let path = self.0.join(out).join(relative);
        fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()))
    }

    fn built_path(&self, out: &str, relative: &str) -> PathBuf {
        self.0.join(out).join(relative)
    }
}

fn field<'a>(contents: &'a str, key: &str) -> Option<&'a str> {
    let header = contents
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .unwrap_or_else(|| panic!("expected Markdown frontmatter:\n{contents}"))
        .0;
    header.lines().find_map(|line| {
        let (name, value) = line.split_once(": ")?;
        (name == key).then_some(value)
    })
}

const PARAMS: &str =
    "parameters:\n  fast: {type: bool, default: true}\n  slow: {type: bool, default: false}\n";

/// Reads both declared parameters, so no unused-parameter finding mixes into the output under test.
const PARAM_USE_BODY: &str = "{{ params.fast }} {{ params.slow }}";

const MALFORMED_MAIN_AGENT: [&str; 4] = ["null", "\"true\"", "1", "[true]"];

const ALPHA_BODY: &str = "Alpha body marker.";

const CLAUDE_AND_ANTIGRAVITY: &str = "targets: {supported: [claude-code, antigravity]}\n";

/// Where a build writes the Antigravity subagent `name`.
fn antigravity_agent(name: &str) -> String {
    format!("antigravity/.agents/agents/{name}.md")
}

impl Fixture {
    fn agent(&self, name: &str, description: &str, fields: &str, body: &str) {
        self.write(
            &format!("agents/{name}.md"),
            format!("---\nname: {name}\ndescription: {description}\n{fields}---\n{body}\n"),
        );
    }

    fn run(&self, subcommand: &str, args: &[&str]) -> Run {
        let mut command = self.cmd(subcommand);
        command.args(args);
        let output = command.output().unwrap();
        Run {
            ok: output.status.success(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }

    fn run_build(&self, out: &str, args: &[&str]) -> Run {
        let mut all = vec!["--out", out];
        all.extend_from_slice(args);
        self.run("build", &all)
    }

    fn bytes(&self, out: &str, relative: &str) -> Vec<u8> {
        fs::read(self.built_path(out, relative)).unwrap()
    }
}

struct Run {
    ok: bool,
    stdout: String,
    stderr: String,
}

impl Run {
    fn all(&self) -> String {
        format!("{}\n{}", self.stdout, self.stderr)
    }
}

fn error_lines<'a>(text: &'a str, rule: &str) -> Vec<&'a str> {
    let prefix = format!("error[{rule} ");
    text.lines()
        .filter(|line| line.starts_with(&prefix))
        .collect()
}

fn assert_error(text: &str, rule: &str, fragments: &[&str]) {
    assert!(
        error_lines(text, rule)
            .iter()
            .any(|line| fragments.iter().all(|fragment| line.contains(fragment))),
        "expected error[{rule}] naming {fragments:?}:\n{text}"
    );
}

/// Exactly one WLS015 line for `agents/<name>.md`, naming the field, Boolean type, artifact and host.
fn assert_main_agent_error(text: &str, name: &str) {
    let source = Path::new("agents").join(format!("{name}.md"));
    let source = source.to_str().unwrap();
    let lines: Vec<_> = error_lines(text, "WLS015")
        .into_iter()
        .filter(|line| line.contains(source))
        .collect();
    assert_eq!(
        lines.len(),
        1,
        "expected one WLS015 error for {source}:\n{text}"
    );
    let line = lines[0];
    assert!(
        line.contains("main_agent")
            && line.to_lowercase().contains("boolean")
            && line.contains(name)
            && line.contains("antigravity"),
        "{line}"
    );
}

fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                let relative = path.strip_prefix(base).unwrap().to_string_lossy();
                out.insert(relative.replace('\\', "/"), fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

/// The rows `weaft tokens` prints under one host heading.
fn token_rows<'a>(stdout: &'a str, host: &str) -> &'a str {
    let heading = format!("({host}):\n");
    let start = stdout
        .find(&heading)
        .unwrap_or_else(|| panic!("no {host} section:\n{stdout}"))
        + heading.len();
    let rest = &stdout[start..];
    &rest[..rest.find("\n\n").unwrap_or(rest.len())]
}

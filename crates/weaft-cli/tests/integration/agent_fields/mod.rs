//! Effective host override views, conditional `when.<param>` values and selected model fields
//! (ADR-0030, ADR-0031) through the public compiler API and commands.

#![allow(clippy::unwrap_used)]

mod advisory_collection;
mod antigravity_guard_lint;
mod antigravity_model;
mod claude_native_fields;
mod claude_readonly_lists;
mod claude_skill_fields;
mod codex_model;
mod commands;
mod conditional_validation;
mod effective_view;
mod override_reads;
mod passthrough_and_registry;
mod selected_scope;
mod shipment_drops;
mod shipment_regressions;
mod source_model;
mod unread_overrides;

use crate::support::weaft;
use assert_cmd::Command;

use serde_json::{Value as Json, json};

use crate::support::Scratch;
use std::collections::BTreeSet;

use std::fs;

use std::path::{Path, PathBuf};

use weaft_core::Diagnostic;

use weaft_core::ir::{Artifact, Project, Unit};

use weaft_core::pipeline::map::{NoTransforms, map_fields};

use weaft_core::pipeline::overrides::{OverrideView, select};

use weaft_core::pipeline::resolve::{Scope, resolve};

use weaft_hosts::kind::ArtifactKind;

use weaft_hosts::model_aliases::{MappedValue, ValueTable, lookup, tables};

use weaft_hosts::rules::{self, WLC016, WLC017};

use weaft_targets::target_by_id;

const AGENT: &str = "agents/reviewer.md";

const SKILL: &str = "skills/review/SKILL.md";

const CODEX_AGENT: &str = "codex/.codex/agents/reviewer.toml";

const CLAUDE_AGENT: &str = "claude-code/agents/reviewer.md";

const ANTIGRAVITY_AGENT: &str = "antigravity/.agents/agents/reviewer.md";

struct Fixture(Scratch);

impl Fixture {
    fn new(tag: &str, manifest: &str) -> Self {
        let fixture = Self(Scratch::tagged(tag));
        fixture.write(
            "weaft.yaml",
            format!("name: fixture\nversion: 0.1.0\n{manifest}"),
        );
        fixture
    }

    fn write(&self, relative: &str, contents: impl AsRef<[u8]>) {
        self.0.write(relative, contents);
    }

    /// A Markdown source named after its file (or its skill directory), whose `fields` follow
    /// `description: <description>`.
    fn source(&self, relative: &str, description: &str, fields: &str, body: &str) {
        let path = Path::new(relative);
        let stem = path.file_stem().unwrap().to_str().unwrap();
        let name = if stem == "SKILL" {
            path.parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
        } else {
            stem
        };
        self.write(
            relative,
            format!("---\nname: {name}\ndescription: {description}\n{fields}---\n{body}\n"),
        );
    }

    fn agent(&self, name: &str, fields: &str) {
        self.source(
            &format!("agents/{name}.md"),
            "Reviews files.",
            fields,
            "Review files.",
        );
    }

    fn cmd(&self, subcommand: &str) -> Command {
        let mut command = weaft();
        command.current_dir(&self.0).env("NO_COLOR", "1").args([
            subcommand,
            "--manifest-path",
            "weaft.yaml",
        ]);
        command
    }

    fn build(&self, out: &str) -> Command {
        let mut command = self.cmd("build");
        command.args(["--out", out]);
        command
    }

    fn mapped_build(&self, out: &str) -> Command {
        let mut command = self.build(out);
        command.arg("--sourcemap");
        command
    }

    fn codex_zip(&self) -> Command {
        let mut command = self.build("out");
        command.args(["--target", "codex", "--zip"]);
        command
    }

    fn read(&self, relative: &str) -> String {
        let path = self.0.join(relative);
        fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()))
    }

    fn bytes(&self, relative: &str) -> Vec<u8> {
        fs::read(self.0.join(relative)).unwrap()
    }

    fn load(&self) -> Project {
        weaft_core::parse::load_project(&self.0).unwrap()
    }
}

struct Run {
    success: bool,
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn run(mut command: Command) -> Run {
    let output = command.output().unwrap();
    Run {
        success: output.status.success(),
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

fn lines_with<'a>(text: &'a str, needle: &str) -> Vec<&'a str> {
    text.lines().filter(|line| line.contains(needle)).collect()
}

/// A Markdown frontmatter value on one line.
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

/// A top-level TOML string value written as `key = "value"`; any other form is a failure.
fn toml_value<'a>(contents: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("{key} = ");
    let raw = contents
        .lines()
        .find_map(|line| line.strip_prefix(prefix.as_str()))?;
    let value = raw
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .unwrap_or_else(|| panic!("`{key}` is not a basic TOML string: {raw}"));
    Some(value)
}

fn artifact<'a>(project: &'a Project, name: &str) -> &'a Artifact {
    project
        .units()
        .into_iter()
        .flat_map(Unit::artifacts)
        .find(|artifact| artifact.frontmatter.name == name)
        .unwrap_or_else(|| panic!("no artifact named {name}"))
}

/// Select the override view for an artifact of the flat project with `--param` style overrides.
fn select_flat(
    project: &Project,
    name: &str,
    host: &str,
    overrides: &[(&str, &str)],
) -> Result<OverrideView, Vec<Diagnostic>> {
    let declared = &project.units()[0].info().parameters;
    let overrides: Vec<(String, String)> = overrides
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect();
    let params = weaft_core::params::resolve(declared, &overrides).unwrap();
    select(artifact(project, name), host, declared, &params)
}

fn view(result: Result<OverrideView, Vec<Diagnostic>>) -> OverrideView {
    result.unwrap_or_else(|errors| panic!("expected a valid override view, got {errors:?}"))
}

fn errors(result: Result<OverrideView, Vec<Diagnostic>>) -> Vec<Diagnostic> {
    match result {
        Ok(_) => panic!("expected conditional-override errors"),
        Err(errors) => errors,
    }
}

fn json(value: &impl serde::Serialize) -> Json {
    serde_json::to_value(value).unwrap()
}

fn get(view: &OverrideView, key: &str) -> Option<Json> {
    view.get(key).map(json)
}

/// Every error is a WLC016 finding for `host` and `artifact`, and one names `path`.
fn assert_conditional_error(errors: &[Diagnostic], path: &str, host: &str, artifact: &str) {
    assert!(!errors.is_empty(), "expected an error naming {path}");
    for error in errors {
        assert_eq!(error.rule(), &WLC016, "{error:?}");
        assert!(error.is_error(), "{error:?}");
        assert_eq!(error.host.as_deref(), Some(host), "{error:?}");
        assert_eq!(
            error.artifact.as_ref().map(|a| a.name.as_str()),
            Some(artifact),
            "{error:?}"
        );
    }
    assert!(
        errors.iter().any(|error| error.message.contains(path)),
        "no error names `{path}`: {errors:?}"
    );
}

fn outcome(value: MappedValue) -> String {
    match value {
        MappedValue::Absent => "absent".to_owned(),
        MappedValue::Mapped(value) => format!("mapped:{value}"),
        MappedValue::Rejected { value } => format!("rejected:{value}"),
    }
}

fn subagent_lookup(host: &str, field: &str, value: Option<&str>) -> String {
    outcome(lookup(host, ArtifactKind::Subagent, field, value))
}

/// The dated value tables for a subagent field on one host.
fn subagent_tables(host: &str, field: &str) -> Vec<&'static ValueTable> {
    tables()
        .iter()
        .filter(|table| {
            table.host == host && table.kind == ArtifactKind::Subagent && table.field == field
        })
        .collect()
}

/// `YYYY-MM-DD` with a month of 01-12 and a day of 01-31.
fn is_iso_date(text: &str) -> bool {
    let digits = |part: &str, len: usize| {
        part.len() == len && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    let parts: Vec<&str> = text.split('-').collect();
    let [year, month, day] = parts.as_slice() else {
        return false;
    };
    digits(year, 4)
        && digits(month, 2)
        && digits(day, 2)
        && (1..=12).contains(&month.parse::<u32>().unwrap())
        && (1..=31).contains(&day.parse::<u32>().unwrap())
}

/// A value table names where its data came from and when it was checked.
fn assert_dated(table: &ValueTable) {
    let label = format!("{} {}", table.host, table.field);
    assert!(!table.source.trim().is_empty(), "{label}: empty source");
    assert!(
        is_iso_date(table.checked_on),
        "{label}: checked_on {:?} is not YYYY-MM-DD",
        table.checked_on
    );
}

const FLAT_BOOLS: &str = "parameters:\n  fast: {type: bool, default: false}\n  deep: {type: bool, default: false}\n  quick: {type: bool, default: false}\n  tone: {type: string, default: calm}\n";

/// A flat project supporting `hosts` (a comma-separated list) with the [`FLAT_BOOLS`] parameters.
fn flat_fixture(tag: &str, hosts: &str) -> Fixture {
    Fixture::new(
        tag,
        &format!("targets: {{supported: [{hosts}]}}\n{FLAT_BOOLS}"),
    )
}

fn flat_api_fixture(tag: &str, overrides: &str) -> Fixture {
    let fixture = flat_fixture(tag, "claude-code, codex, cursor");
    fixture.agent("reviewer", &format!("targets:\n{overrides}"));
    fixture
}

/// Shared readers for emitted frontmatter types and per-path lint lines.
mod field_lint_support {
    use super::*;

    /// Emitted Markdown frontmatter parsed as YAML by the public loader, keyed by field.
    /// `name` and `description` are structural and stay out of the map.
    pub(super) fn typed_frontmatter(tag: &str, contents: &str) -> Json {
        let probe = Fixture::new(&format!("{tag}-typed"), "");
        probe.write("skills/probe/SKILL.md", contents);
        json(&probe.load().artifacts[0].frontmatter.fields)
    }

    /// Top-level frontmatter keys in emitted order.
    pub(super) fn header_keys(contents: &str) -> Vec<&str> {
        let header = contents
            .strip_prefix("---\n")
            .and_then(|rest| rest.split_once("\n---\n"))
            .unwrap_or_else(|| panic!("expected Markdown frontmatter:\n{contents}"))
            .0;
        header
            .lines()
            .filter(|line| !line.starts_with([' ', '-']))
            .filter_map(|line| line.split_once(':').map(|(key, _)| key))
            .collect()
    }

    fn is_finding(line: &str) -> bool {
        line.starts_with("warning[") || line.starts_with("error[")
    }

    /// Finding lines of one rule, without their help lines.
    pub(super) fn findings<'a>(stderr: &'a str, rule: &str) -> Vec<&'a str> {
        let tag = format!("[{rule} ");
        stderr
            .lines()
            .filter(|line| is_finding(line) && line.contains(&tag))
            .collect()
    }

    /// `line` names `path` itself, not a longer path that starts with it.
    pub(super) fn names_path(line: &str, path: &str) -> bool {
        line.match_indices(path).any(|(at, _)| {
            line[at + path.len()..]
                .chars()
                .next()
                .is_none_or(|next| !(next.is_alphanumeric() || matches!(next, '.' | '_' | '-')))
        })
    }

    /// Finding lines of any rule that name `path`.
    pub(super) fn naming<'a>(stderr: &'a str, path: &str) -> Vec<&'a str> {
        stderr
            .lines()
            .filter(|line| is_finding(line) && names_path(line, path))
            .collect()
    }

    /// The help printed under the first finding that names `path`.
    pub(super) fn help_for(stderr: &str, path: &str) -> String {
        let lines: Vec<&str> = stderr.lines().collect();
        let at = lines
            .iter()
            .position(|line| is_finding(line) && names_path(line, path))
            .unwrap_or_else(|| panic!("no finding names {path}: {stderr}"));
        lines[at + 1..]
            .iter()
            .take_while(|line| line.starts_with("  "))
            .map(|line| line.trim())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The attribution suffix of a finding with an artifact, host and project source.
    pub(super) fn context(artifact: &str, host: &str, source: &str) -> String {
        let source = Path::new(source).components().collect::<PathBuf>();
        format!("({artifact} → {host}, {})", source.display())
    }

    /// Exactly one finding of any rule names `path`; it starts with `prefix` (for example
    /// `warning[WLC003 `) and, when given, carries the attribution `context`.
    pub(super) fn assert_one_finding(
        stderr: &str,
        prefix: &str,
        path: &str,
        context: Option<&str>,
    ) {
        let lines = naming(stderr, path);
        assert_eq!(lines.len(), 1, "{path}: {stderr}");
        assert!(
            lines[0].starts_with(prefix)
                && context.is_none_or(|context| lines[0].contains(context)),
            "{path}: expected {prefix}: {stderr}"
        );
    }

    /// A collection project with one plugin `demo`; `plugin_fields` extend its `plugin.yaml`.
    pub(super) fn plugin_fixture(tag: &str, targets: &str, plugin_fields: &str) -> Fixture {
        let fixture = Fixture::new(
            tag,
            &format!(
                "plugins_dir: plugins\ntargets: {{supported: [{targets}]}}\nmarketplace: {{name: fixture-market, owner: {{name: Fixture}}}}\n"
            ),
        );
        fixture.write(
            "plugins/demo/plugin.yaml",
            format!(
                "description: Demo.\nversion: 0.1.0\nauthor: {{name: Fixture}}\n{plugin_fields}"
            ),
        );
        fixture
    }

    /// Renames `relative` to a non-UTF-8 file name and adds a clean source at its lossy lookalike.
    /// Returns the quoted lossless display a finding must use instead of the lookalike.
    #[cfg(target_os = "linux")]
    pub(super) fn non_utf8_source(fixture: &Fixture, relative: &str) -> String {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let source = fixture.0.join(relative);
        let stem = source.file_stem().unwrap().to_str().unwrap().to_owned();
        let native = [stem.as_bytes(), b"\xfe.md"].concat();
        fs::rename(&source, source.with_file_name(OsStr::from_bytes(&native))).unwrap();
        let dir = Path::new(relative).parent().unwrap().to_str().unwrap();
        let lookalike = format!("{dir}/{stem}\u{fffd}.md");
        fixture.write(
            &lookalike,
            "---\nname: clean\ndescription: Reviews.\n---\nReview.\n",
        );
        format!("\"{dir}/{stem}\\xFE.md\"")
    }
}

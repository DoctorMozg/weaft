//! Activation and tool guards: Claude emission, WLC019 findings and `--strict-migration`
//! (ADR-0049) through the public CLI.

mod activation_intent;
mod claude_guards;
mod claude_surviving_tools;
mod field_lint;
mod invalid_guards;
mod lint_severity;
mod projections;
mod roles;
mod strict_builds;
mod strict_lint;

use crate::support::zip::files::{Inventory, inventory, materialize};
use crate::support::{Scratch, weaft};
use serde_json::Value as Json;
use std::path::Path;

const PLUGIN: &str = "description: Fixture plugin.\nversion: 1.0.0\nauthor: {name: Fixture}\n";

/// Boolean parameters the conditional overrides select on, plus one that is not a Boolean.
const PARAMS: &str = "parameters:\n  live: {type: bool, default: false}\n  other: {type: bool, default: false}\n  tone: {type: string, default: calm}\n";

const ALL_HOSTS: &str = "claude-code, cursor, agents-md";

const READER: &str = "tools: [Read, Grep, Glob]\n";

// Compiled as text only; no test runs a hook.
const HOOKS: &str = "hooks:\n  PreToolUse:\n    - matcher: Bash\n      hooks: [{type: command, command: \"echo fixture\"}]\n";

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

impl Run {
    #[track_caller]
    fn exits(self, code: i32) -> Self {
        assert_eq!(self.code, Some(code), "{}", self.stderr);
        self
    }

    fn lines(&self, severity: &str, rule: &str) -> Vec<&str> {
        let start = format!("{severity}[{rule} ");
        self.stderr
            .lines()
            .filter(|line| line.starts_with(&start))
            .collect()
    }

    fn guard_lines(&self) -> Vec<&str> {
        let mut lines = self.lines("warning", "WLC019");
        lines.extend(self.lines("error", "WLC019"));
        lines
    }

    #[track_caller]
    fn has_no_losses(&self) {
        assert!(self.guard_lines().is_empty(), "{}", self.stderr);
    }

    /// The WLC019 lines are exactly `expected`, all at `severity`.
    #[track_caller]
    fn has_losses(&self, severity: &str, expected: &[Loss<'_>]) {
        let lines = self.guard_lines();
        for loss in expected {
            assert_eq!(
                lines.iter().filter(|line| loss.matches(line)).count(),
                1,
                "expected one WLC019 for {loss:?}:\n{}",
                self.stderr
            );
        }
        assert_eq!(lines.len(), expected.len(), "{}", self.stderr);
        assert_eq!(
            self.lines(severity, "WLC019").len(),
            expected.len(),
            "expected {severity} severity:\n{}",
            self.stderr
        );
    }
}

/// One expected finding: the artifact, the host and the authored path it names in backticks.
#[derive(Debug, Clone, Copy)]
struct Loss<'a>(&'a str, &'a str, &'a str);

impl Loss<'_> {
    fn matches(&self, line: &str) -> bool {
        let Self(artifact, host, path) = self;
        let context = format!("({artifact} → {host}");
        line.contains(&format!("`{path}`"))
            && line
                .split_once(&context)
                .is_some_and(|(_, rest)| rest.starts_with([',', ')']))
    }
}

struct Fixture(Scratch);

impl Fixture {
    /// A flat project for `hosts` with [`PARAMS`]; `tail` adds manifest keys.
    fn flat(hosts: &str, tail: &str) -> Self {
        let fixture = Self(Scratch::tagged("guard-loss"));
        fixture.manifest(hosts, tail);
        fixture
    }

    fn manifest(&self, hosts: &str, tail: &str) {
        self.0.write(
            "weaft.yaml",
            format!(
                "name: guard-fixture\nversion: 0.1.0\ntargets: {{supported: [{hosts}]}}\n{PARAMS}{tail}"
            ),
        );
    }

    /// A collection for `hosts` with the named empty plugins.
    fn collection(hosts: &str, plugins: &[&str]) -> Self {
        let fixture = Self::flat(
            hosts,
            "plugins_dir: plugins\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n",
        );
        for plugin in plugins {
            fixture
                .0
                .write(&format!("plugins/{plugin}/plugin.yaml"), PLUGIN);
        }
        fixture
    }

    /// The `guards` collection of the approved test strategy.
    fn guards() -> Self {
        let fixture = Self::collection(ALL_HOSTS, &["guards"]);
        fixture.skill(
            "plugins/guards/",
            "manual",
            "disable-model-invocation: true\n",
        );
        fixture.skill(
            "plugins/guards/",
            "forked",
            &format!("context: fork\nagent: Explore\npaths: [\"src/**\"]\n{HOOKS}"),
        );
        fixture.agent("plugins/guards/", "reader", READER);
        fixture.agent(
            "plugins/guards/",
            "rev",
            "tools: [Read, Grep]\ndisallowedTools: [Write]\npermissionMode: plan\n",
        );
        fixture
    }

    fn skill(&self, root: &str, name: &str, fields: &str) {
        self.source(
            &format!("{root}skills/{name}/SKILL.md"),
            name,
            fields,
            &format!("Body of {name}."),
        );
    }

    fn agent(&self, root: &str, name: &str, fields: &str) {
        self.source(
            &format!("{root}agents/{name}.md"),
            name,
            fields,
            &format!("Body of {name}."),
        );
    }

    fn source(&self, path: &str, name: &str, fields: &str, body: &str) {
        self.0.write(
            path,
            format!("---\nname: {name}\ndescription: Fixture {name}.\n{fields}---\n{body}\n"),
        );
    }

    fn run(&self, subcommand: &str, args: &[&str]) -> Run {
        run(&self.0, subcommand, args)
    }

    fn build(&self, args: &[&str]) -> Run {
        self.run("build", &[&["--out", "out"], args].concat())
    }

    fn read(&self, relative: &str) -> String {
        let path = self.0.join(relative);
        std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()))
    }

    fn exists(&self, relative: &str) -> bool {
        self.0.join(relative).exists()
    }

    /// Emitted frontmatter, parsed as YAML by the public loader.
    fn emitted(&self, relative: &str) -> Json {
        let contents = self.read(relative);
        let probe = Self::flat("claude-code", "");
        probe.0.write("skills/probe/SKILL.md", &contents);
        let project = weaft_core::parse::load_project(&probe.0)
            .unwrap_or_else(|error| panic!("parsing {relative}: {error:?}\n{contents}"));
        serde_json::to_value(&project.artifacts[0].frontmatter.fields).unwrap()
    }
}

fn run(project: &Path, subcommand: &str, args: &[&str]) -> Run {
    let output = weaft()
        .current_dir(project)
        .env("NO_COLOR", "1")
        .args([subcommand, "--manifest-path", "weaft.yaml"])
        .args(args)
        .output()
        .unwrap();
    Run {
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap().replace('\\', "/"),
    }
}

const STRICT: &str = "--strict-migration";

const CLAUDE_PATH: &str = "targets.claude-code.disable_model_invocation";

const LIVE_PATH: &str = "targets.claude-code.when.live.disable_model_invocation";

/// A Cursor-only skill whose Claude activation override needs the unresolved-leaf rules.
struct Unresolved {
    label: &'static str,
    /// Everything under `targets.claude-code`.
    block: &'static str,
    params: &'static [&'static str],
    /// The one path reported on Cursor, or `None` when the branch is known to be false.
    path: Option<&'static str>,
}

const UNRESOLVED: [Unresolved; 10] = [
    Unresolved {
        label: "quoted manual-only flag",
        block: "{disable_model_invocation: \"true\"}",
        params: &[],
        path: Some(CLAUDE_PATH),
    },
    Unresolved {
        label: "quoted user-invocable flag",
        block: "{user_invocable: \"false\"}",
        params: &[],
        path: Some("targets.claude-code.user_invocable"),
    },
    Unresolved {
        label: "active malformed conditional value",
        block: "{when: {live: {disable_model_invocation: \"true\"}}}",
        params: &["--param", "live=true"],
        path: Some(LIVE_PATH),
    },
    Unresolved {
        label: "direct leaf beside a malformed when",
        block: "{disable_model_invocation: true, when: []}",
        params: &[],
        path: Some(CLAUDE_PATH),
    },
    Unresolved {
        label: "active leaf beside a malformed sibling",
        block: "{when: {live: {disable_model_invocation: true}, other: []}}",
        params: &["--param", "live=true"],
        path: Some(LIVE_PATH),
    },
    Unresolved {
        label: "undeclared selector",
        block: "{when: {ghost: {disable_model_invocation: true}}}",
        params: &[],
        path: Some("targets.claude-code.when.ghost.disable_model_invocation"),
    },
    Unresolved {
        label: "selector that is not a Boolean",
        block: "{when: {tone: {disable_model_invocation: true}}}",
        params: &[],
        path: Some("targets.claude-code.when.tone.disable_model_invocation"),
    },
    Unresolved {
        label: "restrictive leaf in a false branch",
        block: "{when: {live: {disable_model_invocation: true}}}",
        params: &[],
        path: None,
    },
    Unresolved {
        label: "quoted leaf in a false branch",
        block: "{when: {live: {disable_model_invocation: \"true\"}}}",
        params: &[],
        path: None,
    },
    Unresolved {
        label: "false branch beside a malformed sibling",
        block: "{when: {live: {disable_model_invocation: true}, other: []}}",
        params: &[],
        path: None,
    },
];

impl Unresolved {
    fn fixture(&self) -> Fixture {
        let fixture = Fixture::flat("cursor", "");
        fixture.skill(
            "",
            "manual",
            &format!("targets:\n  claude-code: {}\n", self.block),
        );
        fixture
    }

    /// Exactly the case's finding at `severity`, or none for a branch known to be false.
    #[track_caller]
    fn check(&self, run: &Run, severity: &str) {
        let label = self.label;
        let lines = run.guard_lines();
        assert_eq!(
            lines.len(),
            usize::from(self.path.is_some()),
            "{label}: {}",
            run.stderr
        );
        if let Some(path) = self.path {
            assert!(
                Loss("manual", "cursor", path).matches(lines[0]) && lines[0].starts_with(severity),
                "{label}: {}",
                lines[0]
            );
        }
    }
}

/// The inventory Codex collection with tool lists on emitted and unemitted roles.
fn role_inventory() -> Fixture {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/port_codex_roles/inventory");
    let fixture = Fixture(Scratch::tagged("guard-loss-roles"));
    materialize(&fixture.0, &inventory(&source));
    for role in [
        "alpha/agents/local",
        "beta/agents/reviewer",
        "beta/agents/unused",
    ] {
        let path = format!("plugins/{role}.md");
        let (head, rest) = split_after_description(&fixture.read(&path));
        fixture
            .0
            .write(&path, format!("{head}tools: [Read]\n{rest}"));
    }
    fixture.agent("plugins/alpha/", "idle", "tools: [Read]\n");
    fixture
}

fn split_after_description(text: &str) -> (String, String) {
    let start = text.find("\ndescription: ").expect("a description line") + 1;
    let end = start + text[start..].find('\n').expect("a full line") + 1;
    (text[..end].to_owned(), text[end..].to_owned())
}

fn tree(fixture: &Fixture, relative: &str) -> Inventory {
    inventory(&fixture.0.join(relative))
}

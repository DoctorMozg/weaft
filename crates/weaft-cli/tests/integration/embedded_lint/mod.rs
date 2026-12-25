//! Embedded lint through the compiler CLI's normal build, preview, and lint entry points.

mod companion_and_dependency_findings;
mod compiler_strictness_and_merged_findings;

use crate::support::weaft;
use assert_cmd::Command;

use serde_json::{Value, json};

use std::ffi::OsStr;

use std::fs;

use std::path::PathBuf;

const PROJECT: &str = "name: fixture\nversion: 0.1.0\ntargets: {supported: [claude-code]}\n";

const COLLECTION: &str = concat!(
    "name: collection\nversion: 0.1.0\n",
    "targets: {supported: [claude-code, cursor, codex]}\nplugins_dir: plugins\n",
    "marketplace: {name: fixture-market, owner: {name: Fixture}}\n"
);

const PACKAGE_INFO: &str = "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\n";

struct Fixture {
    root: PathBuf,
    _dir: crate::support::Scratch,
}

impl Fixture {
    fn new(tag: impl AsRef<OsStr>, manifest: &str) -> Self {
        let dir = crate::support::Scratch::tagged(&format!(
            "embedded-{}",
            tag.as_ref().to_string_lossy()
        ));
        let fixture = Self {
            root: dir.to_path_buf(),
            _dir: dir,
        };
        fixture.write("weaft.yaml", manifest);
        fixture
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn prompt(&self, path: &str, name: &str, fields: &str, body: &str) {
        self.write(
            path,
            &format!("---\nname: {name}\ndescription: Reviews files.\n{fields}---\n{body}\n"),
        );
    }

    fn cmd(&self, subcommand: &str) -> Command {
        let mut command = weaft();
        command
            .current_dir(&self.root)
            .arg(subcommand)
            .arg("--manifest-path")
            .arg(self.root.join("weaft.yaml"));
        if subcommand == "build" {
            command.arg("--out").arg(self.root.join("output"));
        }
        command
    }

    fn lint(&self, args: &[&str], code: i32) -> String {
        let result = self.cmd("lint").args(args).assert().code(code);
        String::from_utf8(result.get_output().stderr.clone()).unwrap()
    }

    fn installed_json(&self, path: &str) -> Value {
        let bytes = fs::read(self.root.join("output").join(path)).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }
}

fn rule_lines<'a>(result: &'a str, rule: &str) -> Vec<&'a str> {
    let marker = format!("[{rule} ");
    result
        .lines()
        .filter(|line| line.contains(&marker))
        .collect()
}

fn message_and_context(line: &str) -> (&str, &str) {
    let (_, diagnostic) = line.split_once("]: ").expect("diagnostic rule prefix");
    let (message, context) = diagnostic.rsplit_once(" (").expect("diagnostic context");
    (message, context.strip_suffix(')').expect("closing context"))
}

fn has_warning(result: &str, rule: &str) -> bool {
    rule_lines(result, rule)
        .iter()
        .any(|line| line.starts_with("warning["))
}

fn collection(tag: &str) -> Fixture {
    let fixture = Fixture::new(tag, COLLECTION);
    for plugin in ["caller", "audit", "other"] {
        fixture.write(&format!("plugins/{plugin}/plugin.yaml"), PACKAGE_INFO);
    }
    fixture.prompt(
        "plugins/caller/agents/dispatch.md",
        "dispatch",
        "tools: ['Agent(audit:check)']\n",
        "Delegate file review.",
    );
    fixture.prompt(
        "plugins/caller/skills/guide.md",
        "guide",
        "",
        "Review files.",
    );
    fixture.prompt(
        "plugins/audit/agents/check.md",
        "check",
        "",
        "Review files.",
    );
    fixture.prompt(
        "plugins/other/agents/misc.md",
        "misc",
        "tools: [Bash]\n",
        "Review files.",
    );
    fixture
}

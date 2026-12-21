use crate::zip_support::files::{Scratch, inventory, materialize, write};
use rawzip::{CompressionMethod, ZipArchive};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

pub const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/shared_resources"
);
pub const COMBOS: [(&str, &str); 4] = [
    ("claude-code", "false"),
    ("claude-code", "true"),
    ("codex", "false"),
    ("codex", "true"),
];

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Member {
    pub mode: u32,
    pub payload: String,
}

#[derive(Deserialize)]
pub struct Baseline {
    pub matrix: BTreeMap<String, Case>,
    pub lint_exit: i32,
    pub lint_stderr: String,
}

#[derive(Deserialize)]
pub struct Case {
    pub members: BTreeMap<String, Member>,
    pub preview: String,
    pub tokens: String,
}

pub fn baseline() -> Baseline {
    serde_json::from_str(include_str!("../fixtures/shared_resources/expected.json")).unwrap()
}

pub fn zip_members(zip: &Path) -> BTreeMap<String, Member> {
    let bytes = fs::read(zip).unwrap();
    let archive = ZipArchive::from_slice(&bytes).unwrap();
    let mut entries = archive.entries();
    let mut members = BTreeMap::new();
    while let Some(entry) = entries.next_entry().unwrap() {
        let file_path = entry.file_path();
        let name = std::str::from_utf8(file_path.as_ref()).unwrap();
        if name.ends_with('/') {
            continue;
        }
        assert_eq!(entry.compression_method(), CompressionMethod::STORE);
        let mode = (entry.external_attributes() >> 16) & 0o7777;
        let data = archive.get_entry(entry.wayfinder()).unwrap();
        let payload = String::from_utf8(data.data().to_vec()).unwrap();
        let previous = members.insert(name.to_owned(), Member { mode, payload });
        assert!(previous.is_none(), "duplicate archive path {name}");
    }
    members
}

pub fn copy_tree(from: &Path, to: &Path) {
    materialize(to, &inventory(from));
}

pub struct Project(pub Scratch);

impl Project {
    pub fn new(hosts: &str, tail: &str) -> Self {
        let project = Self(Scratch::new());
        project.write(
            "weaft.yaml",
            format!(
                "name: shared-fixture\nversion: 0.1.0\nplugins_dir: plugins\n\
                 targets: {{supported: [{hosts}]}}\nparameters:\n  t3: {{type: bool, default: false}}\n\
                 marketplace: {{name: fixture-market, owner: {{name: Fixture}}}}\n{tail}"
            ),
        );
        project
    }

    pub fn plugin(&self, name: &str, anchored: bool, extra: &str) {
        self.write(
            &format!("plugins/{name}/plugin.yaml"),
            format!("description: P.\nversion: 1.0.0\nauthor: {{name: Fixture}}\n{extra}"),
        );
        if anchored {
            self.write(
                &format!("plugins/{name}/skills/entry/SKILL.md"),
                "---\nname: entry\ndescription: Entry skill.\n---\nEntry body.\n",
            );
        }
    }

    pub fn write(&self, rel: &str, bytes: impl AsRef<[u8]>) {
        write(&self.path().join(rel), bytes);
    }

    pub fn remove(&self, rel: &str) {
        fs::remove_file(self.path().join(rel)).unwrap();
    }

    pub fn path(&self) -> &Path {
        &self.0.0
    }

    pub fn run(&self, sub: &str, args: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_weaft"));
        command
            .env("NO_GRAPHICS", "1")
            .current_dir(self.path())
            .arg(sub);
        if sub == "bundle-source" {
            command.arg(".");
        } else {
            command.args(["--manifest-path", "weaft.yaml"]);
        }
        command.args(args).output().unwrap()
    }
}

pub fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).replace('\\', "/")
}

pub fn rule_lines<'a>(log: &'a str, code: &str) -> Vec<&'a str> {
    let error = format!("error[{code} ");
    let warning = format!("warning[{code} ");
    log.lines()
        .filter(|line| line.starts_with(&error) || line.starts_with(&warning))
        .collect()
}

//! CLI tests for plugin collections (ADR-0012 as amended by ADR-0013).

mod clean_hosts_and_asset_shadowing;
mod declared_files;
mod dropped_collection_agents;
mod install_fixture_and_name_clashes;
mod package_index_and_hand_goldens;
mod plugin_filter;
mod plugin_params_and_package_tree;
mod runtime_options;
mod workflows;

use crate::support::weaft;
use assert_cmd::Command;

use predicates::prelude::*;

use crate::support::Scratch;
use std::collections::BTreeMap;

use std::fs;

use std::path::{Path, PathBuf};

/// A temp collection on disk: `weaft.yaml` with `plugins_dir: plugins` and a marketplace, plus
/// whatever plugins the test writes.
struct Fixture {
    root: Scratch,
    // `out()` gets its own scratch directory, apart from the root.
    dist: Scratch,
    hosts: Vec<String>,
    marketplace: bool,
    extra: String,
}

impl Fixture {
    /// A fresh collection supporting `hosts`, in a temp dir named after `tag`.
    fn new(tag: &str, hosts: &[&str]) -> Self {
        let fixture = Self {
            root: Scratch::tagged(tag),
            dist: Scratch::tagged(tag),
            hosts: hosts.iter().map(|h| (*h).to_owned()).collect(),
            marketplace: true,
            extra: String::new(),
        };
        fixture.write_manifest();
        fixture
    }

    /// Rewrite `weaft.yaml` without the `marketplace:` block.
    fn without_marketplace(mut self) -> Self {
        self.marketplace = false;
        self.write_manifest();
        self
    }

    /// Append top-level YAML keys (e.g. `parameters:`, `settings:`) and rewrite `weaft.yaml`.
    fn manifest_extra(mut self, yaml: &str) -> Self {
        self.extra.push_str(yaml);
        self.write_manifest();
        self
    }

    fn write_manifest(&self) {
        let market = if self.marketplace {
            "marketplace:\n  name: test-market\n  owner:\n    name: t\n"
        } else {
            ""
        };
        self.write(
            "weaft.yaml",
            &format!(
                "name: fx\nversion: 0.1.0\ndescription: Test collection.\nplugins_dir: plugins\n\
                 targets:\n  supported: [{}]\n{market}{}",
                self.hosts.join(", "),
                self.extra,
            ),
        );
    }

    /// Write the default `plugin.yaml` for `name` unless it already has one.
    fn plugin(self, name: &str) -> Self {
        let rel = format!("plugins/{name}/plugin.yaml");
        if !self.root.join(&rel).exists() {
            self.write(
                &rel,
                &format!("description: Plugin {name}.\nversion: 1.0.0\nauthor:\n  name: t\n"),
            );
        }
        self
    }

    /// Replace `plugins/<name>/plugin.yaml` verbatim.
    fn plugin_yaml(self, name: &str, yaml: &str) -> Self {
        self.write(&format!("plugins/{name}/plugin.yaml"), yaml);
        self
    }

    /// `plugins/<p>/skills/<name>/SKILL.md`.
    fn skill(self, p: &str, name: &str, body: &str) -> Self {
        self.prose(p, &format!("skills/{name}/SKILL.md"), name, body)
    }

    /// `plugins/<p>/agents/<name>.md`.
    fn agent(self, p: &str, name: &str, body: &str) -> Self {
        self.prose(p, &format!("agents/{name}.md"), name, body)
    }

    /// `plugins/<p>/instructions/<name>.md`.
    fn instruction(self, p: &str, name: &str, body: &str) -> Self {
        self.prose(p, &format!("instructions/{name}.md"), name, body)
    }

    /// `plugins/<p>/assets/<rel>`.
    fn asset(self, p: &str, rel: &str, contents: &str) -> Self {
        let fixture = self.plugin(p);
        fixture.write(&format!("plugins/{p}/assets/{rel}"), contents);
        fixture
    }

    /// Raw write at `<root>/<rel>`.
    fn file(self, rel: &str, contents: &str) -> Self {
        self.write(rel, contents);
        self
    }

    /// `weaft <sub> --manifest-path <root>`, plus `--out <out>` for `build`.
    fn cmd(&self, sub: &str) -> Command {
        let mut cmd = weaft();
        cmd.arg(sub).arg("--manifest-path").arg(&self.root);
        if sub == "build" {
            cmd.arg("--out").arg(self.out());
        }
        cmd
    }

    fn out(&self) -> PathBuf {
        self.dist.join("dist")
    }

    /// A prose file at `plugins/<p>/<rel>`; its description names the kind folder `rel` is in.
    fn prose(self, p: &str, rel: &str, name: &str, body: &str) -> Self {
        let label = match rel.split('/').next() {
            Some("skills") => "Skill",
            Some("agents") => "Agent",
            _ => "Instruction",
        };
        let fixture = self.plugin(p);
        fixture.write(
            &format!("plugins/{p}/{rel}"),
            &format!("---\nname: {name}\ndescription: {label} {name}.\n---\n{body}"),
        );
        fixture
    }

    fn write(&self, rel: &str, contents: &str) {
        self.root.write(rel, contents);
    }
}

fn install_fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugin-collection")
}

/// Every file under `dir`, keyed by its `/`-separated relative path.
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                let rel = path.strip_prefix(base).unwrap().to_string_lossy();
                out.insert(rel.replace('\\', "/"), fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn temp_out(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("weaft-pkg-out-{tag}-{}", std::process::id()));
    drop(fs::remove_dir_all(&dir));
    dir
}

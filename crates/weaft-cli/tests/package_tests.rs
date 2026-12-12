//! Feature-on CLI tests for plugin collections (ADR-0012 as amended by ADR-0013).
#![cfg(feature = "unstable-plugin-packages")]

use assert_cmd::Command;
use std::fs;
use std::path::PathBuf;

/// A temp collection on disk: `weaft.yaml` with `plugins_dir: plugins` and a marketplace, plus
/// whatever plugins the test writes. Each helper lands with its first caller.
struct Fixture {
    root: PathBuf,
}

impl Fixture {
    /// A fresh collection supporting `hosts`, in a temp dir named after `tag`.
    fn new(tag: &str, hosts: &[&str]) -> Self {
        let root = std::env::temp_dir().join(format!("weaft-pkg-{tag}-{}", std::process::id()));
        let fixture = Self { root };
        drop(fs::remove_dir_all(&fixture.root));
        drop(fs::remove_dir_all(fixture.out()));
        fixture.write(
            "weaft.yaml",
            &format!(
                "name: fx\nversion: 0.1.0\ndescription: Test collection.\nplugins_dir: plugins\n\
                 targets:\n  supported: [{}]\nmarketplace:\n  name: test-market\n  owner:\n    \
                 name: t\n",
                hosts.join(", ")
            ),
        );
        fixture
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

    /// `plugins/<p>/instructions/<name>.md`.
    fn instruction(self, p: &str, name: &str, body: &str) -> Self {
        self.prose(p, &format!("instructions/{name}.md"), name, body)
    }

    /// `weaft <sub> --manifest-path <root>`, plus `--out <out>` for `build`.
    fn cmd(&self, sub: &str) -> Command {
        let mut cmd = Command::cargo_bin("weaft").unwrap();
        cmd.arg(sub).arg("--manifest-path").arg(&self.root);
        if sub == "build" {
            cmd.arg("--out").arg(self.out());
        }
        cmd
    }

    fn out(&self) -> PathBuf {
        self.root.with_extension("dist")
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
        let path = self.root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.root));
        drop(fs::remove_dir_all(self.out()));
    }
}

#[test]
fn one_plugin_collection_fences_merged_files() {
    let fx = Fixture::new("fence-solo", &["agents-md"]).instruction("solo", "rules", "Be kind.\n");
    fx.cmd("build").assert().success();
    let agents = fs::read_to_string(fx.out().join("agents-md/AGENTS.md")).unwrap();
    assert!(
        agents.starts_with("<!-- weaft:plugin solo -->\n# Plugin: solo\n\n"),
        "got: {agents:?}"
    );
    assert!(agents.contains("Be kind."), "got: {agents:?}");
    assert!(
        agents.ends_with("<!-- weaft:end plugin -->\n"),
        "got: {agents:?}"
    );
}

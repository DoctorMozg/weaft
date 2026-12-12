//! Feature-on CLI tests for plugin collections (ADR-0012 as amended by ADR-0013).
#![cfg(feature = "unstable-plugin-packages")]

use assert_cmd::Command;
use predicates::prelude::*;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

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

    /// `plugins/<p>/skills/<name>/SKILL.md`.
    fn skill(self, p: &str, name: &str, body: &str) -> Self {
        self.prose(p, &format!("skills/{name}/SKILL.md"), name, body)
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

/// `weaft <args>` with no fixture.
fn weaft() -> Command {
    Command::cargo_bin("weaft").unwrap()
}

fn quickstart() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/quickstart")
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

#[test]
fn unknown_plugin_lists_known() {
    let fx = Fixture::new("unknown-plugin", &["claude-code"])
        .skill("alpha", "a", "A.\n")
        .skill("beta", "b", "B.\n");
    for sub in ["build", "preview", "tokens", "lint"] {
        fx.cmd(sub)
            .args(["--plugin", "nope"])
            .assert()
            .code(1)
            .stderr(predicate::str::contains("weaft::plugin::unknown"))
            .stderr(predicate::str::contains("unknown plugin `nope`"))
            .stderr(predicate::str::contains("known plugins: alpha, beta"));
    }
    assert!(
        !fx.out().exists(),
        "an unknown plugin must fail before any compile"
    );
}

#[test]
fn flat_accepts_implicit_plugin_only() {
    let base = std::env::temp_dir().join(format!("weaft-pkg-flat-filter-{}", std::process::id()));
    let (plain, filtered) = (base.join("plain"), base.join("filtered"));
    drop(fs::remove_dir_all(&base));
    for (out, extra) in [(&plain, None), (&filtered, Some("quickstart"))] {
        let mut cmd = weaft();
        cmd.arg("build")
            .arg("--manifest-path")
            .arg(quickstart())
            .arg("--out")
            .arg(out);
        if let Some(name) = extra {
            cmd.args(["--plugin", name]);
        }
        cmd.assert().success();
    }
    assert_eq!(tree(&plain), tree(&filtered));

    weaft()
        .args(["preview", "--plugin", "other", "--manifest-path"])
        .arg(quickstart())
        .assert()
        .code(1)
        .stderr(predicate::str::contains("weaft::plugin::unknown"))
        .stderr(predicate::str::contains("known plugins: quickstart"));
    drop(fs::remove_dir_all(&base));
}

#[test]
fn tokens_plugin_filter_skips_excluded() {
    let fx = Fixture::new("tokens-filter", &["claude-code"])
        .skill("alpha", "alpha-s", "A.\n")
        .skill("beta", "beta-s", "B.\n");
    fx.cmd("tokens")
        .args(["--plugin", "alpha"])
        .assert()
        .success()
        .stdout(predicate::str::contains("alpha-s"))
        .stdout(predicate::str::contains("beta-s").not());
    fx.cmd("tokens")
        .assert()
        .success()
        .stdout(predicate::str::contains("alpha-s"))
        .stdout(predicate::str::contains("beta-s"));
}

/// ADR-0014: a filtered build would overwrite the map with a partial one.
#[test]
fn sourcemap_with_plugin_filter_is_an_error() {
    let fx = Fixture::new("sourcemap-filter", &["claude-code"]).skill("alpha", "a", "A.\n");
    fx.cmd("build")
        .args(["--sourcemap", "--plugin", "alpha"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains(
            "`--sourcemap` cannot be combined with `--plugin`",
        ));
    assert!(!fx.out().exists(), "the error must come before any write");
}

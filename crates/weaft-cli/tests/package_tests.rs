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
    hosts: Vec<String>,
    extra: String,
}

impl Fixture {
    /// A fresh collection supporting `hosts`, in a temp dir named after `tag`.
    fn new(tag: &str, hosts: &[&str]) -> Self {
        let root = std::env::temp_dir().join(format!("weaft-pkg-{tag}-{}", std::process::id()));
        let fixture = Self {
            root,
            hosts: hosts.iter().map(|h| (*h).to_owned()).collect(),
            extra: String::new(),
        };
        drop(fs::remove_dir_all(&fixture.root));
        drop(fs::remove_dir_all(fixture.out()));
        fixture.write_manifest();
        fixture
    }

    /// Append top-level YAML keys (e.g. `parameters:`, `settings:`) and rewrite `weaft.yaml`.
    fn manifest_extra(mut self, yaml: &str) -> Self {
        self.extra.push_str(yaml);
        self.write_manifest();
        self
    }

    fn write_manifest(&self) {
        self.write(
            "weaft.yaml",
            &format!(
                "name: fx\nversion: 0.1.0\ndescription: Test collection.\nplugins_dir: plugins\n\
                 targets:\n  supported: [{}]\nmarketplace:\n  name: test-market\n  owner:\n    \
                 name: t\n{}",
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

#[test]
fn plugin_filter_keeps_merged_files_full() {
    let fx = Fixture::new("filter-merged", &["agents-md", "claude-code"])
        .instruction("alpha", "a-rules", "ALPHA-INSTR.\n")
        .skill("alpha", "a-skill", "ALPHA-SKILL.\n")
        .instruction("beta", "b-rules", "BETA-ONLY instr.\n")
        .skill("beta", "b-skill", "BETA-ONLY skill.\n");

    fx.cmd("build").assert().success();
    let full_agents = fs::read(fx.out().join("agents-md/AGENTS.md")).unwrap();

    drop(fs::remove_dir_all(fx.out()));
    fx.cmd("build")
        .args(["--plugin", "alpha"])
        .assert()
        .success();

    let filtered = tree(&fx.out());
    assert_eq!(
        filtered.get("agents-md/AGENTS.md"),
        Some(&full_agents),
        "agents-md/AGENTS.md must stay byte-identical under --plugin"
    );
    let merged_paths = ["agents-md/AGENTS.md", "claude-code/CLAUDE.md"];
    for (path, bytes) in &filtered {
        let text = String::from_utf8_lossy(bytes);
        if !merged_paths.contains(&path.as_str()) {
            assert!(
                !text.contains("BETA-ONLY"),
                "excluded plugin leaked into non-merged file {path}: {text}"
            );
        }
    }
    assert!(
        filtered.iter().any(|(p, b)| {
            p.starts_with("claude-code/")
                && !merged_paths.contains(&p.as_str())
                && String::from_utf8_lossy(b).contains("ALPHA-SKILL.")
        }),
        "included plugin's non-merged skill must be written; got keys: {:?}",
        filtered.keys().collect::<Vec<_>>()
    );
}

#[test]
fn tokens_prefixes_plugin_lines() {
    let fx = Fixture::new("tokens-prefix", &["claude-code"]).skill("alpha", "greet", "Hello.\n");
    let out = fx.cmd("tokens").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(
        stdout
            .lines()
            .any(|line| line.starts_with("  [alpha] greet:")),
        "collection tokens lines must start with `  [alpha] `; got:\n{stdout}"
    );

    let flat_out = weaft()
        .args(["tokens", "--manifest-path"])
        .arg(quickstart())
        .output()
        .unwrap();
    assert!(flat_out.status.success());
    let flat_stdout = String::from_utf8(flat_out.stdout).unwrap();
    let item_lines: Vec<&str> = flat_stdout
        .lines()
        .filter(|line| line.starts_with("  "))
        .collect();
    assert!(!item_lines.is_empty(), "got:\n{flat_stdout}");
    assert!(
        item_lines.iter().all(|line| !line.starts_with("  [")),
        "quickstart tokens lines must stay unprefixed; got:\n{flat_stdout}"
    );
}

#[test]
fn explicit_target_outside_plugin_list_warns() {
    let fx = Fixture::new("explicit-narrow", &["claude-code", "cursor"])
        .skill("alpha", "a", "A.\n")
        .plugin_yaml(
            "beta",
            "description: Plugin beta.\nversion: 1.0.0\nauthor:\n  name: t\n\
             targets:\n  supported: [claude-code]\n",
        )
        .skill("beta", "b", "B.\n");

    let assert = fx
        .cmd("build")
        .args(["--target", "cursor"])
        .assert()
        .success();
    let stderr = String::from_utf8(assert.get_output().stderr.clone()).unwrap();
    assert!(
        stderr.contains(
            "warning[WLP012 target-skipped]: [beta] plugin `beta` does not target `cursor`; skipped"
        ),
        "expected WLP012 target-skipped for beta on cursor; got:\n{stderr}"
    );

    let files = tree(&fx.out().join("cursor"));
    assert!(
        files
            .values()
            .any(|b| String::from_utf8_lossy(b).contains("A.")),
        "alpha must compile under cursor; got: {:?}",
        files.keys().collect::<Vec<_>>()
    );
    assert!(
        files
            .values()
            .all(|b| !String::from_utf8_lossy(b).contains("B.")),
        "narrowed beta must not compile under cursor; got: {:?}",
        files.keys().collect::<Vec<_>>()
    );
}

#[test]
fn filtered_commands_skip_excluded_render_failure() {
    let fx = Fixture::new("filter-render", &["claude-code", "cursor"])
        .skill("alpha", "a", "A.\n")
        .skill("beta", "b", "{% include \"missing.md\" %}\n");

    fx.cmd("build")
        .args(["--plugin", "alpha"])
        .assert()
        .success()
        .stderr(predicate::str::contains("error[").not());
    fx.cmd("lint")
        .args(["--plugin", "alpha"])
        .assert()
        .success()
        .stderr(predicate::str::contains("error[").not());
    fx.cmd("preview")
        .args(["--plugin", "alpha", "--target", "claude-code"])
        .assert()
        .success()
        .stdout(predicate::str::contains("A."));

    fx.cmd("build").assert().code(1);
    let lint_out = fx.cmd("lint").output().unwrap();
    assert_eq!(lint_out.status.code(), Some(1));
    let stderr = String::from_utf8(lint_out.stderr).unwrap();
    assert!(
        stderr
            .lines()
            .any(|line| line.starts_with("error[WLT001 render]: [beta] ")),
        "expected render error tagged [beta]; got:\n{stderr}"
    );
}

#[test]
fn filtered_param_override_skips_excluded_coercion() {
    let fx = Fixture::new("filter-param", &["claude-code"])
        .skill("alpha", "a", "Mode {{ params.mode }}.\n")
        .plugin_yaml(
            "beta",
            "description: Plugin beta.\nversion: 1.0.0\nauthor:\n  name: t\n\
             parameters:\n  mode:\n    type: bool\n",
        )
        .skill("beta", "b", "B.\n");

    fx.cmd("build")
        .args(["--plugin", "alpha", "--param", "mode=fast"])
        .assert()
        .success();
    let files = tree(&fx.out().join("claude-code"));
    assert!(
        files
            .values()
            .any(|b| String::from_utf8_lossy(b).contains("Mode fast.")),
        "alpha must render with string override; got: {:?}",
        files.keys().collect::<Vec<_>>()
    );

    fx.cmd("preview")
        .args([
            "--plugin",
            "alpha",
            "--target",
            "claude-code",
            "--param",
            "mode=fast",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("Mode fast."));

    fx.cmd("build")
        .args(["--param", "mode=fast"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("weaft::param::type_mismatch"));
}

#[test]
fn narrowed_plugin_absent_everywhere() {
    let fx = Fixture::new("narrow-absent", &["claude-code", "cursor"])
        .skill("alpha", "a", "A.\n")
        .plugin_yaml(
            "beta",
            "description: Plugin beta.\nversion: 1.0.0\nauthor:\n  name: t\n\
             targets:\n  supported: [cursor]\n",
        )
        .skill("beta", "b", "BETA-BODY.\n")
        .asset("beta", "n.txt", "beta asset\n");

    fx.cmd("build").assert().success();
    let claude_files = tree(&fx.out().join("claude-code"));
    assert!(
        claude_files.iter().all(|(path, bytes)| {
            !path.contains("n.txt") && !String::from_utf8_lossy(bytes).contains("BETA-BODY.")
        }),
        "no build file or asset of beta may appear under claude-code/; got: {:?}",
        claude_files.keys().collect::<Vec<_>>()
    );

    fx.cmd("preview")
        .args(["--target", "claude-code"])
        .assert()
        .success()
        .stdout(predicate::str::contains("BETA-BODY.").not())
        .stdout(predicate::str::contains("beta").not());

    let tokens_out = fx.cmd("tokens").output().unwrap();
    assert!(tokens_out.status.success());
    let stdout = String::from_utf8(tokens_out.stdout).unwrap();
    let claude_section = stdout
        .split("Claude Code (claude-code):")
        .nth(1)
        .expect("Claude Code section")
        .split("\n\n")
        .next()
        .unwrap();
    assert!(
        !claude_section.contains("beta"),
        "tokens claude section must lack narrowed beta; got:\n{claude_section}"
    );
    assert!(
        stdout.contains("  [beta] b:"),
        "tokens cursor section must still include beta; got:\n{stdout}"
    );

    let lint_out = fx.cmd("lint").output().unwrap();
    assert!(lint_out.status.success());
    let stderr = String::from_utf8(lint_out.stderr).unwrap();
    assert!(
        !stderr
            .lines()
            .any(|line| line.contains("[beta]") && line.contains("claude-code")),
        "lint must not emit a beta-tagged diagnostic naming claude-code; got:\n{stderr}"
    );
}

#[test]
fn plugin_param_default_applies_in_every_command() {
    let fx = Fixture::new("param-default", &["claude-code"])
        .manifest_extra("parameters:\n  tone:\n    type: string\n    default: friendly\n")
        .plugin_yaml(
            "alpha",
            "description: Plugin alpha.\nversion: 1.0.0\nauthor:\n  name: t\n\
             parameters:\n  tone:\n    type: string\n    default: formal\n",
        )
        .skill("alpha", "s", "Tone {{ params.tone }}.\n");

    fx.cmd("build").assert().success();
    let files = tree(&fx.out().join("claude-code"));
    assert!(
        files
            .values()
            .any(|b| String::from_utf8_lossy(b).contains("Tone formal.")),
        "build must use plugin default; got: {:?}",
        files.keys().collect::<Vec<_>>()
    );
    fx.cmd("preview")
        .assert()
        .success()
        .stdout(predicate::str::contains("Tone formal."));

    fx.cmd("build")
        .args(["--param", "tone=dry"])
        .assert()
        .success();
    let files = tree(&fx.out().join("claude-code"));
    assert!(
        files
            .values()
            .any(|b| String::from_utf8_lossy(b).contains("Tone dry.")),
        "build --param must override plugin default; got: {:?}",
        files.keys().collect::<Vec<_>>()
    );
    fx.cmd("preview")
        .args(["--param", "tone=dry"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Tone dry."));
}

#[test]
fn package_tree_paths() {
    let fx = Fixture::new("pkg-tree", &["claude-code", "codex", "cursor", "opencode"])
        .skill("alpha", "s", "Skill body.\n")
        .asset("alpha", "a.txt", "asset body\n")
        .agent("alpha", "r", "Agent body.\n");

    fx.cmd("build").assert().success();
    let files = tree(&fx.out());
    let paths: Vec<&str> = files.keys().map(String::as_str).collect();

    for expected in [
        "claude-code/plugins/alpha/skills/s/SKILL.md",
        "claude-code/plugins/alpha/skills/s/a.txt",
        "claude-code/plugins/alpha/agents/r.md",
        "codex/plugins/alpha/skills/s/SKILL.md",
        "codex/plugins/alpha/skills/s/a.txt",
        "codex/.codex/agents/r.toml",
        "cursor/plugins/alpha/rules/s.mdc",
    ] {
        assert!(
            files.contains_key(expected),
            "expected `{expected}` in dist tree; got: {paths:?}"
        );
    }

    assert!(
        !paths
            .iter()
            .any(|p| p.starts_with("cursor/plugins/alpha/skills")),
        "cursor must not write under skills/; got: {paths:?}"
    );
    assert!(
        !paths.iter().any(|p| p.starts_with("opencode/")),
        "pending opencode must write no files; got: {paths:?}"
    );
}

#[test]
fn tokens_skips_unwritten() {
    let fx = Fixture::new("tokens-unwritten", &["claude-code", "opencode"])
        .skill("alpha", "s", "Skill body.\n")
        .agent("alpha", "r", "Agent body.\n");

    let out = fx.cmd("tokens").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(
        stdout.contains("  [alpha] s:"),
        "claude-code skill must appear in tokens; got:\n{stdout}"
    );
    let opencode_section = stdout
        .split("opencode (opencode):")
        .nth(1)
        .expect("opencode section")
        .split("\n\n")
        .next()
        .unwrap();
    assert!(
        !opencode_section.contains("[alpha]"),
        "pending opencode artifacts must not appear in tokens; got:\n{opencode_section}"
    );
}

#[test]
fn outside_package_and_pending_warnings_build_and_lint() {
    let fx = Fixture::new("placement-warns", &["claude-code", "codex", "opencode"])
        .manifest_extra("settings:\n  permissions:\n    defaultMode: acceptEdits\n")
        .instruction("alpha", "i", "Rules.\n")
        .skill("alpha", "s", "Skill.\n")
        .agent("alpha", "r", "Agent.\n");

    let expected_outside = [
        ("[alpha]", "instruction `i`", "`claude-code`"),
        (
            "settings `settings` from weaft.yaml",
            "`claude-code`",
            "`.claude/settings.json`",
        ),
        ("[alpha]", "instruction `i`", "`codex`"),
        ("[alpha]", "subagent `r`", "`.codex/agents/r.toml`"),
    ];
    for sub in ["build", "lint"] {
        let out = fx.cmd(sub).output().unwrap();
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(out.status.success(), "{sub} failed:\n{stderr}");

        let outside: Vec<&str> = stderr
            .lines()
            .filter(|l| l.starts_with("warning[WLP001 outside-package]:"))
            .collect();
        let pending: Vec<&str> = stderr
            .lines()
            .filter(|l| l.starts_with("warning[WLP004 opencode-pending]:"))
            .collect();
        assert_eq!(outside.len(), 4, "{sub}:\n{outside:#?}\nfull:\n{stderr}");
        for (a, b, c) in expected_outside {
            assert_eq!(
                outside
                    .iter()
                    .filter(|l| l.contains(a) && l.contains(b) && l.contains(c))
                    .count(),
                1,
                "{sub} missing ({a}, {b}, {c}):\n{outside:#?}"
            );
        }
        assert_eq!(pending.len(), 2, "{sub}:\n{pending:#?}\nfull:\n{stderr}");
        for needle in ["skill `s`", "subagent `r`"] {
            assert_eq!(
                pending
                    .iter()
                    .filter(|l| l.contains("[alpha]") && l.contains(needle))
                    .count(),
                1,
                "{sub} missing pending {needle}:\n{pending:#?}"
            );
        }
    }
}

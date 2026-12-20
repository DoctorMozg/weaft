//! CLI tests for plugin collections (ADR-0012 as amended by ADR-0013).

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
    marketplace: bool,
    extra: String,
}

impl Fixture {
    /// A fresh collection supporting `hosts`, in a temp dir named after `tag`.
    fn new(tag: &str, hosts: &[&str]) -> Self {
        let root = std::env::temp_dir().join(format!("weaft-pkg-{tag}-{}", std::process::id()));
        let fixture = Self {
            root,
            hosts: hosts.iter().map(|h| (*h).to_owned()).collect(),
            marketplace: true,
            extra: String::new(),
        };
        drop(fs::remove_dir_all(&fixture.root));
        drop(fs::remove_dir_all(fixture.out()));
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
        "codex/plugins/alpha/roles/r.md",
        "cursor/plugins/alpha/rules/s.mdc",
        "opencode/plugins/alpha/index.ts",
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
        assert_eq!(outside.len(), 3, "{sub}:\n{outside:#?}\nfull:\n{stderr}");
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
        assert_eq!(pending.len(), 0, "{sub}:\n{pending:#?}\nfull:\n{stderr}");
    }
    assert!(
        fx.out().join("opencode/plugins/alpha/index.ts").is_file(),
        "opencode inline plugin must be emitted"
    );
}

fn temp_out(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("weaft-pkg-out-{tag}-{}", std::process::id()));
    drop(fs::remove_dir_all(&dir));
    dir
}

#[test]
fn one_plugin_package_and_index() {
    let fx = Fixture::new("solo-pkg", &["claude-code", "cursor", "codex"])
        .skill("solo", "s", "Skill body.\n")
        .agent("solo", "r", "Agent body.\n");

    fx.cmd("build").assert().success();
    let files = tree(&fx.out());
    for expected in [
        "claude-code/plugins/solo/.claude-plugin/plugin.json",
        "claude-code/plugins/solo/skills/s/SKILL.md",
        "claude-code/plugins/solo/agents/r.md",
        "cursor/plugins/solo/.cursor-plugin/plugin.json",
        "cursor/plugins/solo/rules/s.mdc",
        "cursor/plugins/solo/agents/r.md",
        "codex/plugins/solo/.codex-plugin/plugin.json",
        "codex/plugins/solo/skills/s/SKILL.md",
    ] {
        assert!(
            files.contains_key(expected),
            "missing `{expected}`; got: {:?}",
            files.keys().collect::<Vec<_>>()
        );
    }

    let codex_market = fs::read_to_string(fx.out().join("codex/.agents/plugins/marketplace.json"))
        .expect("codex marketplace.json");
    let expected_codex = r#"{
  "name": "test-market",
  "owner": {
    "name": "t"
  },
  "plugins": [
    {
      "description": "Plugin solo.",
      "name": "solo",
      "source": {
        "path": "./plugins/solo",
        "source": "local"
      },
      "version": "1.0.0"
    }
  ]
}"#;
    assert_eq!(codex_market, expected_codex);

    let claude_market =
        fs::read_to_string(fx.out().join("claude-code/.claude-plugin/marketplace.json"))
            .expect("claude marketplace.json");
    let expected_claude = r#"{
  "name": "test-market",
  "owner": {
    "name": "t"
  },
  "plugins": [
    {
      "description": "Plugin solo.",
      "name": "solo",
      "source": "./plugins/solo",
      "version": "1.0.0"
    }
  ]
}"#;
    assert_eq!(claude_market, expected_claude);
}

#[test]
fn agent_only_plugin_has_no_codex_package() {
    let fx = Fixture::new("agent-only-codex", &["codex"])
        .without_marketplace()
        .plugin_yaml("solo", "license: MIT\n")
        .agent("solo", "r", "R.\n");

    let out = fx.cmd("build").output().unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "build failed:\n{stderr}");
    assert!(!stderr.contains("error["), "unexpected error:\n{stderr}");

    assert!(!stderr.contains("WLP001"), "{stderr}");
    assert!(!stderr.contains("WLP005"), "{stderr}");
    assert!(!stderr.contains("WLP007"), "{stderr}");

    let files = tree(&fx.out());
    assert!(!files.contains_key("codex/.codex/agents/r.toml"));
    assert!(
        !files.keys().any(|p| p.starts_with("codex/plugins/")),
        "agent-only plugin must have no codex package dir: {:?}",
        files.keys().collect::<Vec<_>>()
    );
    assert!(
        !files.contains_key("codex/.agents/plugins/marketplace.json"),
        "agent-only plugin must write no marketplace index"
    );
}

#[test]
fn plugin_filter_writes_no_index_and_warns() {
    let out_dir = temp_out("filter-index");
    let build = weaft()
        .args(["build", "--manifest-path"])
        .arg(install_fixture())
        .arg("--out")
        .arg(&out_dir)
        .args(["--plugin", "greeter"])
        .output()
        .unwrap();
    let build_stderr = String::from_utf8(build.stderr).unwrap();
    assert!(build.status.success(), "build failed:\n{build_stderr}");

    let files = tree(&out_dir);
    assert!(
        !files.keys().any(|p| p.ends_with("marketplace.json")),
        "filtered build must write no marketplace.json; got: {:?}",
        files.keys().collect::<Vec<_>>()
    );
    for expected in [
        "claude-code/plugins/greeter/.claude-plugin/plugin.json",
        "cursor/plugins/greeter/.cursor-plugin/plugin.json",
        "codex/plugins/greeter/.codex-plugin/plugin.json",
    ] {
        assert!(files.contains_key(expected), "missing `{expected}`");
    }
    for absent in [
        "claude-code/plugins/reviewer-kit/.claude-plugin/plugin.json",
        "cursor/plugins/reviewer-kit/.cursor-plugin/plugin.json",
        "codex/plugins/reviewer-kit/.codex-plugin/plugin.json",
    ] {
        assert!(!files.contains_key(absent), "unexpected `{absent}`");
    }

    let lint = weaft()
        .args(["lint", "--manifest-path"])
        .arg(install_fixture())
        .args(["--plugin", "greeter"])
        .output()
        .unwrap();
    let lint_stderr = String::from_utf8(lint.stderr).unwrap();
    assert!(lint.status.success(), "lint failed:\n{lint_stderr}");

    for (label, stderr) in [("build", &build_stderr), ("lint", &lint_stderr)] {
        let skipped: Vec<&str> = stderr
            .lines()
            .filter(|l| l.starts_with("warning[WLP013 index-skipped]:"))
            .collect();
        assert_eq!(skipped.len(), 3, "{label}:\n{skipped:#?}\nfull:\n{stderr}");
        for host in ["claude-code", "cursor", "codex"] {
            assert_eq!(
                skipped
                    .iter()
                    .filter(|l| l.contains(&format!("`{host}`")))
                    .count(),
                1,
                "{label} missing index-skipped for {host}:\n{skipped:#?}"
            );
        }
    }
    drop(fs::remove_dir_all(&out_dir));
}

const INSTALL_FIXTURE_PATHS: &[&str] = &[
    "agents-md/AGENTS.md",
    "claude-code/.claude-plugin/marketplace.json",
    "claude-code/.claude/settings.json",
    "claude-code/CLAUDE.md",
    "claude-code/plugins/greeter/.claude-plugin/plugin.json",
    "claude-code/plugins/greeter/.mcp.json",
    "claude-code/plugins/greeter/skills/greet/SKILL.md",
    "claude-code/plugins/greeter/skills/greet/greeting.txt",
    "claude-code/plugins/reviewer-kit/.claude-plugin/plugin.json",
    "claude-code/plugins/reviewer-kit/agents/code-reviewer.md",
    "claude-code/plugins/reviewer-kit/skills/review-checklist/SKILL.md",
    "codex/.agents/plugins/marketplace.json",
    "codex/AGENTS.md",
    "codex/plugins/greeter/.codex-plugin/plugin.json",
    "codex/plugins/greeter/skills/greet/SKILL.md",
    "codex/plugins/greeter/skills/greet/greeting.txt",
    "codex/plugins/reviewer-kit/.codex-plugin/plugin.json",
    "codex/plugins/reviewer-kit/roles/code-reviewer.md",
    "codex/plugins/reviewer-kit/skills/review-checklist/SKILL.md",
    "cursor/.cursor-plugin/marketplace.json",
    "cursor/plugins/greeter/.cursor-plugin/plugin.json",
    "cursor/plugins/greeter/rules/greet.mdc",
    "cursor/plugins/reviewer-kit/.cursor-plugin/plugin.json",
    "cursor/plugins/reviewer-kit/agents/code-reviewer.md",
    "cursor/plugins/reviewer-kit/rules/review-checklist.mdc",
    "opencode/plugins/greeter/index.ts",
    "opencode/plugins/reviewer-kit/index.ts",
];

const INSTALL_CLAUDE_MARKETPLACE_GOLDEN: &str = r#"{
  "name": "weaft-examples",
  "owner": {
    "name": "weaft"
  },
  "plugins": [
    {
      "description": "Greets the user in a configurable tone.",
      "name": "greeter",
      "source": "./plugins/greeter",
      "version": "1.0.0"
    },
    {
      "description": "Review helpers for pull requests.",
      "name": "reviewer-kit",
      "source": "./plugins/reviewer-kit",
      "version": "0.2.0"
    }
  ]
}"#;

const INSTALL_CURSOR_REVIEWER_GOLDEN: &str = r#"{
  "author": {
    "email": "weaft@example.com",
    "name": "weaft"
  },
  "description": "Review helpers for pull requests.",
  "homepage": "https://example.com/weaft/reviewer-kit",
  "license": "MIT",
  "name": "reviewer-kit",
  "repository": "https://example.com/weaft/reviewer-kit.git",
  "version": "0.2.0"
}"#;

#[test]
fn install_fixture_hand_goldens() {
    let out_dir = temp_out("install-hand");
    weaft()
        .args(["build", "--manifest-path"])
        .arg(install_fixture())
        .arg("--out")
        .arg(&out_dir)
        .assert()
        .success();

    let files = tree(&out_dir);
    let actual_paths: Vec<&str> = files.keys().map(String::as_str).collect();
    assert_eq!(actual_paths, INSTALL_FIXTURE_PATHS);
    assert_eq!(
        files["codex/plugins/reviewer-kit/roles/code-reviewer.md"],
        b"Review the diff with high strictness. Report each finding with its file and line.\n"
    );

    let claude_market =
        fs::read_to_string(out_dir.join("claude-code/.claude-plugin/marketplace.json")).unwrap();
    assert_eq!(claude_market, INSTALL_CLAUDE_MARKETPLACE_GOLDEN);

    let cursor_manifest =
        fs::read_to_string(out_dir.join("cursor/plugins/reviewer-kit/.cursor-plugin/plugin.json"))
            .unwrap();
    assert_eq!(cursor_manifest, INSTALL_CURSOR_REVIEWER_GOLDEN);

    for path in [
        "claude-code/CLAUDE.md",
        "codex/AGENTS.md",
        "agents-md/AGENTS.md",
    ] {
        let text = fs::read_to_string(out_dir.join(path)).unwrap();
        assert!(
            text.contains("<!-- weaft:plugin reviewer-kit -->"),
            "{path} missing reviewer-kit fence:\n{text}"
        );
    }
    let agents_md = fs::read_to_string(out_dir.join("agents-md/AGENTS.md")).unwrap();
    let greeter_pos = agents_md
        .find("<!-- weaft:plugin greeter -->")
        .expect("greeter fence");
    let reviewer_pos = agents_md
        .find("<!-- weaft:plugin reviewer-kit -->")
        .expect("reviewer-kit fence");
    assert!(
        greeter_pos < reviewer_pos,
        "greeter group must precede reviewer-kit in agents-md/AGENTS.md"
    );

    drop(fs::remove_dir_all(&out_dir));
}

#[test]
fn install_fixture_build_warnings() {
    let out_dir = temp_out("install-build-warns");
    let out = weaft()
        .args(["build", "--manifest-path"])
        .arg(install_fixture())
        .arg("--out")
        .arg(&out_dir)
        .output()
        .unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "build failed:\n{stderr}");
    assert!(!stderr.contains("error["), "unexpected error:\n{stderr}");

    let mut actual: Vec<&str> = stderr
        .lines()
        .filter(|l| l.starts_with("warning["))
        .collect();
    actual.sort_unstable();

    let mut expected = vec![
        "warning[WLP001 outside-package]: settings `settings` from weaft.yaml is written outside every `claude-code` package, at `.claude/settings.json` (settings)",
        "warning[WLP001 outside-package]: [reviewer-kit] instruction `review-rules` of plugin `reviewer-kit` is written outside its `claude-code` package, at `CLAUDE.md` (review-rules)",
        "warning[WLP001 outside-package]: [reviewer-kit] instruction `review-rules` of plugin `reviewer-kit` is written outside its `codex` package, at `AGENTS.md` (review-rules)",
        "warning[WLC001 dropped]: [reviewer-kit] instruction `review-rules` skipped: host `cursor` cannot represent its kind (review-rules)",
        "warning[WLC001 dropped]: [reviewer-kit] instruction `review-rules` skipped: host `opencode` cannot represent its kind (review-rules)",
        "warning[WLC001 dropped]: settings `settings` skipped: host `cursor` cannot represent its kind (settings)",
        "warning[WLC001 dropped]: settings `settings` skipped: host `codex` cannot represent its kind (settings)",
        "warning[WLC001 dropped]: settings `settings` skipped: host `agents-md` cannot represent its kind (settings)",
        "warning[WLC001 dropped]: settings `settings` skipped: host `opencode` cannot represent its kind (settings)",
        "warning[WLC001 dropped]: [greeter] mcp_server `mcp` skipped: host `cursor` cannot represent its kind (mcp)",
        "warning[WLC001 dropped]: [greeter] mcp_server `mcp` skipped: host `codex` cannot represent its kind (mcp)",
        "warning[WLC001 dropped]: [greeter] mcp_server `mcp` skipped: host `agents-md` cannot represent its kind (mcp)",
        "warning[WLC001 dropped]: [greeter] mcp_server `mcp` skipped: host `opencode` cannot represent its kind (mcp)",
        "warning[WLC001 dropped]: [reviewer-kit] subagent `code-reviewer` skipped: host `agents-md` cannot represent its kind (code-reviewer)",
        "warning[WLP014 inline-assets]: [greeter] skill `greet` of plugin `greeter` is inlined into the `opencode` code plugin, which carries no assets; its `assets/` files are not shipped (greet)",
    ];
    expected.sort_unstable();
    assert_eq!(actual, expected);
    drop(fs::remove_dir_all(&out_dir));
}

#[test]
fn install_fixture_lint_warnings() {
    let out = weaft()
        .args(["lint", "--manifest-path"])
        .arg(install_fixture())
        .output()
        .unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "lint failed:\n{stderr}");
    assert!(!stderr.contains("error["), "unexpected error:\n{stderr}");

    let mut actual: Vec<&str> = stderr
        .lines()
        .filter(|l| l.starts_with("warning["))
        .collect();
    actual.sort_unstable();

    let mut expected = vec![
        "warning[WLP001 outside-package]: settings `settings` from weaft.yaml is written outside every `claude-code` package, at `.claude/settings.json` (settings)",
        "warning[WLP001 outside-package]: [reviewer-kit] instruction `review-rules` of plugin `reviewer-kit` is written outside its `claude-code` package, at `CLAUDE.md` (review-rules)",
        "warning[WLP001 outside-package]: [reviewer-kit] instruction `review-rules` of plugin `reviewer-kit` is written outside its `codex` package, at `AGENTS.md` (review-rules)",
        "warning[WLC001 dropped]: [reviewer-kit] instruction `review-rules` targets `cursor`, which cannot represent its kind; it will be skipped (review-rules)",
        "warning[WLC001 dropped]: [reviewer-kit] instruction `review-rules` targets `opencode`, which cannot represent its kind; it will be skipped (review-rules)",
        "warning[WLC001 dropped]: settings `settings` targets `cursor`, which cannot represent its kind; it will be skipped (settings)",
        "warning[WLC001 dropped]: settings `settings` targets `codex`, which cannot represent its kind; it will be skipped (settings)",
        "warning[WLC001 dropped]: settings `settings` targets `agents-md`, which cannot represent its kind; it will be skipped (settings)",
        "warning[WLC001 dropped]: settings `settings` targets `opencode`, which cannot represent its kind; it will be skipped (settings)",
        "warning[WLC001 dropped]: [greeter] mcp_server `mcp` targets `cursor`, which cannot represent its kind; it will be skipped (mcp)",
        "warning[WLC001 dropped]: [greeter] mcp_server `mcp` targets `codex`, which cannot represent its kind; it will be skipped (mcp)",
        "warning[WLC001 dropped]: [greeter] mcp_server `mcp` targets `agents-md`, which cannot represent its kind; it will be skipped (mcp)",
        "warning[WLC001 dropped]: [greeter] mcp_server `mcp` targets `opencode`, which cannot represent its kind; it will be skipped (mcp)",
        "warning[WLC001 dropped]: [reviewer-kit] subagent `code-reviewer` targets `agents-md`, which cannot represent its kind; it will be skipped (code-reviewer)",
        "warning[WLP014 inline-assets]: [greeter] skill `greet` of plugin `greeter` is inlined into the `opencode` code plugin, which carries no assets; its `assets/` files are not shipped (greet)",
        "warning[WLC003 field-not-represented]: [reviewer-kit] weaft does not emit the authored `tools` field for `cursor` (code-reviewer)",
        "warning[WLC003 field-not-represented]: [reviewer-kit] weaft does not emit the authored `tools` field for `codex` (code-reviewer)",
        "warning[WLC003 field-not-represented]: [reviewer-kit] weaft does not emit the authored `model` field for `codex` (code-reviewer)",
        "warning[WLC003 field-not-represented]: [reviewer-kit] weaft does not emit the authored `description` field for `codex` (code-reviewer)",
        "warning[WLC003 field-not-represented]: [reviewer-kit] weaft does not emit the authored `tools` field for `opencode` (code-reviewer)",
    ];
    expected.sort_unstable();
    assert_eq!(actual, expected);
}

#[test]
fn install_fixture_dist_golden() {
    use std::fmt::Write as _;

    let out_dir = temp_out("install-snap");
    weaft()
        .args(["build", "--manifest-path"])
        .arg(install_fixture())
        .arg("--out")
        .arg(&out_dir)
        .assert()
        .success();

    let files = tree(&out_dir);
    let mut rendered = String::new();
    rendered.push_str("# files\n");
    for path in files.keys() {
        let _ = writeln!(rendered, "{path}");
    }
    for (path, bytes) in &files {
        let _ = writeln!(rendered, "\n=== {path} ===");
        if Path::new(path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
        {
            let _ = writeln!(rendered, "<asset: {} bytes>", bytes.len());
        } else {
            let text = std::str::from_utf8(bytes).expect("text file");
            rendered.push_str(text);
            if !text.ends_with('\n') {
                rendered.push_str("\n<no trailing newline>\n");
            }
        }
    }
    insta::assert_snapshot!("install_fixture_dist", rendered);
    drop(fs::remove_dir_all(&out_dir));
}

#[test]
fn collection_build_sourcemap_maps_plugins_and_generated_files() {
    use weaft_hosts::sourcemap::{SourceMap, SourceMapFile, fnv1a64_hex, sidecar_path};
    fn find_entry<'a>(map: &'a SourceMap, path: &str) -> &'a SourceMapFile {
        map.files
            .iter()
            .find(|f| f.path == path)
            .unwrap_or_else(|| panic!("missing `{path}` in sourcemap"))
    }

    let out_dir = temp_out("install-sourcemap");
    weaft()
        .args(["build", "--sourcemap", "--manifest-path"])
        .arg(install_fixture())
        .arg("--out")
        .arg(&out_dir)
        .assert()
        .success();

    let claude_json = fs::read_to_string(sidecar_path(&out_dir, "claude-code")).unwrap();
    let claude_map = SourceMap::from_json(&claude_json).unwrap();

    for generated in [
        ".claude-plugin/marketplace.json",
        "plugins/greeter/.claude-plugin/plugin.json",
        "plugins/reviewer-kit/.claude-plugin/plugin.json",
    ] {
        let entry = claude_map
            .files
            .iter()
            .find(|f| f.path == generated)
            .unwrap_or_else(|| panic!("missing `{generated}` in claude sourcemap"));
        assert!(
            entry.sources.is_empty(),
            "generated `{generated}` must have sources: []; got: {:?}",
            entry.sources
        );
        let bytes = fs::read(out_dir.join("claude-code").join(generated)).unwrap();
        assert_eq!(entry.fnv1a64, fnv1a64_hex(&bytes));
    }

    let greet = find_entry(&claude_map, "plugins/greeter/skills/greet/SKILL.md");
    assert_eq!(greet.sources.len(), 1);
    assert_eq!(greet.sources[0].artifact, "greet");
    assert_eq!(
        greet.sources[0].source_path,
        "plugins/greeter/skills/greet/SKILL.md"
    );
    let reviewer = find_entry(&claude_map, "plugins/reviewer-kit/agents/code-reviewer.md");
    assert_eq!(reviewer.sources.len(), 1);
    assert_eq!(
        reviewer.sources[0].source_path,
        "plugins/reviewer-kit/agents/code-reviewer.md"
    );

    let opencode_map =
        SourceMap::from_json(&fs::read_to_string(sidecar_path(&out_dir, "opencode")).unwrap())
            .unwrap();
    for generated in ["plugins/greeter/index.ts", "plugins/reviewer-kit/index.ts"] {
        let entry = find_entry(&opencode_map, generated);
        let bytes = fs::read(out_dir.join("opencode").join(generated)).unwrap();
        assert_eq!(entry.fnv1a64, fnv1a64_hex(&bytes));
    }
    drop(fs::remove_dir_all(&out_dir));
}

struct ErrorChannelCase {
    tag: &'static str,
    plugin_yaml: Option<&'static str>,
    drop_marketplace: bool,
    rule_prefix: &'static str,
    error_hosts: &'static [&'static str],
    expect_alpha_named: bool,
    withheld: &'static [&'static str],
    written: &'static [&'static str],
    expect_claude_asset: bool,
}

const ERROR_CHANNEL_CASES: &[ErrorChannelCase] = &[
    ErrorChannelCase {
        tag: "err-bad-version",
        plugin_yaml: Some("description: Plugin alpha.\nversion: 1.0\nauthor:\n  name: t\n"),
        drop_marketplace: false,
        rule_prefix: "error[WLP006 manifest-value]:",
        error_hosts: &["claude-code", "codex"],
        expect_alpha_named: true,
        withheld: &["claude-code", "codex"],
        written: &["agents-md"],
        expect_claude_asset: false,
    },
    ErrorChannelCase {
        tag: "err-bad-url",
        plugin_yaml: Some(
            "description: Plugin alpha.\nversion: 1.0.0\nauthor:\n  name: t\n\
             homepage: example.com\n",
        ),
        drop_marketplace: false,
        rule_prefix: "error[WLP006 manifest-value]:",
        error_hosts: &["claude-code", "codex"],
        expect_alpha_named: true,
        withheld: &["claude-code", "codex"],
        written: &["agents-md"],
        expect_claude_asset: false,
    },
    ErrorChannelCase {
        tag: "err-missing-codex-field",
        plugin_yaml: Some("version: 1.0.0\nauthor:\n  name: t\n"),
        drop_marketplace: false,
        rule_prefix: "error[WLP005 manifest-field]:",
        error_hosts: &["codex"],
        expect_alpha_named: true,
        withheld: &["codex"],
        written: &["claude-code", "agents-md"],
        expect_claude_asset: true,
    },
    ErrorChannelCase {
        tag: "err-missing-marketplace",
        plugin_yaml: None,
        drop_marketplace: true,
        rule_prefix: "error[WLP007 marketplace]:",
        error_hosts: &["claude-code", "codex"],
        expect_alpha_named: false,
        withheld: &["claude-code", "codex"],
        written: &["agents-md"],
        expect_claude_asset: false,
    },
];

#[test]
fn metadata_errors_block_host_in_every_command() {
    for case in ERROR_CHANNEL_CASES {
        assert_error_channel_case(case);
    }
}

fn assert_error_channel_case(case: &ErrorChannelCase) {
    let mut fx = Fixture::new(case.tag, &["claude-code", "codex", "agents-md"])
        .skill("alpha", "s", "S.\n")
        .asset("alpha", "note.txt", "note\n");
    if case.drop_marketplace {
        fx = fx.without_marketplace();
    }
    if let Some(yaml) = case.plugin_yaml {
        fx = fx.plugin_yaml("alpha", yaml);
    }

    assert_error_channel_build(&fx, case);

    let lint = fx.cmd("lint").output().unwrap();
    let lint_stderr = String::from_utf8(lint.stderr).unwrap();
    assert_eq!(
        lint.status.code(),
        Some(1),
        "{}: lint:\n{lint_stderr}",
        case.tag
    );
    assert!(
        lint_stderr.lines().any(|l| l.starts_with(case.rule_prefix)),
        "{}: lint missing `{}`:\n{lint_stderr}",
        case.tag,
        case.rule_prefix
    );

    let preview = fx
        .cmd("preview")
        .args(["--target", "codex"])
        .output()
        .unwrap();
    let preview_stderr = String::from_utf8(preview.stderr).unwrap();
    let preview_stdout = String::from_utf8(preview.stdout).unwrap();
    assert_eq!(
        preview.status.code(),
        Some(1),
        "{}: preview:\n{preview_stderr}",
        case.tag
    );
    assert!(
        preview_stderr
            .lines()
            .any(|l| l.starts_with(case.rule_prefix)),
        "{}: preview missing `{}`:\n{preview_stderr}",
        case.tag,
        case.rule_prefix
    );
    assert!(
        preview_stdout.is_empty(),
        "{}: preview stdout must be empty on withheld host; got:\n{preview_stdout}",
        case.tag
    );
}

fn assert_error_channel_build(fx: &Fixture, case: &ErrorChannelCase) {
    let build = fx.cmd("build").output().unwrap();
    let build_stderr = String::from_utf8(build.stderr).unwrap();
    assert_eq!(
        build.status.code(),
        Some(1),
        "{}: build must exit 1:\n{build_stderr}",
        case.tag
    );
    let matching_lines: Vec<&str> = build_stderr
        .lines()
        .filter(|l| l.starts_with(case.rule_prefix))
        .collect();
    for host in case.error_hosts {
        assert_eq!(
            matching_lines
                .iter()
                .filter(|l| l.contains(host) && (!case.expect_alpha_named || l.contains("alpha")))
                .count(),
            1,
            "{}: expected one `{}` line for `{host}`; got:\n{build_stderr}",
            case.tag,
            case.rule_prefix
        );
    }
    for host in case.withheld {
        assert!(
            !fx.out().join(host).exists(),
            "{}: withheld host `{host}` must not exist",
            case.tag
        );
    }
    for host in case.written {
        assert!(
            fx.out().join(host).is_dir(),
            "{}: clean host `{host}` must still be written",
            case.tag
        );
    }
    if case.expect_claude_asset {
        assert!(
            fx.out()
                .join("claude-code/plugins/alpha/skills/s/note.txt")
                .is_file(),
            "{}: claude-code asset must be written",
            case.tag
        );
    }
}

#[test]
fn non_kebab_plugin_fails_every_command() {
    for (tag, name) in [
        ("bad-name-under", "my_tools"),
        ("bad-name-dot", "my.tools"),
        ("bad-name-claude", "claude-tools"),
    ] {
        let fx = Fixture::new(tag, &["claude-code"]).file(
            &format!("plugins/{name}/skills/s.md"),
            "---\nname: s\ndescription: Skill s.\n---\nBody.\n",
        );
        for sub in ["build", "lint", "preview"] {
            fx.cmd(sub)
                .assert()
                .code(1)
                .stderr(predicate::str::contains("weaft::plugin::name"));
        }
        assert!(!fx.out().exists(), "{name}: build must not create out dir");
    }
}

#[test]
fn same_stem_skill_forms_fail_collection_build() {
    let fx = Fixture::new("dup-stem", &["claude-code"])
        .file(
            "plugins/alpha/skills/x.md",
            "---\nname: x\ndescription: Flat skill x.\n---\nFlat.\n",
        )
        .skill("alpha", "x", "Dir.\n");

    let build = fx.cmd("build").output().unwrap();
    let build_stderr = String::from_utf8(build.stderr).unwrap();
    assert_eq!(build.status.code(), Some(1), "build:\n{build_stderr}");
    assert!(
        build_stderr.lines().any(|l| {
            l.starts_with("error[WLP015 duplicate]:")
                && l.contains("skills/x.md")
                && l.contains("skills/x/SKILL.md")
        }),
        "build missing WLP015 duplicate for skills/x.md and skills/x/SKILL.md:\n{build_stderr}"
    );
    assert!(!fx.out().exists(), "build must not create out dir");

    let lint = fx.cmd("lint").output().unwrap();
    let lint_stderr = String::from_utf8(lint.stderr).unwrap();
    assert_eq!(lint.status.code(), Some(1), "lint:\n{lint_stderr}");
    let dup_lines: Vec<&str> = lint_stderr
        .lines()
        .filter(|l| l.starts_with("error[WLP015 duplicate]:"))
        .collect();
    assert_eq!(dup_lines.len(), 1, "lint:\n{lint_stderr}");
    assert!(
        !lint_stderr.contains("WLX002") && !lint_stderr.contains("duplicate-skill"),
        "collection must not emit duplicate-skill:\n{lint_stderr}"
    );

    let preview = fx.cmd("preview").output().unwrap();
    let preview_stderr = String::from_utf8(preview.stderr).unwrap();
    assert_eq!(preview.status.code(), Some(1), "preview:\n{preview_stderr}");
    assert!(preview.stdout.is_empty(), "preview stdout must be empty");
}

#[test]
fn same_name_distinct_files_fail_collection_build() {
    let fx = Fixture::new("dup-name", &["claude-code"])
        .file(
            "plugins/alpha/skills/a.md",
            "---\nname: x\ndescription: Skill a.\n---\nA.\n",
        )
        .skill("alpha", "x", "X.\n");

    let build = fx.cmd("build").output().unwrap();
    let build_stderr = String::from_utf8(build.stderr).unwrap();
    assert_eq!(build.status.code(), Some(1), "build:\n{build_stderr}");
    assert!(
        build_stderr.lines().any(|l| {
            l.starts_with("error[WLP015 duplicate]:") && l.contains("declares skill `x` twice")
        }),
        "build missing WLP015 duplicate:\n{build_stderr}"
    );
    assert!(!fx.out().exists(), "build must not create out dir");

    for sub in ["preview", "lint"] {
        let res = fx.cmd(sub).output().unwrap();
        let stderr = String::from_utf8(res.stderr).unwrap();
        assert_eq!(res.status.code(), Some(1), "{sub}:\n{stderr}");
        assert!(
            stderr.lines().any(|l| {
                l.starts_with("error[WLP015 duplicate]:") && l.contains("declares skill `x` twice")
            }),
            "{sub} missing WLP015 duplicate:\n{stderr}"
        );
    }
}

#[test]
fn lint_config_applies_to_dry_run_index_skipped() {
    let fx = Fixture::new("lint-cfg-wlp013", &["claude-code"])
        .manifest_extra("lint:\n  rules:\n    WLP013: off\n")
        .skill("alpha", "a", "A.\n")
        .skill("beta", "b", "B.\n");

    let out = fx.cmd("lint").args(["--plugin", "alpha"]).output().unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "lint failed:\n{stderr}");
    assert!(
        !stderr.contains("WLP013"),
        "lint.rules WLP013: off must silence index-skipped:\n{stderr}"
    );
}

fn clash_fixture(tag: &str) -> Fixture {
    Fixture::new(tag, &["claude-code", "cursor", "codex"])
        .skill("alpha", "shared", "S.\n")
        .agent("alpha", "reviewer", "Alpha role.\n")
        .skill("beta", "shared", "S.\n")
        .agent("beta", "reviewer", "Beta role.\n")
}

#[test]
fn clash_on_cursor() {
    let fx = clash_fixture("clash-cursor");

    let build = fx
        .cmd("build")
        .args(["--target", "cursor"])
        .output()
        .unwrap();
    let build_stderr = String::from_utf8(build.stderr).unwrap();
    assert_eq!(build.status.code(), Some(1), "build:\n{build_stderr}");
    let clash_lines: Vec<&str> = build_stderr
        .lines()
        .filter(|l| l.starts_with("error[WLP002 clash]:"))
        .collect();
    assert!(
        clash_lines.iter().any(|l| {
            l.contains("skill `shared`")
                && l.contains("alpha")
                && l.contains("beta")
                && l.contains("cursor")
        }),
        "missing cursor skill clash:\n{build_stderr}"
    );
    assert!(
        clash_lines.iter().any(|l| {
            l.contains("subagent `reviewer`")
                && l.contains("alpha")
                && l.contains("beta")
                && l.contains("cursor")
        }),
        "missing cursor subagent clash:\n{build_stderr}"
    );
    assert!(
        !fx.out().join("cursor").exists(),
        "withheld cursor dir must not exist"
    );

    let lint = fx.cmd("lint").output().unwrap();
    let lint_stderr = String::from_utf8(lint.stderr).unwrap();
    assert_eq!(lint.status.code(), Some(1), "lint:\n{lint_stderr}");
    assert!(
        lint_stderr
            .lines()
            .any(|l| l.starts_with("error[WLP002 clash]:") && l.contains("cursor")),
        "lint missing cursor clash:\n{lint_stderr}"
    );

    let preview = fx
        .cmd("preview")
        .args(["--target", "cursor"])
        .output()
        .unwrap();
    let preview_stderr = String::from_utf8(preview.stderr).unwrap();
    assert_eq!(preview.status.code(), Some(1), "preview:\n{preview_stderr}");
    assert!(
        preview.stdout.is_empty(),
        "preview stdout must be empty on withheld host"
    );
}

#[test]
fn same_names_clean_in_separate_codex_packages() {
    let fx = clash_fixture("clash-codex");
    fx.cmd("build")
        .args(["--target", "codex"])
        .assert()
        .success();
    for (plugin, prompt) in [("alpha", "Alpha role.\n"), ("beta", "Beta role.\n")] {
        assert_eq!(
            fs::read_to_string(
                fx.out()
                    .join(format!("codex/plugins/{plugin}/roles/reviewer.md"))
            )
            .unwrap(),
            prompt
        );
    }
    assert!(!fx.out().join("codex/.codex/agents/reviewer.toml").exists());
}

#[test]
fn same_names_clean_on_claude() {
    let fx = clash_fixture("clash-claude");

    let build = fx
        .cmd("build")
        .args(["--target", "claude-code"])
        .output()
        .unwrap();
    let stderr = String::from_utf8(build.stderr).unwrap();
    assert!(build.status.success(), "claude build failed:\n{stderr}");
    assert!(
        fx.out()
            .join("claude-code/plugins/alpha/skills/shared/SKILL.md")
            .is_file()
    );
    assert!(
        fx.out()
            .join("claude-code/plugins/beta/skills/shared/SKILL.md")
            .is_file()
    );
}

#[test]
fn full_build_writes_only_clean_hosts() {
    let fx = clash_fixture("clash-full");
    let prior = fx.out().join("cursor/prior.txt");
    fs::create_dir_all(prior.parent().unwrap()).unwrap();
    fs::write(&prior, "prior cursor build").unwrap();

    fx.cmd("build").assert().code(1).stderr(
        predicate::str::contains("error[WLP002 clash]:").and(predicate::str::contains("`cursor`")),
    );
    assert!(fx.out().join("claude-code").is_dir());
    assert_eq!(
        tree(&fx.out().join("cursor")),
        BTreeMap::from([("prior.txt".to_owned(), b"prior cursor build".to_vec())])
    );
    assert!(
        fx.out()
            .join("codex/plugins/beta/roles/reviewer.md")
            .is_file()
    );
}

#[test]
fn filtered_commands_keep_full_clash_inventory() {
    let selected_role = "plugins/alpha/roles/local.md";
    let fx = Fixture::new("clash-filtered", &["codex"])
        .agent("alpha", "local", "Local role.\n")
        .skill("alpha", "entry", "Selected prompt.\n")
        .plugin_yaml(
            "excluded",
            "description: Excluded.\nversion: 1.0.0\ndependencies: [beta, gamma]\n",
        )
        .skill("excluded", "entry", "{{ must_not_render }}\n")
        .agent("beta", "reviewer", "{{ must_not_render }}\n")
        .agent("gamma", "reviewer", "{{ must_not_render }}\n");

    for sub in ["build", "preview", "lint"] {
        let run = fx.cmd(sub).args(["--plugin", "alpha"]).output().unwrap();
        let stderr = String::from_utf8(run.stderr).unwrap();
        assert!(!stderr.contains("WLP015"), "{sub}: {stderr}");
        assert!(!stderr.contains("must_not_render"), "{sub}: {stderr}");
        assert!(run.status.success(), "{sub}: {stderr}");
        if sub == "preview" {
            let preview = String::from_utf8(run.stdout).unwrap();
            assert!(preview.contains(selected_role), "{preview}");
            for path in [
                "plugins/excluded/",
                "plugins/beta/",
                "plugins/gamma/",
                "marketplace.json",
            ] {
                assert!(!preview.contains(path), "{preview}");
            }
        }
        if sub == "lint" {
            assert!(
                stderr.lines().any(|line| {
                    line.starts_with("warning[WLC003 field-not-represented]: [alpha] ")
                        && line.contains("authored `description` field for `codex` (local")
                }),
                "{stderr}"
            );
        }
    }

    let codex = fx.out().join("codex");
    assert_eq!(
        fs::read_to_string(codex.join(selected_role)).unwrap(),
        "Local role.\n"
    );
    for path in [
        "plugins/excluded",
        "plugins/beta",
        "plugins/gamma",
        ".agents/plugins/marketplace.json",
    ] {
        assert!(!codex.join(path).exists(), "unexpected {path}");
    }
}

#[test]
fn asset_shadowing_emitted_file_blocks_host() {
    let fx = Fixture::new("asset-shadow", &["claude-code", "agents-md"])
        .skill("alpha", "s", "S.\n")
        .asset("alpha", "SKILL.md", "shadow\n");

    let build = fx.cmd("build").output().unwrap();
    let stderr = String::from_utf8(build.stderr).unwrap();
    assert_eq!(build.status.code(), Some(1), "build:\n{stderr}");
    assert!(
        stderr.lines().any(|l| {
            l.starts_with("error[WLP015 duplicate]:")
                && l.contains("plugins/alpha/skills/s/SKILL.md")
                && l.contains("claude-code")
        }),
        "missing asset shadowing duplicate:\n{stderr}"
    );
    assert!(!fx.out().join("claude-code").exists());
    assert!(fx.out().join("agents-md/AGENTS.md").is_file());
}

#[test]
fn asset_under_emitted_file_blocks_host() {
    let fx = Fixture::new("asset-under", &["claude-code", "agents-md"])
        .skill("alpha", "s", "S.\n")
        .asset("alpha", "SKILL.md/note.txt", "nested\n");

    let build = fx.cmd("build").output().unwrap();
    let stderr = String::from_utf8(build.stderr).unwrap();
    assert_eq!(build.status.code(), Some(1), "build:\n{stderr}");
    assert!(
        stderr.lines().any(|l| {
            l.starts_with("error[WLP015 duplicate]:")
                && l.contains("plugins/alpha/skills/s/SKILL.md")
                && l.contains("claude-code")
        }),
        "missing file/dir duplicate:\n{stderr}"
    );
    assert!(!fx.out().join("claude-code").exists());
    assert!(fx.out().join("agents-md/AGENTS.md").is_file());
}

#[test]
fn help_shows_plugin_flag() {
    for sub in ["build", "preview", "tokens", "lint"] {
        Command::cargo_bin("weaft")
            .unwrap()
            .args([sub, "--help"])
            .assert()
            .success()
            .stdout(predicate::str::contains("--plugin <NAME>"));
    }
}

/// Parse-time warnings (`skipped_dir`) reach every command's stderr.
#[test]
fn parse_warnings_reach_every_command() {
    let root = std::env::temp_dir().join(format!("weaft-gate-warn-{}", std::process::id()));
    drop(fs::remove_dir_all(&root));
    fs::create_dir_all(root.join("plugins/notes")).unwrap();
    fs::create_dir_all(root.join("plugins/a/skills")).unwrap();
    fs::write(
        root.join("weaft.yaml"),
        "name: gate\nversion: 0.1.0\nplugins_dir: plugins\ntargets:\n  supported: [claude-code]\n",
    )
    .unwrap();
    let out = root.with_extension("dist");
    for sub in ["build", "preview", "tokens", "lint"] {
        let mut cmd = Command::cargo_bin("weaft").unwrap();
        cmd.args([sub, "--manifest-path"]).arg(&root);
        if sub == "build" {
            cmd.arg("--out").arg(&out);
        }
        cmd.assert().success().stderr(predicate::str::contains(
            "warning[WLP009 skipped-dir]: `plugins/notes` is not a plugin \
             (no kind folder or plugin.yaml); skipped",
        ));
    }
    drop(fs::remove_dir_all(&root));
    drop(fs::remove_dir_all(&out));
}

#[test]
fn targets_prints_plugin_scope_column() {
    let output = Command::cargo_bin("weaft")
        .unwrap()
        .arg("targets")
        .output()
        .expect("run `weaft targets`");
    assert!(output.status.success(), "`weaft targets` failed");

    let stdout = String::from_utf8(output.stdout).expect("valid utf-8 stdout");
    let mut lines = stdout.lines();
    let _heading = lines
        .find(|l| l.starts_with("plugin-scope disposition"))
        .unwrap_or_else(|| panic!("missing plugin-scope table heading:\n{stdout}"));
    let header_line = lines
        .next()
        .unwrap_or_else(|| panic!("missing plugin-scope table header:\n{stdout}"));
    let headers: Vec<&str> = header_line.split_whitespace().collect();
    let opencode_col = headers
        .iter()
        .position(|&col| col == "opencode")
        .unwrap_or_else(|| {
            panic!("missing `opencode` column in header `{header_line}`:\n{stdout}")
        });

    let mut skill_cell = None;
    let mut subagent_cell = None;
    for row in lines {
        if row.trim().is_empty() {
            break;
        }
        let cols: Vec<&str> = row.split_whitespace().collect();
        if cols.len() <= opencode_col {
            continue;
        }
        match cols[0] {
            "skill" => skill_cell = Some(cols[opencode_col]),
            "subagent" => subagent_cell = Some(cols[opencode_col]),
            _ => {},
        }
    }

    assert_eq!(
        skill_cell,
        Some("inline"),
        "expected opencode skill cell to be `inline`:\n{stdout}"
    );
    assert_eq!(
        subagent_cell,
        Some("inline"),
        "expected opencode subagent cell to be `inline`:\n{stdout}"
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "checks the same warning across CLI surfaces and lint settings"
)]
fn readme_and_icon_placement_advisories_are_grouped_and_can_be_muted_only_in_lint() {
    let fixture = Fixture::new("package-root-advisories", &["cursor", "opencode", "codex"])
        .skill("alpha", "s", "Review changes.\n")
        .file("plugins/alpha/README.md", "# Raw {{ never_rendered }}\n")
        .file("plugins/alpha/icon.jpg", "test image")
        .file("plugins/alpha/docs/x.md", "Private notes.\n");

    let check = |log: &str, host: &str| {
        let lines: Vec<_> = log
            .lines()
            .filter(|line| {
                line.contains("plugin-files-skipped")
                    && line.contains(host)
                    && line.contains("alpha")
            })
            .collect();
        assert_eq!(lines.len(), 1, "{host}: {log}");
        let line = lines[0];
        assert!(
            line.starts_with("warning[") && line.contains("icon.jpg"),
            "{line}"
        );
        if host == "codex" {
            assert!(!line.contains("README.md"), "{line}");
        } else {
            assert!(
                line.find("README.md").unwrap() < line.find("icon.jpg").unwrap(),
                "{line}"
            );
        }
    };
    let first = fixture.cmd("lint").arg("--strict").assert().success();
    let log = String::from_utf8_lossy(&first.get_output().stderr);
    for host in ["cursor", "opencode", "codex"] {
        check(&log, host);
    }
    let rule = log
        .lines()
        .find_map(|line| {
            if line.contains("plugin-files-skipped") {
                line.strip_prefix("warning[")?.split_whitespace().next()
            } else {
                None
            }
        })
        .expect("registered plugin-files-skipped rule");
    let fixture = fixture.manifest_extra(&format!("lint:\n  rules:\n    {rule}: off\n"));
    let muted = fixture.cmd("lint").arg("--strict").assert().success();
    let muted = String::from_utf8_lossy(&muted.get_output().stderr);
    assert!(
        !muted.contains("plugin-files-skipped") && muted.contains("plugin-entry-skipped"),
        "{muted}"
    );

    for host in ["cursor", "opencode", "codex"] {
        for (sub, flags) in [
            ("build", &[][..]),
            ("build", &["--zip"][..]),
            ("preview", &[][..]),
        ] {
            let run = fixture
                .cmd(sub)
                .args(["--target", host])
                .args(flags)
                .assert()
                .success();
            check(&String::from_utf8_lossy(&run.get_output().stderr), host);
        }
        let root = fixture.out().join(host).join("plugins/alpha");
        assert_eq!(root.join("README.md").exists(), host == "codex", "{host}");
        assert!(!root.join("icon.jpg").exists(), "{host}");
    }
}

fn collection_agent(fields: &str) -> String {
    format!("---\nname: alpha\ndescription: Agent alpha.\n{fields}---\nA.\n")
}

#[test]
fn dropped_collection_agent_keeps_its_drop_and_one_scoped_main_agent_finding() {
    let source = ["plugins", "demo", "agents", "alpha.md"]
        .iter()
        .collect::<PathBuf>();
    for value in ["true", "false"] {
        let fx = Fixture::new(
            &format!("main-agent-drop-{value}"),
            &["claude-code", "antigravity"],
        )
        .plugin("demo")
        .file(
            "plugins/demo/agents/alpha.md",
            &collection_agent(&format!("main_agent: {value}\n")),
        );
        let output = fx.cmd("lint").output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{value}: {stderr}");
        assert!(
            stderr
                .lines()
                .any(|line| line.starts_with("warning[WLC001 ")
                    && line.contains("[demo] ")
                    && line.contains("alpha")
                    && line.contains("antigravity")),
            "{stderr}"
        );
        let findings: Vec<_> = stderr
            .lines()
            .filter(|line| {
                (line.contains("[WLC003 ") || line.contains("[WLC005 "))
                    && line.contains("main_agent")
            })
            .collect();
        assert_eq!(findings.len(), 1, "{value}: {stderr}");
        let finding = findings[0];
        assert!(
            finding.starts_with("warning[WLC003 ")
                && finding.contains("[demo] ")
                && finding.contains("alpha")
                && finding.contains("antigravity")
                && finding.contains(source.to_str().unwrap()),
            "{value}: {stderr}"
        );
    }
}

#[test]
fn dropped_collection_agent_reports_no_antigravity_guard_errors() {
    let fx = Fixture::new("antigravity-guard-drop", &["claude-code", "antigravity"])
        .plugin("demo")
        .file(
            "plugins/demo/agents/alpha.md",
            &collection_agent(
                "main_agent: \"true\"\ntools: [Read]\ntargets:\n  antigravity:\n    inherit_mcp: false\n",
            ),
        );
    let lint = fx.cmd("lint").output().unwrap();
    let stderr = String::from_utf8_lossy(&lint.stderr);
    assert!(
        !stderr.contains("WLS015") && !stderr.contains("WLC018"),
        "{stderr}"
    );
    assert!(stderr.contains("WLC001"), "{stderr}");
    fx.cmd("build")
        .args(["--target", "antigravity"])
        .assert()
        .success()
        .stderr(predicate::str::contains("WLC001"))
        .stderr(predicate::str::contains("built 0 file(s)"));
}

#[test]
fn fr4_inline_skill_does_not_validate_or_emit_unread_overrides() {
    let fixture = Fixture::new("fr4-inline-reader", &["opencode"])
        .manifest_extra("parameters:\n  fast: {type: bool, default: true}\n")
        .skill("alpha", "s", "Skill body.\n");
    fixture.cmd("build").assert().success();
    let emitted = fixture.out().join("opencode/plugins/alpha/index.ts");
    let baseline = fs::read(&emitted).unwrap();
    fixture.write(
        "plugins/alpha/skills/s/SKILL.md",
        "---\nname: s\ndescription: Skill s.\ntargets:\n  opencode:\n    allowed-tools: Read\n    model: direct\n    when:\n      fast: {model: false, allowed_tools: 42}\n---\nSkill body.\n",
    );
    fixture.cmd("build").assert().success();
    assert_eq!(fs::read(emitted).unwrap(), baseline);
    let lint = fixture.cmd("lint").output().unwrap();
    let stderr = String::from_utf8(lint.stderr).unwrap();
    assert!(lint.status.success(), "{stderr}");
    for path in ["model", "when.fast.model", "when.fast.allowed_tools"] {
        assert!(
            stderr.lines().any(|line| line.contains("WLC003")
                && line.contains(&format!("targets.opencode.{path}`"))),
            "{stderr}"
        );
    }
    assert!(
        stderr.contains("unknown field `targets.opencode.allowed-tools`"),
        "{stderr}"
    );
    assert!(
        !stderr.contains("reads `allowed_tools`") && !stderr.contains("WLT002"),
        "{stderr}"
    );
}

#[test]
fn portable_inline_skill_embeds_source_asset_without_publishing_a_path() {
    let fx = Fixture::new("portable-inline", &["opencode"])
        .skill(
            "alpha",
            "triage",
            r#"{% from "weaft/ops.j2" import read_asset, available %}
{% if available("asset","notes.txt") %}Unexpected path{% endif %}
{{ read_asset("notes.txt",fallback="embed") }}"#,
        )
        .file("plugins/alpha/assets/notes.txt", "Inline rubric");
    fx.cmd("preview")
        .assert()
        .success()
        .stdout(predicate::str::contains("Inline rubric"))
        .stdout(predicate::str::contains("Unexpected path").not());
}

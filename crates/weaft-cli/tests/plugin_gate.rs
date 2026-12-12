//! Release gate for plugin packages (ADR-0013 item 13).
//!
//! `plugins_dir:` is a parse error unless weaft is built with the `unstable-plugin-packages`
//! cargo feature. The guard tests run in both modes and fail if any manifest could switch the
//! feature on indirectly, so a default build can never ship package mode.

use std::path::{Path, PathBuf};

const FEATURE: &str = "unstable-plugin-packages";

/// The one line each crate that declares the feature must carry under `[features]`.
const PINNED: &[(&str, &str)] = &[
    ("weaft-core", "unstable-plugin-packages = []"),
    (
        "weaft-targets",
        "unstable-plugin-packages = [\"weaft-core/unstable-plugin-packages\"]",
    ),
    (
        "weaft-cli",
        "unstable-plugin-packages = [\"weaft-core/unstable-plugin-packages\", \"weaft-targets/unstable-plugin-packages\"]",
    ),
];

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Check a manifest's mentions of the feature.
///
/// With `pinned = Some(line)` exactly one line may mention the feature: it must sit under
/// `[features]` and equal `line` byte-for-byte. With `pinned = None` (the virtual root) no line
/// may mention it and there may be no `[features]` table.
fn check_feature_mentions(text: &str, pinned: Option<&str>) -> Result<(), String> {
    let mut section = "";
    let mut mentions = Vec::new();
    for line in text.lines() {
        if has_escape(line) {
            return Err(format!(
                "escaped characters are not allowed in manifests: {line}"
            ));
        }
        let trimmed = line.split('#').next().unwrap_or_default().trim();
        if trimmed.starts_with('[') {
            section = trimmed;
            if pinned.is_none() && trimmed == "[features]" {
                return Err("the virtual root must not have a [features] table".into());
            }
        }
        if line.contains(FEATURE) {
            mentions.push((section, line));
        }
    }
    match (pinned, mentions.as_slice()) {
        (None, []) => Ok(()),
        (None, _) => Err(format!("unexpected mentions of {FEATURE}: {mentions:?}")),
        (Some(want), [(section, line)]) if *section == "[features]" && *line == want => Ok(()),
        (Some(want), _) => Err(format!(
            "expected exactly `{want}` under [features], found {mentions:?}"
        )),
    }
}

/// A TOML `\u`/`\U` escape could spell the feature name without matching the substring scan.
fn has_escape(line: &str) -> bool {
    line.contains("\\u") || line.contains("\\U")
}

/// Every crate manifest outside [`PINNED`] must not mention the feature at all.
fn check_no_mentions(text: &str) -> Result<(), String> {
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| l.contains(FEATURE) || has_escape(l))
        .collect();
    if lines.is_empty() {
        Ok(())
    } else {
        Err(format!("unexpected mentions of {FEATURE}: {lines:?}"))
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()))
}

#[test]
fn guard_feature_mentions_are_pinned() {
    let root = workspace_root();
    check_feature_mentions(&read(&root.join("Cargo.toml")), None).expect("virtual root");

    let mut seen = Vec::new();
    for entry in std::fs::read_dir(root.join("crates")).unwrap() {
        let dir = entry.unwrap().path();
        let manifest = dir.join("Cargo.toml");
        if !manifest.is_file() {
            continue;
        }
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        let text = read(&manifest);
        let result = match PINNED.iter().find(|(crate_name, _)| *crate_name == name) {
            Some((_, line)) => check_feature_mentions(&text, Some(line)),
            None => check_no_mentions(&text),
        };
        result.unwrap_or_else(|e| panic!("{name}: {e}"));
        seen.push(name);
    }
    for (crate_name, _) in PINNED {
        assert!(
            seen.iter().any(|s| s == crate_name),
            "{crate_name} manifest not found"
        );
    }
}

#[test]
fn guard_rejects_indirect_enablement() {
    let core = PINNED[0].1;
    let ok = format!("[package]\nname = \"x\"\n\n[features]\n{core}\n");
    check_feature_mentions(&ok, Some(core)).expect("pinned line alone passes");

    let bad = [
        format!("{ok}default = [\"weaft-core/unstable-plugin-packages\"]\n"),
        format!("{ok}extra = [\n  \"weaft-core/unstable-plugin-packages\",\n]\n"),
        format!(
            "[dependencies]\nweaft-core = {{ path = \"..\", features = [\"unstable-plugin-packages\"] }}\n\n[features]\n{core}\n"
        ),
        "[features]\nunstable-plugin-packages=[]\n".to_owned(),
        format!("[package]\nname = \"x\"\n\n[dev-dependencies]\n{core}\n"),
    ];
    for text in &bad {
        assert!(
            check_feature_mentions(text, Some(core)).is_err(),
            "must reject:\n{text}"
        );
    }
    assert!(check_feature_mentions("[features]\n", None).is_err());
    assert!(check_feature_mentions("[features] # note\n", None).is_err());
    assert!(
        check_feature_mentions(
            "[features]\n\"unstable\\u002dplugin-packages\" = []\n",
            None
        )
        .is_err()
    );
    assert!(check_no_mentions("[features]\nx = [\"unstable\\u002dplugin-packages\"]\n").is_err());
    assert!(check_feature_mentions("[workspace]\n# unstable-plugin-packages\n", None).is_err());
    assert!(check_no_mentions("[features]\nx = [\"unstable-plugin-packages\"]\n").is_err());
}

#[cfg(not(feature = "unstable-plugin-packages"))]
mod default_build {
    use assert_cmd::Command;
    use predicates::prelude::*;
    use std::path::PathBuf;

    fn collection(tag: &str, plugins_dir: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("weaft-gate-{tag}-{}", std::process::id()));
        drop(std::fs::remove_dir_all(&root));
        std::fs::create_dir_all(root.join("plugins/a/skills")).unwrap();
        std::fs::write(
            root.join("weaft.yaml"),
            format!("name: gate\nversion: 0.1.0\n{plugins_dir}\n"),
        )
        .unwrap();
        std::fs::write(
            root.join("plugins/a/skills/x.md"),
            "---\nname: x\ndescription: Skill x.\n---\nBody.\n",
        )
        .unwrap();
        root
    }

    fn assert_rejected(sub: &str, root: &PathBuf) {
        let out = root.with_extension("dist");
        drop(std::fs::remove_dir_all(&out));
        let mut cmd = Command::cargo_bin("weaft").unwrap();
        cmd.args([sub, "--manifest-path"]).arg(root);
        if sub == "build" {
            cmd.arg("--out").arg(&out);
        }
        cmd.assert()
            .code(1)
            .stderr(predicate::str::contains("weaft::plugin::unavailable"))
            .stderr(predicate::str::contains(
                "plugin packages are not yet available",
            ));
        assert!(!out.exists(), "{sub} must not create {}", out.display());
    }

    #[test]
    fn default_build_rejects_plugins_dir_build() {
        let root = collection("build", "plugins_dir: plugins");
        assert_rejected("build", &root);
        drop(std::fs::remove_dir_all(&root));
    }

    #[test]
    fn default_build_rejects_plugins_dir_lint() {
        let root = collection("lint", "plugins_dir: plugins");
        assert_rejected("lint", &root);
        drop(std::fs::remove_dir_all(&root));
    }

    #[test]
    fn default_build_rejects_plugins_dir_preview() {
        let root = collection("preview", "plugins_dir: plugins");
        assert_rejected("preview", &root);
        drop(std::fs::remove_dir_all(&root));
    }

    #[test]
    fn help_hides_plugin_flag() {
        for sub in ["build", "preview", "tokens", "lint"] {
            Command::cargo_bin("weaft")
                .unwrap()
                .args([sub, "--help"])
                .assert()
                .success()
                .stdout(predicate::str::contains("--plugin").not());
        }
        Command::cargo_bin("weaft")
            .unwrap()
            .args(["build", "--plugin", "x"])
            .assert()
            .code(2)
            .stderr(predicate::str::contains("unexpected argument '--plugin'"));
    }

    #[test]
    fn default_build_rejects_null_plugins_dir() {
        let root = collection("null", "plugins_dir:");
        assert_rejected("build", &root);
        drop(std::fs::remove_dir_all(&root));
    }

    #[test]
    fn targets_hides_plugin_scope_column() {
        Command::cargo_bin("weaft")
            .unwrap()
            .arg("targets")
            .assert()
            .success()
            .stdout(predicate::str::contains("plugin-scope").not());
    }

    #[test]
    fn default_build_rejects_plugin_collection_example() {
        let example = super::workspace_root().join("examples/plugin-collection");
        let out =
            std::env::temp_dir().join(format!("weaft-gate-example-dist-{}", std::process::id()));
        drop(std::fs::remove_dir_all(&out));
        for sub in ["build", "lint", "preview", "tokens"] {
            let mut cmd = Command::cargo_bin("weaft").unwrap();
            cmd.args([sub, "--manifest-path"]).arg(&example);
            if sub == "build" {
                cmd.arg("--out").arg(&out);
            }
            cmd.assert()
                .code(1)
                .stderr(predicate::str::contains("weaft::plugin::unavailable"))
                .stderr(predicate::str::contains(
                    "plugin packages are not yet available",
                ));
        }
        assert!(
            !out.exists(),
            "build must not create {} when rejected",
            out.display()
        );
    }
}

#[cfg(feature = "unstable-plugin-packages")]
mod feature_build {
    use assert_cmd::Command;
    use predicates::prelude::*;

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
        drop(std::fs::remove_dir_all(&root));
        std::fs::create_dir_all(root.join("plugins/notes")).unwrap();
        std::fs::create_dir_all(root.join("plugins/a/skills")).unwrap();
        std::fs::write(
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
        drop(std::fs::remove_dir_all(&root));
        drop(std::fs::remove_dir_all(&out));
    }

    #[test]
    fn targets_prints_plugin_scope_column() {
        Command::cargo_bin("weaft")
            .unwrap()
            .arg("targets")
            .assert()
            .success()
            .stdout(predicate::str::contains("plugin-scope"));
    }
}

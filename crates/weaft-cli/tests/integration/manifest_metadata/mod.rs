//! Source and native package metadata through the public compiler.

mod claude_marketplace_entry;
mod codex_destination_inspection;
mod codex_listing_assets;
#[cfg(unix)]
mod codex_withdrawn_rebuilds;
mod competing_codex_roots;
mod metadata_warnings;
mod native_manifest_values;

use assert_cmd::Command;

use serde_json::{Value, json};

use std::fs;

use std::path::Path;

use std::process::Output;

use crate::support::Scratch;
use crate::support::zip::files::{inventory, materialize, write};

use crate::support::weaft;
use crate::support::zip::read_stored_zip;

const META: &str = "version: 1.0.0\ndescription: Reviews files.\nauthor: {name: Fixture}\n";

const SKILL: &str = "---\nname: review\ndescription: Reviews files.\n---\nReview files.\n";

const MARKET: &str = "marketplace:\n  name: fixture-market\n  owner: {name: Fixture}\n";

const MARKET_META: &str = "  description: Review and helper plugins.\n  version: 2.3.4\n";

const CLAUDE_MANIFEST: &str = "claude-code/plugins/review/.claude-plugin/plugin.json";

const CODEX_MANIFEST: &str = "codex/plugins/review/.codex-plugin/plugin.json";

const CODEX_INDEX: &str = "codex/.agents/plugins/marketplace.json";

const CODEX_ROOT_MANIFEST: &str = "codex/plugins/review/plugin.json";

const CODEX_SOURCEMAP: &str = ".weaft/codex.sourcemap.json";

const CLAUDE_HELPER_MANIFEST: &str = "claude-code/plugins/helper/.claude-plugin/plugin.json";

const CODEX_HELPER_MANIFEST: &str = "codex/plugins/helper/.codex-plugin/plugin.json";

struct Collection(Scratch);

impl Collection {
    fn new(hosts: &str, market_metadata: &str) -> Self {
        let project = Self(Scratch::new());
        project.write(
            "weaft.yaml",
            format!(
                "name: manifest-fixture\nversion: 0.1.0\ntargets: {{supported: [{hosts}]}}\nplugins_dir: plugins\n{MARKET}{market_metadata}"
            ),
        );
        project
    }

    fn plugin(&self, name: &str, metadata: &str, with_skill: bool) {
        self.write(
            &format!("plugins/{name}/plugin.yaml"),
            format!("{META}{metadata}"),
        );
        if with_skill {
            self.write(
                &format!("plugins/{name}/skills/{name}/SKILL.md"),
                SKILL.replace("name: review", &format!("name: {name}")),
            );
        }
    }

    fn write(&self, path: &str, contents: impl AsRef<[u8]>) {
        write(&self.0.join(path), contents);
    }

    fn out(&self, path: &str) -> std::path::PathBuf {
        self.0.join("out").join(path)
    }

    fn bytes(&self, path: &str) -> Vec<u8> {
        fs::read(self.out(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    fn json(&self, path: &str) -> Value {
        serde_json::from_slice(&self.bytes(path)).unwrap()
    }

    fn cmd(&self, command: &str) -> Command {
        let mut cmd = weaft();
        cmd.current_dir(&self.0)
            .args([command, "--manifest-path", "weaft.yaml"]);
        if command == "build" {
            cmd.args(["--out", "out"]);
        }
        cmd
    }

    fn run(&self, command: &str, args: &[&str]) -> Output {
        self.cmd(command).args(args).output().unwrap()
    }
}

fn log(run: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&run.stderr).replace('\\', "/"),
        String::from_utf8_lossy(&run.stdout)
    )
}

fn approved(run: &Output) -> String {
    let diagnostics = log(run);
    assert!(run.status.success(), "{diagnostics}");
    diagnostics
}

fn interface_yaml(field: &str) -> String {
    format!("targets:\n  codex:\n    interface:\n      {field}\n")
}

fn prompt_yaml(prompts: &[&str]) -> String {
    interface_yaml(&format!("default_prompt: {}", json!(prompts)))
}

fn assert_invalid_value(project: &Collection, host: &str, fragments: &[&str]) -> String {
    let outcome = project.run("build", &["--target", host]);
    let diagnostics = log(&outcome);
    assert!(!outcome.status.success(), "{host}: {diagnostics}");
    assert!(
        diagnostics
            .lines()
            .any(|line| line.contains("error[WLP006 manifest-value]")
                && line.contains(host)
                && fragments.iter().all(|fragment| line.contains(fragment))),
        "{host} {fragments:?}: {diagnostics}"
    );
    assert!(!project.out(host).exists(), "{diagnostics}");
    diagnostics
}

const PACKAGE_METADATA: &str = "\
category: development
dependencies: [helper]
display_name: Review Toolkit
documentation_url: https://example.com/handbook
privacy_policy_url: https://example.com/privacy
support_url: https://example.com/help
terms_of_service_url: https://example.com/terms
";

const DROP_LINE: &str = "[WLP023 manifest-metadata-skipped]";

const PLACEMENT_LINE: &str = "[WLP022 plugin-files-skipped]";

const CODEX_DROPS: &[&str] = &[
    "category",
    "dependencies",
    "documentation_url",
    "support_url",
];

const CURSOR_AND_OPENCODE_DROPS: &[&str] = &[
    "category",
    "dependencies",
    "display_name",
    "documentation_url",
    "privacy_policy_url",
    "support_url",
    "terms_of_service_url",
];

const INDEX_FIELDS: &[&str] = &["marketplace.description", "marketplace.version"];

fn drop_fixture() -> Collection {
    let project = Collection::new(
        "claude-code, codex, cursor, opencode, antigravity, pi, agents-md",
        MARKET_META,
    );
    for name in ["zulu", "alpha"] {
        project.plugin(name, PACKAGE_METADATA, true);
    }
    project.plugin("helper", "", true);
    project.plugin(
        "excluded",
        &format!("{PACKAGE_METADATA}targets: {{supported: [claude-code]}}\n"),
        true,
    );
    project.plugin("icon-only", PACKAGE_METADATA, false);
    project.write("plugins/icon-only/icon.svg", "<svg/>");
    project.write(
        "plugins/alpha/icon.SVG",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
    );
    project.write("plugins/alpha/README.md", "# Review toolkit\n");
    project
}

fn assert_affected_plugins(line: &str, plugins: &[&str]) {
    let positions: Vec<_> = plugins
        .iter()
        .map(|name| {
            line.find(&format!("`{name}`"))
                .unwrap_or_else(|| panic!("missing {name}: {line}"))
        })
        .collect();
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "{line}");
    for name in ["alpha", "zulu", "excluded", "icon-only", "helper"] {
        if !plugins.contains(&name) {
            assert!(!line.contains(&format!("`{name}`")), "{line}");
        }
    }
}

fn assert_drops(diagnostics: &str, hosts: &[&str], indexes: bool, plugins: &[&str]) {
    let notices: Vec<_> = diagnostics
        .lines()
        .filter(|line| line.contains(DROP_LINE))
        .collect();
    let mut expected = 0;
    for host in hosts {
        let expected_fields = match *host {
            "codex" => CODEX_DROPS,
            "cursor" | "opencode" => CURSOR_AND_OPENCODE_DROPS,
            _ => panic!("unexpected test host {host}"),
        };
        let package_notices: Vec<_> = notices
            .iter()
            .copied()
            .filter(|line| {
                line.contains(host) && !INDEX_FIELDS.iter().any(|field| line.contains(field))
            })
            .collect();
        assert_eq!(
            package_notices.len(),
            expected_fields.len(),
            "{host}: {diagnostics}"
        );
        for (line, field) in package_notices.into_iter().zip(expected_fields) {
            assert!(
                line.starts_with("warning") && line.contains(&format!("`{field}`")),
                "{host} expected {field}: {line}"
            );
            assert_affected_plugins(line, plugins);
            if *field == "category" && *host == "codex" {
                let next_line = diagnostics
                    .lines()
                    .skip_while(|entry| *entry != line)
                    .nth(1)
                    .unwrap_or_default();
                assert!(
                    line.contains("targets.codex.interface.category")
                        || (next_line.trim_start().starts_with("help:")
                            && next_line.contains("targets.codex.interface.category")),
                    "{diagnostics}"
                );
            }
            expected += 1;
        }
        if indexes && ["codex", "cursor"].contains(host) {
            for field in INDEX_FIELDS {
                assert_eq!(
                    notices
                        .iter()
                        .filter(|line| line.contains(host) && line.contains(field))
                        .count(),
                    1,
                    "{host} {field}: {diagnostics}"
                );
                expected += 1;
            }
        }
    }
    assert_eq!(notices.len(), expected, "{diagnostics}");
}

fn withdrawn_codex_package(plant: impl FnOnce(&Path)) -> Collection {
    let project = Collection::new("codex, claude-code", "");
    for name in ["review", "helper"] {
        project.plugin(name, "", true);
    }
    approved(&project.run("build", &["--sourcemap"]));
    assert!(project.out(CODEX_MANIFEST).is_file());
    plant(&project.out(CODEX_ROOT_MANIFEST));
    project.write("out/codex/plugins/review/local-notes.txt", "local notes\n");
    fs::rename(
        project.0.join("plugins/review"),
        project.0.join("withdrawn-review"),
    )
    .unwrap();
    project.write("plugins/helper/plugin.yaml", META.replace("1.0.0", "1.1.0"));
    project
}

const COMPETING_REVIEW: &[u8] =
    br#"{"$schema":"https://agent-plugins.org/schemas/v1/plugin.schema.json","name":"review"}"#;

fn codex_manifest_conflicts(diagnostics: &str) -> Vec<&str> {
    diagnostics
        .lines()
        .filter(|line| line.contains("[WLP002 "))
        .map(|line| {
            line.split_once("codex: `")
                .and_then(|(_, message)| message.split_once("` conflicts with"))
                .map_or(line, |(path, _)| path)
        })
        .collect()
}

fn codex_rebuild_with_metadata_warning(plant: impl FnOnce(&Path)) -> Collection {
    let project = withdrawn_codex_package(plant);
    project.write(
        "plugins/helper/plugin.yaml",
        format!(
            "{}documentation_url: https://example.com/docs\n",
            META.replace("1.0.0", "1.1.0")
        ),
    );
    project
}

fn codex_helper_metadata_warnings(diagnostics: &str) -> usize {
    diagnostics
        .lines()
        .filter(|line| {
            line.starts_with("warning")
                && line.contains(DROP_LINE)
                && line.contains("`codex`")
                && line.contains("`documentation_url`")
                && line.contains("`helper`")
        })
        .count()
}

fn assert_successful_codex_rebuild(project: &Collection) {
    use weaft_hosts::sourcemap::{SourceMap, fnv1a64_hex};

    let diagnostics = approved(&project.run("build", &["--sourcemap"]));
    assert!(
        codex_manifest_conflicts(&diagnostics).is_empty(),
        "{diagnostics}"
    );
    assert_eq!(
        codex_helper_metadata_warnings(&diagnostics),
        1,
        "{diagnostics}"
    );
    assert_eq!(project.json(CODEX_HELPER_MANIFEST)["version"], "1.1.0");
    assert_eq!(project.json(CLAUDE_HELPER_MANIFEST)["version"], "1.1.0");

    let index = project.json(CODEX_INDEX);
    let plugins = index["plugins"].as_array().expect("Codex index plugins");
    let [helper] = plugins.as_slice() else {
        panic!("expected only helper in the rebuilt Codex index: {index}");
    };
    assert_eq!(helper["name"], "helper");
    assert_eq!(helper["version"], "1.1.0");

    let sidecar = fs::read_to_string(project.out(CODEX_SOURCEMAP)).unwrap();
    let map = SourceMap::from_json(&sidecar).unwrap();
    let expected = [
        CODEX_INDEX,
        CODEX_HELPER_MANIFEST,
        "codex/plugins/helper/skills/helper/SKILL.md",
    ];
    assert_eq!(map.files.len(), expected.len(), "{sidecar}");
    for path in expected {
        let relative = path.strip_prefix("codex/").unwrap();
        let entry = map.files.iter().find(|file| file.path == relative);
        let hash = fnv1a64_hex(&project.bytes(path));
        assert_eq!(entry.map(|file| &file.fnv1a64), Some(&hash), "{sidecar}");
    }
}

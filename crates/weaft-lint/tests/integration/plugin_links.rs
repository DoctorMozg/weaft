//! Plugin dependency declarations, local agent lookup and plugin symlink targets.

#![allow(clippy::unwrap_used)]

use crate::support::Project;

use crate::support::pin::{repo, scan};

use serde_json::{Value, json};

const MARKET: &str = ".claude-plugin/marketplace.json";

const CALLER: &str = "plugins/caller";

fn prompt(name: &str, fields: &str) -> String {
    format!("---\nname: {name}\ndescription: Reviews files.\n{fields}---\nBody.\n")
}

fn claude(rule: &str, path: &str, message: &str) -> String {
    format!("{rule} warning claude-code {path}: {message}")
}

/// A marketplace whose `caller` plugin dispatches to `review:check` in `audit`.
fn dependency_tree(manifest_deps: Option<&Value>, entry_deps: Option<&Value>) -> Project {
    let tree = repo();
    let mut manifest = json!({"name": "caller"});
    let mut entry = json!({"name": "caller", "source": "./plugins/caller"});
    if let Some(deps) = manifest_deps {
        manifest["dependencies"] = deps.clone();
    }
    if let Some(deps) = entry_deps {
        entry["dependencies"] = deps.clone();
    }
    tree.file(
        &format!("{CALLER}/.claude-plugin/plugin.json"),
        manifest.to_string(),
    );
    tree.file(
        "plugins/audit/.claude-plugin/plugin.json",
        r#"{"name": "review"}"#,
    );
    tree.file(
        MARKET,
        json!({"name": "test-market", "owner": {"name": "Fixture"}, "plugins": [
            entry, {"name": "audit", "source": "./plugins/audit"}
        ]})
        .to_string(),
    );
    tree.file("plugins/audit/agents/check.md", prompt("check", ""));
    tree.file(
        &format!("{CALLER}/agents/dispatch.md"),
        prompt("dispatch", "tools: [Read, 'Agent(review:check)']\n"),
    );
    tree
}

struct DependencyRow<'a> {
    name: &'a str,
    manifest: Option<Value>,
    entry: Option<Value>,
    expected: Vec<String>,
}

fn missing_declaration() -> String {
    claude(
        "WLP016",
        "plugins/caller/agents/dispatch.md:4",
        "Dispatch to `review:check` requires a dependency on plugin `audit`",
    )
}

fn unavailable(name: &str) -> String {
    claude(
        "WLP016",
        "plugins/caller/.claude-plugin/plugin.json",
        &format!("Plugin `caller` declares local dependency `{name}`, which is unavailable"),
    )
}

fn row(
    name: &str,
    manifest: Option<Value>,
    entry: Option<Value>,
    expected: Vec<String>,
) -> DependencyRow<'_> {
    DependencyRow {
        name,
        manifest,
        entry,
        expected,
    }
}

fn declared_rows<'a>() -> Vec<DependencyRow<'a>> {
    vec![
        row("no declarations", None, None, vec![missing_declaration()]),
        row(
            "manifest names the plugin",
            Some(json!(["audit"])),
            None,
            vec![],
        ),
        row(
            "marketplace entry names the plugin",
            None,
            Some(json!([{"name": "audit"}])),
            vec![],
        ),
        row(
            "both sides declare, even empty lists",
            Some(json!([])),
            Some(json!([])),
            vec![],
        ),
        row(
            "dependencies is not a list",
            Some(json!("audit")),
            None,
            vec![],
        ),
        row(
            "manifest names another plugin",
            Some(json!([{"name": "other"}])),
            None,
            vec![unavailable("other"), missing_declaration()],
        ),
        row(
            "a valid dependency next to an unavailable one",
            Some(json!(["audit", "x"])),
            None,
            vec![unavailable("x")],
        ),
    ]
}

fn qualified_rows<'a>() -> Vec<DependencyRow<'a>> {
    vec![
        row(
            "string dependency from another marketplace",
            Some(json!(["audit@other-market"])),
            None,
            vec![missing_declaration()],
        ),
        row(
            "string dependency from this marketplace",
            Some(json!(["audit@test-market"])),
            None,
            vec![],
        ),
        row(
            "object dependency from another marketplace",
            Some(json!([{"name": "audit", "marketplace": "other-market"}])),
            None,
            vec![missing_declaration()],
        ),
        row(
            "unparsable dependency name",
            Some(json!([{"name": "bad name"}])),
            None,
            vec![],
        ),
        row("non-string dependency", Some(json!([3])), None, vec![]),
    ]
}

#[test]
fn dispatch_needs_a_declared_dependency_that_matches_name_and_marketplace() {
    for case in declared_rows().into_iter().chain(qualified_rows()) {
        let tree = dependency_tree(case.manifest.as_ref(), case.entry.as_ref());
        assert_eq!(scan(&tree, &[]), (0, case.expected), "{}", case.name);
    }
}

struct AgentCase<'a> {
    name: &'a str,
    files: &'a [(&'a str, String)],
    manifest: Value,
    config: Option<&'a str>,
    expected: &'a [String],
}

fn unknown_agent(path: &str) -> String {
    claude(
        "WLX007",
        &format!("{path}:4"),
        "Dispatch names unknown agent `caller:target` in local plugin `caller`",
    )
}

fn run_agent_cases(dispatcher: (&str, &str), cases: &[AgentCase<'_>]) {
    for case in cases {
        let tree = repo();
        tree.file(
            &format!("{CALLER}/.claude-plugin/plugin.json"),
            case.manifest.to_string(),
        );
        tree.file(dispatcher.0, dispatcher.1);
        for (path, contents) in case.files {
            tree.file(path, contents);
        }
        if let Some(config) = case.config {
            tree.file("weaft-lint.toml", config);
        }
        assert_eq!(
            scan(&tree, &[]),
            (0, case.expected.to_vec()),
            "{}",
            case.name
        );
    }
}

const DISPATCHER_PATH: &str = "plugins/caller/agents/dispatch.md";

fn run_agent_folder_cases(cases: &[AgentCase<'_>]) {
    let dispatcher = prompt("dispatch", "tools: [Read, 'Agent(caller:target)']\n");
    run_agent_cases((DISPATCHER_PATH, &dispatcher), cases);
}

#[test]
fn a_dispatched_agent_is_unknown_when_the_agents_folder_provably_lacks_it() {
    let plain = json!({"name": "caller"});
    run_agent_folder_cases(&[
        AgentCase {
            name: "the folder holds only the dispatcher",
            files: &[],
            manifest: plain.clone(),
            config: None,
            expected: &[unknown_agent(DISPATCHER_PATH)],
        },
        AgentCase {
            name: "another agent is present",
            files: &[("plugins/caller/agents/other.md", prompt("other", ""))],
            manifest: plain.clone(),
            config: None,
            expected: &[unknown_agent(DISPATCHER_PATH)],
        },
        AgentCase {
            name: "non-markdown files do not count",
            files: &[("plugins/caller/agents/README.txt", "Notes.".to_owned())],
            manifest: plain.clone(),
            config: None,
            expected: &[unknown_agent(DISPATCHER_PATH)],
        },
        AgentCase {
            name: "a nested folder is not scanned for the agent",
            files: &[("plugins/caller/agents/sub/a.md", prompt("target", ""))],
            manifest: plain,
            config: None,
            expected: &[unknown_agent(DISPATCHER_PATH)],
        },
    ]);
}

#[test]
fn a_dispatched_agent_is_not_reported_when_it_could_exist() {
    let plain = json!({"name": "caller"});
    run_agent_folder_cases(&[
        AgentCase {
            name: "the agent is present",
            files: &[("plugins/caller/agents/target.md", prompt("target", ""))],
            manifest: plain.clone(),
            config: None,
            expected: &[],
        },
        AgentCase {
            name: "an agent without a name could be the target",
            files: &[(
                "plugins/caller/agents/x.md",
                "---\ndescription: Reviews files.\n---\nBody.\n".to_owned(),
            )],
            manifest: plain,
            config: None,
            expected: &[claude(
                "WLS006",
                "plugins/caller/agents/x.md",
                "Claude Code skips this subagent because it is missing `name`",
            )],
        },
        AgentCase {
            name: "the manifest lists agents explicitly",
            files: &[],
            manifest: json!({"name": "caller", "agents": ["./agents/t.md"]}),
            config: None,
            expected: &[],
        },
    ]);
}

#[test]
fn a_skill_dispatch_is_judged_by_whether_the_agents_folder_can_be_read() {
    let skill = "---\nname: s\ndescription: Does a thing.\nallowed-tools: Agent(caller:target)\n---\nBody.\n";
    let path = "plugins/caller/skills/s/SKILL.md";
    let plain = json!({"name": "caller"});
    run_agent_cases(
        (path, skill),
        &[
            AgentCase {
                name: "no agents folder",
                files: &[],
                manifest: plain.clone(),
                config: None,
                expected: &[unknown_agent(path)],
            },
            AgentCase {
                name: "agents is a file",
                files: &[("plugins/caller/agents", "x".to_owned())],
                manifest: plain.clone(),
                config: None,
                expected: &[],
            },
            AgentCase {
                name: "agents folder is excluded from the scan",
                files: &[],
                manifest: plain,
                config: Some("version = 1\nexclude = [\"plugins/caller/agents\"]\n"),
                expected: &[],
            },
        ],
    );
}

#[cfg(unix)]
mod symlinks {
    use super::*;

    /// Install a link with the target text exactly as written.
    fn link(tree: &Project, link_rel: &str, target: &str) {
        let path = tree.path().join(link_rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(target, path).unwrap();
    }

    fn market(tree: &Project, root: &str) {
        tree.file(
            &format!("{root}.claude-plugin/marketplace.json"),
            json!({"name": "m", "owner": {"name": "o"}, "plugins": [
                {"name": "p", "source": "./plugins/p"}
            ]})
            .to_string(),
        );
        tree.file(
            &format!("{root}plugins/p/.claude-plugin/plugin.json"),
            r#"{"name": "p"}"#,
        );
    }

    fn links(tree: &Project) -> Vec<String> {
        let (code, lines) = scan(tree, &[]);
        assert_eq!(code, 0, "{lines:?}");
        lines
    }

    #[test]
    fn marketplace_links_must_stay_inside_the_marketplace_and_resolve() {
        let tree = repo();
        market(&tree, "");
        let root = tree.path().to_str().unwrap().to_owned();
        tree.file("outside/x.md", "x");
        link(
            &tree,
            "plugins/p/abs-out.md",
            &format!("{root}/outside/x.md"),
        );
        link(
            &tree,
            "plugins/p/abs-missing.md",
            &format!("{root}/nothing.md"),
        );
        link(&tree, "plugins/p/abs-ext.md", "/etc/hostname");
        link(
            &tree,
            "plugins/p/rel-up.md",
            "../../../../../../../etc/hostname",
        );
        link(&tree, "plugins/p/via-file.md", "AGENTS.md/child");
        link(&tree, "plugins/p/rel-missing.md", "nodir/file.md");
        let message =
            |kind: &str, target: &str| format!("Plugin symlink target `{target}` is {kind}");
        let outside = |target: &str| message("outside its marketplace copy boundary", target);
        let expected = vec![
            claude("WLP017", "plugins/p/abs-ext.md", &outside("/etc/hostname")),
            claude(
                "WLP017",
                "plugins/p/abs-missing.md",
                &message("missing", &format!("{root}/nothing.md")),
            ),
            claude(
                "WLP017",
                "plugins/p/rel-missing.md",
                &message("missing", "nodir/file.md"),
            ),
            claude(
                "WLP017",
                "plugins/p/rel-up.md",
                &outside("../../../../../../../etc/hostname"),
            ),
            claude(
                "WLP017",
                "plugins/p/via-file.md",
                &message("missing", "AGENTS.md/child"),
            ),
        ];
        assert_eq!(links(&tree), expected);
    }

    #[test]
    fn links_above_a_nested_marketplace_root_escape_its_boundary() {
        let tree = repo();
        market(&tree, "mk/");
        let root = tree.path().to_str().unwrap().to_owned();
        tree.file("mk/shared/n.md", "n");
        tree.file("outside.md", "o");
        link(&tree, "mk/plugins/p/ok.md", "../../shared/n.md");
        link(&tree, "mk/plugins/p/dotted.md", "./../../shared/./n.md");
        link(&tree, "mk/plugins/p/out.md", "../../../outside.md");
        link(&tree, "mk/plugins/p/abs.md", &format!("{root}/outside.md"));
        let expected = vec![
            claude(
                "WLP017",
                "mk/plugins/p/abs.md",
                &format!(
                    "Plugin symlink target `{root}/outside.md` is outside its marketplace copy boundary"
                ),
            ),
            claude(
                "WLP017",
                "mk/plugins/p/out.md",
                "Plugin symlink target `../../../outside.md` is outside its marketplace copy boundary",
            ),
        ];
        assert_eq!(links(&tree), expected);
    }

    #[test]
    fn a_standalone_plugin_only_reports_links_it_can_prove_missing() {
        let tree = repo();
        tree.file("plugins/p/.claude-plugin/plugin.json", r#"{"name": "p"}"#);
        tree.file("outside.md", "o");
        link(&tree, "plugins/p/out.md", "../../outside.md");
        link(&tree, "plugins/p/abs-ext.md", "/etc/hostname");
        link(&tree, "plugins/p/missing.md", "gone.md");
        link(
            &tree,
            "plugins/p/up-far.md",
            "../../../../../../etc/hostname",
        );
        let expected = vec![claude(
            "WLP017",
            "plugins/p/missing.md",
            "Plugin symlink target `gone.md` is missing",
        )];
        assert_eq!(links(&tree), expected);
    }

    #[test]
    fn every_host_that_owns_the_plugin_reports_a_missing_target() {
        let tree = repo();
        for host in ["claude", "cursor", "codex"] {
            tree.file(
                &format!("plugins/s/.{host}-plugin/plugin.json"),
                r#"{"name": "s"}"#,
            );
        }
        link(&tree, "plugins/s/link.md", "gone.md");
        let expected: Vec<String> = ["claude-code", "cursor", "codex"]
            .iter()
            .map(|host| {
                format!(
                    "WLP017 warning {host} plugins/s/link.md: Plugin symlink target `gone.md` is missing"
                )
            })
            .collect();
        assert_eq!(links(&tree), expected);
    }

    #[test]
    fn links_that_lead_back_to_themselves_are_reported() {
        let tree = repo();
        market(&tree, "");
        let root = tree.path().to_str().unwrap().to_owned();
        let absolute = format!("{root}/plugins/p/c");
        link(&tree, "plugins/p/a", "a");
        link(&tree, "plugins/p/b", "../p/b/deeper.md");
        link(&tree, "plugins/p/c", &absolute);
        let expected: Vec<_> = [("a", "a"), ("b", "../p/b/deeper.md"), ("c", &absolute)]
            .into_iter()
            .map(|(name, target)| {
                claude(
                    "WLP017",
                    &format!("plugins/p/{name}"),
                    &format!("Plugin symlink target `{target}` leads back to the link itself"),
                )
            })
            .collect();
        assert_eq!(links(&tree), expected);
    }

    #[test]
    fn links_that_pass_through_other_links_are_left_alone() {
        let tree = repo();
        market(&tree, "");
        tree.file("real.md", "r");
        link(&tree, "mid.md", "real.md");
        link(&tree, "plugins/p/chain.md", "../../mid.md");
        link(&tree, "plugins/p/parentlink", "../..");
        link(&tree, "plugins/p/viadir.md", "parentlink/real.md");
        assert_eq!(links(&tree), Vec::<String>::new());
    }
}

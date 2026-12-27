use super::{ComponentKind, Marketplace, Selection, select};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

struct Plugin {
    _dir: TempDir,
    root: PathBuf,
}

impl Plugin {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        Self { _dir: dir, root }
    }

    fn root(&self) -> &Path {
        &self.root
    }

    fn file(&self, path: &str, content: &str) -> PathBuf {
        let path = self.root().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    fn json(&self, path: &str, value: &Value) -> PathBuf {
        self.file(path, &value.to_string())
    }

    fn manifest(&self, value: &Value) {
        self.json(".claude-plugin/plugin.json", value);
    }

    fn catalog(&self, entry: &Value) -> PathBuf {
        self.json(
            ".claude-plugin/marketplace.json",
            &json!({"name":"catalog","plugins":[entry]}),
        )
    }
}

fn paths(selection: &Selection, kind: ComponentKind) -> Vec<&Path> {
    selection
        .components
        .iter()
        .filter(|item| item.kind == kind)
        .map(|item| item.path.as_path())
        .collect()
}

#[test]
fn defaults_are_discovered_and_unlisted_nested_skills_are_skipped() {
    let plugin = Plugin::new();
    plugin.file("skills/named/SKILL.md", "");
    plugin.file("skills/named/hidden/SKILL.md", "");
    plugin.file("tools/unselected/SKILL.md", "");
    plugin.file("SKILL.md", "");
    plugin.file("commands/db/migrate.md", "");
    plugin.file("agents/review/auditor.md", "");
    plugin.file("workflows/compare.js", "");

    let selection = select(plugin.root(), None).unwrap();
    assert_eq!(
        selection.manifest["name"],
        plugin.root().file_name().unwrap().to_str().unwrap()
    );
    assert_eq!(
        paths(&selection, ComponentKind::Skill),
        [Path::new("skills/named/SKILL.md")]
    );
    assert_eq!(
        paths(&selection, ComponentKind::Command),
        [Path::new("commands/db/migrate.md")]
    );
    assert_eq!(
        paths(&selection, ComponentKind::Agent),
        [Path::new("agents/review/auditor.md")]
    );
    assert_eq!(
        paths(&selection, ComponentKind::Workflow),
        [Path::new("workflows/compare.js")]
    );
}

#[test]
fn root_skill_loads_when_there_is_no_directory_or_declared_skill() {
    let plugin = Plugin::new();
    plugin.file("SKILL.md", "");
    assert_eq!(
        paths(&select(plugin.root(), None).unwrap(), ComponentKind::Skill),
        [Path::new("SKILL.md")]
    );

    fs::create_dir(plugin.root().join("skills")).unwrap();
    assert!(paths(&select(plugin.root(), None).unwrap(), ComponentKind::Skill).is_empty());

    plugin.manifest(&json!({"name":"tool","skills":"."}));
    assert_eq!(
        paths(&select(plugin.root(), None).unwrap(), ComponentKind::Skill),
        [Path::new("SKILL.md")]
    );
}

#[test]
fn explicit_skills_add_once_while_other_paths_replace_defaults() {
    let plugin = Plugin::new();
    plugin.manifest(&json!({
        "name":"tool",
        "skills":["./skills/main/","./extra","./extra/deep/more"],
        "agents":"./elsewhere/review.md",
        "commands":["./elsewhere/cmds", "./other/lookup.md"],
        "workflows":"./other/run.js"
    }));
    for file in [
        "skills/main/SKILL.md",
        "extra/named/SKILL.md",
        "extra/deep/more/SKILL.md",
        "agents/default.md",
        "commands/default.md",
        "workflows/default.js",
        "elsewhere/review.md",
        "elsewhere/cmds/nested/inspect.md",
        "other/lookup.md",
        "other/run.js",
    ] {
        plugin.file(file, "");
    }

    let selection = select(plugin.root(), None).unwrap();
    assert_eq!(
        paths(&selection, ComponentKind::Skill),
        [
            Path::new("extra/deep/more/SKILL.md"),
            Path::new("extra/named/SKILL.md"),
            Path::new("skills/main/SKILL.md")
        ]
    );
    assert_eq!(
        paths(&selection, ComponentKind::Command),
        [
            Path::new("elsewhere/cmds/nested/inspect.md"),
            Path::new("other/lookup.md")
        ]
    );
    assert_eq!(
        paths(&selection, ComponentKind::Agent),
        [Path::new("elsewhere/review.md")]
    );
    assert_eq!(
        paths(&selection, ComponentKind::Workflow),
        [Path::new("other/run.js")]
    );
}

#[test]
fn root_entry_skill_list_suppresses_default_discovery() {
    let plugin = Plugin::new();
    plugin.file("skills/chosen/SKILL.md", "");
    plugin.file("skills/default/SKILL.md", "");
    plugin.file("extra/SKILL.md", "");
    let path = plugin.catalog(&json!({"name":"entry","source":"./","skills":"./skills/chosen"}));
    plugin.manifest(&json!({"name":"tool","skills":"./extra"}));

    let selected = select(
        plugin.root(),
        Some(Marketplace {
            path: &path,
            entry: "entry",
        }),
    )
    .unwrap();
    assert_eq!(
        paths(&selected, ComponentKind::Skill),
        [
            Path::new("extra/SKILL.md"),
            Path::new("skills/chosen/SKILL.md")
        ]
    );

    let path = plugin.catalog(&json!({"name":"entry","source":"."}));
    let selected = select(
        plugin.root(),
        Some(Marketplace {
            path: &path,
            entry: "entry",
        }),
    )
    .unwrap();
    assert_eq!(paths(&selected, ComponentKind::Skill).len(), 3);
}

#[test]
fn manifestless_strict_false_uses_entry_runtime_options_and_components() {
    let plugin = Plugin::new();
    plugin.file("native/review.md", "");
    let path = plugin.catalog(&json!({
        "name":"entry","source":".","strict":false,
        "agents":"./native/review.md",
        "userConfig":{"path":{"type":"string","default":"safe"}},
        "mcpServers":{"site":{"type":"http","url":"https://example.com/mcp"}},
        "hooks":{"SessionStart":[{"hooks":[]}]}
    }));
    let selected = select(
        plugin.root(),
        Some(Marketplace {
            path: &path,
            entry: "entry",
        }),
    )
    .unwrap();
    assert_eq!(selected.manifest["name"], "entry");
    assert_eq!(selected.manifest["userConfig"]["path"]["default"], "safe");
    assert_eq!(selected.marketplace_name.as_deref(), Some("catalog"));
    assert_eq!(selected.marketplace_source.as_deref(), Some("."));
    assert_eq!(selected.marketplace_entry.unwrap()["strict"], false);
    assert_eq!(
        selected.hooks[0].value["hooks"]["SessionStart"][0],
        json!({"hooks":[]})
    );
    assert_eq!(selected.mcp[0].value["site"]["type"], "http");
    assert_eq!(selected.components[0].path, Path::new("native/review.md"));
}

#[test]
fn strict_false_conflicts_with_disjoint_entry_components() {
    let plugin = Plugin::new();
    plugin.manifest(&json!({"name":"tool"}));
    let path = plugin.catalog(&json!({"name":"entry","source":".","strict":false,"commands":[]}));
    let error = select(
        plugin.root(),
        Some(Marketplace {
            path: &path,
            entry: "entry",
        }),
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("conflicting manifests: strict=false entry declares commands")
    );
}

#[test]
fn marketplace_hooks_must_be_inline_at_either_strict_setting() {
    let plugin = Plugin::new();
    for (strict, hooks) in [(false, json!("./native/hooks.json")), (true, json!([]))] {
        let path =
            plugin.catalog(&json!({"name":"entry","source":".","strict":strict,"hooks":hooks}));
        let error = select(
            plugin.root(),
            Some(Marketplace {
                path: &path,
                entry: "entry",
            }),
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("hooks must be an inline event map")
        );
    }
}

#[test]
fn entry_hooks_replace_matching_explicit_events_and_keep_default_hooks() {
    let plugin = Plugin::new();
    plugin.json(
        "hooks/hooks.json",
        &json!({"hooks":{"PreToolUse":[{"matcher":"default"}]}}),
    );
    plugin.json(
        "native/hooks.json",
        &json!({"hooks":{
            "PreToolUse":[{"matcher":"manifest-file"}],"PostToolUse":[{"matcher":"kept-file"}]
        }}),
    );
    plugin.manifest(&json!({
        "name":"tool","version":"1.0","description":"Plugin","defaultEnabled":true,
        "hooks":["./hooks/hooks.json","./native/hooks.json",{
            "PreToolUse":[{"matcher":"manifest-inline"}],"PostToolUse":[{"matcher":"kept-inline"}]
        }]
    }));
    let path = plugin.catalog(&json!({
        "name":"entry","source":".","version":"2.0","description":"Listing","defaultEnabled":false,
        "mcpServers":{"unused":{"command":"node"}},
        "hooks":{"PreToolUse":[{"matcher":"entry"}]}
    }));
    let selected = select(
        plugin.root(),
        Some(Marketplace {
            path: &path,
            entry: "entry",
        }),
    )
    .unwrap();
    assert_eq!(selected.manifest["name"], "tool");
    assert_eq!(selected.manifest["version"], "1.0");
    assert_eq!(selected.manifest["description"], "Listing");
    assert_eq!(selected.manifest["defaultEnabled"], false);
    assert!(selected.mcp.is_empty());
    assert_eq!(selected.omissions[0].field, "marketplace.mcpServers");
    assert_eq!(selected.hooks.len(), 2);
    assert_eq!(
        selected.hooks[0].path.as_deref(),
        Some(Path::new("hooks/hooks.json"))
    );
    assert_eq!(
        selected.hooks[0].value["hooks"]["PreToolUse"],
        json!([{"matcher":"default"}])
    );
    assert_eq!(selected.hooks[1].path, None);
    assert_eq!(
        selected.hooks[1].value["hooks"],
        json!({
            "PreToolUse":[{"matcher":"entry"}],
            "PostToolUse":[{"matcher":"kept-file"},{"matcher":"kept-inline"}]
        })
    );
    assert_eq!(
        selected.materialized_hook_sources,
        [PathBuf::from("native/hooks.json")]
    );
}

#[test]
fn hooks_load_defaults_before_explicit_sources_and_deduplicate_paths() {
    let plugin = Plugin::new();
    plugin.json(
        "hooks/hooks.json",
        &json!({"hooks":{"Stop":[{"hooks":[]}]}}),
    );
    plugin.json(
        "config/extra.json",
        &json!({"hooks":{"PreToolUse":[{"hooks":[]}]}}),
    );
    plugin.manifest(&json!({
        "name":"tool",
        "hooks":["./config/extra.json", {"PostToolUse":[{"hooks":[]}]}, "./hooks/./hooks.json"]
    }));

    let selected = select(plugin.root(), None).unwrap();
    let paths: Vec<_> = selected
        .hooks
        .iter()
        .map(|doc| doc.path.as_deref())
        .collect();
    assert_eq!(
        paths,
        [
            Some(Path::new("hooks/hooks.json")),
            Some(Path::new("config/extra.json")),
            None
        ]
    );
    assert_eq!(
        selected.hooks[2].value,
        json!({"hooks":{"PostToolUse":[{"hooks":[]}]}})
    );
}

#[test]
fn mcp_loads_defaults_then_explicit_sources_and_reports_bundles() {
    let plugin = Plugin::new();
    plugin.json(
        ".mcp.json",
        &json!({"mcpServers":{"api":{"command":"default"}}}),
    );
    plugin.json(
        "config/servers.json",
        &json!({"api":{"command":"file"},"extra":{"command":"extra"}}),
    );
    plugin.file("config/ignored.dxt", "opaque local bundle");
    plugin.manifest(&json!({
        "name":"tool",
        "commands":{"named":{"content":"inline command"}},
        "mcpServers":["./config/servers.json", {"api":{"command":"inline"}},
            "https://example.com/remote.mcpb", "./config/ignored.dxt"]
    }));

    let selected = select(plugin.root(), None).unwrap();
    let precedence: Vec<_> = selected
        .mcp
        .iter()
        .map(|doc| doc.value["api"]["command"].as_str().unwrap())
        .collect();
    assert_eq!(precedence, ["default", "file", "inline"]);
    assert_eq!(
        selected.mcp[0].path.as_deref(),
        Some(Path::new(".mcp.json"))
    );
    assert_eq!(
        selected.mcp[1].path.as_deref(),
        Some(Path::new("config/servers.json"))
    );
    let omissions: Vec<_> = selected
        .omissions
        .iter()
        .map(|item| item.field.as_str())
        .collect();
    assert_eq!(omissions, ["commands.named", "mcpServers", "mcpServers"]);
    assert_eq!(
        selected.omissions[2].path.as_deref(),
        Some(Path::new("config/ignored.dxt"))
    );
    assert!(selected.omissions[1].reason.contains("remote"));
}

#[test]
fn strict_entry_appends_only_supported_component_fields() {
    let plugin = Plugin::new();
    for path in [
        "commands/default.md",
        "native/base.md",
        "native/listing.md",
        "workflows/default.js",
        "native/listing.js",
    ] {
        plugin.file(path, "");
    }
    plugin.manifest(&json!({"name":"tool","commands":"./native/base.md"}));
    let path = plugin.catalog(&json!({
        "name":"entry","source":".","strict":true,
        "commands":"./native/listing.md","workflows":"./native/listing.js"
    }));
    let selection = select(
        plugin.root(),
        Some(Marketplace {
            path: &path,
            entry: "entry",
        }),
    )
    .unwrap();
    assert_eq!(
        paths(&selection, ComponentKind::Command),
        [Path::new("native/base.md"), Path::new("native/listing.md")]
    );
    assert_eq!(
        paths(&selection, ComponentKind::Workflow),
        [Path::new("workflows/default.js")]
    );
    assert_eq!(selection.omissions[0].field, "marketplace.workflows");
}

#[test]
fn marketplace_can_remove_all_explicit_matchers_for_an_event() {
    let plugin = Plugin::new();
    plugin.json(
        "config/hooks.json",
        &json!({"hooks":{"Stop":[{"hooks":[]}]}}),
    );
    plugin.manifest(&json!({"name":"tool","hooks":"./config/hooks.json"}));
    let path = plugin.catalog(&json!({"name":"entry","source":".","hooks":{"Stop":[]}}));
    let selected = select(
        plugin.root(),
        Some(Marketplace {
            path: &path,
            entry: "entry",
        }),
    )
    .unwrap();
    assert!(selected.hooks.is_empty());
    assert_eq!(
        selected.materialized_hook_sources,
        [PathBuf::from("config/hooks.json")]
    );
}

#[test]
fn marketplace_bare_source_resolves_within_its_plugin_root() {
    let catalog = Plugin::new();
    let path = catalog.json(
        ".claude-plugin/marketplace.json",
        &json!({
            "name":"catalog","metadata":{"pluginRoot":"./plugins"},
            "plugins":[{"name":"entry","source":"tool"}]
        }),
    );
    catalog.file("plugins/tool/skills/main/SKILL.md", "");
    let selected = select(
        &catalog.root().join("plugins/tool"),
        Some(Marketplace {
            path: &path,
            entry: "entry",
        }),
    )
    .unwrap();
    assert_eq!(selected.manifest["name"], "entry");
    assert_eq!(selected.marketplace_source.as_deref(), Some("tool"));
    let error = select(
        catalog.root(),
        Some(Marketplace {
            path: &path,
            entry: "entry",
        }),
    )
    .unwrap_err();
    assert!(error.to_string().contains("but the plugin root is"));
}

#[test]
fn invalid_declared_paths_are_rejected_before_reading() {
    let plugin = Plugin::new();
    for (path, error) in [
        ("./../outside.md", "must stay within its root"),
        ("/elsewhere/review.md", "must begin with ./"),
        ("./elsewhere\\review.md", "must stay within its root"),
        ("./missing.md", "does not exist"),
    ] {
        plugin.manifest(&json!({"name":"tool","agents":path}));
        assert!(
            select(plugin.root(), None)
                .unwrap_err()
                .to_string()
                .contains(error)
        );
    }
}

#[cfg(unix)]
#[test]
fn linked_parents_and_files_are_rejected_for_selected_inputs() {
    use std::os::unix::fs::symlink;

    let plugin = Plugin::new();
    let outside = Plugin::new();
    let review = outside.file("review.md", "");
    symlink(outside.root(), plugin.root().join("escape")).unwrap();
    symlink(review, plugin.root().join("review.md")).unwrap();
    for path in ["./escape/review.md", "./review.md"] {
        plugin.manifest(&json!({"name":"tool","agents":path}));
        assert!(
            select(plugin.root(), None)
                .unwrap_err()
                .to_string()
                .contains("linked input path")
        );
    }
    let linked_root = plugin.root().join("escape");
    assert!(
        select(&linked_root, None)
            .unwrap_err()
            .to_string()
            .contains("linked input path")
    );
}

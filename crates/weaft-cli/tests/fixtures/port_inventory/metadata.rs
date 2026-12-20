use super::port_inventory::Fixture;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

struct Listing {
    name: &'static str,
    display: &'static str,
    description: &'static str,
    version: &'static str,
    action: &'static str,
    claude_category: &'static str,
    codex_category: &'static str,
    capability: &'static str,
    color: &'static str,
}

const PLUGINS: [Listing; 2] = [
    Listing {
        name: "alpha",
        display: "Alpha Review",
        description: "Review changes in Alpha.",
        version: "1.2.0",
        action: "Review changes",
        claude_category: "review",
        codex_category: "Developer Tools",
        capability: "Read",
        color: "#A14E20",
    },
    Listing {
        name: "beta",
        display: "Beta Release",
        description: "Prepare releases in Beta.",
        version: "2.1.0",
        action: "Prepare releases",
        claude_category: "release",
        codex_category: "Productivity",
        capability: "Write",
        color: "#2477C0",
    },
];

pub(super) fn assert_native_metadata(fixture: &Fixture) {
    for (host, vendor) in [
        ("claude-code", ".claude-plugin"),
        ("codex", ".codex-plugin"),
        ("cursor", ".cursor-plugin"),
    ] {
        let root = fixture.out.join(host);
        for plugin in &PLUGINS {
            let pkg = root.join("plugins").join(plugin.name);
            assert_json(
                &pkg.join(vendor).join("plugin.json"),
                &manifest(host, plugin),
            );
            if host == "claude-code" {
                assert_eq!(
                    fs::read(pkg.join(".claude-plugin/icon.png")).unwrap(),
                    fs::read(
                        fixture
                            .project
                            .join("plugins")
                            .join(plugin.name)
                            .join("icon.png")
                    )
                    .unwrap(),
                    "{} icon bytes",
                    plugin.name,
                );
            }
        }
        let marketplace_dir = if host == "codex" {
            ".agents/plugins"
        } else {
            vendor
        };
        assert_json(
            &root.join(marketplace_dir).join("marketplace.json"),
            &index(host),
        );
    }
}

fn manifest(host: &str, plugin: &Listing) -> Value {
    let name = plugin.name;
    let display = plugin.display;
    let url = format!("https://example.com/{name}");
    let mut value = json!({
        "author": {"name": format!("{display} Team")},
        "description": plugin.description,
        "name": name,
        "version": plugin.version,
    });
    match host {
        "claude-code" => {
            value["displayName"] = json!(display);
            value["documentationUrl"] = json!(format!("{url}/docs"));
            value["supportUrl"] = json!(format!("{url}/support"));
            value["privacyPolicyUrl"] = json!(format!("{url}/privacy"));
            value["termsOfServiceUrl"] = json!(format!("{url}/terms"));
            value["icon"] = json!("./.claude-plugin/icon.png");
            if name == "alpha" {
                value["dependencies"] = json!(["beta"]);
            }
        },
        "codex" => {
            let action = plugin.action;
            value["hooks"] = json!("./hooks/hooks.json");
            value["interface"] = json!({
                "displayName": display,
                "shortDescription": format!("{action}."),
                "longDescription": format!("{action} with {display}."),
                "developerName": format!("{display} Studio"),
                "category": plugin.codex_category,
                "capabilities": [plugin.capability],
                "defaultPrompt": [format!("{action}."), format!("Summarize {name} results.")],
                "websiteURL": url,
                "brandColor": plugin.color,
                "privacyPolicyURL": format!("{url}/privacy"),
                "termsOfServiceURL": format!("{url}/terms"),
            });
        },
        "cursor" => (),
        _ => unreachable!(),
    }
    value
}

fn index(host: &str) -> Value {
    let entries = PLUGINS.each_ref().map(|plugin| {
        let path = format!("./plugins/{}", plugin.name);
        let mut value = json!({
            "description": plugin.description,
            "name": plugin.name,
            "source": path,
            "version": plugin.version,
        });
        match host {
            "claude-code" => value["category"] = json!(plugin.claude_category),
            "codex" => {
                value["category"] = json!(plugin.codex_category);
                value["source"] = json!({"source": "local", "path": path});
            },
            "cursor" => (),
            _ => unreachable!(),
        }
        value
    });
    let mut value = json!({
        "name": "inventory-market",
        "owner": {"name": "Inventory Team"},
        "plugins": entries,
    });
    if host == "claude-code" {
        value["metadata"] = json!({
            "description": "Collection of review and release tools.",
            "version": "3.4.0",
        });
    }
    value
}

fn assert_json(path: &Path, expected: &Value) {
    let actual: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(&actual, expected, "{}", path.display());
}

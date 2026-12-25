use super::*;

#[test]
fn plugin_manifest_rejects_unknown_keys() {
    for bad in [
        "settings: {a: 1}\n",
        "name: x\n",
        "author:\n  name: a\n  twitter: b\n",
    ] {
        assert!(
            yaml_serde::from_str::<PluginManifest>(bad).is_err(),
            "must reject:\n{bad}"
        );
    }
    let full = "description: d\nversion: 1.0.0\ntargets:\n  supported: [claude-code]\n\
                mcp_servers: {}\nparameters:\n  tone:\n    type: string\n    default: x\n\
                author:\n  name: a\n  email: a@example.com\n  url: https://example.com\n\
                homepage: https://example.com/h\nrepository: https://example.com/r.git\n\
                license: MIT\nkeywords: [k1, k2]\n";
    let m: PluginManifest = yaml_serde::from_str(full).expect("full manifest parses");
    assert_eq!(m.keywords, ["k1", "k2"]);
    assert!(m.mcp_servers.is_some_and(|s| s.is_empty()));
    assert_eq!(m.author.map(|a| a.name).as_deref(), Some("a"));

    let empty: PluginManifest = yaml_serde::from_str("{}").unwrap();
    assert!(empty.mcp_servers.is_none() && empty.targets.is_none());
}

#[test]
fn marketplace_requires_name_and_owner_name() {
    assert!(yaml_serde::from_str::<Marketplace>("name: m\nowner:\n  name: o\n").is_ok());
    assert!(yaml_serde::from_str::<Marketplace>("name: m\n").is_err());
    assert!(yaml_serde::from_str::<Marketplace>("name: m\nowner: {email: e}\n").is_err());
    assert!(yaml_serde::from_str::<Marketplace>("name: m\nowner: {name: o}\nextra: 1\n").is_err());
}

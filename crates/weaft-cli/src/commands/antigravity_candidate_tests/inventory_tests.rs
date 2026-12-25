//! The candidate build against the portable inventory baseline.

use super::*;

#[path = "../../../tests/fixtures/port_inventory/support.rs"]
mod port_inventory;

#[test]
fn antigravity_inventory_matches_the_portable_baseline() {
    let baseline = port_inventory::fixture_root().join("expected/candidate/antigravity");
    for reverse in [false, true] {
        let fixture = port_inventory::Fixture::new(reverse);
        let out = fixture.out.to_str().unwrap();
        for flag in ["--sourcemap", "--zip"] {
            let output = invoke(
                &fixture.project,
                &["build", "--target", "antigravity", "--out", out, flag],
            );
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        fixture.assert_inventory("antigravity", &baseline).unwrap();
        for (plugin, display) in [("alpha", "Alpha Review"), ("beta", "Beta Release")] {
            let relative = Path::new("plugins").join(plugin);
            let package = fixture.out.join("antigravity").join(&relative);
            let manifest: serde_json::Value =
                serde_json::from_slice(&fs::read(package.join("plugin.json")).unwrap()).unwrap();
            assert_eq!(manifest["displayName"], display);
            assert_eq!(manifest["logo"], "assets/logo.png");
            assert_eq!(
                fs::read(package.join(manifest["logo"].as_str().unwrap())).unwrap(),
                fs::read(fixture.project.join(relative).join("icon.png")).unwrap()
            );
            for key in ["category", "documentation_url", "support_url", "interface"] {
                assert!(manifest.get(key).is_none(), "{plugin} emitted {key}");
            }
        }
    }
}

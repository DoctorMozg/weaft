//! Registry consistency between the core capability slice and the targets backend slice.
//!
//! ADR-0003 / C-REGISTRY model the host set as **two parallel ordered slices joined by id**: the
//! core slice is [`weaft_hosts::capability::all`]; the targets slice is [`weaft_targets::all_targets`].
//! Every declared host MUST have a backend and every backend MUST have a declared host, **in the
//! same order**. This test is the fail-closed gate for that invariant.
//!
//! It lives in `weaft-cli`, the top of the dependency direction cli → targets → core → hosts,
//! so it sees **both** slices through their public APIs: the core slice in `weaft-hosts` and
//! the targets slice in `weaft-targets`.
//!
//! It fails when a host is added to one slice but not the other, or in a different position.

use weaft_hosts::capability;
use weaft_targets::{all_targets, target_by_id};

/// The rule, stated once, reused in every failure message so a drift report reads as the policy.
const RULE: &str = "C-REGISTRY (ADR-0003): every declared host needs a backend and every backend \
     needs a declared host, listed in the SAME order in both slices.";

#[test]
fn core_and_targets_slices_have_identical_id_sequences() {
    // The headline invariant: the core capability slice and the targets backend slice must be equal
    // id-for-id AND in the same order. Comparing the two `Vec<&str>` as ordered sequences pins both
    // membership and ordering in one assertion (a set comparison would miss a reorder).
    let core_ids: Vec<&'static str> = capability::all().iter().map(|h| h.id).collect();
    let target_ids: Vec<&'static str> = all_targets().iter().map(|t| t.id()).collect();

    assert_eq!(
        core_ids, target_ids,
        "core capability slice and targets backend slice disagree.\n  \
         capability::all() ids = {core_ids:?}\n  all_targets()      ids = {target_ids:?}\n{RULE}",
    );
}

#[test]
fn every_declared_host_has_a_backend() {
    // Forward direction: for each host in the core slice, `target_by_id(host.id)` must resolve to a
    // backend that reports the same id. A host declared in the matrix with no registered backend is
    // a build-breaking drift.
    for host in capability::all() {
        let backend = target_by_id(host.id).unwrap_or_else(|| {
            panic!(
                "declared host `{}` has no registered backend (target_by_id returned None).\n{RULE}",
                host.id,
            )
        });
        assert_eq!(
            backend.id(),
            host.id,
            "target_by_id(\"{}\") resolved to a backend reporting id \"{}\" — the registry key and \
             the backend id must agree.\n{RULE}",
            host.id,
            backend.id(),
        );
    }
}

#[test]
fn every_backend_has_a_declared_host() {
    // Reverse direction: for each registered backend, `capability::by_id(backend.id())` must resolve
    // to a host with the same id. A backend with no matching matrix entry is the symmetric drift.
    for backend in all_targets() {
        let host = capability::by_id(backend.id()).unwrap_or_else(|| {
            panic!(
                "registered backend `{}` has no declared host (capability::by_id returned None).\n{RULE}",
                backend.id(),
            )
        });
        assert_eq!(
            host.id,
            backend.id(),
            "capability::by_id(\"{}\") resolved to a host reporting id \"{}\" — the backend id and \
             the matrix id must agree.\n{RULE}",
            backend.id(),
            host.id,
        );
    }
}

#[test]
fn both_slices_are_the_same_length() {
    // A length mismatch is the simplest possible drift (one slice gained a host the other did not).
    // Asserting it directly gives a crisp failure even before the per-id checks above run.
    let core_len = capability::all().len();
    let target_len = all_targets().len();
    assert_eq!(
        core_len, target_len,
        "capability::all() has {core_len} host(s) but all_targets() has {target_len} backend(s).\n{RULE}",
    );
}

#[test]
fn only_package_hosts_emit_package_files() {
    use std::path::PathBuf;
    use weaft_core::plugin::{Author, PluginManifest};
    use weaft_targets::PluginPackage;

    let manifest = PluginManifest {
        description: Some("Example plugin.".to_owned()),
        version: Some("1.0.0".to_owned()),
        author: Some(Author {
            name: "weaft".to_owned(),
            email: None,
            url: None,
        }),
        ..PluginManifest::default()
    };
    let pkg = PluginPackage {
        name: "p",
        manifest: &manifest,
        icon_path: None,
        files: vec![PathBuf::from("plugins/p/skills/s/SKILL.md")],
        inline: Vec::new(),
    };

    for backend in all_targets() {
        let host = backend.capabilities();
        let files = backend
            .package_files(backend.capabilities(), std::slice::from_ref(&pkg), None)
            .unwrap_or_else(|diags| panic!("host `{}` rejected valid package: {diags:?}", host.id));
        if let Some(manifest_path) = host.package.and_then(|spec| spec.manifest_path) {
            let expected = PathBuf::from("plugins/p").join(manifest_path);
            assert_eq!(
                files.len(),
                1,
                "host `{}` must emit one manifest when marketplace is None",
                host.id
            );
            assert_eq!(files[0].relative_path, expected);
            assert_eq!(files[0].plugin.as_deref(), Some("p"));
        } else {
            assert!(
                files.is_empty(),
                "host `{}` without manifest_path must return Ok([])",
                host.id
            );
        }
    }

    for id in ["agents-md", "antigravity", "pi"] {
        let backend = target_by_id(id).unwrap();
        let files = backend
            .package_files(backend.capabilities(), std::slice::from_ref(&pkg), None)
            .unwrap();
        assert!(files.is_empty(), "host `{id}` must return Ok([])");
    }
}

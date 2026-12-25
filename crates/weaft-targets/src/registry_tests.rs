//! The registry's host list: order, uniqueness and the join to the capability matrix.

use super::{all_targets, target_by_id, target_for_host};
use crate::package::PluginPackage;
use std::collections::BTreeSet;
use std::path::PathBuf;
use weaft_core::ir::{Author, PluginManifest};
use weaft_hosts::capability;

const HOST_IDS: [&str; 7] = [
    "claude-code",
    "cursor",
    "agents-md",
    "opencode",
    "codex",
    "antigravity",
    "pi",
];

#[test]
fn registry_lists_a_matching_backend_for_every_host_in_capability_order() {
    // ADR-0003 parallel slices: `all_targets` must follow `capability::all` order, and each
    // registry key must join its backend to the capability matrix of the same id.
    let target_ids: Vec<_> = all_targets().iter().map(|target| target.id()).collect();
    assert_eq!(target_ids, capability::known_ids());
    for host in capability::all() {
        let backend = target_by_id(host.id)
            .unwrap_or_else(|| panic!("target_by_id({:?}) must resolve", host.id));
        assert_eq!(backend.id(), host.id);
        assert_eq!(backend.capabilities().id, host.id);
    }
    let base = target_by_id("pi").expect("base Pi target");
    assert!(!base.capabilities().supports_subagents);
    let enabled = target_for_host(&capability::PI_SUBAGENTS).expect("Pi extension target");
    assert_eq!(enabled.id(), base.id());
    assert!(enabled.capabilities().supports_subagents);
}

#[test]
fn all_targets_and_the_capability_registry_list_the_seven_hosts_in_one_fixed_order() {
    let target_ids: Vec<_> = all_targets().iter().map(|target| target.id()).collect();
    let host_ids: Vec<_> = capability::all().iter().map(|host| host.id).collect();
    assert_eq!(target_ids, HOST_IDS);
    assert_eq!(host_ids, HOST_IDS);
}

#[test]
fn backend_ids_are_unique() {
    let targets = all_targets();
    let ids: BTreeSet<_> = targets.iter().map(|target| target.id()).collect();
    assert_eq!(ids.len(), targets.len());
}

/// The rule, stated once, reused in every failure message so a drift report reads as the policy.
const RULE: &str = "C-REGISTRY (ADR-0003): every declared host needs a backend and every backend \
     needs a declared host, listed in the SAME order in both slices.";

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
fn only_package_hosts_emit_package_files() {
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

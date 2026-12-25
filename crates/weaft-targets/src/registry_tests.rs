//! The registry's host list: order, uniqueness and the join to the capability matrix.

use super::{all_targets, target_by_id, target_for_host};
use std::collections::BTreeSet;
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

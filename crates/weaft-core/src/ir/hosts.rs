//! Host selection: which registered hosts a project or unit targets.

use super::manifest::ProjectInfo;
use super::project::Unit;
use std::collections::HashSet;
use weaft_hosts::capability::{self, HostCapabilities};

/// The hosts one `ProjectInfo` targets; an empty `supported` list means every implicit target.
pub fn info_hosts(info: &ProjectInfo) -> Vec<&'static HostCapabilities> {
    if info.targets.supported.is_empty() {
        capability::all()
            .iter()
            .filter(|host| host.implicit_target)
            .filter_map(|host| info.targets.host(host.id))
            .collect()
    } else {
        let mut seen = HashSet::new();
        info.targets
            .supported
            .iter()
            .filter_map(|id| info.targets.host(id))
            .filter(|host| seen.insert(host.id))
            .collect()
    }
}

/// A unit's effective hosts: the one host list compile, lint, tokens and assets all read.
pub fn unit_hosts(unit: Unit<'_>) -> Vec<&'static HostCapabilities> {
    info_hosts(unit.info())
}

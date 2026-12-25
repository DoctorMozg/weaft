//! Collision gate over the selected and conservatively reserved host inventory.

mod collisions;

use super::claims::{Claim, gate_path};
use super::pipeline::CompileOutput;
use crate::output::archive::inventory::portable_path_key;
use std::collections::{BTreeMap, BTreeSet};
use weaft_core::diag::Diagnostic;
use weaft_core::pipeline::resolve::Placement;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

/// One resolved artifact entry recorded for the collision gate (every unit, every artifact that
/// targets the host).
pub(crate) struct GateEntry {
    pub plugin: Option<String>,
    pub kind: ArtifactKind,
    pub name: String,
    pub placement: Placement,
}

#[derive(Default)]
pub(crate) struct RoleGates {
    pub(crate) host_blocked: bool,
    pub(crate) packages: BTreeSet<String>,
}

impl RoleGates {
    pub(crate) fn block_package(&mut self, name: &str) {
        self.packages.insert(name.to_owned());
    }
}

struct CollisionFindings<'a> {
    diagnostics: Vec<Diagnostic>,
    token_scope: Option<(&'a BTreeSet<String>, &'a mut RoleGates)>,
}

impl CollisionFindings<'_> {
    fn push<'a>(&mut self, diagnostic: Diagnostic, owners: impl IntoIterator<Item = &'a str>) {
        if let Some((relevant, gates)) = &mut self.token_scope {
            let mut owners = owners.into_iter().peekable();
            if owners.peek().is_none() {
                if relevant.is_empty() {
                    return;
                }
                gates.host_blocked = true;
            } else {
                let mut affected = false;
                for owner in owners {
                    if relevant.contains(owner) {
                        gates.block_package(owner);
                        affected = true;
                    }
                }
                if !affected {
                    return;
                }
            }
        }
        self.diagnostics.push(diagnostic);
    }
}

/// Check all package claims, or collisions involving companions in a flat build.
pub(crate) fn check(out: &CompileOutput) -> Vec<Diagnostic> {
    check_with_scope(out, None)
}

pub(crate) fn token_role_collisions(
    out: &CompileOutput,
    relevant: &BTreeSet<String>,
    gates: &mut RoleGates,
) -> Vec<Diagnostic> {
    check_with_scope(out, Some((relevant, gates)))
}

fn check_with_scope(
    out: &CompileOutput,
    token_scope: Option<(&BTreeSet<String>, &mut RoleGates)>,
) -> Vec<Diagnostic> {
    let mut collisions = CollisionFindings {
        diagnostics: Vec::new(),
        token_scope,
    };
    if out.is_collection {
        check_unnamespaced_packages(out, out.host.id, &mut collisions);
        check_collisions(out, false, &mut collisions);
    }
    if !out.companions.is_empty() {
        check_collisions(out, true, &mut collisions);
    }
    collisions.diagnostics
}

fn check_collisions(out: &CompileOutput, companions: bool, diags: &mut CollisionFindings<'_>) {
    let mut paths: BTreeMap<String, Vec<Claim<'_>>> = BTreeMap::new();
    for claim in out.claims() {
        let path = if companions {
            claim.destination_path()
        } else {
            gate_path(claim.path)
        };
        let key = if companions {
            portable_path_key(&path)
        } else {
            path
        };
        paths.entry(key).or_default().push(claim);
    }
    collisions::check_path_collisions(&paths, out.host.id, companions, diags);
    collisions::check_ancestor_conflicts(&paths, out.host.id, companions, diags);
}

type KindKey<'a> = (usize, &'a str);
type KindGroup<'a> = (ArtifactKind, BTreeSet<&'a str>);

/// Rule (a): `Package` entries of different plugins sharing `(kind, name)` when the host's plugin
/// cell has `namespaced == false`. `Inline` entries are excluded (weaft prefixes opencode ids).
fn check_unnamespaced_packages(
    out: &CompileOutput,
    host_id: &str,
    diags: &mut CollisionFindings<'_>,
) {
    let mut by_key: BTreeMap<KindKey<'_>, KindGroup<'_>> = BTreeMap::new();
    for entry in &out.entries {
        if entry.placement != Placement::Package {
            continue;
        }
        let Some(plugin) = entry.plugin.as_deref() else {
            continue;
        };
        if out.host.kinds.get(entry.kind).plugin.namespaced {
            continue;
        }
        by_key
            .entry((entry.kind.index(), entry.name.as_str()))
            .or_insert_with(|| (entry.kind, BTreeSet::new()))
            .1
            .insert(plugin);
    }

    for ((_, name), (kind, plugins)) in by_key {
        let names: Vec<&str> = plugins.into_iter().collect();
        for i in 0..names.len() {
            for j in (i + 1)..names.len() {
                let (a, b) = (names[i], names[j]);
                diags.push(Diagnostic::error(
                    &rules::WLP002,
                    format!(
                        "{} `{name}` is emitted by plugins `{a}` and `{b}`, and `{host_id}` does \
                         not namespace this kind inside plugins",
                        kind.serde_name()
                    ),
                ), [a, b]);
            }
        }
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;

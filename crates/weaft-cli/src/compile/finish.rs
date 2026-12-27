//! Resolving the final files of a host after the collision gate.

use super::findings::retains;
use super::merge::{Member, MemberKind, check_hard_bytes, merge_and_check};
use super::output::CompileOutput;
use super::plugin_filter::PluginFilter;
use super::withhold::withholds_target;
use crate::paths::filesystem_member_path;
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_core::diag::Diagnostic;
use weaft_hosts::rules::{self, Rule};

/// Rules core lint already reports. [`finish_target`] returns the compile's copies too, and the
/// lint command drops them so each finding appears once.
pub(crate) const COMPILE_OWNED: &[&Rule] = &[&rules::WLP001, &rules::WLP004, &rules::WLP014];

/// Resolve the final files after the collision gate. Legacy flat assets retain last-wins order.
pub(crate) fn finish_target(
    out: CompileOutput,
    filter: &PluginFilter,
) -> (BTreeMap<PathBuf, Member>, Vec<Diagnostic>) {
    let collisions = super::gate::check(&out);
    finish_target_with_collisions(out, filter, collisions)
}

pub(crate) fn finish_target_with_collisions(
    out: CompileOutput,
    filter: &PluginFilter,
    collisions: Vec<Diagnostic>,
) -> (BTreeMap<PathBuf, Member>, Vec<Diagnostic>) {
    // Lint collects these failures and keeps evaluating the remaining artifacts.
    let render_rejected = out
        .diags
        .iter()
        .any(|d| d.is_error() && (d.rule() == &rules::WLT001 || d.rule() == &rules::WLC003));
    let (mut members, merge_diags) = merge_and_check(out.specs);
    let mut byte_diags = Vec::new();
    for companion in out.companions {
        if companion.bytes.is_some() || companion.stream_source.is_some() {
            let bytes = companion.bytes.unwrap_or_default();
            if let Some(budget) = companion.budget {
                let path = filesystem_member_path(&companion.path);
                check_hard_bytes(&budget, bytes.len(), &path, out.host.id, &mut byte_diags);
            }
            members.insert(
                companion.path,
                Member {
                    contents: bytes,
                    sources: vec![companion.source],
                    mode: companion.mode,
                    kind: MemberKind::Companion {
                        plugin: companion.plugin,
                        icon: companion.icon,
                        stream_source: companion.stream_source,
                    },
                },
            );
        }
    }
    for asset in out.assets {
        if filter.includes(asset.plugin.as_deref()) {
            members.insert(asset.dest, Member::asset(asset.source, asset.mode));
        }
    }
    let mut diags: Vec<_> = collisions
        .into_iter()
        .chain(out.diags)
        .chain(merge_diags)
        .chain(byte_diags)
        .filter(|d| retains(filter, d))
        .chain(out.dependency_role_diags)
        .collect();
    if render_rejected || withholds_target(&diags) {
        discard_hook_route_notices(&mut diags);
    }
    (members, diags)
}

/// A withheld host completes no hook-route changes.
pub(crate) fn discard_hook_route_notices(diags: &mut Vec<Diagnostic>) {
    diags.retain(|d| d.rule() != &rules::WLH005);
}

#[cfg(test)]
#[path = "finish_tests.rs"]
mod tests;

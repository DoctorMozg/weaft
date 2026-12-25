//! Unknown target ids in `targets.supported` and `targets.<id>` override keys (WLF002).

use crate::diag::Diagnostic;
use crate::ir::{Artifact, Targets};
use weaft_hosts::capability;
use weaft_hosts::rules;

/// Validate both declared targets and override keys, which build otherwise ignores when unknown.
pub(super) fn check_ids(targets: &Targets, artifact: Option<&Artifact>, out: &mut Vec<Diagnostic>) {
    let ids = targets.supported.iter().map(|id| (id, "target"));
    let overrides = targets.overrides.keys().map(|id| (id, "override target"));
    for (id, label) in ids.chain(overrides) {
        if capability::by_id(id).is_none() {
            let diagnostic =
                Diagnostic::error(&rules::WLF002, format!("unknown {label} id `{id}`")).with_help(
                    format!("known targets: {}", capability::known_ids().join(", ")),
                );
            out.push(match artifact {
                Some(artifact) => {
                    diagnostic.with_artifact(artifact.kind, &artifact.frontmatter.name)
                },
                None => diagnostic.with_location("weaft.yaml"),
            });
        }
    }
}

#[cfg(test)]
#[path = "target_ids_tests.rs"]
mod tests;

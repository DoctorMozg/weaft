//! The stale-hook gate of a host's directory build (ADR-0027 D12, amended by ADR-0050).

mod retained;

use crate::compile::merge::Member;
use crate::compile::output::CompileOutput;
use crate::compile::plugin_filter::PluginFilter;
use crate::output::containment::inspect;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use weaft_core::diag::Diagnostic;
use weaft_core::ir::Project;
use weaft_core::pipeline::resolve::Placement;
use weaft_hosts::capability::{HostCapabilities, PluginDisposition};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::sourcemap::sidecar_path;

/// The selected plugins of one host's compile whose package could hold a discoverable hook.
pub(crate) struct HookOutputs {
    host: Option<&'static HostCapabilities>,
    selected: Vec<String>,
    complete: bool,
    declares_hooks: bool,
}

impl HookOutputs {
    pub(crate) fn capture(out: &CompileOutput, project: &Project, filter: &PluginFilter) -> Self {
        let cell = &out.host.kinds.get(ArtifactKind::Hook).plugin;
        let collection = project
            .collection
            .as_ref()
            .filter(|_| cell.disposition == PluginDisposition::Native);
        let selected = collection
            .into_iter()
            .flat_map(|collection| &collection.plugins)
            .filter(|plugin| filter.includes(Some(&plugin.name)))
            .map(|plugin| plugin.name.clone())
            .collect();
        let declares_hooks = out.entries.iter().any(|entry| {
            entry.kind == ArtifactKind::Hook
                && entry.placement == Placement::Package
                && entry
                    .plugin
                    .as_deref()
                    .is_some_and(|name| filter.includes(Some(name)))
        });
        Self {
            host: collection.map(|_| out.host),
            selected,
            complete: !filter.is_filtered(),
            declares_hooks,
        }
    }

    /// True when a selected plugin declares hooks for this host, even if they all dropped.
    pub(crate) fn carries_hooks(&self) -> bool {
        self.declares_hooks
    }

    /// The first stale or unsafe destination under `out`, as the host's one `WLH008` error.
    pub(crate) fn check(
        &self,
        out: &Path,
        members: &BTreeMap<PathBuf, Member>,
    ) -> miette::Result<Option<Diagnostic>> {
        let Some(host) = self.host else {
            return Ok(None);
        };
        // Windows can report a missing child when the output root is a file.
        if out.is_file() {
            miette::bail!(
                "inspecting output destination {}: expected a directory",
                out.display()
            );
        }
        if let Some(diag) = self.check_retained(out, host, members) {
            return Ok(Some(diag));
        }
        if !self.carries_hooks() {
            return Ok(None);
        }
        for member in members.keys() {
            if let Some(diag) = inspect(out, &Path::new(host.id).join(member), host.id)? {
                return Ok(Some(diag));
            }
        }
        inspect(out, &sidecar_path(Path::new(""), host.id), host.id)
    }
}

//! The stale-hook gate of a host's directory build (ADR-0027 D6 determinations 5 and 12).

use crate::compile::pipeline::CompileOutput;
use crate::compile::plugin_filter::PluginFilter;
use crate::output::containment::{exists, inspect, lstat};
use crate::paths::filesystem_member_path;
use std::path::{Path, PathBuf};
use weaft_core::diag::Diagnostic;
use weaft_core::ir::Project;
use weaft_core::ir::package_root;
use weaft_core::pipeline::resolve::Placement;
use weaft_hosts::capability::PluginDisposition;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;
use weaft_hosts::sourcemap::sidecar_path;

/// A selected plugin of a host that loads package hooks, recorded before empty hook results
/// are pruned from the plan, whether or not the plugin still declares a hook.
struct HookUnit {
    plugin: String,
    hook: PathBuf,
    declares_hook: bool,
    emits_hook: bool,
    packaged: bool,
}

/// The selected plugins of one host's compile whose package could hold a discoverable hook.
pub(crate) struct HookOutputs {
    units: Vec<HookUnit>,
}

impl HookOutputs {
    pub(crate) fn capture(out: &CompileOutput, project: &Project, filter: &PluginFilter) -> Self {
        let cell = &out.host.kinds.get(ArtifactKind::Hook).plugin;
        let plugins = match &project.collection {
            Some(collection) if cell.disposition == PluginDisposition::Native => {
                collection.plugins.as_slice()
            },
            _ => &[],
        };
        let units = plugins
            .iter()
            .map(|plugin| plugin.name.as_str())
            .filter(|plugin| filter.includes(Some(plugin)))
            .map(|plugin| {
                // The hook cell is the singleton `hooks/hooks.json`, so its path needs no name.
                let hook = package_root(plugin).join(cell.layout.path_template);
                let paths = out.package_paths.get(plugin);
                HookUnit {
                    plugin: plugin.to_owned(),
                    declares_hook: out.entries.iter().any(|entry| {
                        entry.kind == ArtifactKind::Hook
                            && entry.placement == Placement::Package
                            && entry.plugin.as_deref() == Some(plugin)
                    }),
                    emits_hook: paths.is_some_and(|paths| paths.contains(&hook)),
                    packaged: paths.is_some() || out.inline.contains_key(plugin),
                    hook,
                }
            })
            .collect();
        Self { units }
    }

    /// True when a selected plugin declares hooks for this host, even if they all dropped.
    pub(crate) fn carries_hooks(&self) -> bool {
        self.units.iter().any(|unit| unit.declares_hook)
    }

    /// The first stale or unsafe destination under `out`, as the host's one `WLH008` error.
    /// Every selected plugin is scanned for a leftover hook, even one whose `hooks/` source was
    /// deleted; link checks (and `members`) apply only on hosts that carry hooks.
    pub(crate) fn check<'a>(
        &self,
        out: &Path,
        host: &str,
        members: impl IntoIterator<Item = &'a PathBuf>,
    ) -> miette::Result<Option<Diagnostic>> {
        // Windows can report a missing child when the output root is a file.
        if !self.units.is_empty() && out.is_file() {
            miette::bail!(
                "inspecting output destination {}: expected a directory",
                out.display()
            );
        }
        let carries_hooks = self.carries_hooks();
        for unit in self.units.iter().filter(|unit| !unit.emits_hook) {
            let hook = Path::new(host).join(&unit.hook);
            if carries_hooks {
                if let Some(diag) = inspect(out, &hook, host)? {
                    return Ok(Some(diag.with_plugin(Some(&unit.plugin))));
                }
            }
            // A hookless host keeps the ordinary writer, so its leftover check follows links too.
            let leftover = if carries_hooks {
                lstat(&out.join(&hook))?.is_some()
            } else {
                exists(&out.join(&hook))?
            };
            if leftover {
                return Ok(Some(stale(host, unit)));
            }
        }
        if !carries_hooks {
            return Ok(None);
        }
        for member in members {
            if let Some(diag) = inspect(out, &Path::new(host).join(member), host)? {
                return Ok(Some(diag));
            }
        }
        inspect(out, &sidecar_path(Path::new(""), host), host)
    }
}

fn stale(host: &str, unit: &HookUnit) -> Diagnostic {
    let hook = filesystem_member_path(&Path::new(host).join(&unit.hook));
    let message = if unit.packaged {
        format!(
            "{host}: output withheld: `{hook}` is stale: plugin `{}` publishes no hook for \
             `{host}` now, but the host would still load this file",
            unit.plugin
        )
    } else {
        let package = filesystem_member_path(&Path::new(host).join(package_root(&unit.plugin)));
        format!(
            "{host}: output withheld: `{package}` is stale: plugin `{}` ships no package for \
             `{host}` now, but its earlier hook output `{hook}` is still discoverable",
            unit.plugin
        )
    };
    Diagnostic::error(&rules::WLH008, message)
        .with_host(host)
        .with_plugin(Some(&unit.plugin))
        .with_help("remove the stale output or build into a fresh `--out`")
}

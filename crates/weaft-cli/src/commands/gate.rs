//! Collision gate over the selected and conservatively reserved host inventory.

use super::archive::portable_path_key;
use super::build::{filesystem_member_path, normalize_separators};
use super::pipeline::{CompileOutput, FileOrigin, has_reference_roles};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use weaft_core::diag::Diagnostic;
use weaft_core::pipeline::resolve::Placement;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules;

/// Normalize a relative path for gate comparisons: `/` separators, collapsing `.` and empty
/// segments (so `a//b` and `./a/b` normalize to `a/b`).
fn gate_path(path: &Path) -> String {
    normalize_separators(path)
        .split('/')
        .filter(|seg| !seg.is_empty() && *seg != ".")
        .collect::<Vec<_>>()
        .join("/")
}

/// One resolved artifact entry recorded for the collision gate (every unit, every artifact that
/// targets the host).
pub(crate) struct GateEntry {
    pub plugin: Option<String>,
    pub kind: ArtifactKind,
    pub name: String,
    pub placement: Placement,
}

#[derive(Default)]
pub(super) struct RoleGates {
    pub(super) host_blocked: bool,
    pub(super) packages: BTreeSet<String>,
}

impl RoleGates {
    pub(super) fn block_package(&mut self, name: &str) {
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

pub(super) fn token_role_collisions(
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
    check_path_collisions(&paths, out.host.id, companions, diags);
    check_ancestor_conflicts(&paths, out.host.id, companions, diags);
}

type KindKey<'a> = (usize, &'a str);
type KindGroup<'a> = (ArtifactKind, BTreeSet<&'a str>);

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClaimKind {
    File,
    Merged,
    Asset,
    ReferenceRole,
}

impl ClaimKind {
    fn emitted(merge: bool, reference_role: bool) -> Self {
        if merge {
            Self::Merged
        } else if reference_role {
            Self::ReferenceRole
        } else {
            Self::File
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ClaimProvenance<'a> {
    pub plugin: Option<&'a str>,
    pub origin: FileOrigin,
    pub reserved: bool,
}

impl<'a> ClaimProvenance<'a> {
    fn local(plugin: Option<&'a str>) -> Self {
        Self {
            plugin,
            origin: FileOrigin::Local,
            reserved: false,
        }
    }
}

pub(super) fn reservation_exempt(a: ClaimProvenance<'_>, b: ClaimProvenance<'_>) -> bool {
    a.reserved
        && b.reserved
        && a.plugin.is_some()
        && a.plugin == b.plugin
        && (a.origin == FileOrigin::Shared || b.origin == FileOrigin::Shared)
}

pub(super) struct Claim<'a> {
    pub path: &'a Path,
    plugin: Option<&'a str>,
    pub(super) authored: Option<&'a str>,
    kind: ClaimKind,
    pub(super) companion: bool,
    pub(super) provenance: ClaimProvenance<'a>,
}

impl Claim<'_> {
    fn destination_path(&self) -> String {
        if self.kind == ClaimKind::Asset || self.companion {
            filesystem_member_path(self.path)
        } else {
            gate_path(self.path)
        }
    }
}

impl CompileOutput {
    pub(super) fn claims(&self) -> impl Iterator<Item = Claim<'_>> {
        let references = has_reference_roles(self.host);
        let is_role =
            move |plugin: Option<&str>, source: Option<&weaft_hosts::sourcemap::SourceEntry>| {
                references
                    && plugin.is_some()
                    && source.is_some_and(|s| s.kind == ArtifactKind::Subagent.serde_name())
            };
        self.specs
            .iter()
            .map(move |item| Claim {
                path: &item.spec.relative_path,
                plugin: item.spec.plugin.as_deref(),
                authored: item
                    .source
                    .as_ref()
                    .map(|source| source.source_path.as_str()),
                kind: ClaimKind::emitted(
                    item.spec.merge,
                    is_role(item.spec.plugin.as_deref(), item.source.as_ref()),
                ),
                companion: false,
                provenance: ClaimProvenance::local(item.spec.plugin.as_deref()),
            })
            .chain(self.unrendered.iter().map(move |item| {
                Claim {
                    path: &item.path,
                    plugin: item.plugin.as_deref(),
                    authored: item
                        .source
                        .as_ref()
                        .map(|source| source.source_path.as_str()),
                    kind: ClaimKind::emitted(
                        false,
                        is_role(item.plugin.as_deref(), item.source.as_ref()),
                    ),
                    companion: false,
                    provenance: ClaimProvenance::local(item.plugin.as_deref()),
                }
            }))
            .chain(self.assets.iter().map(|item| Claim {
                path: &item.dest,
                plugin: item.plugin.as_deref(),
                authored: Some(&item.source_path),
                kind: ClaimKind::Asset,
                companion: false,
                provenance: ClaimProvenance::local(item.plugin.as_deref()),
            }))
            .chain(self.companions.iter().map(|item| Claim {
                path: &item.path,
                plugin: item.plugin.as_deref(),
                authored: Some(&item.source.source_path),
                kind: ClaimKind::File,
                companion: true,
                provenance: ClaimProvenance {
                    plugin: item.plugin.as_deref(),
                    origin: item.origin,
                    reserved: item.reserved,
                },
            }))
    }
}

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

fn check_path_collisions(
    paths: &BTreeMap<String, Vec<Claim<'_>>>,
    host: &str,
    companions: bool,
    diags: &mut CollisionFindings<'_>,
) {
    for (path, claims) in paths {
        let mut owners = BTreeSet::new();
        for (i, a) in claims.iter().enumerate() {
            for b in &claims[i + 1..] {
                if companions != (a.companion || b.companion) {
                    continue;
                }
                if companions {
                    if reservation_exempt(a.provenance, b.provenance) {
                        continue;
                    }
                    diags.push(
                        companion_collision(host, a, b, "both write", &a.destination_path()),
                        [a.plugin, b.plugin].into_iter().flatten(),
                    );
                } else if a.kind == ClaimKind::ReferenceRole || b.kind == ClaimKind::ReferenceRole {
                    let beneficiary = if a.kind == ClaimKind::ReferenceRole {
                        a.plugin
                    } else {
                        b.plugin
                    };
                    let beneficiary = beneficiary.expect("reference roles belong to a package");
                    let source_a = a.authored.unwrap_or("generated output");
                    let source_b = b.authored.unwrap_or("generated output");
                    diags.push(Diagnostic::error(
                        if a.plugin == b.plugin { &rules::WLP015 } else { &rules::WLP002 },
                        format!("`{source_a}` and `{source_b}` both write `{path}` for beneficiary `{beneficiary}` on `{host}`"),
                    ), [a.plugin, b.plugin].into_iter().flatten());
                } else if !(a.kind == ClaimKind::Merged && b.kind == ClaimKind::Merged) {
                    owners.insert((a.plugin.min(b.plugin), a.plugin.max(b.plugin)));
                }
            }
        }
        for (a, b) in owners {
            diags.push(
                path_collision_diag(path, a, b, host),
                [a, b].into_iter().flatten(),
            );
        }
    }
}

fn companion_collision(
    host: &str,
    a: &Claim<'_>,
    b: &Claim<'_>,
    reason: &str,
    path: &str,
) -> Diagnostic {
    let rule = if a.plugin == b.plugin {
        &rules::WLP015
    } else {
        &rules::WLP002
    };
    let source_a = a.authored.unwrap_or("generated output");
    let source_b = b.authored.unwrap_or("generated output");
    Diagnostic::error(
        rule,
        format!("`{source_a}` and `{source_b}` {reason} `{path}` on `{host}`"),
    )
}

fn path_collision_diag(path: &str, a: Option<&str>, b: Option<&str>, host_id: &str) -> Diagnostic {
    if a == b {
        let msg = match a {
            Some(p) => format!("plugin `{p}` writes `{path}` twice on `{host_id}`"),
            None => format!("weaft.yaml writes `{path}` twice on `{host_id}`"),
        };
        Diagnostic::error(&rules::WLP015, msg)
    } else {
        let msg = match (a, b) {
            (Some(p1), Some(p2)) => {
                format!("plugins `{p1}` and `{p2}` both write `{path}` on `{host_id}`")
            },
            (None, Some(p)) | (Some(p), None) => {
                format!("weaft.yaml and plugin `{p}` both write `{path}` on `{host_id}`")
            },
            (None, None) => unreachable!("a != b"),
        };
        Diagnostic::error(&rules::WLP002, msg)
    }
}

/// A file may conflict with any proper path ancestor, even if the claims differ in depth.
fn check_ancestor_conflicts(
    paths: &BTreeMap<String, Vec<Claim<'_>>>,
    host: &str,
    companions: bool,
    diags: &mut CollisionFindings<'_>,
) {
    for (path, children) in paths {
        for (slash, _) in path.match_indices('/') {
            let ancestor = &path[..slash];
            let Some(parents) = paths.get(ancestor) else {
                continue;
            };
            let mut legacy_same_owner = None;
            let mut owners = BTreeSet::new();
            for parent in parents {
                for child in children {
                    if companions != (parent.companion || child.companion) {
                        continue;
                    }
                    if companions {
                        if reservation_exempt(parent.provenance, child.provenance) {
                            continue;
                        }
                        diags.push(
                            companion_collision(
                                host,
                                parent,
                                child,
                                "have a file/directory conflict at",
                                &parent.destination_path(),
                            ),
                            [parent.plugin, child.plugin].into_iter().flatten(),
                        );
                    } else {
                        *legacy_same_owner.get_or_insert(true) &= parent.plugin == child.plugin;
                        owners.extend([parent.plugin, child.plugin].into_iter().flatten());
                    }
                }
            }
            if let Some(same_owner) = legacy_same_owner {
                let rule = if same_owner {
                    &rules::WLP015
                } else {
                    &rules::WLP002
                };
                diags.push(Diagnostic::error(
                    rule,
                    format!("`{ancestor}` is written as a file on `{host}`, but `{path}` needs it as a directory"),
                ), owners);
            }
        }
    }
}

pub(crate) mod containment {
    //! Stale and unsafe destination checks and link-free writes for directory builds of hosts that
    //! carry hooks (ADR-0027 D6 determinations 5 and 12).

    use crate::commands::build::filesystem_member_path;
    use crate::commands::check_relative;
    use crate::commands::pipeline::CompileOutput;
    use crate::commands::plugin_filter::PluginFilter;
    use miette::{IntoDiagnostic, WrapErr};
    use std::io::{ErrorKind, Write};
    use std::path::{Path, PathBuf};
    use weaft_core::diag::Diagnostic;
    use weaft_core::ir::Project;
    use weaft_core::pipeline::resolve::Placement;
    use weaft_core::plugin::package_root;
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
        pub(crate) fn capture(
            out: &CompileOutput,
            project: &Project,
            filter: &PluginFilter,
        ) -> Self {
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

    /// Walk `relative` under the trusted `out` root without following links: every existing parent
    /// must be a real directory and an existing leaf a regular file.
    fn inspect(out: &Path, relative: &Path, host: &str) -> miette::Result<Option<Diagnostic>> {
        let mut path = out.to_path_buf();
        let mut shown = PathBuf::new();
        let mut components = relative.components().peekable();
        while let Some(component) = components.next() {
            path.push(component);
            shown.push(component);
            let Some(kind) = lstat(&path)? else {
                return Ok(None);
            };
            let leaf = components.peek().is_none();
            let reason = if kind.is_symlink() {
                "is linked, so writing through it could change files outside this host's planned output"
            } else if leaf && !kind.is_file() {
                "is non-regular (not a plain file), so it cannot be replaced safely"
            } else if !leaf && !kind.is_dir() {
                "is non-regular: a directory is expected there"
            } else {
                continue;
            };
            return Ok(Some(unsafe_destination(host, &shown, reason)));
        }
        Ok(None)
    }

    fn unsafe_destination(host: &str, shown: &Path, reason: &str) -> Diagnostic {
        let shown = filesystem_member_path(shown);
        Diagnostic::error(
            &rules::WLH008,
            format!("{host}: output withheld: `{shown}` {reason}"),
        )
        .with_host(host)
        .with_help("replace it with a plain file or directory, or build into a fresh `--out`")
    }

    fn lstat(path: &Path) -> miette::Result<Option<std::fs::FileType>> {
        match std::fs::symlink_metadata(path) {
            Ok(meta) => Ok(Some(meta.file_type())),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error)
                .into_diagnostic()
                .wrap_err_with(|| format!("inspecting output destination {}", path.display())),
        }
    }

    fn exists(path: &Path) -> miette::Result<bool> {
        path.try_exists()
            .into_diagnostic()
            .wrap_err_with(|| format!("inspecting output destination {}", path.display()))
    }

    /// Create `relative` under `root` one component at a time, refusing any existing component that
    /// is not a real directory (`create_dir_all` would follow a linked one).
    pub(crate) fn create_dirs(root: &Path, relative: &Path) -> miette::Result<()> {
        // The root is the invocation's own `--out` (or a host directory already verified under it).
        std::fs::create_dir_all(root)
            .into_diagnostic()
            .wrap_err_with(|| format!("creating {}", root.display()))?;
        let mut path = root.to_path_buf();
        for component in relative.components() {
            path.push(component);
            match std::fs::create_dir(&path) {
                Ok(()) => continue,
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {},
                Err(error) => {
                    return Err(error)
                        .into_diagnostic()
                        .wrap_err_with(|| format!("creating {}", path.display()));
                },
            }
            let real_dir = lstat(&path)?.is_some_and(|kind| kind.is_dir() && !kind.is_symlink());
            if !real_dir {
                return Err(miette::miette!(
                    "refusing to write under {}: it is no longer a real directory",
                    path.display()
                ));
            }
        }
        Ok(())
    }

    /// Write `contents` to `root/relative` through a fresh temporary file in the verified parent,
    /// renamed over the leaf so an existing link is replaced, never followed.
    pub(crate) fn write(
        root: &Path,
        relative: &Path,
        contents: &[u8],
        mode: u32,
    ) -> miette::Result<()> {
        check_relative(relative)?;
        // shortcut: parents are re-verified by path, not held open; move to openat-style no-follow
        // opens if builds must withstand a concurrent process swapping output directories.
        let parent = relative.parent().unwrap_or_else(|| Path::new(""));
        create_dirs(root, parent)?;
        let dir = root.join(parent);
        let path = root.join(relative);
        let mut staged = tempfile::NamedTempFile::new_in(&dir)
            .into_diagnostic()
            .wrap_err_with(|| format!("staging {}", path.display()))?;
        staged
            .write_all(contents)
            .into_diagnostic()
            .wrap_err_with(|| format!("staging {}", path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            staged
                .as_file()
                .set_permissions(std::fs::Permissions::from_mode(mode))
                .into_diagnostic()
                .wrap_err_with(|| format!("setting mode {mode:o} on {}", path.display()))?;
        }
        #[cfg(not(unix))]
        let _ = mode;
        staged
            .persist(&path)
            .into_diagnostic()
            .wrap_err_with(|| format!("publishing {}", path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{GateEntry, check};
    use crate::commands::pipeline::{AssetCopy, CompileOutput, TaggedSpec, Unrendered};
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use weaft_core::pipeline::emit::EmittedSpec;
    use weaft_core::pipeline::resolve::Placement;
    use weaft_hosts::capability::{self, HostCapabilities};
    use weaft_hosts::kind::ArtifactKind;
    use weaft_hosts::rules;

    #[test]
    fn exemption_keeps_selected_and_other_recipient_claims() {
        use super::{ClaimProvenance, reservation_exempt};
        use crate::commands::pipeline::FileOrigin::{Local, Shared};

        let shared = ClaimProvenance {
            plugin: Some("p"),
            origin: Shared,
            reserved: true,
        };
        let local = ClaimProvenance {
            plugin: Some("p"),
            origin: Local,
            reserved: true,
        };
        assert!(reservation_exempt(shared, local));
        assert!(reservation_exempt(local, shared));
        assert!(reservation_exempt(shared, shared));
        assert!(!reservation_exempt(local, local));
        assert!(!reservation_exempt(
            shared,
            ClaimProvenance {
                plugin: Some("q"),
                ..local
            }
        ));
        assert!(!reservation_exempt(
            shared,
            ClaimProvenance {
                reserved: false,
                ..local
            }
        ));
        assert!(!reservation_exempt(
            ClaimProvenance {
                plugin: None,
                ..local
            },
            ClaimProvenance {
                plugin: None,
                ..shared
            },
        ));
    }

    fn empty_out(host: &'static HostCapabilities) -> CompileOutput {
        CompileOutput {
            is_collection: true,
            host,
            specs: Vec::new(),
            diags: Vec::new(),
            dependency_role_diags: Vec::new(),
            assets: Vec::new(),
            inline: BTreeMap::new(),
            package_paths: BTreeMap::new(),
            unrendered: Vec::new(),
            companions: Vec::new(),
            omitted: Vec::new(),
            incomplete_companion_roots: Vec::new(),
            entries: Vec::new(),
        }
    }

    fn spec(path: &str, plugin: Option<&str>, merge: bool) -> TaggedSpec {
        TaggedSpec {
            spec: EmittedSpec {
                relative_path: PathBuf::from(path),
                contents: String::new(),
                merge,
                plugin: plugin.map(str::to_owned),
            },
            budget: None,
            host_id: "cursor",
            source: None,
        }
    }

    fn asset(dest: &str, plugin: Option<&str>) -> AssetCopy {
        AssetCopy {
            plugin: plugin.map(str::to_owned),
            source: PathBuf::from("src"),
            dest: PathBuf::from(dest),
            source_path: "src".to_owned(),
            mode: 0o644,
        }
    }

    fn entry(plugin: &str, kind: ArtifactKind, name: &str, placement: Placement) -> GateEntry {
        GateEntry {
            plugin: Some(plugin.to_owned()),
            kind,
            name: name.to_owned(),
            placement,
        }
    }

    #[test]
    fn gate_unit_rules() {
        check_rule_a_cases();
        check_rule_b_and_c_cases();
        check_rule_d_and_unrendered_cases();
    }

    fn check_rule_a_cases() {
        let cursor = capability::by_id("cursor").unwrap();
        let claude = capability::by_id("claude-code").unwrap();

        // (a) namespaced == false, two plugins -> one clash; each pair reported once.
        let mut out = empty_out(cursor);
        out.entries = vec![
            entry("beta", ArtifactKind::Skill, "shared", Placement::Package),
            entry("alpha", ArtifactKind::Skill, "shared", Placement::Package),
            entry("alpha", ArtifactKind::Skill, "shared", Placement::Package),
        ];
        let diags = check(&out);
        assert_eq!(diags.len(), 1, "got: {diags:#?}");
        assert_eq!(diags[0].rule(), &rules::WLP002);
        assert!(diags[0].plugin.is_none());
        assert!(diags[0].message.contains("skill `shared`"));
        assert!(diags[0].message.contains("`alpha` and `beta`"));

        // (a) namespaced == true (claude-code skills) -> none.
        let mut out = empty_out(claude);
        out.entries = vec![
            entry("alpha", ArtifactKind::Skill, "shared", Placement::Package),
            entry("beta", ArtifactKind::Skill, "shared", Placement::Package),
        ];
        assert!(check(&out).is_empty());

        // (a) Inline pair -> none (weaft prefixes opencode ids).
        let mut out = empty_out(cursor);
        out.entries = vec![
            entry("alpha", ArtifactKind::Skill, "shared", Placement::Inline),
            entry("beta", ArtifactKind::Skill, "shared", Placement::Inline),
        ];
        assert!(check(&out).is_empty());
    }

    fn check_rule_b_and_c_cases() {
        let cursor = capability::by_id("cursor").unwrap();
        let claude = capability::by_id("claude-code").unwrap();

        // (b) same path two plugins -> clash; same plugin -> duplicate; `a\b` vs `a/b` collide.
        let mut out = empty_out(cursor);
        out.specs = vec![
            spec(r"a\b", Some("alpha"), false),
            spec("a/b", Some("beta"), false),
            spec("dup/file.md", Some("alpha"), false),
            spec("dup/file.md", Some("alpha"), false),
            spec("dup/file.md", Some("alpha"), false),
        ];
        let diags = check(&out);
        assert_eq!(diags.len(), 2, "each pair once; got: {diags:#?}");
        assert_eq!(diags[0].rule(), &rules::WLP002);
        assert!(diags[0].message.contains("`a/b`"));
        assert_eq!(diags[1].rule(), &rules::WLP015);
        assert!(diags[1].message.contains("`dup/file.md`"));

        // (c) asset dest equal to a spec path -> duplicate; asset hitting a merged path -> clash;
        // duplicate `/` and leading `./` segments normalize before matching.
        let mut out = empty_out(claude);
        out.specs = vec![
            spec("./p//s/SKILL.md", Some("alpha"), false),
            spec("CLAUDE.md", Some("alpha"), true),
            spec("CLAUDE.md", Some("beta"), true),
        ];
        out.assets = vec![
            asset("p/s/SKILL.md", Some("alpha")),
            asset("CLAUDE.md", Some("beta")),
        ];
        let diags = check(&out);
        assert_eq!(diags.len(), 3, "got: {diags:#?}");
        assert!(
            diags
                .iter()
                .any(|d| d.rule() == &rules::WLP015 && d.message.contains("`p/s/SKILL.md`"))
        );
        assert!(
            diags
                .iter()
                .any(|d| d.rule() == &rules::WLP002 && d.message.contains("`CLAUDE.md`"))
        );
        assert!(
            diags
                .iter()
                .any(|d| d.rule() == &rules::WLP015 && d.message.contains("`CLAUDE.md`"))
        );
    }

    fn check_rule_d_and_unrendered_cases() {
        let cursor = capability::by_id("cursor").unwrap();
        let claude = capability::by_id("claude-code").unwrap();

        // (d) file/dir conflict: same owner -> duplicate; different owner -> clash; sibling -> none.
        let mut out = empty_out(claude);
        out.specs = vec![spec("p/s/SKILL.md", Some("alpha"), false)];
        out.assets = vec![
            asset("p/s/SKILL.md/n.txt", Some("alpha")),
            asset("p/s/SKILL.md-x/n.txt", Some("alpha")),
        ];
        let diags = check(&out);
        assert_eq!(diags.len(), 1, "sibling must not match; got: {diags:#?}");
        assert_eq!(diags[0].rule(), &rules::WLP015);
        assert!(diags[0].message.contains("`p/s/SKILL.md`"));
        assert!(diags[0].message.contains("`p/s/SKILL.md/n.txt`"));

        let mut out = empty_out(claude);
        out.specs = vec![spec("p/s/SKILL.md", Some("alpha"), false)];
        out.assets = vec![asset("p/s/SKILL.md/n.txt", Some("beta"))];
        let diags = check(&out);
        assert_eq!(diags.len(), 1, "got: {diags:#?}");
        assert_eq!(diags[0].rule(), &rules::WLP002);

        // unrendered path equal to another plugin's spec -> clash.
        let mut out = empty_out(cursor);
        out.specs = vec![spec(".codex/agents/r.toml", Some("alpha"), false)];
        out.unrendered = vec![Unrendered {
            plugin: Some("beta".into()),
            path: PathBuf::from(".codex/agents/r.toml"),
            source: None,
        }];
        let diags = check(&out);
        assert_eq!(diags.len(), 1, "got: {diags:#?}");
        assert_eq!(diags[0].rule(), &rules::WLP002);
        assert!(diags[0].message.contains("`.codex/agents/r.toml`"));
    }

    #[test]
    fn selected_variant_collides_with_an_excluded_reservation_at_the_same_destination() {
        use crate::commands::pipeline::{Companion, FileOrigin};
        use weaft_hosts::sourcemap::SourceEntry;

        // Valid collection packages have separate roots. Build the shared destination at the gate.
        let destination = "plugins/selected/skills/review/scripts/run.sh";
        let selected = "plugins/selected/skills/review/scripts/run##claude-code.sh";
        let excluded = "plugins/excluded/skills/review/scripts/run##claude-code.sh";
        let mut out = empty_out(capability::by_id("claude-code").unwrap());
        out.companions.push(Companion {
            path: PathBuf::from(destination),
            plugin: Some("selected".into()),
            source: SourceEntry {
                artifact: "review".into(),
                kind: "companion".into(),
                source_path: selected.into(),
            },
            bytes: Some(b"#!/bin/sh\n".to_vec()),
            mode: 0o755,
            budget: None,
            icon: false,
            origin: FileOrigin::Local,
            reserved: false,
        });
        assert!(check(&out).is_empty());

        out.companions.push(Companion {
            path: PathBuf::from(destination),
            plugin: Some("excluded".into()),
            source: SourceEntry {
                artifact: "review".into(),
                kind: "companion".into(),
                source_path: excluded.into(),
            },
            bytes: None,
            mode: 0o755,
            budget: None,
            icon: false,
            origin: FileOrigin::Local,
            reserved: true,
        });
        let diags = check(&out);
        assert_eq!(diags.len(), 1, "{diags:#?}");
        assert_eq!(diags[0].rule(), &rules::WLP002);
        assert!(
            [selected, excluded, destination, "claude-code"]
                .iter()
                .all(|text| diags[0].message.contains(text)),
            "{diags:#?}"
        );

        out.companions.last_mut().unwrap().path =
            PathBuf::from("plugins/excluded/skills/review/scripts/run.sh");
        assert!(check(&out).is_empty());
    }
}

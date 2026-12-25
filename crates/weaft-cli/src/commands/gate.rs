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
#[path = "gate_tests.rs"]
mod tests;

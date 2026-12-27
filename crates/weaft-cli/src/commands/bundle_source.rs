//! Pack a curated project as a source ZIP for runtime compilation.

use crate::compile::load;
use crate::compile::name_findings::shared_name_findings;
use crate::console::errln;
use crate::diagnostics::report;
use crate::output::archive::inventory::{EntryKind, validate_inventory};
use crate::output::archive::{ArchiveEntry, publish_archive};
use crate::paths::file_mode;
use miette::{IntoDiagnostic, Result, WrapErr, bail, miette};
#[cfg(unix)]
use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{self, Path, PathBuf};
use std::process::ExitCode;
use walkdir::{Metadata, WalkDir};
use weaft_core::companions::{SourceDiscovery, directory_root};
use weaft_core::diag::Diagnostic;
use weaft_core::ir::Project;

const MANIFEST: &str = "weaft.yaml";

#[derive(clap::Args)]
pub struct Args {
    /// Curated source directory containing weaft.yaml.
    source: PathBuf,
    /// Destination ZIP file outside the source directory.
    #[arg(long, value_name = "ZIP")]
    out: PathBuf,
}

pub fn run(args: &Args) -> Result<ExitCode> {
    let source = canonical_source(&args.source)?;
    let inventory = source_inventory(&source)?;
    let output = checked_destination(&source, &args.out, &inventory)?;
    validate_inventory(
        inventory
            .members
            .iter()
            .map(|(path, kind)| (path.as_path(), *kind)),
    )?;

    let project = load(&source.join(MANIFEST))?;
    let sources = SourceDiscovery::new(&project);
    if report(&source_diagnostics(&project, &sources)?).has_errors() {
        return Ok(ExitCode::FAILURE);
    }

    let assets: Vec<_> = project
        .units()
        .iter()
        .map(|unit| unit.source_dir().join("assets"))
        .collect();
    let declared_modes: std::collections::BTreeMap<_, _> = project
        .collection
        .iter()
        .flat_map(|collection| &collection.plugins)
        .flat_map(|plugin| &plugin.root_files.declared)
        .map(|file| (&file.source.authored, file.mode))
        .collect();
    let entries: Vec<_> = inventory
        .members
        .into_iter()
        .map(|(name, kind)| match kind {
            EntryKind::File => {
                let input = source.join(&name);
                let mode = declared_modes.get(&input).copied().unwrap_or_else(|| {
                    sources.logical_path(&input).map_or_else(
                        || {
                            assets
                                .iter()
                                .find_map(|root| input.strip_prefix(root).ok())
                                .map_or(0o644, file_mode)
                        },
                        |logical| file_mode(&logical),
                    )
                });
                ArchiveEntry::file(name, input).with_mode(mode)
            },
            EntryKind::Directory => ArchiveEntry::directory(name),
        })
        .collect();
    publish_archive(&output, &entries)?;
    errln!("bundled source project → {}", args.out.display());
    Ok(ExitCode::SUCCESS)
}

fn source_diagnostics(project: &Project, sources: &SourceDiscovery) -> Result<Vec<Diagnostic>> {
    let mut diagnostics = project.warnings.clone();
    diagnostics.extend(shared_name_findings(project, None));
    for unit in project.units() {
        if let Some(plugin) = unit.plugin {
            diagnostics.extend(plugin.root_files.files.diagnostics(unit, &plugin.dir, None));
        }
        for owner in unit.skills() {
            if let Some(root) = directory_root(unit, owner) {
                let discovered = sources.companions(owner, unit, false)?;
                diagnostics.extend(discovered.variants.diagnostics(unit, root, None));
            }
        }
    }
    Ok(diagnostics)
}

fn canonical_source(path: &Path) -> Result<PathBuf> {
    // A trailing slash or `/.` would make a metadata lookup follow a final link.
    let path = path.components().as_path();
    let metadata = walkdir::symlink_metadata(path)
        .into_diagnostic()
        .wrap_err_with(|| format!("could not inspect source directory {}", path.display()))?;
    if !metadata.is_dir() || is_link(&metadata) {
        bail!("source {} must be a real directory", path.display());
    }
    path.canonicalize()
        .into_diagnostic()
        .wrap_err_with(|| format!("could not resolve source directory {}", path.display()))
}

#[derive(Default)]
struct SourceInventory {
    members: Vec<(PathBuf, EntryKind)>,
    #[cfg(unix)]
    directories: HashSet<(u64, u64)>,
}

fn source_inventory(source: &Path) -> Result<SourceInventory> {
    let mut inventory = SourceInventory::default();
    #[cfg(unix)]
    inventory
        .directories
        .insert(directory_id(&walkdir::metadata(source).into_diagnostic()?));
    let mut has_manifest = false;
    for entry in WalkDir::new(source)
        .follow_root_links(false)
        .follow_links(false)
        .min_depth(1)
    {
        let entry = entry.into_diagnostic().wrap_err_with(|| {
            format!("could not enumerate source directory {}", source.display())
        })?;
        let input = entry.path();
        let metadata = entry
            .metadata()
            .into_diagnostic()
            .wrap_err_with(|| format!("could not inspect source entry {}", input.display()))?;
        let kind = if is_link(&metadata) {
            bail!("source entry {} is a link", input.display());
        } else if metadata.is_file() {
            EntryKind::File
        } else if metadata.is_dir() {
            #[cfg(unix)]
            inventory.directories.insert(directory_id(&metadata));
            EntryKind::Directory
        } else {
            bail!(
                "source entry {} is not a regular file or directory",
                input.display()
            );
        };
        let name = input
            .strip_prefix(source)
            .into_diagnostic()
            .wrap_err_with(|| {
                format!(
                    "source entry {} is outside the source root",
                    input.display()
                )
            })?;
        has_manifest |= kind == EntryKind::File && name.as_os_str() == MANIFEST;
        inventory.members.push((name.to_owned(), kind));
    }
    if !has_manifest {
        bail!(
            "source directory {} must contain a regular {MANIFEST} file",
            source.display()
        );
    }
    Ok(inventory)
}

fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use walkdir::os::windows::MetadataExt;

        // Junctions and other reparse points may report as ordinary directories.
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    metadata.is_symlink()
}

fn checked_destination(
    source: &Path,
    output: &Path,
    inventory: &SourceInventory,
) -> Result<PathBuf> {
    let Some(name) = output.file_name() else {
        bail!("output path {} must name a ZIP file", output.display());
    };
    if !output
        .as_os_str()
        .as_encoded_bytes()
        .ends_with(name.as_encoded_bytes())
    {
        bail!("output path {} must name a ZIP file", output.display());
    }
    let output = path::absolute(output)
        .into_diagnostic()
        .wrap_err_with(|| format!("could not resolve output path {}", output.display()))?;
    let parent = output
        .parent()
        .ok_or_else(|| miette!("output path {} has no parent directory", output.display()))?;
    let ancestor = existing_ancestor(parent)?;
    #[cfg(windows)]
    if windows_share(source) != windows_share(&ancestor) {
        bail!(
            "cannot verify output {} is outside source {} across Windows shares; use local paths or one share",
            output.display(),
            source.display()
        );
    }
    if ancestor.starts_with(source) || aliases_source(&ancestor, inventory)? {
        bail!(
            "output path {} must be outside source directory {}",
            output.display(),
            source.display()
        );
    }
    Ok(output)
}

#[cfg(windows)]
fn windows_share(path: &Path) -> Option<(&std::ffi::OsStr, &std::ffi::OsStr)> {
    use std::path::{Component, Prefix};

    let Component::Prefix(prefix) = path.components().next()? else {
        return None;
    };
    match prefix.kind() {
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => Some((server, share)),
        _ => None,
    }
}

fn existing_ancestor(mut path: &Path) -> Result<PathBuf> {
    loop {
        match path.symlink_metadata() {
            Ok(_) => {
                return path.canonicalize().into_diagnostic().wrap_err_with(|| {
                    format!("could not resolve output directory {}", path.display())
                });
            },
            Err(error) if error.kind() == ErrorKind::NotFound && path.file_name().is_some() => {
                path = path.parent().ok_or_else(|| {
                    miette!(
                        "output directory {} has no existing ancestor",
                        path.display()
                    )
                })?;
            },
            Err(error) => {
                return Err(error).into_diagnostic().wrap_err_with(|| {
                    format!("could not inspect output directory {}", path.display())
                });
            },
        }
    }
}

#[cfg(unix)]
fn directory_id(metadata: &Metadata) -> (u64, u64) {
    use walkdir::os::unix::MetadataExt;

    (metadata.dev(), metadata.ino())
}

#[cfg(unix)]
fn aliases_source(ancestor: &Path, source: &SourceInventory) -> Result<bool> {
    // A Unix mount can expose a source subdirectory at a different canonical path.
    for path in ancestor.ancestors() {
        let entry = walkdir::metadata(path)
            .into_diagnostic()
            .wrap_err_with(|| format!("could not inspect output ancestor {}", path.display()))?;
        if source.directories.contains(&directory_id(&entry)) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(not(unix))]
fn aliases_source(_ancestor: &Path, _source: &SourceInventory) -> Result<bool> {
    Ok(false)
}

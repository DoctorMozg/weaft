use crate::output::archive::inventory::{EntryKind, portable_path_key, validate_inventory};
use miette::{WrapErr, bail};
use std::path::Path;
use weaft_core::ir::Project;
use weaft_core::plugin::declared_files::{overlaps, reserved_paths, skill_companion_owner};
use weaft_hosts::capability;

/// The same portability rules apply even when the author only asks for directory output.
pub(super) fn validate(project: &Project) -> miette::Result<()> {
    for plugin in project
        .collection
        .iter()
        .flat_map(|collection| &collection.plugins)
    {
        let files = &plugin.root_files.declared;
        validate_inventory(
            files
                .iter()
                .map(|entry| (Path::new(&entry.path), EntryKind::File)),
        )
        .wrap_err_with(|| format!("plugin `{}` package_files", plugin.name))?;
        for entry in files {
            let key = portable_path_key(&entry.path);
            let skill_companion =
                entry.skill_owner.is_some() && skill_companion_owner(&key).is_some();
            for host in entry.targets.iter().filter_map(|id| capability::by_id(id)) {
                if let Some(path) = reserved_paths(host).find(|path| {
                    !(skill_companion && *path == "skills")
                        && overlaps(&key, &portable_path_key(path))
                }) {
                    bail!(
                        "plugin `{}` package_files path `{}` overlaps reserved path `{path}` for {}",
                        plugin.name,
                        entry.path,
                        host.id,
                    );
                }
            }
        }
    }
    Ok(())
}

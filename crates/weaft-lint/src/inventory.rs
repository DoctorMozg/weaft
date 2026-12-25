//! Collect the files of one invocation and derive the hosts they select.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::context::{
    CheckedFile, EmittedScope, PendingFallback, UnreadableCandidates, infer_hosts,
};
use crate::discovery::{Discovery, entry_reads};
use crate::emitted;
use crate::error::ToolError;
use crate::file_kind::{FileKind, codex_doc_kind};
use crate::hosts::resolve_host;
use crate::walk;

/// Keep report paths relative to the walk root in either mode.
pub(crate) struct Inventory {
    pub(crate) root: PathBuf,
    pub(crate) collection: walk::Collection,
    pub(crate) emitted: Option<EmittedScope>,
}

/// Use the selected host's compiler layout only for an explicit emitted scan.
pub(crate) fn discover(
    selection: Option<(&str, &Path)>,
    config_root: PathBuf,
    cwd: &Path,
    inputs: &[PathBuf],
    config: &Config,
) -> Result<Inventory, ToolError> {
    if let Some((host, dir)) = selection {
        let root = walk::resolve_root(cwd, Some(dir))?;
        let root = root
            .canonicalize()
            .map_err(|error| ToolError::io("resolve emitted root", &root, &error))?;
        let collected = emitted::collect(&root, host, &config.exclude)?;
        return Ok(Inventory {
            root,
            collection: collected.inventory,
            emitted: Some(collected.scope),
        });
    }
    Ok(Inventory {
        collection: walk::collect(
            &config_root,
            cwd,
            inputs,
            &config.exclude,
            config.hosts.as_deref(),
        )?,
        root: config_root,
        emitted: None,
    })
}

/// Installed primary readers select hosts unless the linter configuration supplies them.
pub(crate) fn native_hosts(
    config: &Config,
    files: &[CheckedFile],
    failures: &[walk::FileFailure],
    discovery: &Discovery,
) -> BTreeSet<&'static str> {
    if let Some(ids) = &config.hosts {
        return ids.iter().copied().collect();
    }
    let mut inferred = infer_hosts(files);
    inferred.extend(
        files
            .iter()
            .flat_map(|file| discovery.additional_target_layouts(&file.rel, file.kind))
            .map(|(host, _)| host),
    );
    inferred.extend(
        files
            .iter()
            .filter_map(|file| {
                let found = discovery.classify(&file.rel)?;
                // An Antigravity agent file alone does not establish Pi's extension is active.
                (found.automatic && found.entry.kind != FileKind::AntigravityAgent)
                    .then_some(found.entry)
            })
            .flat_map(|entry| entry.readers.iter().map(|reader| reader.host)),
    );
    inferred.extend(
        failures
            .iter()
            .filter(|failure| failure.regular)
            .filter_map(|failure| resolve_host(failure.entry?.primary?)),
    );
    inferred
}

/// Give the ordered Codex loader responsibility only when no other selected host reads the file.
pub(crate) fn resolve_file_failures(
    failures: Vec<walk::FileFailure>,
    hosts: &BTreeSet<&str>,
) -> Result<UnreadableCandidates, ToolError> {
    let mut unreadable = UnreadableCandidates::default();
    for failure in failures {
        if !hosts.contains("codex")
            || failure.entry.is_some_and(|entry| {
                hosts
                    .iter()
                    .any(|host| *host != "codex" && entry_reads(host, entry))
            })
        {
            return Err(failure.error);
        }
        if codex_doc_kind(&failure.abs).is_none() {
            unreadable.pending_fallbacks.insert(
                failure.rel,
                PendingFallback {
                    error: failure.error,
                    claimed_by_codex: Cell::new(false),
                },
            );
        }
        if failure.regular {
            unreadable.paths.push(failure.abs);
        }
    }
    Ok(unreadable)
}

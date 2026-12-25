//! The stages that turn one unit's artifacts into emissions and findings.
//!
//! Each stage reads the [`HostRun`](super::mode::HostRun) and writes only the pieces of the
//! compile it names: `intake` and `render` the artifact files, `hooks` the translated hook files,
//! `companions` and `plugin_files` the copied files, `roles` the subagent roles.

pub(super) mod companions;
pub(super) mod hooks;
pub(super) mod intake;
pub(super) mod plugin_files;
pub(super) mod render;
pub(super) mod roles;

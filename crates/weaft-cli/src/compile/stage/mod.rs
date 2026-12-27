//! The stages that turn one unit's artifacts into emissions and findings.
//!
//! `intake` and `render` handle the artifact files, `hooks` the translated hook files,
//! `companions` and `plugin_files` the copied files, `roles` the subagent roles. A stage takes
//! [`Built`](super::state::Built) when it uses findings, emissions and tokens; otherwise it takes
//! only the parts it uses.

pub(super) mod companions;
pub(super) mod hooks;
pub(super) mod intake;
pub(super) mod native_hooks;
pub(super) mod plugin_files;
pub(super) mod render;
pub(super) mod roles;

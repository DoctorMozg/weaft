//! Subagent roles a plugin reaches: what they report, publish and leave unreached.

mod collect;
mod publish;
mod unreached;

pub(in crate::compile) use collect::RoleReport;
pub(in crate::compile) use publish::publish_roles;
pub(in crate::compile) use unreached::{reserve_roles, unrepresented_role_findings};

//! Codex role resolution and the rendered dispatch graph for one beneficiary.

mod catalog;
mod launch;
mod lookup;
mod model;
mod run;

pub use catalog::has_direct_reference_dependency;
pub use lookup::{RoleLookup, ScopedCtx};
pub(super) use model::DispatchSite;
pub use model::{
    DependencyParameterError, DispatchRequest, ReachedRole, RoleFinding, RoleIdentity,
};
pub(super) use run::DispatchRun;

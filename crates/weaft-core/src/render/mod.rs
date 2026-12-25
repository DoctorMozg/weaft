//! Renders a compiled artifact to a host-specific string via minijinja.
//!
//! The files form a stack: error, context, values, condition, loader and inventory at the bottom,
//! then environment, `read_companion`, the dispatch state, operations and install, with artifact,
//! file and scoped on top. The one loop is artifact -> install -> `dispatch::launch` -> artifact:
//! a rendered body can call `dispatch()`, which renders a role through the same renderer.

mod artifact;
mod condition;
mod context;
mod dispatch;
mod environment;
mod error;
mod file;
mod install;
mod inventory;
mod loader;
mod operations;
mod read_companion;
mod scoped;
mod values;

pub use artifact::render;
pub use condition::{artifact_enabled_for, lint_artifact_enabled_for};
pub use context::{PluginView, RenderCtx};
pub use dispatch::{
    DependencyParameterError, DispatchRequest, ReachedRole, RoleFinding, RoleIdentity, RoleLookup,
    ScopedCtx, has_direct_reference_dependency,
};
pub use error::{is_operation_failure, is_raw_variant_include};
pub use file::{CompanionRender, render_companion, render_plugin_markdown};
pub use inventory::Inventory;
pub use scoped::{
    render_companion_scoped, render_plugin_markdown_scoped, render_scoped,
    render_shared_markdown_scoped,
};

#[cfg(test)]
mod companion_gating_tests;
#[cfg(test)]
mod companion_tests;
#[cfg(test)]
mod dispatch_context_tests;
#[cfg(test)]
#[path = "dispatch_tests/fixtures.rs"]
mod dispatch_fixtures;
#[cfg(test)]
mod dispatch_markdown_tests;
#[cfg(test)]
mod dispatch_native_tests;
#[cfg(test)]
mod dispatch_pins_tests;
#[cfg(test)]
mod dispatch_roles_tests;
#[cfg(test)]
mod dispatch_walk_tests;
#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod newline_tests;

//! Fixtures and helpers shared by the integration modules.

pub mod pin;
// The fixture also backs the unit tests under `src/`, so it stays outside this binary's tree.
#[path = "../../common/mod.rs"]
mod project;

pub use project::Tree as Project;

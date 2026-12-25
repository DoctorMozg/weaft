//! A skill's companion files: finding them, rendering them and planning their copies.

mod context;
mod outcome;
mod plan;
mod prepare;
mod probe;
mod validate;

pub(in crate::compile) use context::CompanionCx;
pub(in crate::compile) use outcome::{RenderedAt, RenderedCompanion, handle_companion_render};
pub(in crate::compile) use plan::reserve_artifact;
pub(in crate::compile) use validate::{validate_companions, validate_rejected_companions};

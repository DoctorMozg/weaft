//! A skill's companion files: finding them, rendering them and planning their copies.

mod context;
mod outcome;
mod plan;
mod prepare;
mod probe;

pub(in crate::compile) use context::CompanionCx;
pub(in crate::compile) use outcome::{RenderedAt, RenderedCompanion, handle_companion_render};
pub(in crate::compile) use probe::{validate_companions, validate_rejected_companions};

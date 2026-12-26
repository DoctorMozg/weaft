//! The pure stages of the ADR-0001 pipeline that live in `weaft-core`: they read only the
//! capability matrix and the IR.
//!
//! - [`resolve`] decides native / fold / drop and the effective kind of an `(artifact, host)` pair.
//! - [`map`] turns canonical fields into host-keyed, ordered output fields.
//! - [`emit`] computes the output path and merge flag from the layout template.
//!
//! `serialize` and the transform impls live in `weaft-targets`, and `merge` in `weaft-cli`, because
//! they pull in emission dependencies or need both crates' data.

pub(crate) mod denylist;
pub mod emit;
pub mod guards;
pub mod map;
pub mod overrides;
pub mod resolve;

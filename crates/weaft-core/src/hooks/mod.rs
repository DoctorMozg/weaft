//! Structured hook sources (ADR-0027 D6, ADR-0028 D7).
//!
//! A root's `hooks/hooks.json` is decoded in source order, validated against Claude Code's
//! documented shape plus the closed `targets` route grammar, and packed into one Hook artifact.
//! The translator in `weaft-targets` reads [`HookDocument`] without rendering its payload.

mod handler;
mod load;
mod model;
mod parse;
mod parser;

pub use model::{
    HookAdvisory, HookAdvisoryKind, HookDocument, HookEvent, HookGroup, HookHandler, RouteAction,
};
pub use weaft_hosts::ordered_json::JsonValue;

pub(crate) use load::load_hooks_dir;

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;

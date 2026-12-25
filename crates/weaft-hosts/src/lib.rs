//! weaft-hosts: the host capability registry shared by weaft and weaft-lint.
//!
//! Holds the (host × kind) [`capability`] matrix, the closed [`kind`] set, [`budget`]
//! checks, the approximate [`tokens`] counter, the [`serfmt`] format selector and the dated
//! [`model_aliases`] value tables.

pub mod budget;
pub mod capability;
pub mod hooks;
pub mod kind;
pub mod model_aliases;
pub mod operations;
pub mod ordered_json;
pub mod rules;
pub mod serfmt;
pub mod sourcemap;
pub mod tokens;
pub mod variants;

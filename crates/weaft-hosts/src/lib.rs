//! weaft-hosts: the host capability registry shared by weaft and weaft-lint.
//!
//! Holds the (host × kind) [`capability`] matrix, the closed [`kind`] set, [`budget`]
//! checks, the approximate [`tokens`] counter and the [`serfmt`] format selector.

pub mod budget;
pub mod capability;
pub mod kind;
pub mod operations;
pub mod rules;
pub mod serfmt;
pub mod sourcemap;
pub mod tokens;

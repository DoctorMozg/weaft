//! Lint rule IDs and configuration selectors shared by both tools.

mod model;
#[macro_use]
mod table;
mod selectors;

pub use model::{Alias, Category, ConfigIssue, Level, Owner, Rule, Scope, Status};
pub use selectors::{
    LevelResolution, PROFILES, SetResolution, inactive_profile, resolve_levels, resolve_set,
};
pub use table::*;

#[cfg(test)]
#[path = "rules_tests.rs"]
mod tests;

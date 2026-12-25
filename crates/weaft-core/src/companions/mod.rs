//! Discover the file inventory of a directory skill before any host-specific rendering.
//!
//! The files form a stack, bottom up: types, `variant_scope`, discovery, `include_scan`,
//! `skill_scan`, `token_probe`. Each imports only the files before it; `SourceDiscovery`'s
//! methods that scan a skill are declared in the files above it, as separate `impl` blocks.

mod discovery;
mod include_scan;
mod skill_scan;
mod token_probe;
mod types;
mod variant_scope;

#[cfg(test)]
pub(crate) use discovery::DISCOVERIES;
pub use discovery::SourceDiscovery;
pub(crate) use discovery::TemplateSelection;
pub(crate) use skill_scan::declared_fragments;
pub use skill_scan::discover;
pub use token_probe::{RejectedCompanionProbe, TokenCompanionProbe};
pub(crate) use types::RejectedCompanionInclude;
pub use types::{
    CompanionCandidate, CompanionDiscovery, CompanionFinding, directory_root,
    is_rejected_companion_include,
};

#[cfg(test)]
pub(crate) mod fixtures;
#[cfg(test)]
mod include_advisory_tests;
#[cfg(test)]
mod include_scan_tests;
#[cfg(test)]
mod skill_scan_tests;
#[cfg(all(test, unix))]
mod token_probe_alias_tests;
#[cfg(all(test, unix))]
mod token_probe_rejected_tests;
#[cfg(test)]
mod token_probe_tests;
#[cfg(all(test, unix))]
mod token_probe_unsafe_tests;

//! Plugin collections built as per-host packages (ADR-0012 as amended by ADR-0013).
//!
//! Everything here sits behind the `unstable-plugin-packages` cargo feature. Logic branches on
//! [`PLUGIN_PACKAGES`] (or on a collection existing, which only the parse gate can create) rather
//! than on `#[cfg]`, so a default build still compiles and lints every branch.

/// Whether this build accepts `plugins_dir:`. A default build rejects it at parse time.
pub const PLUGIN_PACKAGES: bool = cfg!(feature = "unstable-plugin-packages");

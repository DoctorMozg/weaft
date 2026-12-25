//! Loading authored artifacts: the kind-folder walk, skills in both forms, manifest singletons
//! and the parser that turns one file's text into an artifact.

pub(crate) mod artifact;
pub(crate) mod read;
pub(crate) mod singletons;
pub(crate) mod skills;
pub(crate) mod walk;

/// Source folders that must live inside a plugin once `plugins_dir:` is set.
pub(crate) const ROOT_SOURCES: [&str; 6] = [
    "skills",
    "agents",
    "instructions",
    "commands",
    "hooks",
    "assets",
];

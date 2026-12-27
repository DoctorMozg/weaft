//! The parsed in-memory form of a weaft project: a [`Project`] holds the `weaft.yaml` info plus
//! one kind-tagged `Vec<Artifact>`, and the plain data of plugin collections.

mod artifact;
mod collection;
mod hosts;
mod manifest;
pub(crate) mod model_profiles;
mod parameter;
mod project;
mod root_files;
mod shared_resource;
mod targets;
mod template_import;
mod user_config;

pub use artifact::{Agent, AgentMeta, Artifact, ArtifactMeta, SINGLETON_KEY, Skill, SkillMeta};
pub(crate) use collection::marks_literal_markdown;
pub use collection::{
    Author, ClaudeMarketplaceEntry, ClaudePluginTarget, CodexInterface, CodexPluginTarget,
    Collection, Marketplace, NativeHookDecl, Owner, PackageFileDecl, Plugin, PluginManifest,
    PluginTargets, package_root,
};
pub use hosts::{info_hosts, unit_hosts};
pub(crate) use manifest::INVALID_LINT_TAG;
pub use manifest::{Meta, PluginIdentity, ProjectInfo};
pub use model_profiles::{ModelProfiles, ModelSelection, ModelTier};
pub use parameter::Parameter;
pub use project::{Project, Unit};
pub use root_files::{DeclaredPackageFile, Icon, RootFiles};
pub use shared_resource::{SharedResource, SharedResourceDecl};
pub use targets::Targets;
pub use template_import::TemplateImport;
pub use user_config::{UserConfigDefault, UserConfigOption, UserConfigType};

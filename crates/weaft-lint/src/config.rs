//! Load the root configuration and resolve its selectors.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde::Deserialize;

use crate::finding::{Finding, Severity};
use crate::hosts::{
    resolve_host,
    rules::{self, ConfigIssue, Level, LevelResolution, Owner, SetResolution, WLF003},
    selectable_hosts,
};
use crate::run::ToolError;

const FILE_NAME: &str = "weaft-lint.toml";
const DOTFILE_NAME: &str = ".weaft-lint.toml";
const VERSION: u32 = 1;
pub(crate) const PORTABLE: &str = "portable";
pub(crate) const AUTHORING: &str = "authoring";

/// Codex settings supplied by the linter or by one project config layer.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodexConfig {
    /// Byte budget shared by the instructions in one chain.
    pub project_doc_max_bytes: Option<usize>,
    /// Ordered document names after the two built-in candidates.
    pub project_doc_fallback_filenames: Option<Vec<String>>,
}

impl CodexConfig {
    /// Keep valid Codex project settings when another recognized key is invalid.
    pub(crate) fn project_layer(bytes: &[u8]) -> (Self, Vec<String>) {
        const CAP: &str = "project_doc_max_bytes";
        const FALLBACKS: &str = "project_doc_fallback_filenames";

        let table = std::str::from_utf8(bytes)
            .map_err(|error| error.to_string())
            .and_then(|contents| {
                toml::from_str::<toml::Table>(contents).map_err(|error| error.to_string())
            });
        let table = match table {
            Ok(table) => table,
            Err(error) => {
                return (
                    Self::default(),
                    vec![format!("Invalid Codex config TOML: {error}")],
                );
            },
        };

        let mut settings = Self::default();
        let mut problems = Vec::new();
        if let Some(value) = table.get(CAP) {
            settings.project_doc_max_bytes =
                value.as_integer().and_then(|cap| usize::try_from(cap).ok());
            if settings.project_doc_max_bytes.is_none() {
                problems.push(format!(
                    "{CAP} must be a nonnegative byte count, got {value}"
                ));
            }
        }
        if let Some(value) = table.get(FALLBACKS) {
            settings.project_doc_fallback_filenames = value.as_array().and_then(|names| {
                names
                    .iter()
                    .map(|name| name.as_str().map(str::to_owned))
                    .collect()
            });
            if settings.project_doc_fallback_filenames.is_none() {
                problems.push(format!(
                    "{FALLBACKS} must be a list of filenames, got {value}"
                ));
            }
        }
        (settings, problems)
    }
}

/// Lint configuration after resolving host IDs and rule selectors.
pub struct Config {
    /// Supported version of the configuration schema.
    pub version: u32,
    /// Explicit host selection, including an empty override.
    pub hosts: Option<Vec<&'static str>>,
    /// Selected profile IDs.
    pub profiles: Vec<&'static str>,
    /// Root-relative prefixes skipped during walks.
    pub exclude: Vec<String>,
    /// Codex settings below project config in the precedence order.
    pub codex: CodexConfig,
    /// Resolved rule severity overrides.
    pub levels: LevelResolution,
    /// Rule suppressions by root-relative prefix.
    pub ignores: Vec<(String, SetResolution)>,
    profile_selectors: BTreeSet<String>,
}

impl Config {
    pub(crate) fn profile_notices(&self, profiles: &BTreeSet<&str>) -> Vec<Finding> {
        let active: Vec<_> = profiles.iter().copied().collect();
        self.profile_selectors
            .iter()
            .filter_map(|selector| {
                let profile = rules::inactive_profile(selector, &active)?;
                Some(notice(format!(
                    "Lint selector `{selector}` requires the `{profile}` profile"
                )))
            })
            .collect()
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: VERSION,
            hosts: None,
            profiles: Vec::new(),
            exclude: Vec::new(),
            codex: CodexConfig::default(),
            levels: rules::resolve_levels(rules::all(), Owner::WeaftLint, &[], &[]),
            ignores: Vec::new(),
            profile_selectors: BTreeSet::new(),
        }
    }
}

/// Authored values before IDs and selectors are validated.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    version: u32,
    hosts: Option<Vec<String>>,
    #[serde(default)]
    profiles: Vec<String>,
    #[serde(default)]
    exclude: Vec<String>,
    #[serde(default)]
    rules: BTreeMap<String, String>,
    #[serde(default)]
    ignore: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    codex: CodexConfig,
}

/// Read the canonical file or return the defaults with any config notices.
pub fn load(root: &Path) -> Result<(Config, Vec<Finding>), ToolError> {
    let path = root.join(FILE_NAME);
    let contents = match fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            // A dangling canonical link is still the selected config entry.
            match fs::symlink_metadata(&path) {
                Err(probe) if probe.kind() == ErrorKind::NotFound => return load_defaults(root),
                Err(probe) => return Err(ToolError::io("inspect config", &path, &probe)),
                Ok(_) => return Err(ToolError::io("read config", &path, &error)),
            }
        },
        Err(error) => return Err(ToolError::io("read config", &path, &error)),
    };
    let raw: ConfigFile =
        toml::from_str(&contents).map_err(|error| invalid_config(&error.to_string()))?;
    raw.resolve()
}

/// Detect the alternate name without interpreting its contents.
fn load_defaults(root: &Path) -> Result<(Config, Vec<Finding>), ToolError> {
    let dotfile = root.join(DOTFILE_NAME);
    let notices = match fs::symlink_metadata(&dotfile) {
        Ok(_) => vec![notice(format!(
            "`{DOTFILE_NAME}` was ignored. Use `{FILE_NAME}` to configure weaft-lint."
        ))],
        Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(ToolError::io("inspect config", &dotfile, &error)),
    };
    Ok((Config::default(), notices))
}

impl ConfigFile {
    /// Validate the input and retain each advisory registry issue as a finding.
    fn resolve(self) -> Result<(Config, Vec<Finding>), ToolError> {
        let mut config = Config {
            version: self.version,
            exclude: self.exclude,
            codex: self.codex,
            ..Config::default()
        };
        if config.version != VERSION {
            return Err(invalid_config(&format!(
                "unsupported version {}; expected {VERSION}",
                config.version
            )));
        }
        config.profiles = resolve_profiles(&self.profiles, FILE_NAME)?;
        if config.exclude.iter().any(String::is_empty) {
            return Err(invalid_config("exclude contains an empty path prefix"));
        }

        let mut notices = Vec::new();
        config.hosts = self
            .hosts
            .map(|ids| resolve_hosts(&ids, &mut notices))
            .transpose()?;
        config.profile_selectors.extend(
            self.rules
                .keys()
                .filter(|key| rules::inactive_profile(key, &[]).is_some())
                .cloned(),
        );
        config.levels = resolve_levels(self.rules)?;
        record_issues(config.levels.issues(), &mut notices)?;
        for (prefix, selectors) in self.ignore {
            if prefix.is_empty() {
                return Err(invalid_config("ignore contains an empty path prefix"));
            }
            config.profile_selectors.extend(
                selectors
                    .iter()
                    .filter(|key| rules::inactive_profile(key, &[]).is_some())
                    .cloned(),
            );
            let set = rules::resolve_set(rules::all(), Owner::WeaftLint, &[], &selectors);
            record_issues(set.issues(), &mut notices)?;
            config.ignores.push((prefix, set));
        }
        Ok((config, notices))
    }
}

/// Keep configured paths from matching sibling names that share the same initial letters.
pub(crate) fn path_prefix_matches(path: &str, prefix: &str) -> bool {
    path.strip_prefix(prefix).is_some_and(|rest| {
        !prefix.is_empty() && (rest.is_empty() || prefix.ends_with('/') || rest.starts_with('/'))
    })
}

/// Resolve hosts through the adapter and report a deprecated spelling when one was used.
fn resolve_hosts(
    ids: &[String],
    notices: &mut Vec<Finding>,
) -> Result<Vec<&'static str>, ToolError> {
    ids.iter()
        .map(|id| {
            let host = resolve_host(id).ok_or_else(|| {
                invalid_config(&format!(
                    "unknown or unavailable host `{id}`; supported hosts: {}",
                    selectable_hosts().join(", ")
                ))
            })?;
            if host != id {
                notices.push(notice(format!(
                    "host ID `{id}` is deprecated. Use `{host}`."
                )));
            }
            Ok(host)
        })
        .collect()
}

/// Resolve profile IDs independently of the host registry.
pub(crate) fn resolve_profiles(
    ids: &[String],
    source: &str,
) -> Result<Vec<&'static str>, ToolError> {
    ids.iter()
        .map(|id| {
            rules::PROFILES
                .iter()
                .copied()
                .find(|profile| profile == id)
                .ok_or_else(|| ToolError::new(format!("{source}: unknown profile `{id}`")))
        })
        .collect()
}

/// Parse the three user-facing levels before applying selector precedence.
fn resolve_levels(entries: BTreeMap<String, String>) -> Result<LevelResolution, ToolError> {
    let levels = entries
        .into_iter()
        .map(|(key, value)| {
            let level = Level::parse(&value).ok_or_else(|| {
                invalid_config(&format!(
                    "rules.{key} expects `off`, `warn` or `error`, got `{value}`"
                ))
            })?;
            Ok::<_, ToolError>((key, level))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rules::resolve_levels(
        rules::all(),
        Owner::WeaftLint,
        &[],
        &levels,
    ))
}

/// Separate invalid selectors from advisory registry issues for this tool.
fn record_issues(issues: &[ConfigIssue], notices: &mut Vec<Finding>) -> Result<(), ToolError> {
    for issue in issues {
        match issue {
            ConfigIssue::Unknown { .. }
            | ConfigIssue::OtherOwner { .. }
            | ConfigIssue::NotConfigurable { .. }
            | ConfigIssue::Conflict { .. } => return Err(invalid_config(&issue.message())),
            ConfigIssue::Retired { .. }
            | ConfigIssue::Redirected { .. }
            | ConfigIssue::Alias { .. }
            | ConfigIssue::NoOpSelector { .. } => notices.push(notice(issue.message())),
        }
    }
    Ok(())
}

/// Keep the diagnosed file visible in tool errors.
fn invalid_config(message: &str) -> ToolError {
    ToolError::new(format!("{FILE_NAME}: {message}"))
}

/// The registry fixes config notices at warning severity.
fn notice(message: String) -> Finding {
    Finding::new(&WLF003, Severity::Warning, FILE_NAME, message)
}

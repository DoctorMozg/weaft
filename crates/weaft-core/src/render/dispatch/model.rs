//! Role identities, requests and findings, and the state a lookup keeps between renders.

use crate::diag::{Diagnostic, WeftError};
use crate::profiles::RolePins;
use minijinja::{Error, ErrorKind};
use std::error::Error as _;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoleIdentity<'a> {
    pub owner: Option<&'a str>,
    pub name: &'a str,
    pub source_path: &'a Path,
}

#[derive(Debug, Clone)]
pub struct ReachedRole<'a> {
    pub identity: RoleIdentity<'a>,
    pub beneficiary: Option<&'a str>,
    pub body: String,
    pub pins: RolePins,
}

/// A dispatch callback reached by the latest render, even if lookup or rendering fails.
#[derive(Debug, Clone)]
pub struct DispatchRequest {
    pub role: String,
    pub caller: String,
    pub source: String,
    pub host: &'static str,
    pub beneficiary: Option<String>,
}

/// A mapped-value finding with the beneficiary kept separate from the diagnostic's source.
#[derive(Debug)]
pub struct RoleFinding<'a> {
    pub diagnostic: Diagnostic,
    pub beneficiary: Option<&'a str>,
}

/// A reached dependency's rejected parameter, owned by its index in `Project::units()`.
#[derive(Debug, thiserror::Error)]
#[error("{diagnostic}")]
pub struct DependencyParameterError {
    pub owner: usize,
    pub plugin: String,
    pub host: &'static str,
    pub(super) diagnostic: WeftError,
}

impl DependencyParameterError {
    #[must_use]
    pub fn from_render(error: &WeftError) -> Option<&Self> {
        let mut cause = error.source();
        while let Some(inner) = cause {
            if let Some(error) = inner.downcast_ref::<Self>() {
                return Some(error);
            }
            cause = inner.source();
        }
        None
    }

    #[must_use]
    pub fn diagnostic(&self) -> WeftError {
        let WeftError::ParamType {
            name,
            expected,
            got,
        } = &self.diagnostic
        else {
            unreachable!("dependency parameter errors contain only type mismatches");
        };
        WeftError::ParamType {
            name: name.clone(),
            expected,
            got: got.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RoleId {
    pub(super) owner: usize,
    pub(super) index: usize,
}

pub(super) struct RoleOutput {
    pub(super) body: String,
    pub(super) pins: RolePins,
}

#[derive(Default)]
pub(super) struct DispatchResults {
    pub(super) last_requests: Vec<DispatchRequest>,
    pub(super) attempted: Vec<RoleId>,
    pub(super) reached: Vec<(RoleId, RoleOutput)>,
    pub(super) findings: Vec<(RoleId, Vec<Diagnostic>)>,
}

pub(super) type Pending = Vec<(RoleId, Option<RoleOutput>)>;

#[derive(Clone)]
pub(crate) struct DispatchSite {
    pub host: &'static str,
    pub caller: String,
    pub source: String,
    pub in_skill: bool,
}

impl DispatchSite {
    pub(crate) fn error(&self, reason: impl std::fmt::Display) -> Error {
        Error::new(
            ErrorKind::InvalidOperation,
            format!(
                "{} dispatch from {} ({}): {reason}",
                self.host, self.caller, self.source
            ),
        )
    }
}

//! Parser state and the value checks shared by document and handler parsing.

use super::model::{HookAdvisory, HookAdvisoryKind};
use crate::diag::HookSourceError;
use std::path::Path;
use weaft_hosts::ordered_json::JsonValue;

pub(super) struct Parser<'a> {
    pub(super) path: &'a Path,
    pub(super) advisories: Vec<HookAdvisory>,
    pub(super) when: Option<String>,
}

type Members = [(String, JsonValue)];

impl Parser<'_> {
    pub(super) fn error(&self, pointer: &str, message: impl Into<String>) -> HookSourceError {
        HookSourceError {
            path: self.path.to_path_buf(),
            pointer: pointer.to_owned(),
            message: message.into(),
        }
    }

    pub(super) fn misplaced_targets(&self, pointer: &str) -> HookSourceError {
        self.error(pointer, "`targets` belongs on a handler, not here")
    }

    pub(super) fn advise(&mut self, pointer: String, kind: HookAdvisoryKind) {
        self.advisories.push(HookAdvisory {
            path: self.path.to_path_buf(),
            pointer,
            kind,
        });
    }

    pub(super) fn object<'v>(
        &self,
        value: &'v JsonValue,
        pointer: &str,
        what: &str,
    ) -> Result<&'v Members, HookSourceError> {
        match value {
            JsonValue::Object(members) => Ok(members),
            _ => Err(self.error(pointer, format!("{what} must be a JSON object"))),
        }
    }

    pub(super) fn string<'v>(
        &self,
        value: &'v JsonValue,
        pointer: &str,
        what: &str,
    ) -> Result<&'v str, HookSourceError> {
        match value {
            JsonValue::String(s) => Ok(s),
            _ => Err(self.error(pointer, format!("{what} must be a string"))),
        }
    }
}

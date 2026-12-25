//! What the collision gate found, and which packages it blocks when only counting tokens.

use std::collections::BTreeSet;
use weaft_core::diag::Diagnostic;

#[derive(Default)]
pub(crate) struct RoleGates {
    pub(crate) host_blocked: bool,
    pub(crate) packages: BTreeSet<String>,
}

impl RoleGates {
    pub(crate) fn block_package(&mut self, name: &str) {
        self.packages.insert(name.to_owned());
    }
}

pub(super) struct CollisionFindings<'a> {
    diagnostics: Vec<Diagnostic>,
    token_scope: Option<(&'a BTreeSet<String>, &'a mut RoleGates)>,
}

impl<'s> CollisionFindings<'s> {
    pub(super) fn new(token_scope: Option<(&'s BTreeSet<String>, &'s mut RoleGates)>) -> Self {
        Self {
            diagnostics: Vec::new(),
            token_scope,
        }
    }

    pub(super) fn into_diagnostics(self) -> Vec<Diagnostic> {
        self.diagnostics
    }

    pub(super) fn push<'a>(
        &mut self,
        diagnostic: Diagnostic,
        owners: impl IntoIterator<Item = &'a str>,
    ) {
        if let Some((relevant, gates)) = &mut self.token_scope {
            let mut owners = owners.into_iter().peekable();
            if owners.peek().is_none() {
                if relevant.is_empty() {
                    return;
                }
                gates.host_blocked = true;
            } else {
                let mut affected = false;
                for owner in owners {
                    if relevant.contains(owner) {
                        gates.block_package(owner);
                        affected = true;
                    }
                }
                if !affected {
                    return;
                }
            }
        }
        self.diagnostics.push(diagnostic);
    }
}

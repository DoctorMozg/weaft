//! What a host compile builds: its findings, its emissions and the `tokens` bookkeeping.

use super::{Emissions, RoleGuards, TokenState};
use weaft_core::diag::Diagnostic;

#[derive(Default)]
pub(crate) struct Built {
    // Findings are owned here and handed to the helpers that report, so their order stays visible.
    pub(crate) diags: Vec<Diagnostic>,
    pub(crate) role_guards: RoleGuards,
    pub(crate) emissions: Emissions,
    pub(crate) tokens: Option<TokenState>,
}

impl Built {
    pub(crate) fn new(tracks_tokens: bool) -> Self {
        Self {
            tokens: tracks_tokens.then(TokenState::default),
            ..Self::default()
        }
    }

    pub(crate) fn tokens_mut(&mut self) -> &mut TokenState {
        self.tokens.as_mut().expect("tokens compile")
    }

    pub(crate) fn is_token_relevant(&self, plugin: &str) -> bool {
        self.tokens
            .as_ref()
            .is_some_and(|tokens| tokens.is_relevant(plugin))
    }
}

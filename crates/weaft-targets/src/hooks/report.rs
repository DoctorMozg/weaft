//! Collects what one translation reports, in the order it happens.

use super::{
    HookContext, HookRouteNotice, HookTranslationAdvisory, HookTranslationError, RouteOutcome,
};
use weaft_core::hooks::{HookGroup, HookHandler};

/// Where a handler sits in the source document.
pub(super) struct Site<'s, 'd> {
    pub event: &'d str,
    pub group: &'d HookGroup,
    pub handler: &'d HookHandler,
    pub group_pointer: &'s str,
    pub pointer: String,
}

pub(super) struct Report<'a> {
    ctx: &'a HookContext<'a>,
    pub notices: Vec<HookRouteNotice>,
    pub advisories: Vec<HookTranslationAdvisory>,
    pub errors: Vec<HookTranslationError>,
}

impl<'a> Report<'a> {
    pub(super) fn new(ctx: &'a HookContext<'a>) -> Self {
        Self {
            ctx,
            notices: Vec::new(),
            advisories: Vec::new(),
            errors: Vec::new(),
        }
    }

    pub(super) fn error(&mut self, pointer: &str, reason: impl Into<String>) {
        self.errors.push(HookTranslationError {
            host: self.ctx.host,
            plugin: self.ctx.plugin.map(str::to_owned),
            source_path: self.ctx.source_path.to_path_buf(),
            pointer: pointer.to_owned(),
            reason: reason.into(),
        });
    }

    pub(super) fn notice(&mut self, site: &Site<'_, '_>, outcome: RouteOutcome) {
        self.notices.push(HookRouteNotice {
            host: self.ctx.host,
            plugin: self.ctx.plugin.map(str::to_owned),
            source_path: self.ctx.source_path.to_path_buf(),
            pointer: site.pointer.clone(),
            event: site.event.to_owned(),
            matcher: site.group.matcher.clone(),
            outcome,
        });
    }

    pub(super) fn omitted_cosmetic(&mut self, pointer: String, key: String) {
        self.advisories
            .push(HookTranslationAdvisory::OmittedCosmetic { pointer, key });
    }
}

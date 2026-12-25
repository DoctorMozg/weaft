//! The translation walk: routes each source handler (identity, move, replace, drop, adapt)
//! and hands the results to the output document.

use super::adapt::Adapters;
use super::handler::{Fields, HandlerRules};
use super::output::{Output, Slot, envelope, native_layout, source_layout};
use super::report::{Report, Site};
use super::{
    HookContext, HookTranslation, HookTranslationAdvisory, HookTranslationError, RouteOutcome,
    TranslatedHooks, matcher,
};
use crate::portable_hooks::RouteMode;
use weaft_core::hooks::{HookDocument, HookEvent, RouteAction};
use weaft_hosts::hooks::{
    HookDialect, HookEnvelope, HookEventRule, HookGrouping, TransitionAction,
};
use weaft_hosts::ordered_json::pointer_push;

/// Marks a failure already recorded in the report.
struct Reported;

/// Per-source-group state for identity handlers: layout is computed once, on first use.
enum GroupState {
    Pending,
    Ready,
    Failed,
}

struct Translator<'a, 'd> {
    dialect: &'a HookDialect,
    ctx: &'a HookContext<'a>,
    mode: RouteMode,
    adapters: Adapters,
    output: Output<'d>,
    report: Report<'a>,
}

/// Translate `doc` for one host in `mode`; any collected error fails the translation.
pub(super) fn run(
    doc: &HookDocument,
    dialect: &HookDialect,
    ctx: &HookContext<'_>,
    mode: RouteMode,
) -> Result<HookTranslation, Vec<HookTranslationError>> {
    let mut translator = Translator {
        dialect,
        ctx,
        mode,
        adapters: Adapters::default(),
        output: Output::default(),
        report: Report::new(ctx),
    };
    if dialect.envelope == HookEnvelope::PluginGroup && ctx.plugin.is_none() {
        translator.report.error(
            "",
            "this host groups hooks under a plugin name, but no plugin was given",
        );
    }
    for event in &doc.events {
        translator.event(event);
    }
    let Translator {
        adapters,
        output,
        mut report,
        ..
    } = translator;
    let output = output
        .into_events_object()
        .and_then(|events| envelope(events, doc, dialect, ctx.plugin, &mut report))
        .map(|document| TranslatedHooks {
            document,
            adapter_scripts: adapters.into_scripts(),
        });
    if !report.errors.is_empty() {
        return Err(report.errors);
    }
    if output.is_none() {
        report.advisories.push(HookTranslationAdvisory::Empty);
    }
    Ok(HookTranslation {
        output,
        notices: report.notices,
        advisories: report.advisories,
    })
}

impl<'a, 'd> Translator<'a, 'd> {
    fn handler_rules(&self) -> HandlerRules<'a> {
        HandlerRules {
            dialect: self.dialect,
            host: self.ctx.host,
        }
    }

    fn event(&mut self, event: &'d HookEvent) {
        let event_pointer = pointer_push("/hooks", &event.name);
        let mut identity: Option<Option<&'static HookEventRule>> = None;
        for (gi, group) in event.groups.iter().enumerate() {
            let group_pointer = pointer_push(&event_pointer, &gi.to_string());
            let flat = self.identity_flat(&event.name);
            let slot = self.output.open_group(&event.name, flat, group);
            let mut state = GroupState::Pending;
            for (hi, handler) in group.handlers.iter().enumerate() {
                let site = Site {
                    event: &event.name,
                    group,
                    handler,
                    group_pointer: &group_pointer,
                    pointer: pointer_push(&pointer_push(&group_pointer, "hooks"), &hi.to_string()),
                };
                let action = handler
                    .routes
                    .iter()
                    .find(|(host, _)| host == self.ctx.host)
                    .map(|(_, action)| action);
                match action {
                    Some(RouteAction::Adapt) => self.adapted(&site),
                    Some(RouteAction::Drop) => self.report.notice(&site, RouteOutcome::Dropped),
                    Some(RouteAction::Move { event: to }) if *to != event.name => {
                        self.moved(&site, to);
                    },
                    Some(RouteAction::Replace {
                        event: to,
                        matcher,
                        handler: replacement,
                    }) => self.replaced(&site, to, matcher.as_deref(), replacement),
                    Some(RouteAction::Move { .. }) | None => {
                        let rule = *identity
                            .get_or_insert_with(|| self.identity_rule(&event.name, &event_pointer));
                        self.identity(&site, rule, slot, &mut state);
                    },
                }
            }
        }
    }

    fn identity_flat(&self, event: &str) -> bool {
        self.dialect
            .event(event)
            .is_some_and(|rule| rule.grouping == HookGrouping::Flat)
    }

    /// The receiving rule for identity on `event`; `None` on the native dialect or after an error.
    fn identity_rule(&mut self, event: &str, pointer: &str) -> Option<&'static HookEventRule> {
        if self.dialect.native_source {
            return None;
        }
        match self.dialect.event(event) {
            Some(rule) if rule.identity => Some(rule),
            _ => {
                self.report.error(
                    pointer,
                    format!(
                        "no verified route for `{event}` on {}: it has no identity event there; \
                         add an explicit route or `drop: true`",
                        self.ctx.host
                    ),
                );
                None
            },
        }
    }

    fn identity(
        &mut self,
        site: &Site<'_, 'd>,
        rule: Option<&'static HookEventRule>,
        slot: Slot,
        state: &mut GroupState,
    ) {
        if self.dialect.native_source {
            if matches!(state, GroupState::Pending) {
                self.output.set_layout(slot, native_layout(site.group));
                *state = GroupState::Ready;
            }
            self.output.push_handler(slot, site.handler.fields.clone());
            return;
        }
        let Some(rule) = rule else { return };
        if matches!(state, GroupState::Pending) {
            match self.matcher(site, rule) {
                Ok(matcher) => {
                    self.output
                        .set_layout(slot, source_layout(site.group, matcher));
                    *state = GroupState::Ready;
                },
                Err(Reported) => *state = GroupState::Failed,
            }
        }
        // Fields are checked even after a matcher failure so every error is reported.
        let fields = self.handler_rules().fields(&mut self.report, site, rule);
        if let (GroupState::Ready, Some(fields)) = (&*state, fields) {
            self.output.push_handler(slot, fields);
        }
    }

    fn matcher(
        &mut self,
        site: &Site<'_, 'd>,
        rule: &HookEventRule,
    ) -> Result<Option<String>, Reported> {
        let pointer = pointer_push(site.group_pointer, "matcher");
        matcher::translate(
            self.dialect,
            self.ctx.host,
            site.group.matcher.as_deref(),
            rule,
        )
        .map_err(|reason| {
            self.report.error(&pointer, reason);
            Reported
        })
    }

    fn adapted(&mut self, site: &Site<'_, 'd>) {
        match self.adapters.plan(self.mode, self.dialect, self.ctx, site) {
            Ok(planned) => {
                if let Some(emission) = planned.emission {
                    self.output.push_routed(
                        emission.rule,
                        emission.native_matcher,
                        emission.fields,
                        (site.group, Some(site.handler)),
                    );
                }
                self.report.notice(
                    site,
                    RouteOutcome::Adapted {
                        event: planned.event.to_owned(),
                    },
                );
            },
            Err(reason) => self.report.error(&site.pointer, reason),
        }
    }

    fn moved(&mut self, site: &Site<'_, 'd>, to: &str) {
        let Some(rule) = self.route_rule(TransitionAction::Move, site, to) else {
            return;
        };
        let matcher = self.matcher(site, rule);
        let fields = self.handler_rules().fields(&mut self.report, site, rule);
        if let (Ok(matcher), Some(fields)) = (matcher, fields) {
            self.output
                .push_routed(rule, matcher, fields, (site.group, Some(site.handler)));
            self.report.notice(
                site,
                RouteOutcome::Moved {
                    event: rule.name.to_owned(),
                },
            );
        }
    }

    fn replaced(
        &mut self,
        site: &Site<'_, 'd>,
        to: &str,
        matcher: Option<&str>,
        replacement: &Fields,
    ) {
        let Some(rule) = self.route_rule(TransitionAction::Replace, site, to) else {
            return;
        };
        let handler_ok =
            self.handler_rules()
                .check_replacement(&mut self.report, replacement, &site.pointer);
        let matcher_ok = match matcher::check_native(self.ctx.host, matcher, rule) {
            Ok(()) => true,
            Err(reason) => {
                self.report.error(&site.pointer, reason);
                false
            },
        };
        if handler_ok && matcher_ok {
            self.output.push_routed(
                rule,
                matcher.map(str::to_owned),
                replacement.clone(),
                (site.group, Some(site.handler)),
            );
            self.report.notice(
                site,
                RouteOutcome::Replaced {
                    event: rule.name.to_owned(),
                    matcher: matcher.map(str::to_owned),
                },
            );
        }
    }

    /// The destination rule of an eligible `action` pair; an error when the host lacks it.
    fn route_rule(
        &mut self,
        action: TransitionAction,
        site: &Site<'_, '_>,
        to: &str,
    ) -> Option<&'static HookEventRule> {
        let verb = match action {
            TransitionAction::Move => "move",
            TransitionAction::Replace => "replacement",
        };
        if self.dialect.transition(action, site.event, to).is_none() {
            self.report.error(
                &site.pointer,
                format!(
                    "no eligible {verb} from `{}` to `{to}` on {} (routes are never remapped)",
                    site.event, self.ctx.host
                ),
            );
            return None;
        }
        let rule = self.dialect.event(to);
        if rule.is_none() {
            self.report.error(
                &site.pointer,
                format!("`{to}` is not a {} hook event", self.ctx.host),
            );
        }
        rule
    }
}

#[cfg(test)]
#[path = "translate_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "translate_route_tests.rs"]
mod route_tests;

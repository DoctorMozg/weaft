//! Hook translation (ADR-0027 D6, ADR-0028 D7): one parsed `hooks/hooks.json` to one host's
//! hook file, driven by the host's [`HookDialect`] data.
//!
//! Each handler resolves its explicit `targets.<host>` action first, then identity. There is no
//! implicit remap: a handler with no verified route is a host-local error.

use crate::portable_hooks::{RouteMode, command_route, command_script};
use std::fmt;
use std::path::{Path, PathBuf};
use weaft_core::hooks::{HookDocument, HookEvent, HookGroup, HookHandler, JsonValue, RouteAction};
use weaft_hosts::hooks::{
    CLAUDE_CODE_HOOKS, HookDialect, HookEnvelope, HookEventRule, HookGrouping, HookTimeout,
    MatcherDomain, TransitionAction,
};
use weaft_hosts::ordered_json::{encode_json, pointer_push};

/// Who the translation is for: host id, owning plugin and the source file.
#[derive(Debug, Clone, Copy)]
pub struct HookContext<'a> {
    pub host: &'static str,
    pub plugin: Option<&'a str>,
    pub source_path: &'a Path,
}

/// A successful translation: the host file (if any handler survived), route notices and advisories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookTranslation {
    /// `None` when every handler was dropped or the document had no handlers.
    pub output: Option<TranslatedHooks>,
    pub notices: Vec<HookRouteNotice>,
    pub advisories: Vec<HookTranslationAdvisory>,
}

/// The ordered output document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslatedHooks {
    document: JsonValue,
    adapter_scripts: Vec<String>,
}

impl TranslatedHooks {
    #[must_use]
    pub fn needs_adapter(&self) -> bool {
        !self.adapter_scripts.is_empty()
    }

    #[must_use]
    pub fn adapter_scripts(&self) -> &[String] {
        &self.adapter_scripts
    }

    /// Deterministic JSON bytes via [`encode_json`]: 2-space indented, object members in output
    /// order, number literals verbatim, trailing newline.
    #[must_use]
    pub fn to_json(&self) -> String {
        encode_json(&self.document)
    }
}

/// One admitted route action (D7 determination 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookRouteNotice {
    pub host: &'static str,
    pub plugin: Option<String>,
    pub source_path: PathBuf,
    /// Pointer of the routed handler.
    pub pointer: String,
    /// Authored source event.
    pub event: String,
    /// Authored source group matcher.
    pub matcher: Option<String>,
    pub outcome: RouteOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteOutcome {
    Moved {
        event: String,
    },
    Replaced {
        event: String,
        matcher: Option<String>,
    },
    Dropped,
    Adapted {
        event: String,
    },
}

/// A host-local translation failure for one handler, group, event or envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookTranslationError {
    pub host: &'static str,
    pub plugin: Option<String>,
    pub source_path: PathBuf,
    pub pointer: String,
    pub reason: String,
}

impl fmt::Display for HookTranslationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.host)?;
        if let Some(plugin) = &self.plugin {
            write!(f, " (plugin `{plugin}`)")?;
        }
        write!(f, ": {}", self.source_path.display())?;
        if !self.pointer.is_empty() {
            write!(f, " at {}", self.pointer)?;
        }
        write!(f, ": {}", self.reason)
    }
}

impl std::error::Error for HookTranslationError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookTranslationAdvisory {
    /// A cosmetic member the host has no field for was left out.
    OmittedCosmetic { pointer: String, key: String },
    /// Valid but empty result; no file is written.
    Empty,
}

/// Handler keys that only change presentation, so leaving them out cannot change behavior.
/// `once` is not one: it limits how often a handler runs.
const COSMETIC_KEYS: [&str; 1] = ["statusMessage"];
const PLUGIN_ROOT_TOKEN: &str = "CLAUDE_PLUGIN_ROOT";

/// Translate `doc` for one host. Every error is collected; any error fails the translation.
pub fn translate(
    doc: &HookDocument,
    dialect: &HookDialect,
    ctx: &HookContext<'_>,
) -> Result<HookTranslation, Vec<HookTranslationError>> {
    translate_with_mode(doc, dialect, ctx, RouteMode::Package)
}

/// Translate for isolated replay only. Candidate commands require pinned evidence before publication.
pub fn translate_candidate(
    doc: &HookDocument,
    dialect: &HookDialect,
    ctx: &HookContext<'_>,
) -> Result<HookTranslation, Vec<HookTranslationError>> {
    translate_with_mode(doc, dialect, ctx, RouteMode::Replay)
}

fn translate_with_mode(
    doc: &HookDocument,
    dialect: &HookDialect,
    ctx: &HookContext<'_>,
    mode: RouteMode,
) -> Result<HookTranslation, Vec<HookTranslationError>> {
    let mut translator = Translator {
        dialect,
        ctx,
        mode,
        adapters: Vec::new(),
        events: Vec::new(),
        notices: Vec::new(),
        advisories: Vec::new(),
        errors: Vec::new(),
    };
    if dialect.envelope == HookEnvelope::PluginGroup && ctx.plugin.is_none() {
        translator.error(
            "",
            "this host groups hooks under a plugin name, but no plugin was given",
        );
    }
    for event in &doc.events {
        translator.event(event);
    }
    let output = translator.envelope(doc).map(|document| {
        let mut adapter_scripts = Vec::new();
        for registration in translator.adapters {
            if !adapter_scripts.contains(&registration.script) {
                adapter_scripts.push(registration.script);
            }
        }
        TranslatedHooks {
            document,
            adapter_scripts,
        }
    });
    if !translator.errors.is_empty() {
        return Err(translator.errors);
    }
    if output.is_none() {
        translator.advisories.push(HookTranslationAdvisory::Empty);
    }
    Ok(HookTranslation {
        output,
        notices: translator.notices,
        advisories: translator.advisories,
    })
}

/// One member of an output group, in emission order.
#[derive(Debug, Clone, PartialEq, Eq)]
enum GroupMember {
    Matcher(String),
    Hooks,
    Extra(String, JsonValue),
}

type Fields = Vec<(String, JsonValue)>;

struct OutGroup<'d> {
    layout: Vec<GroupMember>,
    handlers: Vec<Fields>,
    /// The source group (and routed handler) this output came from; merges compare it.
    source: (&'d HookGroup, Option<&'d HookHandler>),
}

struct OutEvent<'d> {
    name: String,
    flat: bool,
    groups: Vec<OutGroup<'d>>,
}

/// Marks a failure already recorded in `Translator::errors`.
struct Reported;

/// Per-source-group state for identity handlers: layout is computed once, on first use.
enum GroupState {
    Pending,
    Ready,
    Failed,
}

struct AdapterRegistration {
    event: &'static str,
    native_matcher: Option<&'static str>,
    matcher: String,
    script: String,
    timeout: u64,
}

struct Translator<'a, 'd> {
    mode: RouteMode,
    adapters: Vec<AdapterRegistration>,
    dialect: &'a HookDialect,
    ctx: &'a HookContext<'a>,
    events: Vec<OutEvent<'d>>,
    notices: Vec<HookRouteNotice>,
    advisories: Vec<HookTranslationAdvisory>,
    errors: Vec<HookTranslationError>,
}

/// Where a handler sits in the source document.
struct Site<'s, 'd> {
    event: &'d str,
    group: &'d HookGroup,
    handler: &'d HookHandler,
    group_pointer: &'s str,
    pointer: String,
}

impl<'d> Translator<'_, 'd> {
    fn error(&mut self, pointer: &str, reason: impl Into<String>) {
        self.errors.push(HookTranslationError {
            host: self.ctx.host,
            plugin: self.ctx.plugin.map(str::to_owned),
            source_path: self.ctx.source_path.to_path_buf(),
            pointer: pointer.to_owned(),
            reason: reason.into(),
        });
    }

    fn notice(&mut self, site: &Site<'_, '_>, outcome: RouteOutcome) {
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

    /// The output event named `name`, appended on first contribution.
    fn out_event(&mut self, name: &str, flat: bool) -> usize {
        if let Some(i) = self.events.iter().position(|e| e.name == name) {
            return i;
        }
        self.events.push(OutEvent {
            name: name.to_owned(),
            flat,
            groups: Vec::new(),
        });
        self.events.len() - 1
    }

    fn event(&mut self, event: &'d HookEvent) {
        let event_pointer = pointer_push("/hooks", &event.name);
        let mut identity: Option<Option<&'static HookEventRule>> = None;
        for (gi, group) in event.groups.iter().enumerate() {
            let group_pointer = pointer_push(&event_pointer, &gi.to_string());
            // The source group's slot comes before its routed handlers; empty slots are pruned.
            let flat = self.identity_flat(&event.name);
            let e = self.out_event(&event.name, flat);
            self.events[e].groups.push(OutGroup {
                layout: Vec::new(),
                handlers: Vec::new(),
                source: (group, None),
            });
            let slot = (e, self.events[e].groups.len() - 1);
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
                    Some(RouteAction::Drop) => self.notice(&site, RouteOutcome::Dropped),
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
                self.error(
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
        (e, g): (usize, usize),
        state: &mut GroupState,
    ) {
        if self.dialect.native_source {
            if matches!(state, GroupState::Pending) {
                self.events[e].groups[g].layout = native_layout(site.group);
                *state = GroupState::Ready;
            }
            self.events[e].groups[g]
                .handlers
                .push(site.handler.fields.clone());
            return;
        }
        let Some(rule) = rule else { return };
        if matches!(state, GroupState::Pending) {
            let matcher_pointer = pointer_push(site.group_pointer, "matcher");
            match self.matcher(site.group.matcher.as_deref(), rule, &matcher_pointer) {
                Ok(matcher) => {
                    self.events[e].groups[g].layout = source_layout(site.group, matcher);
                    *state = GroupState::Ready;
                },
                Err(Reported) => *state = GroupState::Failed,
            }
        }
        if let (GroupState::Ready, Some(fields)) = (&*state, self.fields(site, rule)) {
            self.events[e].groups[g].handlers.push(fields);
        }
    }

    fn adapted(&mut self, site: &Site<'_, 'd>) {
        if let Err(reason) = self.adapt_command(site) {
            self.error(&site.pointer, reason);
        }
    }

    fn adapt_command(&mut self, site: &Site<'_, 'd>) -> Result<(), String> {
        let source_matcher = site.group.matcher.as_deref().unwrap_or_default();
        let (event, native_matcher, matcher) =
            command_route(self.mode, self.ctx.host, site.event, source_matcher)?;
        if self.ctx.plugin.is_none() {
            return Err("`adapt: true` requires a plugin command handler".into());
        }
        let script = Self::adapted_script(site, native_matcher.is_some())?;
        let outcome = RouteOutcome::Adapted {
            event: event.to_owned(),
        };
        let timeout = Self::adapter_timeout(site)?;
        let native_timeout = timeout
            .checked_add(1)
            .ok_or("adapter timeout exceeds host range")?;
        if let Some(existing) = self.adapters.iter().find(|registration| {
            registration.event == event
                && registration.script == script
                && (registration.native_matcher.is_none()
                    || native_matcher.is_none()
                    || registration.native_matcher == native_matcher)
        }) {
            if existing.matcher == matcher && existing.timeout == timeout {
                self.notice(site, outcome);
                return Ok(());
            }
            return Err(format!(
                "overlapping adapter registrations for {event} and {script:?} differ in matcher or timeout"
            ));
        }
        let fields = self.adapter_fields(site, &matcher, script, (timeout, native_timeout));
        let rule = self
            .dialect
            .event(event)
            .ok_or_else(|| format!("host is missing event {event}"))?;
        self.push_routed(rule, native_matcher.map(str::to_owned), fields, site);
        self.adapters.push(AdapterRegistration {
            event,
            native_matcher,
            matcher,
            script: script.to_owned(),
            timeout,
        });
        self.notice(site, outcome);
        Ok(())
    }

    fn adapter_fields(
        &self,
        site: &Site<'_, 'd>,
        matcher: &str,
        script: &str,
        (timeout, native_timeout): (u64, u64),
    ) -> Fields {
        let root = if self.ctx.host == "antigravity" {
            "."
        } else {
            "${CLAUDE_PLUGIN_ROOT}"
        };
        let command = format!(
            "python3 \"{root}/scripts/weaft-adapter.py\" {} '{}' '{matcher}' '{script}' {timeout}",
            self.ctx.host, site.event
        );
        let mut fields = vec![
            ("type".to_owned(), JsonValue::String("command".into())),
            ("command".to_owned(), JsonValue::String(command)),
            (
                "timeout".to_owned(),
                JsonValue::Number(native_timeout.to_string()),
            ),
        ];
        if self.ctx.host == "codex" {
            if let Some(message) = site.handler.get("statusMessage") {
                fields.push(("statusMessage".into(), message.clone()));
            }
        }
        fields
    }

    fn adapted_script(site: &Site<'_, 'd>, file_route: bool) -> Result<&'d str, String> {
        let source_matcher = site.group.matcher.as_deref().unwrap_or_default();
        if site.handler.handler_type() != "command" {
            return Err("`adapt: true` requires a plugin command handler".into());
        }
        if !site.group.extra.is_empty() {
            return Err("adapter cannot preserve unknown hook group controls".into());
        }
        for (key, value) in &site.handler.fields {
            match key.as_str() {
                "type" | "command" | "timeout" | "statusMessage" => {},
                "if" if file_route
                    && matches!(source_matcher, "Edit" | "Write")
                    && *value == JsonValue::String(format!("{source_matcher}(//**/*.md)")) => {},
                _ => return Err(format!("adapter cannot preserve handler field `{key}`")),
            }
        }
        let Some(JsonValue::String(command)) = site.handler.get("command") else {
            return Err("adapter requires a command".into());
        };
        command_script(command)
    }

    fn adapter_timeout(site: &Site<'_, 'd>) -> Result<u64, String> {
        match site.handler.get("timeout") {
            Some(JsonValue::Number(value)) => value.parse::<u64>().ok(),
            _ => match CLAUDE_CODE_HOOKS.event(site.event).map(|rule| rule.timeout) {
                Some(HookTimeout::Seconds(seconds)) => Some(u64::from(seconds)),
                _ => None,
            },
        }
        .filter(|seconds| *seconds > 0)
        .ok_or_else(|| {
            "adapter requires a positive timeout in seconds; set an explicit `timeout`".into()
        })
    }

    fn moved(&mut self, site: &Site<'_, 'd>, to: &str) {
        let Some(rule) = self.route_rule(TransitionAction::Move, site, to) else {
            return;
        };
        let matcher_pointer = pointer_push(site.group_pointer, "matcher");
        let matcher = self.matcher(site.group.matcher.as_deref(), rule, &matcher_pointer);
        let fields = self.fields(site, rule);
        if let (Ok(matcher), Some(fields)) = (matcher, fields) {
            self.push_routed(rule, matcher, fields, site);
            self.notice(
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
        let handler_ok = self.check_replacement(replacement, &site.pointer);
        let matcher_ok = self.check_native_matcher(matcher, rule, &site.pointer);
        if handler_ok && matcher_ok {
            self.push_routed(rule, matcher.map(str::to_owned), replacement.clone(), site);
            self.notice(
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
            self.error(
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
            self.error(
                &site.pointer,
                format!("`{to}` is not a {} hook event", self.ctx.host),
            );
        }
        rule
    }

    fn push_routed(
        &mut self,
        rule: &'static HookEventRule,
        matcher: Option<String>,
        fields: Fields,
        site: &Site<'_, 'd>,
    ) {
        let flat = rule.grouping == HookGrouping::Flat;
        let mut layout: Vec<GroupMember> = matcher.into_iter().map(GroupMember::Matcher).collect();
        layout.push(GroupMember::Hooks);
        let e = self.out_event(rule.name, flat);
        self.events[e].groups.push(OutGroup {
            layout,
            handlers: vec![fields],
            source: (site.group, Some(site.handler)),
        });
    }

    /// Translate a group matcher for `rule` (rule 6).
    fn matcher(
        &mut self,
        matcher: Option<&str>,
        rule: &HookEventRule,
        pointer: &str,
    ) -> Result<Option<String>, Reported> {
        let Some(matcher) = matcher else {
            return Ok(None);
        };
        if is_unscoped(matcher) {
            return Ok(Some(matcher.to_owned()));
        }
        let mapped = match (rule.grouping, rule.matcher) {
            (HookGrouping::Flat, _) | (_, MatcherDomain::Unscoped) => Err(format!(
                "scoped matcher `{matcher}` cannot reach `{}` on {}, which ignores matchers",
                rule.name, self.ctx.host
            )),
            (_, MatcherDomain::Native) => Ok(matcher.to_owned()),
            (_, MatcherDomain::Tools(verified)) => map_tokens(matcher, |token| {
                self.dialect
                    .matcher_map
                    .iter()
                    .find(|(from, _)| *from == token)
                    .map(|(_, to)| *to)
                    .or_else(|| verified.iter().copied().find(|v| *v == token))
            }),
            (_, MatcherDomain::Values(values)) => map_tokens(matcher, |token| {
                values.iter().copied().find(|v| *v == token)
            }),
        };
        mapped.map(Some).map_err(|reason| {
            self.error(pointer, reason);
            Reported
        })
    }

    /// A native replacement matcher is emitted verbatim; check it fits `rule`'s domain.
    fn check_native_matcher(
        &mut self,
        matcher: Option<&str>,
        rule: &HookEventRule,
        pointer: &str,
    ) -> bool {
        let Some(matcher) = matcher.filter(|m| !is_unscoped(m)) else {
            return true;
        };
        let admitted = match (rule.grouping, rule.matcher) {
            (HookGrouping::Flat, _) | (_, MatcherDomain::Unscoped) => &[][..],
            (_, MatcherDomain::Native) => return true,
            (_, MatcherDomain::Tools(list) | MatcherDomain::Values(list)) => list,
        };
        if matcher.split('|').all(|token| admitted.contains(&token)) {
            return true;
        }
        self.error(
            pointer,
            format!(
                "replacement matcher `{matcher}` is not a verified {} matcher for `{}`",
                self.ctx.host, rule.name
            ),
        );
        false
    }

    /// Translate a source handler's fields for `rule` (rules 7-9). `None` after an error.
    fn fields(&mut self, site: &Site<'_, '_>, rule: &HookEventRule) -> Option<Fields> {
        let handler = site.handler;
        let errors_before = self.errors.len();
        let handler_type = handler.handler_type();
        if !self.dialect.handler_types.contains(&handler_type) {
            self.error(
                &pointer_push(&site.pointer, "type"),
                format!(
                    "handler type `{handler_type}` is not supported on {}",
                    self.ctx.host
                ),
            );
        }
        let mut fields = Fields::new();
        for (key, value) in &handler.fields {
            let pointer = pointer_push(&site.pointer, key);
            if self.dialect.handler_fields.contains(&key.as_str()) {
                let value = match (key.as_str(), value) {
                    ("command", JsonValue::String(command)) => {
                        JsonValue::String(self.command(command, &pointer)?)
                    },
                    _ => value.clone(),
                };
                fields.push((key.clone(), value));
            } else if COSMETIC_KEYS.contains(&key.as_str()) {
                self.advisories
                    .push(HookTranslationAdvisory::OmittedCosmetic {
                        pointer,
                        key: key.clone(),
                    });
            } else {
                self.error(
                    &pointer,
                    format!(
                        "`{key}` is an execution control {} does not verify; drop or route this handler",
                        self.ctx.host
                    ),
                );
            }
        }
        if handler.get("timeout").is_none() {
            if let Some(timeout) = self.carried_timeout(site, rule) {
                fields.push(("timeout".to_owned(), timeout));
            }
        }
        (self.errors.len() == errors_before).then_some(fields)
    }

    /// The source default timeout made explicit when the destination default differs (rule 8).
    fn carried_timeout(&mut self, site: &Site<'_, '_>, rule: &HookEventRule) -> Option<JsonValue> {
        // An event Claude does not document has no source default to preserve.
        let source = CLAUDE_CODE_HOOKS.event(site.event)?.timeout;
        if let (HookTimeout::Seconds(from), HookTimeout::Seconds(to)) = (source, rule.timeout) {
            return (from != to).then(|| JsonValue::Number(from.to_string()));
        }
        self.error(
            &site.pointer,
            format!(
                "`{}` to `{}` on {} has a constrained default timeout; set an explicit `timeout`",
                site.event, rule.name, self.ctx.host
            ),
        );
        None
    }

    /// Rewrite a leading plugin-root prefix (rule 9). `None` after an error.
    fn command(&mut self, command: &str, pointer: &str) -> Option<String> {
        let rewritten = self
            .dialect
            .command_root
            .iter()
            .find_map(|(prefix, to)| {
                command
                    .strip_prefix(prefix)
                    .map(|rest| format!("{to}{rest}"))
            })
            .unwrap_or_else(|| command.to_owned());
        if !self.dialect.command_root.is_empty() && rewritten.contains(PLUGIN_ROOT_TOKEN) {
            self.error(
                pointer,
                format!(
                    "only a leading ${{{PLUGIN_ROOT_TOKEN}}} can be rewritten for {}",
                    self.ctx.host
                ),
            );
            return None;
        }
        Some(rewritten)
    }

    /// A replacement handler is native to the host; check its keys, type and command (rule 4).
    fn check_replacement(&mut self, handler: &Fields, pointer: &str) -> bool {
        let errors_before = self.errors.len();
        let get = |key: &str| handler.iter().find(|(k, _)| k == key).map(|(_, v)| v);
        for (key, _) in handler {
            if !self.dialect.handler_fields.contains(&key.as_str()) {
                self.error(
                    pointer,
                    format!(
                        "replacement key `{key}` is not a {} handler key",
                        self.ctx.host
                    ),
                );
            }
        }
        let handler_type = match get("type") {
            Some(JsonValue::String(t)) => Some(t.as_str()),
            Some(_) => None,
            None => self.dialect.default_handler_type,
        };
        match handler_type {
            Some(t) if self.dialect.handler_types.contains(&t) => {
                let command_ok =
                    matches!(get("command"), Some(JsonValue::String(c)) if !c.trim().is_empty());
                if t == "command" && !command_ok {
                    self.error(
                        pointer,
                        "a replacement `command` handler needs a nonblank `command`",
                    );
                } else if let Some(JsonValue::String(c)) = get("command") {
                    if !self.dialect.command_root.is_empty() && c.contains(PLUGIN_ROOT_TOKEN) {
                        self.error(
                            pointer,
                            format!(
                                "a native {} command cannot use ${{{PLUGIN_ROOT_TOKEN}}}",
                                self.ctx.host
                            ),
                        );
                    }
                }
            },
            _ => self.error(
                pointer,
                format!(
                    "the replacement handler needs a `type` supported on {}",
                    self.ctx.host
                ),
            ),
        }
        self.errors.len() == errors_before
    }

    /// Wrap the surviving events in the host envelope (rule 11). `None` when nothing survived.
    fn envelope(&mut self, doc: &HookDocument) -> Option<JsonValue> {
        let events = self.events_object()?;
        match self.dialect.envelope {
            HookEnvelope::HooksWrapper if self.dialect.native_source => {
                let members = doc
                    .member_order
                    .iter()
                    .filter_map(|key| {
                        let value = match key.as_str() {
                            "description" => JsonValue::String(doc.description.clone()?),
                            "hooks" => events.clone(),
                            _ => doc.extra.iter().find(|(k, _)| k == key)?.1.clone(),
                        };
                        Some((key.clone(), value))
                    })
                    .collect();
                Some(JsonValue::Object(members))
            },
            HookEnvelope::HooksWrapper => {
                let description = doc
                    .description
                    .clone()
                    .map(|d| ("description".to_owned(), JsonValue::String(d)));
                let hooks = ("hooks".to_owned(), events);
                Some(JsonValue::Object(
                    description.into_iter().chain([hooks]).collect(),
                ))
            },
            HookEnvelope::PluginGroup => {
                if doc.description.is_some() {
                    self.advisories
                        .push(HookTranslationAdvisory::OmittedCosmetic {
                            pointer: "/description".to_owned(),
                            key: "description".to_owned(),
                        });
                }
                let plugin = self.ctx.plugin?.to_owned();
                Some(JsonValue::Object(vec![(plugin, events)]))
            },
        }
    }

    /// Prune empty groups and events, merge groups translation made equal, and build the
    /// events object (rule 10). `None` when no handler survived.
    fn events_object(&mut self) -> Option<JsonValue> {
        let mut out = Vec::new();
        for event in std::mem::take(&mut self.events) {
            let mut kept: Vec<OutGroup<'_>> = Vec::new();
            for group in event.groups.into_iter().filter(|g| !g.handlers.is_empty()) {
                let merged = !event.flat
                    && kept.iter().any(|k| {
                        k.layout == group.layout
                            && k.handlers == group.handlers
                            && k.source != group.source
                    });
                if !merged {
                    kept.push(group);
                }
            }
            if kept.is_empty() {
                continue;
            }
            let items = if event.flat {
                kept.into_iter()
                    .flat_map(|g| g.handlers)
                    .map(JsonValue::Object)
                    .collect()
            } else {
                kept.into_iter().map(group_object).collect()
            };
            out.push((event.name, JsonValue::Array(items)));
        }
        (!out.is_empty()).then_some(JsonValue::Object(out))
    }
}

fn group_object(group: OutGroup<'_>) -> JsonValue {
    let mut handlers = Some(group.handlers);
    let members = group
        .layout
        .into_iter()
        .map(|member| match member {
            GroupMember::Matcher(m) => ("matcher".to_owned(), JsonValue::String(m)),
            GroupMember::Extra(key, value) => (key, value),
            GroupMember::Hooks => (
                "hooks".to_owned(),
                JsonValue::Array(
                    handlers
                        .take()
                        .unwrap_or_default()
                        .into_iter()
                        .map(JsonValue::Object)
                        .collect(),
                ),
            ),
        })
        .collect();
    JsonValue::Object(members)
}

/// Claude identity: every group member in source order, values verbatim.
fn native_layout(group: &HookGroup) -> Vec<GroupMember> {
    group
        .member_order
        .iter()
        .filter_map(|key| match key.as_str() {
            "matcher" => group.matcher.clone().map(GroupMember::Matcher),
            "hooks" => Some(GroupMember::Hooks),
            _ => group
                .extra
                .iter()
                .find(|(k, _)| k == key)
                .map(|(k, v)| GroupMember::Extra(k.clone(), v.clone())),
        })
        .collect()
}

/// Non-native identity: `matcher` and `hooks` in source order; extras are not emitted.
fn source_layout(group: &HookGroup, matcher: Option<String>) -> Vec<GroupMember> {
    let mut matcher = matcher;
    group
        .member_order
        .iter()
        .filter_map(|key| match key.as_str() {
            "matcher" => matcher.take().map(GroupMember::Matcher),
            "hooks" => Some(GroupMember::Hooks),
            _ => None,
        })
        .collect()
}

/// Absent, empty and `*` matchers match every occurrence.
fn is_unscoped(matcher: &str) -> bool {
    matcher.is_empty() || matcher == "*"
}

/// Map an exact `|`/`,` token list; tokens deduplicate in first-seen order and join with `|`.
fn map_tokens(
    matcher: &str,
    mut map: impl FnMut(&str) -> Option<&'static str>,
) -> Result<String, String> {
    let exact = matcher
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ' ' | ',' | '|'));
    if !exact {
        return Err(format!(
            "matcher `{matcher}` is not an exact list; only `|`- or `,`-separated names translate"
        ));
    }
    let mut out: Vec<&'static str> = Vec::new();
    for token in matcher.split(['|', ',']).map(str::trim) {
        let Some(mapped) = map(token) else {
            return Err(format!(
                "matcher token `{token}` has no verified equivalent"
            ));
        };
        if !out.contains(&mapped) {
            out.push(mapped);
        }
    }
    Ok(out.join("|"))
}

#[cfg(test)]
#[path = "hooks_tests.rs"]
mod tests;

//! `adapt: true` routes: a handler replaced by the portable adapter command (ADR-0028 D7).

use super::HookContext;
use super::handler::Fields;
use super::report::Site;
use crate::portable_hooks::{RouteMode, command_route, command_script};
use weaft_core::hooks::JsonValue;
use weaft_hosts::hooks::{CLAUDE_CODE_HOOKS, HookDialect, HookEventRule, HookTimeout};

struct Registration {
    event: &'static str,
    native_matcher: Option<&'static str>,
    matcher: String,
    script: String,
    timeout: u64,
}

/// The adapter handlers registered so far; overlapping ones must agree.
#[derive(Default)]
pub(super) struct Adapters {
    registrations: Vec<Registration>,
}

/// A new adapter handler to emit on `rule`.
pub(super) struct Emission {
    pub rule: &'static HookEventRule,
    pub native_matcher: Option<String>,
    pub fields: Fields,
}

/// An admitted adapt route: `emission` is `None` when an equal registration already exists.
pub(super) struct Planned {
    pub event: &'static str,
    pub emission: Option<Emission>,
}

impl Adapters {
    /// Distinct adapter scripts in registration order.
    pub(super) fn into_scripts(self) -> Vec<String> {
        let mut scripts = Vec::new();
        for registration in self.registrations {
            if !scripts.contains(&registration.script) {
                scripts.push(registration.script);
            }
        }
        scripts
    }

    pub(super) fn plan(
        &mut self,
        mode: RouteMode,
        dialect: &HookDialect,
        ctx: &HookContext<'_>,
        site: &Site<'_, '_>,
    ) -> Result<Planned, String> {
        let source_matcher = site.group.matcher.as_deref().unwrap_or_default();
        let (event, native_matcher, matcher) =
            command_route(mode, ctx.host, site.event, source_matcher)?;
        if ctx.plugin.is_none() {
            return Err("`adapt: true` requires a plugin command handler".into());
        }
        let script = adapted_script(site, native_matcher.is_some())?;
        let timeout = adapter_timeout(site)?;
        let native_timeout = timeout
            .checked_add(1)
            .ok_or("adapter timeout exceeds host range")?;
        if let Some(existing) = self.registrations.iter().find(|registration| {
            registration.event == event
                && registration.script == script
                && (registration.native_matcher.is_none()
                    || native_matcher.is_none()
                    || registration.native_matcher == native_matcher)
        }) {
            if existing.matcher == matcher && existing.timeout == timeout {
                return Ok(Planned {
                    event,
                    emission: None,
                });
            }
            return Err(format!(
                "overlapping adapter registrations for {event} and {script:?} differ in matcher or timeout"
            ));
        }
        let fields = adapter_fields(ctx.host, site, &matcher, script, (timeout, native_timeout));
        let rule = dialect
            .event(event)
            .ok_or_else(|| format!("host is missing event {event}"))?;
        self.registrations.push(Registration {
            event,
            native_matcher,
            matcher,
            script: script.to_owned(),
            timeout,
        });
        Ok(Planned {
            event,
            emission: Some(Emission {
                rule,
                native_matcher: native_matcher.map(str::to_owned),
                fields,
            }),
        })
    }
}

fn adapter_fields(
    host: &str,
    site: &Site<'_, '_>,
    matcher: &str,
    script: &str,
    (timeout, native_timeout): (u64, u64),
) -> Fields {
    let root = if host == "antigravity" {
        "."
    } else {
        "${CLAUDE_PLUGIN_ROOT}"
    };
    let command = format!(
        "python3 \"{root}/scripts/weaft-adapter.py\" {host} '{}' '{matcher}' '{script}' {timeout}",
        site.event
    );
    let mut fields = vec![
        ("type".to_owned(), JsonValue::String("command".into())),
        ("command".to_owned(), JsonValue::String(command)),
        (
            "timeout".to_owned(),
            JsonValue::Number(native_timeout.to_string()),
        ),
    ];
    if host == "codex" {
        if let Some(message) = site.handler.get("statusMessage") {
            fields.push(("statusMessage".into(), message.clone()));
        }
    }
    fields
}

fn adapted_script<'d>(site: &Site<'_, 'd>, file_route: bool) -> Result<&'d str, String> {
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

fn adapter_timeout(site: &Site<'_, '_>) -> Result<u64, String> {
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

#[cfg(test)]
#[path = "adapt_tests.rs"]
mod tests;

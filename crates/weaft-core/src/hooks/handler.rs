use super::model::{HookAdvisoryKind, HookHandler, RouteAction};
use super::parser::Parser;
use crate::diag::HookSourceError;
use weaft_hosts::capability;
use weaft_hosts::hooks::claude_handler_keys;
use weaft_hosts::ordered_json::{JsonValue, pointer_push};

impl Parser<'_> {
    pub(super) fn handler(
        &mut self,
        value: &JsonValue,
        pointer: &str,
    ) -> Result<HookHandler, HookSourceError> {
        let members = self.object(value, pointer, "a hook handler")?;
        let handler_type = match value.get("type") {
            Some(JsonValue::String(t)) => t.as_str(),
            Some(_) => {
                return Err(self.error(&pointer_push(pointer, "type"), "`type` must be a string"));
            },
            None => return Err(self.error(pointer, "a hook handler needs a string `type`")),
        };
        if handler_type == "command" {
            match value.get("command") {
                Some(JsonValue::String(c)) if !c.trim().is_empty() => {},
                _ => {
                    return Err(self.error(
                        pointer,
                        "a `command` handler needs a nonblank string `command`",
                    ));
                },
            }
        }
        let known_keys = claude_handler_keys(handler_type);
        if known_keys.is_none() {
            self.advise(
                pointer.to_owned(),
                HookAdvisoryKind::UnknownHandlerType {
                    handler_type: handler_type.to_owned(),
                },
            );
        }
        let mut handler = HookHandler {
            fields: Vec::new(),
            routes: Vec::new(),
        };
        for (key, member) in members {
            let member_pointer = pointer_push(pointer, key);
            if key == "targets" {
                handler.routes = self.targets(member, &member_pointer)?;
                continue;
            }
            check_control(key, member).map_err(|message| self.error(&member_pointer, message))?;
            if known_keys.is_some_and(|keys| !keys.contains(&key.as_str())) {
                self.advise(
                    member_pointer,
                    HookAdvisoryKind::UnknownHandlerKey {
                        key: key.clone(),
                        handler_type: handler_type.to_owned(),
                    },
                );
            }
            handler.fields.push((key.clone(), member.clone()));
        }
        Ok(handler)
    }

    fn targets(
        &self,
        value: &JsonValue,
        pointer: &str,
    ) -> Result<Vec<(String, RouteAction)>, HookSourceError> {
        let members = self.object(value, pointer, "`targets`")?;
        members
            .iter()
            .map(|(host, action)| {
                if capability::by_id(host).is_none() {
                    return Err(self.error(
                        &pointer_push(pointer, host),
                        format!(
                            "`{host}` is not a registered host; known hosts: {}",
                            capability::known_ids().join(", ")
                        ),
                    ));
                }
                let route_pointer = pointer_push(pointer, host);
                let action = self.route(action, &route_pointer)?;
                if action == RouteAction::Adapt && !matches!(host.as_str(), "codex" | "antigravity")
                {
                    return Err(self.error(
                        &route_pointer,
                        "`adapt: true` is only available for codex and antigravity",
                    ));
                }
                Ok((host.clone(), action))
            })
            .collect()
    }

    fn route(&self, value: &JsonValue, pointer: &str) -> Result<RouteAction, HookSourceError> {
        const SHAPE: &str =
            "a route needs exactly one of `event`, `drop: true`, `replace` or `adapt: true`";
        let members = self.object(value, pointer, "a route")?;
        let [(key, member)] = members else {
            return Err(self.error(pointer, SHAPE));
        };
        let member_pointer = pointer_push(pointer, key);
        match (key.as_str(), member) {
            ("event", JsonValue::String(event)) => Ok(RouteAction::Move {
                event: event.clone(),
            }),
            ("drop", JsonValue::Bool(true)) => Ok(RouteAction::Drop),
            ("adapt", JsonValue::Bool(true)) => Ok(RouteAction::Adapt),
            ("replace", _) => self.replace(member, &member_pointer),
            _ => Err(self.error(&member_pointer, SHAPE)),
        }
    }

    fn replace(&self, value: &JsonValue, pointer: &str) -> Result<RouteAction, HookSourceError> {
        let members = self.object(value, pointer, "`replace`")?;
        let (mut event, mut matcher, mut handler) = (None, None, None);
        for (key, member) in members {
            let member_pointer = pointer_push(pointer, key);
            match key.as_str() {
                "event" => event = Some(self.string(member, &member_pointer, "`replace.event`")?),
                "matcher" => {
                    matcher = Some(self.string(member, &member_pointer, "`replace.matcher`")?);
                },
                "handler" => {
                    let fields = self.object(member, &member_pointer, "`replace.handler`")?;
                    for (field, field_value) in fields {
                        let field_pointer = pointer_push(&member_pointer, field);
                        if field == "targets" {
                            return Err(self.error(
                                &field_pointer,
                                "a replacement handler is native and cannot carry `targets`",
                            ));
                        }
                        check_control(field, field_value)
                            .map_err(|message| self.error(&field_pointer, message))?;
                    }
                    handler = Some(fields);
                },
                _ => {
                    return Err(self.error(
                        &member_pointer,
                        format!(
                            "`replace` admits only `event`, `matcher` and `handler`, not `{key}`"
                        ),
                    ));
                },
            }
        }
        match (event, handler) {
            (Some(event), Some(handler)) => Ok(RouteAction::Replace {
                event: event.to_owned(),
                matcher: matcher.map(str::to_owned),
                handler: handler.to_vec(),
            }),
            _ => Err(self.error(
                pointer,
                "`replace` needs a string `event` and an object `handler`",
            )),
        }
    }
}

/// Type-check a recognized handler control; other keys are free-form.
fn check_control(key: &str, value: &JsonValue) -> Result<(), String> {
    let ok = match key {
        "if" | "statusMessage" => matches!(value, JsonValue::String(_)),
        "timeout" => {
            matches!(value, JsonValue::Number(n) if n.bytes().all(|b| b.is_ascii_digit()) && n != "0")
        },
        "async" | "asyncRewake" | "once" => matches!(value, JsonValue::Bool(_)),
        "shell" => matches!(value, JsonValue::String(s) if s == "bash" || s == "powershell"),
        "args" => {
            matches!(value, JsonValue::Array(items) if items.iter().all(|i| matches!(i, JsonValue::String(_))))
        },
        "onFailure" => matches!(value, JsonValue::String(s) if s == "continue" || s == "block"),
        _ => true,
    };
    if ok {
        return Ok(());
    }
    let expected = match key {
        "if" | "statusMessage" => "a string",
        "timeout" => "a positive integer",
        "async" | "asyncRewake" | "once" => "a boolean",
        "shell" => "`bash` or `powershell`",
        "args" => "an array of strings",
        _ => "`continue` or `block`",
    };
    Err(format!("`{key}` must be {expected}"))
}

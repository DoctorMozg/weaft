//! Structured hook sources (ADR-0027 D6, ADR-0028 D7).
//!
//! A root's `hooks/hooks.json` is decoded in source order, validated against Claude Code's
//! documented shape plus the closed `targets` route grammar, and packed into one Hook artifact.
//! The translator in `weaft-targets` reads [`HookDocument`] without rendering its payload.

use crate::diag::{Diagnostic, WeftError};
use crate::ir::{Artifact, SINGLETON_KEY};
use std::path::{Path, PathBuf};
use weaft_hosts::capability;
use weaft_hosts::hooks::{CLAUDE_CODE_HOOKS, claude_handler_keys};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::ordered_json::{decode_json, pointer_push};
use weaft_hosts::rules::{WLC005, WLP022};

pub use weaft_hosts::ordered_json::JsonValue;

/// One parsed `hooks/hooks.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookDocument {
    pub description: Option<String>,
    /// Members of the document object other than `description`/`hooks`, in order (advisory).
    pub extra: Vec<(String, JsonValue)>,
    /// Events in source order.
    pub events: Vec<HookEvent>,
    /// Every document member name in source order, so identity output keeps positions.
    pub member_order: Vec<String>,
}

/// One event and its matcher groups, in source order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookEvent {
    pub name: String,
    pub groups: Vec<HookGroup>,
}

/// One matcher group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookGroup {
    pub matcher: Option<String>,
    /// Group members other than `matcher`/`hooks`, in order.
    pub extra: Vec<(String, JsonValue)>,
    pub handlers: Vec<HookHandler>,
    /// Every group member name in source order.
    pub member_order: Vec<String>,
}

/// One handler with its authored routes split off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookHandler {
    /// Every member except `targets`, in source order, values verbatim.
    pub fields: Vec<(String, JsonValue)>,
    /// Parsed `targets` block, in source order; empty when absent.
    pub routes: Vec<(String, RouteAction)>,
}

impl HookHandler {
    /// The handler's `type` (validated as a string when parsed).
    #[must_use]
    pub fn handler_type(&self) -> &str {
        match self.get("type") {
            Some(JsonValue::String(t)) => t,
            _ => "",
        }
    }

    /// The first field named `key`.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        self.fields.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
}

/// One authored route for one host (D7 determination 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteAction {
    Move {
        event: String,
    },
    Drop,
    Adapt,
    Replace {
        event: String,
        matcher: Option<String>,
        handler: Vec<(String, JsonValue)>,
    },
}

/// A hook declaration that cannot load. Names the file and the JSON pointer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, miette::Diagnostic)]
#[error("invalid hook declaration {}{}: {message}", .path.display(), pointer_suffix(.pointer))]
#[diagnostic(code(weaft::hooks::source))]
pub struct HookSourceError {
    pub path: PathBuf,
    pub pointer: String,
    pub message: String,
}

fn pointer_suffix(pointer: &str) -> String {
    if pointer.is_empty() {
        String::new()
    } else {
        format!(" at {pointer}")
    }
}

/// A sourced non-fatal finding about a hook declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookAdvisory {
    pub path: PathBuf,
    pub pointer: String,
    pub kind: HookAdvisoryKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookAdvisoryKind {
    UnknownEvent {
        event: String,
    },
    UnknownHandlerType {
        handler_type: String,
    },
    UnknownHandlerKey {
        key: String,
        handler_type: String,
    },
    /// A document or group member outside Claude's shape.
    UnknownMember {
        key: String,
    },
    /// A non-hooks.json entry under `hooks/`.
    UnrelatedFile,
}

impl HookAdvisory {
    /// The warning this advisory reports, located at its source path.
    #[must_use]
    pub fn to_diagnostic(&self) -> Diagnostic {
        let at = &self.pointer;
        let diagnostic = match &self.kind {
            HookAdvisoryKind::UnknownEvent { event } => Diagnostic::warning(
                &WLC005,
                format!("hook event `{event}` at {at} is not a documented Claude Code event"),
            ),
            HookAdvisoryKind::UnknownHandlerType { handler_type } => Diagnostic::warning(
                &WLC005,
                format!("hook handler type `{handler_type}` at {at} is not a documented type"),
            ),
            HookAdvisoryKind::UnknownHandlerKey { key, handler_type } => Diagnostic::warning(
                &WLC005,
                format!("hook handler key `{key}` at {at} is not documented for `{handler_type}`"),
            ),
            HookAdvisoryKind::UnknownMember { key } => Diagnostic::warning(
                &WLC005,
                format!("hook member `{key}` at {at} is outside Claude Code's hooks.json shape"),
            ),
            HookAdvisoryKind::UnrelatedFile => {
                let name = self.path.file_name().map_or_else(
                    || self.path.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                Diagnostic::warning(
                    &WLP022,
                    format!("`{name}` under hooks/ is not shipped: only hooks/hooks.json is read"),
                )
            },
        };
        diagnostic.with_location(self.path.display().to_string())
    }
}

impl HookDocument {
    /// Decode and validate one hooks.json source. `path` is used in errors and advisories.
    pub fn parse(
        path: &Path,
        src: &str,
    ) -> Result<(HookDocument, Vec<HookAdvisory>), HookSourceError> {
        let parsed = Self::parse_source(path, src)?;
        Ok((parsed.document, parsed.advisories))
    }

    fn parse_source(path: &Path, src: &str) -> Result<ParsedHookSource, HookSourceError> {
        let value = decode_json(src).map_err(|e| HookSourceError {
            path: path.to_path_buf(),
            pointer: e.pointer,
            message: e.message,
        })?;
        let mut parser = Parser {
            path,
            advisories: Vec::new(),
            when: None,
        };
        let document = parser.document(&value)?;
        Ok(ParsedHookSource {
            document,
            advisories: parser.advisories,
            when: parser.when,
        })
    }

    /// Rebuild the typed document from a Hook artifact's packed payload (None for other kinds).
    #[must_use]
    pub fn from_artifact(artifact: &Artifact) -> Option<HookDocument> {
        if artifact.kind != ArtifactKind::Hook {
            return None;
        }
        let Some(yaml_serde::Value::String(src)) = artifact.frontmatter.fields.get(SINGLETON_KEY)
        else {
            return None;
        };
        let (document, _) = Self::parse(&artifact.source_path, src)
            .expect("a packed hook source was validated when it was loaded");
        Some(document)
    }
}

struct ParsedHookSource {
    document: HookDocument,
    advisories: Vec<HookAdvisory>,
    when: Option<String>,
}

struct Parser<'a> {
    path: &'a Path,
    advisories: Vec<HookAdvisory>,
    when: Option<String>,
}

type Members = [(String, JsonValue)];

impl Parser<'_> {
    fn error(&self, pointer: &str, message: impl Into<String>) -> HookSourceError {
        HookSourceError {
            path: self.path.to_path_buf(),
            pointer: pointer.to_owned(),
            message: message.into(),
        }
    }

    fn misplaced_targets(&self, pointer: &str) -> HookSourceError {
        self.error(pointer, "`targets` belongs on a handler, not here")
    }

    fn advise(&mut self, pointer: String, kind: HookAdvisoryKind) {
        self.advisories.push(HookAdvisory {
            path: self.path.to_path_buf(),
            pointer,
            kind,
        });
    }

    fn object<'v>(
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

    fn string<'v>(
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

    fn document(&mut self, value: &JsonValue) -> Result<HookDocument, HookSourceError> {
        let members = self.object(value, "", "the hooks.json document")?;
        let mut document = HookDocument {
            description: None,
            extra: Vec::new(),
            events: Vec::new(),
            member_order: Vec::new(),
        };
        let mut hooks = None;
        for (key, member) in members {
            let pointer = pointer_push("", key);
            match key.as_str() {
                "description" => {
                    document.description =
                        Some(self.string(member, &pointer, "`description`")?.to_owned());
                },
                "when" => {
                    self.when = Some(self.string(member, &pointer, "`when`")?.to_owned());
                    continue;
                },
                "hooks" => hooks = Some(self.object(member, &pointer, "`hooks`")?),
                "targets" => return Err(self.misplaced_targets(&pointer)),
                _ => {
                    document.extra.push((key.clone(), member.clone()));
                    self.advise(
                        pointer,
                        HookAdvisoryKind::UnknownMember { key: key.clone() },
                    );
                },
            }
            document.member_order.push(key.clone());
        }
        let hooks = hooks.ok_or_else(|| self.error("", "missing the `hooks` object"))?;
        for (name, groups) in hooks {
            document.events.push(self.event(name, groups)?);
        }
        Ok(document)
    }

    fn event(&mut self, name: &str, groups: &JsonValue) -> Result<HookEvent, HookSourceError> {
        let pointer = pointer_push("/hooks", name);
        let JsonValue::Array(items) = groups else {
            return Err(self.error(
                &pointer,
                format!("event `{name}` must be an array of groups"),
            ));
        };
        if CLAUDE_CODE_HOOKS.event(name).is_none() {
            self.advise(
                pointer.clone(),
                HookAdvisoryKind::UnknownEvent {
                    event: name.to_owned(),
                },
            );
        }
        let groups = items
            .iter()
            .enumerate()
            .map(|(i, item)| self.group(item, &pointer_push(&pointer, &i.to_string())))
            .collect::<Result<_, _>>()?;
        Ok(HookEvent {
            name: name.to_owned(),
            groups,
        })
    }

    fn group(&mut self, value: &JsonValue, pointer: &str) -> Result<HookGroup, HookSourceError> {
        let members = self.object(value, pointer, "a hook group")?;
        let mut group = HookGroup {
            matcher: None,
            extra: Vec::new(),
            handlers: Vec::new(),
            member_order: Vec::new(),
        };
        let mut handlers = None;
        for (key, member) in members {
            let member_pointer = pointer_push(pointer, key);
            match key.as_str() {
                "matcher" => {
                    group.matcher = Some(
                        self.string(member, &member_pointer, "`matcher`")?
                            .to_owned(),
                    );
                },
                "hooks" => match member {
                    JsonValue::Array(items) => handlers = Some((items, member_pointer)),
                    _ => {
                        return Err(
                            self.error(&member_pointer, "`hooks` must be an array of handlers")
                        );
                    },
                },
                "targets" => return Err(self.misplaced_targets(&member_pointer)),
                _ => {
                    group.extra.push((key.clone(), member.clone()));
                    self.advise(
                        member_pointer,
                        HookAdvisoryKind::UnknownMember { key: key.clone() },
                    );
                },
            }
            group.member_order.push(key.clone());
        }
        let (items, hooks_pointer) =
            handlers.ok_or_else(|| self.error(pointer, "a hook group needs a `hooks` array"))?;
        for (i, item) in items.iter().enumerate() {
            let handler = self.handler(item, &pointer_push(&hooks_pointer, &i.to_string()))?;
            group.handlers.push(handler);
        }
        Ok(group)
    }

    fn handler(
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

/// Load a root's `hooks/` folder: the one regular `hooks/hooks.json` becomes a Hook artifact.
/// Links and Markdown fail the load; other entries only produce an advisory.
pub(crate) fn load_hooks_dir(
    root: &Path,
    containment: Option<(&str, &Path)>,
) -> Result<(Option<Artifact>, Vec<HookAdvisory>), WeftError> {
    let dir = root.join("hooks");
    let meta = match std::fs::symlink_metadata(&dir) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((None, Vec::new())),
        Err(source) => return Err(WeftError::Read { path: dir, source }),
    };
    if meta.file_type().is_symlink() {
        return Err(source_error(&dir, "`hooks/` must not be a symbolic link"));
    }
    if !meta.is_dir() {
        return Err(source_error(
            &dir,
            "`hooks` must be a directory holding hooks/hooks.json",
        ));
    }
    let mut scan = Scan::default();
    scan_dir(&dir, true, &mut scan)?;
    let Some(json) = scan.json else {
        return Ok((None, scan.advisories));
    };
    let src = match containment {
        Some((plugin, canonical_root)) => {
            let contained =
                crate::plugin::discover::check_contained_path(plugin, root, &json, canonical_root)?;
            crate::parse::read(&contained)?
        },
        None => crate::parse::read(&json)?,
    };
    let parsed = HookDocument::parse_source(&json, &src)?;
    scan.advisories.extend(parsed.advisories);
    let mut artifact = Artifact::from_file_singleton(
        ArtifactKind::Hook,
        "hooks",
        yaml_serde::Value::String(src),
        json,
    );
    artifact.frontmatter.when = parsed.when;
    Ok((Some(artifact), scan.advisories))
}

#[derive(Default)]
struct Scan {
    json: Option<PathBuf>,
    advisories: Vec<HookAdvisory>,
}

fn source_error(path: &Path, reason: &str) -> WeftError {
    WeftError::HookSource(HookSourceError {
        path: path.to_path_buf(),
        pointer: String::new(),
        message: format!("{reason}; hooks are declared in a regular hooks/hooks.json"),
    })
}

/// Walk `dir` in sorted order. Only direct entries of `hooks/` are reported as unrelated.
fn scan_dir(dir: &Path, top: bool, scan: &mut Scan) -> Result<(), WeftError> {
    let read_error = |source| WeftError::Read {
        path: dir.to_path_buf(),
        source,
    };
    let mut entries = std::fs::read_dir(dir)
        .map_err(read_error)?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(read_error)?;
    entries.sort();
    for path in entries {
        let file_type = std::fs::symlink_metadata(&path)
            .map_err(|source| WeftError::Read {
                path: path.clone(),
                source,
            })?
            .file_type();
        if file_type.is_symlink() {
            return Err(source_error(
                &path,
                "symbolic links are not allowed under hooks/",
            ));
        }
        if top && path.file_name().is_some_and(|n| n == "hooks.json") {
            if !file_type.is_file() {
                return Err(source_error(
                    &path,
                    "hooks/hooks.json must be a regular file",
                ));
            }
            scan.json = Some(path);
            continue;
        }
        if file_type.is_file() && path.extension().is_some_and(|e| e == "md") {
            return Err(source_error(&path, "Markdown hook files are not read"));
        }
        if top {
            scan.advisories.push(HookAdvisory {
                path: path.clone(),
                pointer: String::new(),
                kind: HookAdvisoryKind::UnrelatedFile,
            });
        }
        if file_type.is_dir() {
            scan_dir(&path, false, scan)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "hooks_tests.rs"]
mod tests;

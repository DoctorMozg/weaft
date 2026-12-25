//! Structured hook sources (ADR-0027 D6, ADR-0028 D7).
//!
//! A root's `hooks/hooks.json` is decoded in source order, validated against Claude Code's
//! documented shape plus the closed `targets` route grammar, and packed into one Hook artifact.
//! The translator in `weaft-targets` reads [`HookDocument`] without rendering its payload.

use crate::diag::{Diagnostic, WeftError};
use crate::ir::{Artifact, SINGLETON_KEY};
use std::path::{Path, PathBuf};
use weaft_hosts::capability;
use weaft_hosts::hooks::{CLAUDE_CODE_HOOKS, claude_handler_keys, decode_json, pointer_push};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::rules::{WLC005, WLP022};

pub use weaft_hosts::hooks::JsonValue;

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
mod tests {
    use super::*;
    use crate::ir::Artifact;
    use crate::plugin::test_support::Tree;
    use std::path::{Path, PathBuf};
    use weaft_hosts::hooks::encode_json;
    use weaft_hosts::kind::ArtifactKind;

    const SRC_PATH: &str = "plugins/p/hooks/hooks.json";
    const H: &str = "/hooks/Stop/0/hooks/0";

    const MZ_MEMORY: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../weaft-cli/tests/fixtures/port_structured_hooks/mz-memory.json"
    ));
    const MZ_KNOWLEDGE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../weaft-cli/tests/fixtures/port_structured_hooks/mz-knowledge.json"
    ));
    const MZ_HANDOFF: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../weaft-cli/tests/fixtures/port_structured_hooks/mz-handoff.json"
    ));

    fn path() -> PathBuf {
        PathBuf::from(SRC_PATH)
    }

    fn parse(src: &str) -> (HookDocument, Vec<HookAdvisory>) {
        HookDocument::parse(&path(), src).unwrap_or_else(|e| panic!("parse failed: {e}"))
    }

    fn parse_err(src: &str) -> HookSourceError {
        HookDocument::parse(&path(), src).expect_err(src)
    }

    /// A document with one `Stop` handler (pointer [`H`]) whose members are `handler`.
    fn with_handler(handler: &str) -> String {
        format!(r#"{{"hooks": {{"Stop": [{{"hooks": [{{{handler}}}]}}]}}}}"#)
    }

    /// A command handler carrying `targets` set to `targets`.
    fn with_targets(targets: &str) -> String {
        with_handler(&format!(
            r#""type": "command", "command": "x.sh", "targets": {targets}"#
        ))
    }

    /// The error names the file and points at `within` or one of its members.
    fn assert_error_within(label: &str, err: &HookSourceError, within: &str) {
        assert_eq!(err.path, path(), "{label}: path");
        assert!(
            err.pointer == within || err.pointer.starts_with(&format!("{within}/")),
            "{label}: pointer `{}` not within `{within}`",
            err.pointer
        );
        let shown = err.to_string();
        assert!(
            shown.contains(SRC_PATH),
            "{label}: display `{shown}` lacks path"
        );
        if !err.pointer.is_empty() {
            assert!(
                shown.contains(&err.pointer),
                "{label}: display `{shown}` lacks pointer"
            );
        }
    }

    fn assert_all_within(cases: &[(&str, String, &str, &str)]) {
        for (label, src, within, message) in cases {
            let err = parse_err(src);
            assert_eq!(err.message, *message, "{label}: message");
            assert_error_within(label, &err, within);
        }
    }

    fn event_names(doc: &HookDocument) -> Vec<&str> {
        doc.events.iter().map(|e| e.name.as_str()).collect()
    }

    fn field_keys(handler: &HookHandler) -> Vec<&str> {
        handler.fields.iter().map(|(k, _)| k.as_str()).collect()
    }

    fn string(s: &str) -> JsonValue {
        JsonValue::String(s.to_owned())
    }

    /// Order-sensitive textual summary of a document, independent of IR trait derives.
    fn summary(doc: &HookDocument) -> Vec<String> {
        let object =
            |members: &[(String, JsonValue)]| encode_json(&JsonValue::Object(members.to_vec()));
        let mut out = vec![
            format!("description={:?}", doc.description),
            format!("extra={}", object(&doc.extra)),
        ];
        for event in &doc.events {
            out.push(format!("event {}", event.name));
            for group in &event.groups {
                out.push(format!(
                    "  group matcher={:?} extra={}",
                    group.matcher,
                    object(&group.extra)
                ));
                for handler in &group.handlers {
                    out.push(format!("    handler {}", object(&handler.fields)));
                    for (host, action) in &handler.routes {
                        let action = match action {
                            RouteAction::Move { event } => format!("move {event}"),
                            RouteAction::Drop => "drop".to_owned(),
                            RouteAction::Adapt => "adapt".to_owned(),
                            RouteAction::Replace {
                                event,
                                matcher,
                                handler,
                            } => format!("replace {event} {matcher:?} {}", object(handler)),
                        };
                        out.push(format!("      route {host}: {action}"));
                    }
                }
            }
        }
        out
    }

    mod valid_sources {
        use super::*;

        #[test]
        fn mz_memory_parses_events_groups_and_handlers_in_source_order() {
            let (doc, advisories) = parse(MZ_MEMORY);
            assert!(advisories.is_empty(), "{advisories:?}");
            assert_eq!(doc.description, None);
            assert!(doc.extra.is_empty());
            assert_eq!(
                event_names(&doc),
                [
                    "PostToolUse",
                    "SessionEnd",
                    "SessionStart",
                    "UserPromptSubmit"
                ]
            );
            let post = &doc.events[0].groups[0];
            assert_eq!(post.matcher.as_deref(), Some("AskUserQuestion"));
            assert_eq!(doc.events[1].groups[0].matcher, None);
            let handler = &post.handlers[0];
            assert_eq!(field_keys(handler), ["command", "type"]);
            assert_eq!(handler.handler_type(), "command");
            assert_eq!(
                handler.get("command"),
                Some(&string(
                    "\"${CLAUDE_PLUGIN_ROOT}\"/scripts/journal-capture.sh"
                ))
            );
            assert!(handler.routes.is_empty());
        }

        #[test]
        fn mz_knowledge_keeps_both_write_and_edit_groups_with_their_if_controls() {
            let (doc, advisories) = parse(MZ_KNOWLEDGE);
            assert!(
                advisories.is_empty(),
                "`if` is a documented key: {advisories:?}"
            );
            let groups = &doc.events[0].groups;
            assert_eq!(groups.len(), 2);
            assert_eq!(groups[0].matcher.as_deref(), Some("Write"));
            assert_eq!(groups[1].matcher.as_deref(), Some("Edit"));
            assert_eq!(
                field_keys(&groups[0].handlers[0]),
                ["command", "if", "type"]
            );
            assert_eq!(
                groups[1].handlers[0].get("if"),
                Some(&string("Edit(//**/*.md)"))
            );
        }

        #[test]
        fn mz_handoff_keeps_numeric_timeout_literal() {
            let (doc, _) = parse(MZ_HANDOFF);
            assert_eq!(event_names(&doc), ["SessionStart", "Stop"]);
            let stop = &doc.events[1].groups[0].handlers[0];
            assert_eq!(stop.get("timeout"), Some(&JsonValue::Number("10".into())));
        }

        #[test]
        fn repeated_groups_and_handlers_are_kept() {
            let handler = r#"{"type": "command", "command": "a.sh"}"#;
            let group = format!(r#"{{"hooks": [{handler}, {handler}]}}"#);
            let src = format!(r#"{{"hooks": {{"Stop": [{group}, {group}]}}}}"#);
            let (doc, _) = parse(&src);
            let groups = &doc.events[0].groups;
            assert_eq!(groups.len(), 2);
            assert!(groups.iter().all(|g| g.handlers.len() == 2));
        }

        #[test]
        fn template_and_variable_syntax_in_commands_is_literal() {
            let cmd = r#"echo {{ x }} {# c #} {% if y %} \"${CLAUDE_PLUGIN_ROOT}\"/s.sh"#;
            let (doc, _) = parse(&with_handler(&format!(
                r#""type": "command", "command": "{cmd}""#
            )));
            assert_eq!(
                doc.events[0].groups[0].handlers[0].get("command"),
                Some(&string(
                    r#"echo {{ x }} {# c #} {% if y %} "${CLAUDE_PLUGIN_ROOT}"/s.sh"#
                ))
            );
        }

        #[test]
        fn description_and_document_members_are_kept_in_order() {
            let (doc, advisories) =
                parse(r#"{"description": "Memory hooks", "hooks": {}, "zeta": [1]}"#);
            assert_eq!(doc.description.as_deref(), Some("Memory hooks"));
            assert!(doc.events.is_empty());
            assert_eq!(
                doc.extra,
                vec![(
                    "zeta".to_owned(),
                    JsonValue::Array(vec![JsonValue::Number("1".into())])
                )]
            );
            assert!(advisories.iter().any(|a| matches!(
                &a.kind, HookAdvisoryKind::UnknownMember { key } if key == "zeta"
            )));
        }

        #[test]
        fn routes_parse_in_source_order_and_leave_the_fields() {
            let src = with_handler(
                r#""type": "command",
                   "targets": {
                     "codex": {"replace": {"event": "UserPromptSubmit", "matcher": "", "handler": {"type": "command", "command": "n.sh", "timeout": 30}}},
                     "antigravity": {"drop": true},
                     "claude-code": {"event": "Stop"}
                   },
                   "command": "x.sh""#,
            );
            let (doc, advisories) = parse(&src);
            assert!(advisories.is_empty(), "{advisories:?}");
            let handler = &doc.events[0].groups[0].handlers[0];
            assert_eq!(field_keys(handler), ["type", "command"]);
            assert_eq!(handler.get("targets"), None);
            let hosts: Vec<_> = handler.routes.iter().map(|(h, _)| h.as_str()).collect();
            assert_eq!(hosts, ["codex", "antigravity", "claude-code"]);
            match &handler.routes[0].1 {
                RouteAction::Replace {
                    event,
                    matcher,
                    handler,
                } => {
                    assert_eq!(event, "UserPromptSubmit");
                    assert_eq!(matcher.as_deref(), Some(""));
                    let keys: Vec<_> = handler.iter().map(|(k, _)| k.as_str()).collect();
                    assert_eq!(keys, ["type", "command", "timeout"]);
                },
                _ => panic!("expected the codex route to be a replacement"),
            }
            assert!(matches!(handler.routes[1].1, RouteAction::Drop));
            assert!(matches!(
                &handler.routes[2].1, RouteAction::Move { event } if event == "Stop"
            ));
        }

        #[test]
        fn adapt_requires_true_and_a_supported_host() {
            let (doc, _) = parse(&with_targets(
                r#"{"codex": {"adapt": true}, "antigravity": {"adapt": true}}"#,
            ));
            let routes = &doc.events[0].groups[0].handlers[0].routes;
            assert!(
                routes
                    .iter()
                    .all(|(_, action)| *action == RouteAction::Adapt)
            );

            for invalid in [
                r#"{"codex": {"adapt": false}}"#,
                r#"{"codex": {"adapt": true, "drop": true}}"#,
                r#"{"claude-code": {"adapt": true}}"#,
            ] {
                let error = parse_err(&with_targets(invalid));
                assert!(error.message.contains("adapt: true"));
            }
        }

        #[test]
        fn replace_without_matcher_is_unscoped() {
            let (doc, _) = parse(&with_targets(
                r#"{"codex": {"replace": {"event": "Stop", "handler": {"type": "command", "command": "n.sh"}}}}"#,
            ));
            assert!(matches!(
                &doc.events[0].groups[0].handlers[0].routes[0].1,
                RouteAction::Replace { matcher: None, .. }
            ));
        }
    }

    mod source_errors {
        use super::*;

        #[test]
        fn invalid_json_names_the_file() {
            for src in ["", "{\"hooks\": ", "{\"hooks\": {}} trailing"] {
                let err = parse_err(src);
                assert_eq!(err.path, path());
                assert!(err.to_string().contains(SRC_PATH), "{err}");
            }
        }

        #[test]
        fn invalid_escape_before_non_ascii_names_the_file_and_pointer() {
            let src = with_handler("\"type\": \"command\", \"command\": \"a\\\u{e9}.sh\"");
            assert_error_within("escape", &parse_err(&src), "/hooks/Stop/0/hooks/0/command");
        }

        #[test]
        fn malformed_document_and_group_shapes_are_rejected() {
            assert_all_within(&[
                (
                    "top level array",
                    "[]".into(),
                    "",
                    "the hooks.json document must be a JSON object",
                ),
                (
                    "missing hooks",
                    r#"{"description": "d"}"#.into(),
                    "",
                    "missing the `hooks` object",
                ),
                (
                    "hooks is an array",
                    r#"{"hooks": []}"#.into(),
                    "",
                    "`hooks` must be a JSON object",
                ),
                (
                    "hooks is null",
                    r#"{"hooks": null}"#.into(),
                    "",
                    "`hooks` must be a JSON object",
                ),
                (
                    "event is an object",
                    r#"{"hooks": {"Stop": {}}}"#.into(),
                    "/hooks",
                    "event `Stop` must be an array of groups",
                ),
                (
                    "group is a number",
                    r#"{"hooks": {"Stop": [1]}}"#.into(),
                    "/hooks/Stop",
                    "a hook group must be a JSON object",
                ),
                (
                    "group without hooks",
                    r#"{"hooks": {"Stop": [{"matcher": ""}]}}"#.into(),
                    "/hooks/Stop/0",
                    "a hook group needs a `hooks` array",
                ),
                (
                    "group hooks is an object",
                    r#"{"hooks": {"Stop": [{"hooks": {}}]}}"#.into(),
                    "/hooks/Stop/0",
                    "`hooks` must be an array of handlers",
                ),
            ]);
        }

        #[test]
        fn malformed_handler_shapes_are_rejected() {
            assert_all_within(&[
                (
                    "handler is a string",
                    r#"{"hooks": {"Stop": [{"hooks": ["x.sh"]}]}}"#.into(),
                    "/hooks/Stop/0/hooks",
                    "a hook handler must be a JSON object",
                ),
                (
                    "handler without type",
                    with_handler(r#""command": "x.sh""#),
                    H,
                    "a hook handler needs a string `type`",
                ),
                (
                    "type is a number",
                    with_handler(r#""type": 1, "command": "x.sh""#),
                    H,
                    "`type` must be a string",
                ),
                (
                    "command handler without command",
                    with_handler(r#""type": "command""#),
                    H,
                    "a `command` handler needs a nonblank string `command`",
                ),
                (
                    "blank command",
                    with_handler(r#""type": "command", "command": "  ""#),
                    H,
                    "a `command` handler needs a nonblank string `command`",
                ),
                (
                    "command is a number",
                    with_handler(r#""type": "command", "command": 5"#),
                    H,
                    "a `command` handler needs a nonblank string `command`",
                ),
            ]);
        }

        #[test]
        fn duplicate_members_are_rejected_at_every_depth() {
            let cases = [
                (
                    "document",
                    r#"{"hooks": {}, "hooks": {}}"#.to_owned(),
                    "",
                    "hooks",
                ),
                (
                    "event",
                    r#"{"hooks": {"Stop": [], "Stop": []}}"#.to_owned(),
                    "/hooks",
                    "Stop",
                ),
                (
                    "group",
                    r#"{"hooks": {"Stop": [{"matcher": "a", "matcher": "b", "hooks": []}]}}"#
                        .to_owned(),
                    "/hooks/Stop/0",
                    "matcher",
                ),
                (
                    "handler",
                    with_handler(r#""type": "command", "command": "a.sh", "command": "b.sh""#),
                    H,
                    "command",
                ),
                (
                    "nested input",
                    with_handler(
                        r#""type": "mcp_tool", "server": "s", "tool": "t", "input": {"dupe": 1, "dupe": 2}"#,
                    ),
                    "/hooks/Stop/0/hooks/0/input",
                    "dupe",
                ),
                (
                    "route host",
                    with_targets(r#"{"codex": {"drop": true}, "codex": {"drop": true}}"#),
                    "/hooks/Stop/0/hooks/0/targets",
                    "codex",
                ),
                (
                    "route action",
                    with_targets(r#"{"codex": {"event": "Stop", "event": "Stop"}}"#),
                    "/hooks/Stop/0/hooks/0/targets/codex",
                    "event",
                ),
            ];
            for (label, src, within, key) in cases {
                let err = parse_err(&src);
                assert_error_within(label, &err, within);
                assert!(err.message.contains(key), "{label}: {}", err.message);
            }
        }

        #[test]
        fn ill_typed_recognized_controls_are_rejected() {
            const POSITIVE: &str = "`timeout` must be a positive integer";
            let handler = |extra: &str| {
                with_handler(&format!(r#""type": "command", "command": "x.sh", {extra}"#))
            };
            let mut cases: Vec<(&str, String, &str, &str)> = [
                ("if", r#""if": 1"#, "`if` must be a string"),
                ("timeout zero", r#""timeout": 0"#, POSITIVE),
                ("timeout negative", r#""timeout": -5"#, POSITIVE),
                ("timeout fraction", r#""timeout": 1.5"#, POSITIVE),
                ("timeout string", r#""timeout": "10""#, POSITIVE),
                (
                    "statusMessage",
                    r#""statusMessage": 1"#,
                    "`statusMessage` must be a string",
                ),
                ("async", r#""async": "yes""#, "`async` must be a boolean"),
                (
                    "asyncRewake",
                    r#""asyncRewake": 1"#,
                    "`asyncRewake` must be a boolean",
                ),
                ("once", r#""once": "true""#, "`once` must be a boolean"),
                (
                    "shell",
                    r#""shell": "zsh""#,
                    "`shell` must be `bash` or `powershell`",
                ),
                (
                    "args string",
                    r#""args": "a b""#,
                    "`args` must be an array of strings",
                ),
                (
                    "args numbers",
                    r#""args": [1]"#,
                    "`args` must be an array of strings",
                ),
                (
                    "onFailure",
                    r#""onFailure": "retry""#,
                    "`onFailure` must be `continue` or `block`",
                ),
            ]
            .into_iter()
            .map(|(label, extra, message)| (label, handler(extra), H, message))
            .collect();
            cases.push((
                "matcher",
                r#"{"hooks": {"Stop": [{"matcher": 1, "hooks": []}]}}"#.into(),
                "/hooks/Stop/0",
                "`matcher` must be a string",
            ));
            cases.push((
                "description",
                r#"{"description": 1, "hooks": {}}"#.into(),
                "",
                "`description` must be a string",
            ));
            assert_all_within(&cases);
        }

        const TARGETS: &str = "/hooks/Stop/0/hooks/0/targets";

        #[test]
        fn route_container_violations_are_rejected() {
            assert_all_within(&[
                (
                    "targets is an array",
                    with_targets("[]"),
                    H,
                    "`targets` must be a JSON object",
                ),
                (
                    "unknown host id",
                    with_targets(r#"{"vscode": {"drop": true}}"#),
                    TARGETS,
                    "`vscode` is not a registered host; known hosts: claude-code, cursor, agents-md, opencode, codex, antigravity, pi",
                ),
                (
                    "action is a string",
                    with_targets(r#"{"codex": "drop"}"#),
                    TARGETS,
                    "a route must be a JSON object",
                ),
                (
                    "empty action",
                    with_targets(r#"{"codex": {}}"#),
                    TARGETS,
                    "a route needs exactly one of `event`, `drop: true`, `replace` or `adapt: true`",
                ),
                (
                    "excluded host still validated",
                    with_targets(r#"{"cursor": {"event": 1}}"#),
                    TARGETS,
                    "a route needs exactly one of `event`, `drop: true`, `replace` or `adapt: true`",
                ),
            ]);
        }

        #[test]
        fn plain_action_violations_are_rejected() {
            assert_all_within(&[
                (
                    "two members",
                    with_targets(r#"{"codex": {"drop": true, "event": "Stop"}}"#),
                    TARGETS,
                    "a route needs exactly one of `event`, `drop: true`, `replace` or `adapt: true`",
                ),
                (
                    "drop false",
                    with_targets(r#"{"codex": {"drop": false}}"#),
                    TARGETS,
                    "a route needs exactly one of `event`, `drop: true`, `replace` or `adapt: true`",
                ),
                (
                    "drop string",
                    with_targets(r#"{"codex": {"drop": "true"}}"#),
                    TARGETS,
                    "a route needs exactly one of `event`, `drop: true`, `replace` or `adapt: true`",
                ),
                (
                    "event number",
                    with_targets(r#"{"codex": {"event": 1}}"#),
                    TARGETS,
                    "a route needs exactly one of `event`, `drop: true`, `replace` or `adapt: true`",
                ),
                (
                    "matcher beside event",
                    with_targets(r#"{"codex": {"event": "Stop", "matcher": "Bash"}}"#),
                    TARGETS,
                    "a route needs exactly one of `event`, `drop: true`, `replace` or `adapt: true`",
                ),
                (
                    "unknown action",
                    with_targets(r#"{"codex": {"move": "Stop"}}"#),
                    TARGETS,
                    "a route needs exactly one of `event`, `drop: true`, `replace` or `adapt: true`",
                ),
            ]);
        }

        #[test]
        fn replace_action_violations_are_rejected() {
            let codex = "/hooks/Stop/0/hooks/0/targets/codex";
            let replace =
                |inner: &str| with_targets(&format!(r#"{{"codex": {{"replace": {inner}}}}}"#));
            assert_all_within(&[
                (
                    "replace is a string",
                    replace(r#""Stop""#),
                    codex,
                    "`replace` must be a JSON object",
                ),
                (
                    "replace without event",
                    replace(r#"{"handler": {"type": "command", "command": "n.sh"}}"#),
                    codex,
                    "`replace` needs a string `event` and an object `handler`",
                ),
                (
                    "replace without handler",
                    replace(r#"{"event": "Stop"}"#),
                    codex,
                    "`replace` needs a string `event` and an object `handler`",
                ),
                (
                    "replace extra member",
                    replace(
                        r#"{"event": "Stop", "handler": {"type": "command", "command": "n.sh"}, "timeout": 5}"#,
                    ),
                    codex,
                    "`replace` admits only `event`, `matcher` and `handler`, not `timeout`",
                ),
                (
                    "replace matcher number",
                    replace(r#"{"event": "Stop", "matcher": 1, "handler": {"command": "n.sh"}}"#),
                    codex,
                    "`replace.matcher` must be a string",
                ),
                (
                    "replace handler string",
                    replace(r#"{"event": "Stop", "handler": "n.sh"}"#),
                    codex,
                    "`replace.handler` must be a JSON object",
                ),
                (
                    "nested targets in replacement",
                    replace(
                        r#"{"event": "Stop", "handler": {"type": "command", "command": "n.sh", "targets": {"codex": {"drop": true}}}}"#,
                    ),
                    codex,
                    "a replacement handler is native and cannot carry `targets`",
                ),
            ]);
        }

        #[test]
        fn ill_typed_replacement_controls_are_rejected() {
            let handler = "/hooks/Stop/0/hooks/0/targets/codex/replace/handler";
            let replace = |control: &str| {
                with_targets(&format!(
                    r#"{{"codex": {{"replace": {{"event": "Stop", "handler": {{"type": "command", "command": "n.sh", {control}}}}}}}}}"#
                ))
            };
            for (control, key) in [
                (r#""timeout": "30""#, "timeout"),
                (r#""timeout": 0"#, "timeout"),
                (r#""async": "yes""#, "async"),
            ] {
                let err = parse_err(&replace(control));
                assert_eq!(err.pointer, format!("{handler}/{key}"), "{control}");
                assert_error_within(control, &err, handler);
            }
        }

        #[test]
        fn misplaced_targets_are_rejected() {
            assert_all_within(&[
                (
                    "group targets",
                    r#"{"hooks": {"Stop": [{"targets": {"codex": {"drop": true}}, "hooks": [{"type": "command", "command": "x.sh"}]}]}}"#.into(),
                    "/hooks/Stop/0",
                    "`targets` belongs on a handler, not here",
                ),
                (
                    "document targets",
                    r#"{"hooks": {}, "targets": {"codex": {"drop": true}}}"#.into(),
                    "",
                    "`targets` belongs on a handler, not here",
                ),
            ]);
        }
    }

    mod advisories {
        use super::*;

        fn advisories(src: &str) -> Vec<HookAdvisory> {
            let (_, advisories) = parse(src);
            assert!(advisories.iter().all(|a| a.path == path()));
            advisories
        }

        fn within(a: &HookAdvisory, prefix: &str) -> bool {
            a.pointer == prefix || a.pointer.starts_with(&format!("{prefix}/"))
        }

        #[test]
        fn unknown_event_is_advisory_with_pointer() {
            let found = advisories(
                r#"{"hooks": {"FutureEvent": [{"hooks": [{"type": "command", "command": "x.sh"}]}]}}"#,
            );
            assert_eq!(found.len(), 1, "{found:?}");
            assert!(matches!(
                &found[0].kind, HookAdvisoryKind::UnknownEvent { event } if event == "FutureEvent"
            ));
            assert!(
                within(&found[0], "/hooks/FutureEvent"),
                "{}",
                found[0].pointer
            );
        }

        #[test]
        fn unknown_handler_type_is_advisory_not_error() {
            let found = advisories(&with_handler(r#""type": "webhook", "endpoint": "u""#));
            assert!(found.iter().any(|a| matches!(
                &a.kind,
                HookAdvisoryKind::UnknownHandlerType { handler_type } if handler_type == "webhook"
            ) && within(a, H)), "{found:?}");
        }

        #[test]
        fn handler_key_outside_its_type_is_advisory() {
            let found = advisories(&with_handler(
                r#""type": "command", "command": "x.sh", "url": "https://x", "commandWindows": "x.cmd""#,
            ));
            let keys: Vec<_> = found
                .iter()
                .filter_map(|a| match &a.kind {
                    HookAdvisoryKind::UnknownHandlerKey { key, handler_type }
                        if handler_type == "command" && within(a, H) =>
                    {
                        Some(key.as_str())
                    },
                    _ => None,
                })
                .collect();
            assert_eq!(keys, ["url", "commandWindows"]);
        }

        #[test]
        fn unknown_group_member_is_advisory() {
            let found = advisories(
                r#"{"hooks": {"Stop": [{"note": "n", "hooks": [{"type": "command", "command": "x.sh"}]}]}}"#,
            );
            assert_eq!(found.len(), 1, "{found:?}");
            assert!(matches!(
                &found[0].kind, HookAdvisoryKind::UnknownMember { key } if key == "note"
            ));
            assert!(within(&found[0], "/hooks/Stop/0"));
        }

        #[test]
        fn documented_shapes_produce_no_advisories() {
            let src = r#"{"description": "d", "hooks": {
                "PreToolUse": [{"matcher": "Bash", "hooks": [
                    {"type": "command", "command": "a.sh", "if": "Bash(git *)", "timeout": 5, "statusMessage": "s", "async": true, "shell": "bash", "onFailure": "block"},
                    {"type": "http", "url": "https://x", "headers": {"a": "b"}, "allowedEnvVars": ["A"]},
                    {"type": "mcp_tool", "server": "s", "tool": "t", "input": {"q": 1}},
                    {"type": "prompt", "prompt": "p", "model": "m"},
                    {"type": "agent", "prompt": "p"}
                ]}]}}"#;
            assert!(advisories(src).is_empty());
        }

        #[test]
        fn advisories_map_to_their_rules() {
            let p = path();
            let field_kinds = [
                HookAdvisoryKind::UnknownEvent { event: "E".into() },
                HookAdvisoryKind::UnknownHandlerType {
                    handler_type: "t".into(),
                },
                HookAdvisoryKind::UnknownHandlerKey {
                    key: "k".into(),
                    handler_type: "command".into(),
                },
                HookAdvisoryKind::UnknownMember { key: "m".into() },
            ];
            for kind in field_kinds {
                let advisory = HookAdvisory {
                    path: p.clone(),
                    pointer: "/hooks/E".into(),
                    kind,
                };
                let diag = advisory.to_diagnostic();
                assert_eq!(diag.rule().code(), "WLC005");
                assert!(!diag.is_error());
                assert_eq!(diag.location.as_deref(), Some(SRC_PATH));
            }

            let stray = Path::new("plugins/p/hooks/notes.txt");
            let diag = HookAdvisory {
                path: stray.to_path_buf(),
                pointer: String::new(),
                kind: HookAdvisoryKind::UnrelatedFile,
            }
            .to_diagnostic();
            assert_eq!(diag.rule().code(), "WLP022");
            assert!(!diag.is_error());
            assert!(diag.message.contains("notes.txt"), "{}", diag.message);
            assert!(
                diag.message.contains("hooks/hooks.json"),
                "{}",
                diag.message
            );
        }
    }

    mod artifact_packing {
        use super::*;

        const RICH: &str = r#"{
            "zeta": {"b": 1, "a": [2.50, -0, 1e3]},
            "description": "Ünïcode \"quoted\"",
            "hooks": {
                "Stop": [
                    {"hooks": [{"type": "command", "command": "\"${CLAUDE_PLUGIN_ROOT}\"/s.sh {{ x }}", "timeout": 10}], "note": {"y": null, "x": true}},
                    {"hooks": [{"type": "command", "command": "\"${CLAUDE_PLUGIN_ROOT}\"/s.sh {{ x }}", "timeout": 10}], "note": {"y": null, "x": true}}
                ],
                "PreToolUse": [
                    {"matcher": "Write|Edit", "hooks": [
                        {"type": "mcp_tool", "server": "s", "tool": "t", "input": {"z": [1, {"k": "v"}], "a": 0.10}},
                        {"command": "y.sh", "type": "command", "targets": {
                            "codex": {"replace": {"event": "PreToolUse", "matcher": "apply_patch", "handler": {"type": "command", "command": "n.sh", "timeout": 30}}},
                            "antigravity": {"drop": true},
                            "claude-code": {"event": "PreToolUse"}
                        }}
                    ]}
                ]
            }
        }"#;

        fn load_hook_artifact(tag: &str, src: &str) -> (Tree, Artifact) {
            let tree = Tree::new(tag, "");
            tree.file("hooks/hooks.json", src);
            let project = tree.load().unwrap();
            let hook = project
                .artifacts
                .iter()
                .find(|a| a.kind == ArtifactKind::Hook)
                .expect("hooks.json yields a Hook artifact")
                .clone();
            (tree, hook)
        }

        #[test]
        fn from_artifact_reverses_the_packed_document_exactly() {
            let (_tree, artifact) = load_hook_artifact("hook-pack-rich", RICH);
            let unpacked = HookDocument::from_artifact(&artifact).expect("Hook artifact unpacks");
            let (parsed, _) = parse(RICH);
            assert_eq!(summary(&unpacked), summary(&parsed));
        }

        #[test]
        fn from_artifact_round_trips_port_fixtures() {
            for (tag, src) in [
                ("hook-pack-memory", MZ_MEMORY),
                ("hook-pack-knowledge", MZ_KNOWLEDGE),
                ("hook-pack-handoff", MZ_HANDOFF),
            ] {
                let (_tree, artifact) = load_hook_artifact(tag, src);
                let unpacked = HookDocument::from_artifact(&artifact).unwrap();
                assert_eq!(summary(&unpacked), summary(&parse(src).0), "{tag}");
            }
        }

        /// Document extra before `hooks`, `description` after it; a group with `hooks`
        /// before `matcher` and an extra member in between.
        const INTERLEAVED: &str = r#"{
            "zeta": 1,
            "hooks": {"PreToolUse": [
                {"hooks": [{"type": "command", "command": "a.sh"}], "note": "n", "matcher": "Bash"}
            ]},
            "description": "d"
        }"#;

        #[test]
        fn from_artifact_keeps_document_and_group_member_order() {
            let (_tree, artifact) = load_hook_artifact("hook-pack-order", INTERLEAVED);
            let (parsed, _) = parse(INTERLEAVED);
            assert_eq!(HookDocument::from_artifact(&artifact), Some(parsed));
        }

        // Guards the test above: IR equality must see a member-order change.
        #[test]
        fn document_equality_covers_member_order() {
            let (interleaved, _) = parse(INTERLEAVED);
            let (document_only, _) = parse(
                r#"{"description": "d", "zeta": 1, "hooks": {"PreToolUse": [
                    {"hooks": [{"type": "command", "command": "a.sh"}], "note": "n", "matcher": "Bash"}
                ]}}"#,
            );
            assert_eq!(summary(&interleaved), summary(&document_only));
            assert_ne!(interleaved, document_only);
            let (group_only, _) = parse(
                r#"{"zeta": 1, "hooks": {"PreToolUse": [
                    {"matcher": "Bash", "hooks": [{"type": "command", "command": "a.sh"}], "note": "n"}
                ]}, "description": "d"}"#,
            );
            assert_eq!(summary(&interleaved), summary(&group_only));
            assert_ne!(interleaved, group_only);
        }

        #[test]
        fn from_artifact_is_none_for_other_kinds() {
            let tree = Tree::new("hook-pack-other", "settings: {a: 1}\n");
            tree.prose("skills/a.md");
            let project = tree.load().unwrap();
            assert!(!project.artifacts.is_empty());
            for artifact in &project.artifacts {
                assert!(
                    HookDocument::from_artifact(artifact).is_none(),
                    "{:?}",
                    artifact.kind
                );
            }
        }
    }

    #[test]
    fn hooks_that_is_a_plain_file_fails_the_load() {
        let tree = Tree::new("hooks-plain-file", "");
        tree.file("hooks", "not a directory");

        let err = tree.load().expect_err("`hooks` is a file");
        assert_eq!(
            err.to_string(),
            format!(
                "invalid hook declaration {}: `hooks` must be a directory holding hooks/hooks.json; hooks are declared in a regular hooks/hooks.json",
                tree.root().join("hooks").display()
            ),
        );
    }
}

//! Hook dialects (ADR-0027 D6, ADR-0028 D7) and the ordered JSON codec hook files use.
//!
//! Each [`HookDialect`] is data: receiving events, matcher domains, handler shape, envelope and
//! the action-specific route pairs a host admits. The translator in `weaft-targets` reads it;
//! nothing here selects a different event on its own.

/// One host's hook dialect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookDialect {
    /// `true` only for Claude Code: the source dialect. Events, matchers and handler keys
    /// pass through verbatim; only route keys are stripped and authored routes applied.
    pub native_source: bool,
    /// Receiving events. `identity: true` rows are reachable by name identity.
    pub events: &'static [HookEventRule],
    /// Source tool token -> host tool token (Codex `Edit`/`Write` -> `apply_patch`, ...).
    pub matcher_map: &'static [(&'static str, &'static str)],
    /// Handler `type` values kept on this host.
    pub handler_types: &'static [&'static str],
    /// Handler keys kept on this host (including `type`).
    pub handler_fields: &'static [&'static str],
    /// `type` assumed when a native replacement handler omits it (Antigravity: `Some("command")`).
    pub default_handler_type: Option<&'static str>,
    /// Leading plugin-root prefixes rewritten in commands (Antigravity -> `./`). Empty = none.
    pub command_root: &'static [(&'static str, &'static str)],
    pub envelope: HookEnvelope,
    /// Action-specific eligible source -> destination pairs (D7 determination 4).
    pub transitions: &'static [HookTransition],
}

impl HookDialect {
    /// The receiving event named exactly `name`, if this host has one.
    #[must_use]
    pub fn event(&self, name: &str) -> Option<&'static HookEventRule> {
        self.events.iter().find(|rule| rule.name == name)
    }

    /// The eligible `action` pair `from` -> `to`, if this host admits it.
    #[must_use]
    pub fn transition(
        &self,
        action: TransitionAction,
        from: &str,
        to: &str,
    ) -> Option<&'static HookTransition> {
        self.transitions
            .iter()
            .find(|t| t.action == action && t.from == from && t.to == to)
    }
}

/// One receiving event of a host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookEventRule {
    pub name: &'static str,
    pub identity: bool,
    pub grouping: HookGrouping,
    pub matcher: MatcherDomain,
    pub timeout: HookTimeout,
}

/// Whether an event holds matcher groups or lists handlers directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookGrouping {
    Grouped,
    Flat,
}

/// What a group `matcher` may say on an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatcherDomain {
    /// Matchers pass through verbatim (Claude, the source dialect).
    Native,
    /// Tool-name matcher; scoped tokens must map through `matcher_map` or be one of these
    /// verified native tokens.
    Tools(&'static [&'static str]),
    /// Closed literal value set (Codex `SessionStart` sources, compact triggers).
    Values(&'static [&'static str]),
    /// Host ignores matchers: only an unscoped matcher is admitted.
    Unscoped,
}

/// An event's default command timeout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookTimeout {
    Seconds(u32),
    /// The host bounds the handler by something other than a fixed default (session teardown).
    Constrained,
}

/// The top-level shape of a host's hook file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEnvelope {
    /// `{"description"?, "hooks": {...}}`.
    HooksWrapper,
    /// `{"<plugin>": {...}}`.
    PluginGroup,
}

/// An authored route action that needs an eligible pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionAction {
    Move,
    Replace,
}

/// One eligible route pair with the runtime evidence it needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookTransition {
    pub action: TransitionAction,
    pub from: &'static str,
    pub to: &'static str,
    /// Required runtime evidence recorded with eligibility.
    pub evidence: &'static str,
    pub hint: Option<&'static str>,
}

const fn grouped(
    name: &'static str,
    matcher: MatcherDomain,
    timeout: HookTimeout,
) -> HookEventRule {
    HookEventRule {
        name,
        identity: true,
        grouping: HookGrouping::Grouped,
        matcher,
        timeout,
    }
}

const CLAUDE_DEFAULT: HookTimeout = HookTimeout::Seconds(600);
const CLAUDE_SHORT: HookTimeout = HookTimeout::Seconds(30);
const CLAUDE_NATIVE: MatcherDomain = MatcherDomain::Native;

const CLAUDE_EVENTS: &[HookEventRule] = &[
    grouped("PreToolUse", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("PostToolUse", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("PostToolUseFailure", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("PermissionRequest", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("PermissionDenied", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("SessionStart", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("Setup", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("SessionEnd", CLAUDE_NATIVE, HookTimeout::Constrained),
    grouped("Notification", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("SubagentStart", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("SubagentStop", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("PreCompact", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("PostCompact", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("PreModelSwitch", CLAUDE_NATIVE, CLAUDE_SHORT),
    grouped("PostModelSwitch", CLAUDE_NATIVE, CLAUDE_SHORT),
    grouped("ConfigChange", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("DirectoryAdded", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("FileChanged", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("StopFailure", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("Interrupt", CLAUDE_NATIVE, CLAUDE_SHORT),
    grouped("InstructionsLoaded", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("UserPromptExpansion", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("PreSkillShellCommand", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("Elicitation", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("ElicitationResult", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("CwdChanged", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("UserPromptSubmit", CLAUDE_NATIVE, CLAUDE_SHORT),
    grouped("PostToolBatch", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("Stop", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("TeammateIdle", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("TaskCreated", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("TaskCompleted", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("WorktreeCreate", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("WorktreeRemove", CLAUDE_NATIVE, CLAUDE_DEFAULT),
    grouped("MessageDisplay", CLAUDE_NATIVE, HookTimeout::Seconds(10)),
];

const CLAUDE_COMMAND_KEYS: &[&str] = &[
    "type",
    "if",
    "timeout",
    "statusMessage",
    "once",
    "command",
    "args",
    "shell",
    "async",
    "asyncRewake",
    "onFailure",
];
const CLAUDE_HTTP_KEYS: &[&str] = &[
    "type",
    "if",
    "timeout",
    "statusMessage",
    "once",
    "url",
    "headers",
    "allowedEnvVars",
    "onFailure",
];
const CLAUDE_MCP_TOOL_KEYS: &[&str] = &[
    "type",
    "if",
    "timeout",
    "statusMessage",
    "once",
    "server",
    "tool",
    "input",
    "onFailure",
];
const CLAUDE_PROMPT_KEYS: &[&str] = &[
    "type",
    "if",
    "timeout",
    "statusMessage",
    "once",
    "prompt",
    "model",
];

/// Claude Code's documented handler keys for one handler `type` (None for an unknown type).
#[must_use]
pub fn claude_handler_keys(handler_type: &str) -> Option<&'static [&'static str]> {
    match handler_type {
        "command" => Some(CLAUDE_COMMAND_KEYS),
        "http" => Some(CLAUDE_HTTP_KEYS),
        "mcp_tool" => Some(CLAUDE_MCP_TOOL_KEYS),
        "prompt" | "agent" => Some(CLAUDE_PROMPT_KEYS),
        _ => None,
    }
}

/// Claude Code: the source dialect. Every documented event passes through by identity.
pub const CLAUDE_CODE_HOOKS: HookDialect = HookDialect {
    native_source: true,
    events: CLAUDE_EVENTS,
    matcher_map: &[],
    handler_types: &["command", "http", "mcp_tool", "prompt", "agent"],
    handler_fields: &[
        "type",
        "if",
        "timeout",
        "statusMessage",
        "once",
        "command",
        "args",
        "shell",
        "async",
        "asyncRewake",
        "onFailure",
        "url",
        "headers",
        "allowedEnvVars",
        "server",
        "tool",
        "input",
        "prompt",
        "model",
    ],
    default_handler_type: None,
    command_root: &[],
    envelope: HookEnvelope::HooksWrapper,
    transitions: &[],
};

const CODEX_TOOLS: MatcherDomain = MatcherDomain::Tools(&["Bash", "apply_patch"]);
const CODEX_COMPACT: MatcherDomain = MatcherDomain::Values(&["manual", "auto"]);
const CODEX_DEFAULT: HookTimeout = HookTimeout::Seconds(600);

const CODEX_EVENTS: &[HookEventRule] = &[
    grouped("PreToolUse", CODEX_TOOLS, CODEX_DEFAULT),
    grouped("PostToolUse", CODEX_TOOLS, CODEX_DEFAULT),
    grouped("PermissionRequest", CODEX_TOOLS, CODEX_DEFAULT),
    grouped("PreCompact", CODEX_COMPACT, CODEX_DEFAULT),
    grouped("PostCompact", CODEX_COMPACT, CODEX_DEFAULT),
    grouped(
        "SessionStart",
        MatcherDomain::Values(&["startup", "resume", "clear", "compact", "fork"]),
        CODEX_DEFAULT,
    ),
    grouped("UserPromptSubmit", MatcherDomain::Unscoped, CODEX_DEFAULT),
    grouped("Stop", MatcherDomain::Unscoped, CODEX_DEFAULT),
    grouped(
        "Interrupt",
        MatcherDomain::Unscoped,
        HookTimeout::Constrained,
    ),
    grouped("PreModelRequest", MatcherDomain::Unscoped, CODEX_DEFAULT),
    grouped("PostModelRequest", MatcherDomain::Unscoped, CODEX_DEFAULT),
    grouped(
        "SessionEnd",
        MatcherDomain::Unscoped,
        HookTimeout::Constrained,
    ),
    grouped("SubagentStart", MatcherDomain::Unscoped, CODEX_DEFAULT),
    grouped("SubagentStop", MatcherDomain::Unscoped, CODEX_DEFAULT),
];

/// `OpenAI` Codex plugin hooks (`hooks/hooks.json`, command handlers only).
pub const CODEX_HOOKS: HookDialect = HookDialect {
    native_source: false,
    events: CODEX_EVENTS,
    matcher_map: &[("Edit", "apply_patch"), ("Write", "apply_patch")],
    handler_types: &["command"],
    handler_fields: &["type", "command", "timeout", "statusMessage", "async"],
    default_handler_type: None,
    command_root: &[],
    envelope: HookEnvelope::HooksWrapper,
    transitions: &[
        HookTransition {
            action: TransitionAction::Replace,
            from: "PostToolUse",
            to: "UserPromptSubmit",
            evidence: "the packaged replacement script runs on Codex UserPromptSubmit with the \
                       pinned runtime and reads the prompt payload it needs",
            hint: None,
        },
        HookTransition {
            action: TransitionAction::Replace,
            from: "PostToolUse",
            to: "PostToolUse",
            evidence: "the packaged replacement script runs on Codex PostToolUse for the native \
                       tool matcher with the pinned runtime",
            hint: None,
        },
    ],
};

const ANTIGRAVITY_TIMEOUT: HookTimeout = HookTimeout::Seconds(30);
const ANTIGRAVITY_TOOLS: MatcherDomain = MatcherDomain::Tools(&[
    "run_command",
    "read_file",
    "write_file",
    "edit_file",
    "ask_question",
    "search_web",
]);

const fn flat(name: &'static str, identity: bool) -> HookEventRule {
    HookEventRule {
        name,
        identity,
        grouping: HookGrouping::Flat,
        matcher: MatcherDomain::Unscoped,
        timeout: ANTIGRAVITY_TIMEOUT,
    }
}

const ANTIGRAVITY_PROMPT_EVIDENCE: &str = "PreInvocation fires before every model call; the \
    packaged script must gate on the first call of each prompt and no-op on later calls";
const ANTIGRAVITY_STOP_EVIDENCE: &str =
    "the packaged script's effects are observed once per Antigravity Stop in the pinned runtime";
const ANTIGRAVITY_STOP_HINT: &str =
    "Antigravity Stop cadence is unverified: it may fire on every agent stop, not once per session";

/// Antigravity plugin-grouped hooks (command handlers, flat session events).
pub const ANTIGRAVITY_HOOKS: HookDialect = HookDialect {
    native_source: false,
    events: &[
        flat("SessionStart", true),
        flat("Stop", true),
        flat("PreInvocation", false),
        flat("PostInvocation", false),
        grouped("PreToolUse", ANTIGRAVITY_TOOLS, ANTIGRAVITY_TIMEOUT),
        grouped("PostToolUse", ANTIGRAVITY_TOOLS, ANTIGRAVITY_TIMEOUT),
    ],
    matcher_map: &[
        ("Write", "write_file"),
        ("Edit", "edit_file"),
        ("Bash", "run_command"),
        ("Read", "read_file"),
        ("AskUserQuestion", "ask_question"),
        ("WebSearch", "search_web"),
    ],
    handler_types: &["command"],
    handler_fields: &["type", "command", "timeout"],
    default_handler_type: Some("command"),
    command_root: &[
        ("\"${CLAUDE_PLUGIN_ROOT}\"/", "./"),
        ("${CLAUDE_PLUGIN_ROOT}/", "./"),
    ],
    envelope: HookEnvelope::PluginGroup,
    transitions: &[
        HookTransition {
            action: TransitionAction::Replace,
            from: "PostToolUse",
            to: "PreInvocation",
            evidence: ANTIGRAVITY_PROMPT_EVIDENCE,
            hint: None,
        },
        HookTransition {
            action: TransitionAction::Move,
            from: "UserPromptSubmit",
            to: "PreInvocation",
            evidence: ANTIGRAVITY_PROMPT_EVIDENCE,
            hint: None,
        },
        HookTransition {
            action: TransitionAction::Replace,
            from: "UserPromptSubmit",
            to: "PreInvocation",
            evidence: ANTIGRAVITY_PROMPT_EVIDENCE,
            hint: None,
        },
        HookTransition {
            action: TransitionAction::Move,
            from: "SessionEnd",
            to: "Stop",
            evidence: ANTIGRAVITY_STOP_EVIDENCE,
            hint: Some(ANTIGRAVITY_STOP_HINT),
        },
        HookTransition {
            action: TransitionAction::Replace,
            from: "SessionEnd",
            to: "Stop",
            evidence: ANTIGRAVITY_STOP_EVIDENCE,
            hint: Some(ANTIGRAVITY_STOP_HINT),
        },
    ],
};

/// JSON value with object members kept in source order. Numbers keep their literal source text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

impl JsonValue {
    /// The first member named `key` of an object; `None` for other values.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        match self {
            JsonValue::Object(members) => members.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

/// Why a JSON document failed to decode, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonDecodeError {
    /// RFC 6901 pointer of the innermost container being read.
    pub pointer: String,
    pub message: String,
}

/// Append one RFC 6901 reference token to `pointer`.
#[must_use]
pub fn pointer_push(pointer: &str, token: &str) -> String {
    format!("{pointer}/{}", token.replace('~', "~0").replace('/', "~1"))
}

/// Decode one JSON document; duplicate object members at any depth are an error whose
/// `pointer` names the object holding the duplicate and whose message names the key.
pub fn decode_json(src: &str) -> Result<JsonValue, JsonDecodeError> {
    let mut decoder = Decoder { src, pos: 0 };
    let value = decoder.value("", 0)?;
    decoder.skip_ws();
    if decoder.pos < src.len() {
        return Err(decoder.error("", "trailing characters after the JSON value"));
    }
    Ok(value)
}

// serde_json's default recursion limit; deeper input fails instead of exhausting the stack.
const MAX_DEPTH: usize = 128;

struct Decoder<'a> {
    src: &'a str,
    pos: usize,
}

impl Decoder<'_> {
    fn error(&self, pointer: &str, message: &str) -> JsonDecodeError {
        let consumed = &self.src[..self.pos.min(self.src.len())];
        let line = consumed.matches('\n').count() + 1;
        let column = consumed
            .rsplit('\n')
            .next()
            .map_or(0, |l| l.chars().count())
            + 1;
        JsonDecodeError {
            pointer: pointer.to_owned(),
            message: format!("{message} at line {line} column {column}"),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.as_bytes().get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, byte: u8, pointer: &str) -> Result<(), JsonDecodeError> {
        self.skip_ws();
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.error(pointer, &format!("expected `{}`", char::from(byte))))
        }
    }

    fn value(&mut self, pointer: &str, depth: usize) -> Result<JsonValue, JsonDecodeError> {
        if depth > MAX_DEPTH {
            return Err(self.error(pointer, "JSON nesting is too deep"));
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.object(pointer, depth),
            Some(b'[') => self.array(pointer, depth),
            Some(b'"') => self.string(pointer).map(JsonValue::String),
            Some(b'-' | b'0'..=b'9') => self.number(pointer),
            Some(b't') => self.literal("true", JsonValue::Bool(true), pointer),
            Some(b'f') => self.literal("false", JsonValue::Bool(false), pointer),
            Some(b'n') => self.literal("null", JsonValue::Null, pointer),
            Some(_) => Err(self.error(pointer, "expected a JSON value")),
            None => Err(self.error(pointer, "unexpected end of input")),
        }
    }

    fn literal(
        &mut self,
        word: &str,
        value: JsonValue,
        pointer: &str,
    ) -> Result<JsonValue, JsonDecodeError> {
        if self.src[self.pos..].starts_with(word) {
            self.pos += word.len();
            Ok(value)
        } else {
            Err(self.error(pointer, "expected a JSON value"))
        }
    }

    fn object(&mut self, pointer: &str, depth: usize) -> Result<JsonValue, JsonDecodeError> {
        self.pos += 1;
        let mut members: Vec<(String, JsonValue)> = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(members));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(self.error(pointer, "expected a member name"));
            }
            let key = self.string(pointer)?;
            if members.iter().any(|(k, _)| *k == key) {
                return Err(JsonDecodeError {
                    pointer: pointer.to_owned(),
                    message: format!("duplicate member `{key}`"),
                });
            }
            self.expect(b':', pointer)?;
            let value = self.value(&pointer_push(pointer, &key), depth + 1)?;
            members.push((key, value));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonValue::Object(members));
                },
                _ => return Err(self.error(pointer, "expected `,` or `}`")),
            }
        }
    }

    fn array(&mut self, pointer: &str, depth: usize) -> Result<JsonValue, JsonDecodeError> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            let item_pointer = pointer_push(pointer, &items.len().to_string());
            items.push(self.value(&item_pointer, depth + 1)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonValue::Array(items));
                },
                _ => return Err(self.error(pointer, "expected `,` or `]`")),
            }
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        self.pos - start
    }

    fn number(&mut self, pointer: &str) -> Result<JsonValue, JsonDecodeError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let leading_zero = self.peek() == Some(b'0');
        let int_digits = self.digits();
        if int_digits == 0 || (leading_zero && int_digits > 1) {
            return Err(self.error(pointer, "invalid number"));
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if self.digits() == 0 {
                return Err(self.error(pointer, "invalid number"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if self.digits() == 0 {
                return Err(self.error(pointer, "invalid number"));
            }
        }
        Ok(JsonValue::Number(self.src[start..self.pos].to_owned()))
    }

    fn hex4(&mut self, pointer: &str) -> Result<u32, JsonDecodeError> {
        let digits = self
            .src
            .get(self.pos..self.pos + 4)
            .filter(|d| d.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| self.error(pointer, "invalid `\\u` escape"))?;
        let code = u32::from_str_radix(digits, 16)
            .map_err(|_| self.error(pointer, "invalid `\\u` escape"))?;
        self.pos += 4;
        Ok(code)
    }

    fn unicode_escape(&mut self, pointer: &str) -> Result<char, JsonDecodeError> {
        let first = self.hex4(pointer)?;
        let code = if (0xD800..0xDC00).contains(&first) {
            if !self.src[self.pos..].starts_with("\\u") {
                return Err(self.error(pointer, "lone leading surrogate in `\\u` escape"));
            }
            self.pos += 2;
            let second = self.hex4(pointer)?;
            if !(0xDC00..0xE000).contains(&second) {
                return Err(self.error(pointer, "invalid trailing surrogate in `\\u` escape"));
            }
            0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00)
        } else {
            first
        };
        char::from_u32(code).ok_or_else(|| self.error(pointer, "lone surrogate in `\\u` escape"))
    }

    fn string(&mut self, pointer: &str) -> Result<String, JsonDecodeError> {
        self.pos += 1;
        let mut out = String::new();
        loop {
            let rest = &self.src[self.pos..];
            let Some(c) = rest.chars().next() else {
                return Err(self.error(pointer, "unterminated string"));
            };
            self.pos += c.len_utf8();
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let escaped = self.peek().map(char::from);
                    self.pos += 1;
                    match escaped {
                        Some('"') => out.push('"'),
                        Some('\\') => out.push('\\'),
                        Some('/') => out.push('/'),
                        Some('b') => out.push('\u{8}'),
                        Some('f') => out.push('\u{c}'),
                        Some('n') => out.push('\n'),
                        Some('r') => out.push('\r'),
                        Some('t') => out.push('\t'),
                        Some('u') => out.push(self.unicode_escape(pointer)?),
                        _ => return Err(self.error(pointer, "invalid string escape")),
                    }
                },
                c if c < ' ' => {
                    return Err(self.error(pointer, "control character in string"));
                },
                c => out.push(c),
            }
        }
    }
}

/// Deterministic JSON text: 2-space indented, members in stored order, numbers as their
/// literal text, strings escaped like `serde_json`, trailing newline.
#[must_use]
pub fn encode_json(value: &JsonValue) -> String {
    let mut out = String::new();
    encode_value(value, 0, &mut out);
    out.push('\n');
    out
}

fn encode_value(value: &JsonValue, indent: usize, out: &mut String) {
    match value {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        JsonValue::Number(text) => out.push_str(text),
        JsonValue::String(s) => encode_string(s, out),
        JsonValue::Array(items) if items.is_empty() => out.push_str("[]"),
        JsonValue::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                out.push_str(if i == 0 { "\n" } else { ",\n" });
                push_indent(indent + 1, out);
                encode_value(item, indent + 1, out);
            }
            out.push('\n');
            push_indent(indent, out);
            out.push(']');
        },
        JsonValue::Object(members) if members.is_empty() => out.push_str("{}"),
        JsonValue::Object(members) => {
            out.push('{');
            for (i, (key, item)) in members.iter().enumerate() {
                out.push_str(if i == 0 { "\n" } else { ",\n" });
                push_indent(indent + 1, out);
                encode_string(key, out);
                out.push_str(": ");
                encode_value(item, indent + 1, out);
            }
            out.push('\n');
            push_indent(indent, out);
            out.push('}');
        },
    }
}

fn push_indent(level: usize, out: &mut String) {
    for _ in 0..level {
        out.push_str("  ");
    }
}

fn encode_string(s: &str, out: &mut String) {
    out.push_str(&serde_json::to_string(s).expect("a str always serializes"));
}

// BEGIN D6D7 TESTS: weaft-hosts hooks
#[cfg(test)]
mod tests {
    use super::*;
    use crate::capability::{self, Disposition, PluginCell};
    use crate::kind::ArtifactKind;
    use crate::serfmt::SerFormat;
    use std::collections::BTreeSet;

    const CLAUDE_EVENTS: [&str; 35] = [
        "PreToolUse",
        "PostToolUse",
        "PostToolUseFailure",
        "PermissionRequest",
        "PermissionDenied",
        "SessionStart",
        "Setup",
        "SessionEnd",
        "Notification",
        "SubagentStart",
        "SubagentStop",
        "PreCompact",
        "PostCompact",
        "PreModelSwitch",
        "PostModelSwitch",
        "ConfigChange",
        "DirectoryAdded",
        "FileChanged",
        "StopFailure",
        "Interrupt",
        "InstructionsLoaded",
        "UserPromptExpansion",
        "PreSkillShellCommand",
        "Elicitation",
        "ElicitationResult",
        "CwdChanged",
        "UserPromptSubmit",
        "PostToolBatch",
        "Stop",
        "TeammateIdle",
        "TaskCreated",
        "TaskCompleted",
        "WorktreeCreate",
        "WorktreeRemove",
        "MessageDisplay",
    ];

    const CODEX_EVENTS: [&str; 14] = [
        "PreToolUse",
        "PostToolUse",
        "PermissionRequest",
        "PreCompact",
        "PostCompact",
        "SessionStart",
        "UserPromptSubmit",
        "Stop",
        "Interrupt",
        "PreModelRequest",
        "PostModelRequest",
        "SessionEnd",
        "SubagentStart",
        "SubagentStop",
    ];

    fn set<'a>(items: impl IntoIterator<Item = &'a str>) -> BTreeSet<&'a str> {
        items.into_iter().collect()
    }

    fn event_names(dialect: &HookDialect) -> BTreeSet<&'static str> {
        dialect.events.iter().map(|e| e.name).collect()
    }

    fn rule(dialect: &HookDialect, name: &str) -> &'static HookEventRule {
        dialect
            .event(name)
            .unwrap_or_else(|| panic!("event {name} missing from dialect"))
    }

    fn transitions(dialect: &HookDialect) -> BTreeSet<(bool, &'static str, &'static str)> {
        dialect
            .transitions
            .iter()
            .map(|t| (t.action == TransitionAction::Move, t.from, t.to))
            .collect()
    }

    mod dialects {
        use super::*;

        #[test]
        fn claude_events_are_identity_grouped_with_native_matchers() {
            let d = &CLAUDE_CODE_HOOKS;
            assert!(d.native_source);
            assert_eq!(d.events.len(), CLAUDE_EVENTS.len());
            assert_eq!(event_names(d), set(CLAUDE_EVENTS));
            for name in CLAUDE_EVENTS {
                let r = rule(d, name);
                assert_eq!(r.name, name);
                assert!(r.identity, "{name} identity");
                assert_eq!(r.grouping, HookGrouping::Grouped, "{name} grouping");
                assert_eq!(r.matcher, MatcherDomain::Native, "{name} matcher");
            }
        }

        #[test]
        fn claude_default_timeouts_follow_documented_event_overrides() {
            let d = &CLAUDE_CODE_HOOKS;
            for name in [
                "UserPromptSubmit",
                "Interrupt",
                "PreModelSwitch",
                "PostModelSwitch",
            ] {
                assert_eq!(rule(d, name).timeout, HookTimeout::Seconds(30), "{name}");
            }
            assert_eq!(rule(d, "MessageDisplay").timeout, HookTimeout::Seconds(10));
            assert_eq!(rule(d, "SessionEnd").timeout, HookTimeout::Constrained);
            for name in ["PreToolUse", "PostToolUse", "SessionStart", "Stop", "Setup"] {
                assert_eq!(rule(d, name).timeout, HookTimeout::Seconds(600), "{name}");
            }
        }

        #[test]
        fn claude_keeps_every_handler_type_and_key_without_rewrites() {
            let d = &CLAUDE_CODE_HOOKS;
            assert_eq!(
                set(d.handler_types.iter().copied()),
                set(["command", "http", "mcp_tool", "prompt", "agent"])
            );
            assert_eq!(
                set(d.handler_fields.iter().copied()),
                set([
                    "type",
                    "if",
                    "timeout",
                    "statusMessage",
                    "once",
                    "command",
                    "args",
                    "shell",
                    "async",
                    "asyncRewake",
                    "onFailure",
                    "url",
                    "headers",
                    "allowedEnvVars",
                    "server",
                    "tool",
                    "input",
                    "prompt",
                    "model",
                ])
            );
            assert!(d.matcher_map.is_empty());
            assert!(d.command_root.is_empty());
            assert_eq!(d.default_handler_type, None);
            assert_eq!(d.envelope, HookEnvelope::HooksWrapper);
            assert!(d.transitions.is_empty(), "Claude has no route transitions");
        }

        #[test]
        fn codex_events_matchers_and_timeouts() {
            let d = &CODEX_HOOKS;
            assert!(!d.native_source);
            assert_eq!(d.events.len(), 14);
            assert_eq!(event_names(d), set(CODEX_EVENTS));
            for name in CODEX_EVENTS {
                let r = rule(d, name);
                assert!(r.identity, "{name} identity");
                assert_eq!(r.grouping, HookGrouping::Grouped, "{name} grouping");
                let expected_timeout = if matches!(name, "SessionEnd" | "Interrupt") {
                    HookTimeout::Constrained
                } else {
                    HookTimeout::Seconds(600)
                };
                assert_eq!(r.timeout, expected_timeout, "{name} timeout");
            }
            for name in ["PreToolUse", "PostToolUse", "PermissionRequest"] {
                assert_eq!(
                    rule(d, name).matcher,
                    MatcherDomain::Tools(&["Bash", "apply_patch"]),
                    "{name}"
                );
            }
            for name in ["PreCompact", "PostCompact"] {
                assert_eq!(
                    rule(d, name).matcher,
                    MatcherDomain::Values(&["manual", "auto"])
                );
            }
            assert_eq!(
                rule(d, "SessionStart").matcher,
                MatcherDomain::Values(&["startup", "resume", "clear", "compact", "fork"])
            );
            for name in [
                "UserPromptSubmit",
                "Stop",
                "Interrupt",
                "PreModelRequest",
                "PostModelRequest",
                "SessionEnd",
                "SubagentStart",
                "SubagentStop",
            ] {
                assert_eq!(rule(d, name).matcher, MatcherDomain::Unscoped, "{name}");
            }
        }

        #[test]
        fn codex_handler_shape_matcher_map_and_envelope() {
            let d = &CODEX_HOOKS;
            assert_eq!(
                d.matcher_map.iter().copied().collect::<BTreeSet<_>>(),
                [("Edit", "apply_patch"), ("Write", "apply_patch")]
                    .into_iter()
                    .collect()
            );
            assert_eq!(d.handler_types, &["command"]);
            assert_eq!(
                set(d.handler_fields.iter().copied()),
                set(["type", "command", "timeout", "statusMessage", "async"])
            );
            assert_eq!(d.default_handler_type, None);
            assert!(d.command_root.is_empty());
            assert_eq!(d.envelope, HookEnvelope::HooksWrapper);
        }

        #[test]
        fn codex_transitions_are_two_replacements_including_same_event() {
            let d = &CODEX_HOOKS;
            assert_eq!(
                transitions(d),
                [
                    (false, "PostToolUse", "UserPromptSubmit"),
                    (false, "PostToolUse", "PostToolUse"),
                ]
                .into_iter()
                .collect()
            );
            let same = d
                .transition(TransitionAction::Replace, "PostToolUse", "PostToolUse")
                .expect("same-event Codex replacement is eligible");
            assert_eq!(same.action, TransitionAction::Replace);
            assert_eq!((same.from, same.to), ("PostToolUse", "PostToolUse"));
            assert!(
                d.transition(TransitionAction::Move, "PostToolUse", "UserPromptSubmit")
                    .is_none(),
                "a replacement pair must not admit a plain move"
            );
            assert!(
                d.transition(TransitionAction::Replace, "UserPromptSubmit", "PostToolUse")
                    .is_none(),
                "pairs are directional"
            );
        }

        #[test]
        fn antigravity_events_grouping_and_matchers() {
            let d = &ANTIGRAVITY_HOOKS;
            assert!(!d.native_source);
            assert_eq!(
                event_names(d),
                set([
                    "SessionStart",
                    "Stop",
                    "PreInvocation",
                    "PostInvocation",
                    "PreToolUse",
                    "PostToolUse",
                ])
            );
            for (name, identity) in [
                ("SessionStart", true),
                ("Stop", true),
                ("PreInvocation", false),
                ("PostInvocation", false),
            ] {
                let r = rule(d, name);
                assert_eq!(r.identity, identity, "{name} identity");
                assert_eq!(r.grouping, HookGrouping::Flat, "{name} grouping");
                assert_eq!(r.matcher, MatcherDomain::Unscoped, "{name} matcher");
            }
            for name in ["PreToolUse", "PostToolUse"] {
                let r = rule(d, name);
                assert!(r.identity, "{name} identity");
                assert_eq!(r.grouping, HookGrouping::Grouped);
                assert_eq!(
                    r.matcher,
                    MatcherDomain::Tools(&[
                        "run_command",
                        "read_file",
                        "write_file",
                        "edit_file",
                        "ask_question",
                        "search_web",
                    ])
                );
            }
            for r in d.events {
                assert_eq!(r.timeout, HookTimeout::Seconds(30), "{} timeout", r.name);
            }
        }

        #[test]
        fn antigravity_handler_shape_command_root_and_envelope() {
            let d = &ANTIGRAVITY_HOOKS;
            assert_eq!(
                d.matcher_map.iter().copied().collect::<BTreeSet<_>>(),
                [
                    ("Write", "write_file"),
                    ("Edit", "edit_file"),
                    ("Bash", "run_command"),
                    ("Read", "read_file"),
                    ("AskUserQuestion", "ask_question"),
                    ("WebSearch", "search_web"),
                ]
                .into_iter()
                .collect()
            );
            assert_eq!(d.handler_types, &["command"]);
            assert_eq!(
                set(d.handler_fields.iter().copied()),
                set(["type", "command", "timeout"])
            );
            assert_eq!(d.default_handler_type, Some("command"));
            assert_eq!(
                d.command_root.iter().copied().collect::<BTreeSet<_>>(),
                [
                    ("\"${CLAUDE_PLUGIN_ROOT}\"/", "./"),
                    ("${CLAUDE_PLUGIN_ROOT}/", "./"),
                ]
                .into_iter()
                .collect()
            );
            assert_eq!(d.envelope, HookEnvelope::PluginGroup);
        }

        #[test]
        fn antigravity_transitions_carry_evidence_and_stop_hint() {
            let d = &ANTIGRAVITY_HOOKS;
            assert_eq!(
                transitions(d),
                [
                    (false, "PostToolUse", "PreInvocation"),
                    (true, "UserPromptSubmit", "PreInvocation"),
                    (false, "UserPromptSubmit", "PreInvocation"),
                    (true, "SessionEnd", "Stop"),
                    (false, "SessionEnd", "Stop"),
                ]
                .into_iter()
                .collect()
            );
            for t in d.transitions {
                assert!(
                    !t.evidence.trim().is_empty(),
                    "{:?} {}->{} needs evidence",
                    t.action,
                    t.from,
                    t.to
                );
            }
            for action in [TransitionAction::Move, TransitionAction::Replace] {
                let stop = d
                    .transition(action, "SessionEnd", "Stop")
                    .expect("SessionEnd->Stop eligible");
                let hint = stop.hint.expect("Stop transition carries a hint");
                assert!(hint.contains("unverified"), "hint: {hint}");
            }
            assert!(
                d.transition(TransitionAction::Move, "PostToolUse", "PreInvocation")
                    .is_none()
            );
            assert!(
                d.transition(TransitionAction::Replace, "SessionStart", "Stop")
                    .is_none()
            );
        }

        #[test]
        fn event_lookup_misses_unknown_and_unregistered_events() {
            assert!(CLAUDE_CODE_HOOKS.event("NotAnEvent").is_none());
            assert!(CODEX_HOOKS.event("Notification").is_none());
            assert!(ANTIGRAVITY_HOOKS.event("UserPromptSubmit").is_none());
            assert!(ANTIGRAVITY_HOOKS.event("SessionEnd").is_none());
            // Lookup is exact: host event names are case-sensitive.
            assert!(CODEX_HOOKS.event("stop").is_none());
        }

        #[test]
        fn claude_handler_keys_follow_documented_type_tables() {
            let common = ["type", "if", "timeout", "statusMessage", "once"];
            let expect = |extra: &[&'static str]| {
                common.iter().chain(extra).copied().collect::<BTreeSet<_>>()
            };
            let keys = |t: &str| {
                claude_handler_keys(t)
                    .unwrap_or_else(|| panic!("{t} is a Claude handler type"))
                    .iter()
                    .copied()
                    .collect::<BTreeSet<_>>()
            };
            assert_eq!(
                keys("command"),
                expect(&[
                    "command",
                    "args",
                    "shell",
                    "async",
                    "asyncRewake",
                    "onFailure"
                ])
            );
            assert_eq!(
                keys("http"),
                expect(&["url", "headers", "allowedEnvVars", "onFailure"])
            );
            assert_eq!(
                keys("mcp_tool"),
                expect(&["server", "tool", "input", "onFailure"])
            );
            assert_eq!(keys("prompt"), expect(&["prompt", "model"]));
            assert_eq!(keys("agent"), expect(&["prompt", "model"]));
            assert_eq!(claude_handler_keys("webhook"), None);
            assert_eq!(claude_handler_keys(""), None);
        }
    }

    mod capability_wiring {
        use super::*;

        #[test]
        fn hook_dialect_is_attached_only_to_hook_hosts() {
            let attached = |id: &str| {
                capability::by_id(id)
                    .unwrap_or_else(|| panic!("missing host {id}"))
                    .hook_dialect
            };
            assert_eq!(attached("claude-code"), Some(&CLAUDE_CODE_HOOKS));
            assert_eq!(attached("codex"), Some(&CODEX_HOOKS));
            assert_eq!(attached("antigravity"), Some(&ANTIGRAVITY_HOOKS));
            for id in ["cursor", "agents-md", "opencode", "pi"] {
                assert_eq!(attached(id), None, "{id}");
            }
            assert_eq!(capability::PI_SUBAGENTS.hook_dialect, None);
        }

        #[test]
        fn hook_kind_cells_are_package_only_on_claude_and_codex() {
            for id in ["claude-code", "codex"] {
                let cell = capability::by_id(id).unwrap().kinds.get(ArtifactKind::Hook);
                assert_eq!(cell.disposition, Disposition::Drop, "{id} project cell");
                assert_eq!(cell.format, SerFormat::Json, "{id} format");
                assert_eq!(
                    cell.plugin,
                    PluginCell::native("hooks/hooks.json", true),
                    "{id} plugin cell"
                );
            }
            let ag = capability::by_id("antigravity")
                .unwrap()
                .kinds
                .get(ArtifactKind::Hook);
            assert_eq!(ag.disposition, Disposition::Drop);
            assert_eq!(ag.plugin, PluginCell::DROP);

            for host in [
                capability::by_id("cursor").unwrap(),
                capability::by_id("agents-md").unwrap(),
                capability::by_id("opencode").unwrap(),
                capability::by_id("pi").unwrap(),
                &capability::PI_SUBAGENTS,
            ] {
                let cell = host.kinds.get(ArtifactKind::Hook);
                assert_eq!(cell.disposition, Disposition::Drop, "{}", host.id);
                assert_eq!(cell.plugin, PluginCell::DROP, "{}", host.id);
            }
        }

        #[test]
        fn template_context_does_not_expose_the_hook_dialect() {
            let json = serde_json::to_value(capability::by_id("codex").unwrap()).unwrap();
            assert!(json.get("hook_dialect").is_none());
        }
    }

    mod json {
        use super::*;

        fn decode(src: &str) -> JsonValue {
            decode_json(src).unwrap_or_else(|e| panic!("decode failed: {e:?}"))
        }

        fn num(text: &str) -> JsonValue {
            JsonValue::Number(text.to_owned())
        }

        #[test]
        fn decode_keeps_member_order_and_value_types() {
            let v = decode(r#"{"z": 1, "a": [true, null, "s"], "m": {"y": false, "b": 2}}"#);
            assert_eq!(
                v,
                JsonValue::Object(vec![
                    ("z".into(), num("1")),
                    (
                        "a".into(),
                        JsonValue::Array(vec![
                            JsonValue::Bool(true),
                            JsonValue::Null,
                            JsonValue::String("s".into()),
                        ])
                    ),
                    (
                        "m".into(),
                        JsonValue::Object(vec![
                            ("y".into(), JsonValue::Bool(false)),
                            ("b".into(), num("2")),
                        ])
                    ),
                ])
            );
            assert_eq!(
                v.get("a"),
                Some(&JsonValue::Array(vec![
                    JsonValue::Bool(true),
                    JsonValue::Null,
                    JsonValue::String("s".into()),
                ]))
            );
            assert_eq!(v.get("missing"), None);
            assert_eq!(JsonValue::Array(vec![]).get("z"), None);
        }

        #[test]
        fn decode_rejects_duplicate_members_at_every_depth() {
            let cases = [
                (r#"{"hooks": {}, "hooks": {}}"#, "", "hooks"),
                (r#"{"hooks": {"Stop": [], "Stop": []}}"#, "/hooks", "Stop"),
                (
                    r#"{"hooks": {"Stop": [{"matcher": "a", "matcher": "b", "hooks": []}]}}"#,
                    "/hooks/Stop/0",
                    "matcher",
                ),
                (
                    r#"{"hooks": {"Stop": [{"hooks": [{"type": "command", "type": "http"}]}]}}"#,
                    "/hooks/Stop/0/hooks/0",
                    "type",
                ),
                (
                    r#"{"a": [{"input": {"dupe": 1, "dupe": 2}}]}"#,
                    "/a/0/input",
                    "dupe",
                ),
            ];
            for (src, pointer, key) in cases {
                let err = decode_json(src).expect_err(src);
                assert_eq!(err.pointer, pointer, "{src}");
                assert!(err.message.contains(key), "{src}: {}", err.message);
            }
        }

        #[test]
        fn pointer_escapes_tilde_and_slash_in_member_names() {
            let err = decode_json(r#"{"a/b": {"c~d": {"x": 1, "x": 2}}}"#).unwrap_err();
            assert_eq!(err.pointer, "/a~1b/c~0d");
        }

        #[test]
        fn decode_rejects_malformed_text() {
            for src in [
                "",
                "{",
                r#"{"a": }"#,
                "{} trailing",
                r#"{"a": 1,}"#,
                "[1 2]",
            ] {
                assert!(decode_json(src).is_err(), "{src:?} must fail");
            }
        }

        #[test]
        fn numbers_keep_their_literal_text_through_encode() {
            let v = decode(r#"{"a": 10, "b": 1.50, "c": -0, "d": 1e3, "e": 12345678901234567890}"#);
            assert_eq!(v.get("b"), Some(&num("1.50")));
            assert_eq!(v.get("d"), Some(&num("1e3")));
            assert_eq!(
                encode_json(&v),
                "{\n  \"a\": 10,\n  \"b\": 1.50,\n  \"c\": -0,\n  \"d\": 1e3,\n  \"e\": 12345678901234567890\n}\n"
            );
        }

        #[test]
        fn strings_decode_escapes_and_encode_like_serde_json() {
            let v = decode(r#"{"s": "q\"b\\n\n\t\u00e9\/\u0001"}"#);
            assert_eq!(
                v.get("s"),
                Some(&JsonValue::String("q\"b\\n\n\t\u{e9}/\u{1}".into()))
            );
            let expected = serde_json::to_string_pretty(&serde_json::json!({
                "s": "q\"b\\n\n\t\u{e9}/\u{1}"
            }))
            .unwrap()
                + "\n";
            assert_eq!(encode_json(&v), expected);
        }

        #[test]
        fn surrogate_pair_escape_decodes_and_encodes_like_serde_json() {
            let v = decode(r#"{"s": "smile \ud83d\ude00"}"#);
            assert_eq!(
                v.get("s"),
                Some(&JsonValue::String("smile \u{1F600}".into()))
            );
            let expected =
                serde_json::to_string_pretty(&serde_json::json!({"s": "smile \u{1F600}"})).unwrap()
                    + "\n";
            assert_eq!(encode_json(&v), expected);
        }

        #[test]
        fn number_with_leading_zero_is_rejected() {
            for src in [r#"{"a": 01}"#, "[-01]", r#"{"timeout": 007}"#] {
                assert!(serde_json::from_str::<serde_json::Value>(src).is_err());
                assert!(decode_json(src).is_err(), "{src:?} must fail");
            }
            assert_eq!(
                decode("[0, -0.5]"),
                JsonValue::Array(vec![num("0"), num("-0.5")])
            );
        }

        #[test]
        fn encode_is_two_space_pretty_in_stored_order_with_trailing_newline() {
            let v = JsonValue::Object(vec![
                ("z".into(), JsonValue::Bool(true)),
                (
                    "a".into(),
                    JsonValue::Array(vec![
                        num("1"),
                        JsonValue::Object(vec![("k".into(), JsonValue::Null)]),
                    ]),
                ),
                (
                    "s".into(),
                    JsonValue::String("${CLAUDE_PLUGIN_ROOT} {{ x }}".into()),
                ),
            ]);
            assert_eq!(
                encode_json(&v),
                "{\n  \"z\": true,\n  \"a\": [\n    1,\n    {\n      \"k\": null\n    }\n  ],\n  \"s\": \"${CLAUDE_PLUGIN_ROOT} {{ x }}\"\n}\n"
            );
        }

        #[test]
        fn port_fixtures_round_trip_byte_for_byte() {
            for src in [
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../weaft-cli/tests/fixtures/port_structured_hooks/mz-memory.json"
                )),
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../weaft-cli/tests/fixtures/port_structured_hooks/mz-knowledge.json"
                )),
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../weaft-cli/tests/fixtures/port_structured_hooks/mz-handoff.json"
                )),
            ] {
                assert_eq!(encode_json(&decode(src)), src);
            }
        }
    }
}
// END D6D7 TESTS: weaft-hosts hooks

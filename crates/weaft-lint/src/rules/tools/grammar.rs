//! Parsing and matching of Claude Code tool names and grant entries.

use yaml_serde::Value;

pub(crate) const BUILTINS: &[&str] = &[
    "Agent",
    "Artifact",
    "AskUserQuestion",
    "Bash",
    "CronCreate",
    "CronDelete",
    "CronList",
    "Edit",
    "EndConversation",
    "EnterPlanMode",
    "EnterWorktree",
    "ExitPlanMode",
    "ExitWorktree",
    "Glob",
    "Grep",
    "LSP",
    "ListAgents",
    "ListMcpResourcesTool",
    "ListPlugins",
    "ListSkills",
    "Monitor",
    "NotebookEdit",
    "PowerShell",
    "Read",
    "ReadMcpResourceTool",
    "REPL",
    "ScheduleWakeup",
    "SearchPlugins",
    "SearchSkills",
    "SendMessage",
    "Skill",
    "SubagentHandback",
    "Task",
    "TaskCreate",
    "TaskGet",
    "TaskList",
    "TaskOutput",
    "TaskStop",
    "TaskUpdate",
    "TodoRead",
    "TodoWrite",
    "ToolSearch",
    "WaitForMcpServers",
    "WebFetch",
    "WebSearch",
    "Workflow",
    "Write",
    "propose_skills",
];

pub(crate) const DISPATCH_FILTER: &[&str] = &[
    "AskUserQuestion",
    "EndConversation",
    "EnterPlanMode",
    "ScheduleWakeup",
    "WaitForMcpServers",
    "Workflow",
    "propose_skills",
];

pub(crate) fn tool_entries(value: &Value) -> Option<Vec<&str>> {
    if let Some(items) = value.as_sequence() {
        return items.iter().map(Value::as_str).collect();
    }
    let text = value.as_str()?;
    let mut entries = Vec::new();
    let mut start = 0;
    let mut depth = 0usize;
    let mut quote = None;
    let mut escaped = false;
    for (offset, character) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if character == '\\' {
            escaped = true;
        } else if quote.is_some() {
            if quote == Some(character) {
                quote = None;
            }
        } else if character == '(' {
            depth += 1;
        } else if character == ')' {
            depth = depth.checked_sub(1)?;
        } else if depth > 0 && matches!(character, '\'' | '"') {
            quote = Some(character);
        } else if depth == 0 && (character == ',' || character.is_whitespace()) {
            if start < offset {
                entries.push(&text[start..offset]);
            }
            start = offset + character.len_utf8();
        }
    }
    if depth != 0 || quote.is_some() || escaped {
        return None;
    }
    if start < text.len() {
        entries.push(&text[start..]);
    }
    Some(entries)
}

pub(crate) fn tool_base(entry: &str) -> &str {
    entry.split_once('(').map_or(entry, |(base, _)| base).trim()
}

pub(crate) fn is_builtin_or_mcp(tool: &str) -> bool {
    BUILTINS.contains(&tool) || is_mcp(tool)
}

pub(crate) fn is_mcp(tool: &str) -> bool {
    tool.strip_prefix("mcp__")
        .and_then(|name| name.split_once("__"))
        .is_some_and(|(server, operation)| !server.is_empty() && !operation.is_empty())
        && tool
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

pub(crate) fn similar_tool(candidate: &str, known: &str) -> bool {
    if candidate.eq_ignore_ascii_case(known) {
        return true;
    }
    if !candidate.is_ascii() || candidate.len().abs_diff(known.len()) > 1 {
        return false;
    }
    let prefix = candidate
        .bytes()
        .zip(known.bytes())
        .take_while(|(left, right)| left == right)
        .count();
    let candidate = &candidate.as_bytes()[prefix..];
    let known = &known.as_bytes()[prefix..];
    match (candidate, known) {
        ([_, more @ ..], original) if more == original => true,
        (original, [_, more @ ..]) if more == original => true,
        ([_, more @ ..], [_, original @ ..]) if more == original => true,
        ([first, second, more @ ..], [other_first, other_second, original @ ..]) => {
            first == other_second && second == other_first && more == original
        },
        _ => false,
    }
}

pub(crate) fn matches_tool(entry: &str, tool: &str, deny: bool) -> bool {
    let mut pattern = tool_base(entry);
    if pattern == tool || pattern == "*" || (tool == "Agent" && pattern == "Task") {
        return true;
    }
    if !tool.starts_with("mcp__") {
        return false;
    }
    if deny && pattern.starts_with("mcp__") && !pattern.contains('*') {
        return tool
            .strip_prefix(pattern)
            .is_some_and(|suffix| suffix.starts_with("__"));
    }
    if let Some(prefix) = pattern.strip_suffix('*') {
        pattern = prefix;
        return tool.starts_with(pattern);
    }
    false
}

pub(crate) fn literal_tool_list(entries: &[&str]) -> bool {
    entries.iter().all(|entry| {
        let entry = tool_base(entry);
        !entry.is_empty()
            && entry
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'*'))
            && (!entry.contains('*')
                || entry == "*"
                || entry
                    .strip_suffix('*')
                    .is_some_and(|prefix| !prefix.contains('*') && prefix.starts_with("mcp__")))
    })
}

pub(crate) fn broad_bash(entry: &str) -> bool {
    if matches!(entry, "Bash" | "Bash(*)") {
        return true;
    }
    let Some(command) = entry
        .strip_prefix("Bash(")
        .and_then(|value| value.strip_suffix(')'))
    else {
        return false;
    };
    let command = command.trim();
    if command == "*" {
        return true;
    }
    let (binary, args) = if let Some(binary) = command.strip_suffix(":*") {
        (binary, "*")
    } else if let Some((binary, args)) = command.split_once(char::is_whitespace) {
        (binary, args.trim())
    } else {
        return command.ends_with('*');
    };
    let binary = binary.trim_matches(['\'', '"']);
    let binary = binary.rsplit('/').next().unwrap_or(binary);
    matches!(
        binary,
        "sh" | "bash"
            | "zsh"
            | "fish"
            | "dash"
            | "ksh"
            | "python"
            | "python2"
            | "python3"
            | "ruby"
            | "perl"
            | "node"
            | "nodejs"
            | "php"
            | "pwsh"
            | "powershell"
            | "env"
            | "xargs"
    ) && args
        .split_whitespace()
        .all(|part| part == "*" || part.starts_with('-'))
        && args.ends_with('*')
}

pub(crate) fn broad_bash_message(entry: &str) -> String {
    format!("`{entry}` grants a broad Bash command scope")
}

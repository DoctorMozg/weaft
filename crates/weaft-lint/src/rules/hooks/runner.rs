//! Resolving and inspecting the script a hook command runs.

use crate::file_kind::FileKind;
use crate::finding::Finding;
use crate::hosts::rules::{Rule, WLH002, WLH003, WLH004};
use crate::paths::normalize_from;
use crate::rules::hooks::shell::emits_context;
use crate::rules::hooks::shell::{RunMode, Shell, Syntax, posix_shebang, root_tail, simple_words};
use crate::rules::hooks::{ANTIGRAVITY, CLAUDE, CODEX, CURSOR, HookFile};
use crate::rules::plain_files::{excluded, plain_metadata};
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

pub(crate) struct Runner<'a> {
    pub(crate) file: &'a HookFile<'a>,
    pub(crate) event: &'a str,
    pub(crate) subject: &'a str,
}

pub(crate) struct ResolvedScript {
    pub(crate) relative: String,
    bundled: bool,
}

impl Runner<'_> {
    pub(crate) fn command(&self, handler: &Map<String, Value>, findings: &mut Vec<Finding>) {
        let Some(command) = handler
            .get("command")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
        else {
            self.file.schema(
                findings,
                self.subject,
                "expected a nonempty `command` string",
            );
            return;
        };
        if let Some(args) = handler.get("args").filter(|_| self.file.host == CLAUDE) {
            let Some(args) = args
                .as_array()
                .and_then(|args| args.iter().map(Value::as_str).collect::<Option<Vec<_>>>())
            else {
                self.file.schema(
                    findings,
                    self.subject,
                    "expected `args` to be an array of strings",
                );
                return;
            };
            if !command.contains(['/', '\\']) && command.contains(char::is_whitespace) {
                self.file.schema(
                    findings,
                    self.subject,
                    "exec form expects one program in `command`; put its arguments in `args`",
                );
                return;
            }
            self.invocation(command, &args, Syntax::Literal, findings);
            return;
        }
        let shell = match handler.get("shell").and_then(Value::as_str) {
            Some("bash") if self.file.host == CLAUDE => Shell::Posix,
            Some("powershell") if self.file.host == CLAUDE => Shell::Pwsh,
            Some(_) if self.file.host == CLAUDE => return,
            _ if cfg!(unix) && self.file.ctx.virtual_assets.is_none() => Shell::Posix,
            // Planned package hooks run under the host's POSIX command form at a known plugin root.
            _ if self.file.ctx.virtual_assets.is_some()
                && self.file.plugin.is_some()
                && self.file.file.kind == FileKind::HookConfig =>
            {
                Shell::Posix
            },
            _ => Shell::Unknown,
        };
        self.shell_command(command, shell, findings);
    }

    pub(crate) fn warn(
        &self,
        rule: &'static Rule,
        message: impl AsRef<str>,
        findings: &mut Vec<Finding>,
    ) {
        findings.push(self.file.finding(rule, self.subject, message));
    }

    fn shell_command(&self, command: &str, shell: Shell, findings: &mut Vec<Finding>) {
        match shell {
            Shell::Posix => {
                self.posix_text(command, None, findings);
                self.simple_invocation(command, Syntax::Posix, findings);
            },
            Shell::Pwsh => {
                if let Some(script) = command
                    .trim()
                    .strip_prefix("& \"")
                    .and_then(|text| text.strip_suffix('"'))
                    .filter(|path| !path.contains(['"', '`']))
                {
                    self.inspect(
                        script,
                        Syntax::PowerShell,
                        RunMode::Interpreted(Shell::Pwsh),
                        findings,
                    );
                }
            },
            Shell::Unknown
                if !command.contains(['"', '\'', '\\', '$', '*', '?', '[', ']', '~']) =>
            {
                self.simple_invocation(command, Syntax::Literal, findings);
            },
            Shell::Unknown => {},
        }
    }

    fn simple_invocation(&self, command: &str, syntax: Syntax, findings: &mut Vec<Finding>) {
        let Some(words) = simple_words(command) else {
            return;
        };
        let Some((program, args)) = words.split_first() else {
            return;
        };
        if !program.literal_dollar && !args.iter().take(2).any(|word| word.literal_dollar) {
            let args: Vec<_> = args.iter().map(|word| word.text.as_str()).collect();
            self.invocation(&program.text, &args, syntax, findings);
        }
    }

    pub(crate) fn invocation(
        &self,
        command: &str,
        args: &[&str],
        syntax: Syntax,
        findings: &mut Vec<Finding>,
    ) {
        let program = command.rsplit('/').next().unwrap_or(command);
        if matches!(syntax, Syntax::Posix) && matches!(program, "." | "source") {
            if let Some(path) = args.first().filter(|path| path.contains('/')) {
                self.inspect(path, syntax, RunMode::Interpreted(Shell::Posix), findings);
            }
            return;
        }
        let (shell, flags): (Option<Shell>, &[&str]) = match program {
            "sh" | "bash" | "dash" | "ksh" | "zsh" => (Some(Shell::Posix), &["-c", "-lc"][..]),
            "pwsh" | "powershell" => (Some(Shell::Pwsh), &["-Command", "-EncodedCommand"]),
            "python" | "python3" | "ruby" | "perl" | "node" | "deno" | "bun" => {
                (None, &["-c", "-e", "--eval"])
            },
            _ => {
                if command.contains('/') {
                    self.inspect(command, syntax, RunMode::Direct, findings);
                }
                return;
            },
        };
        let Some(first) = args.first().copied() else {
            return;
        };
        if flags.contains(&first) {
            if self.file.ctx.profiles.contains("authoring") && args.len() > 1 {
                self.warn(
                    &WLH003,
                    format!("inline interpreter code in `{program}`; move the hook to a script"),
                    findings,
                );
            }
            if let Some(code) = args.get(1).filter(|_| matches!(shell, Some(Shell::Posix))) {
                self.posix_text(code, None, findings);
            }
            return;
        }
        let target = if first == "--" || first.eq_ignore_ascii_case("-File") {
            args.get(1).copied()
        } else {
            (!first.starts_with('-')).then_some(first)
        };
        if let Some(target) = target {
            self.inspect(
                target,
                syntax,
                shell.map_or(RunMode::Other, RunMode::Interpreted),
                findings,
            );
        }
    }

    pub(crate) fn cwd(&self) -> Option<(&str, bool)> {
        if self.file.host == ANTIGRAVITY {
            return self.file.plugin.map(|plugin| (plugin, true));
        }
        if self.file.host == CURSOR {
            if let Some(plugin) = self.file.plugin {
                if !matches!(self.event, "stop" | "subagentStop") {
                    return Some((plugin, true));
                }
            } else if let Some(project) = self.file.project {
                return Some((project, false));
            }
        }
        None
    }

    pub(crate) fn resolve(&self, path: &str, syntax: Syntax) -> Option<ResolvedScript> {
        let plugin_names: &[&str] = match self.file.host {
            CLAUDE => &["CLAUDE_PLUGIN_ROOT"],
            // Codex documents `PLUGIN_ROOT` and keeps the Claude spelling as an alias.
            CODEX => &["PLUGIN_ROOT", "CLAUDE_PLUGIN_ROOT"],
            ANTIGRAVITY => &[],
            _ => &["CURSOR_PLUGIN_ROOT"],
        };
        let (base, bundled, tail) = if Path::new(path).is_absolute() {
            if self.file.ctx.virtual_assets.is_some() {
                return None;
            }
            let base = self.file.plugin.or(self.file.project)?;
            let absolute_base = self.file.ctx.root.join(base);
            (
                base,
                self.file.plugin.is_some(),
                Path::new(path).strip_prefix(absolute_base).ok()?.to_str()?,
            )
        } else if let Some(path) = plugin_names
            .iter()
            .find_map(|name| root_tail(path, name, syntax))
        {
            (self.file.plugin?, true, path)
        } else if let Some(path) = root_tail(path, "CLAUDE_PROJECT_DIR", syntax) {
            if self.file.host != CLAUDE {
                return None;
            }
            (self.file.project?, false, path)
        } else {
            let (root, bundled) = self.cwd()?;
            (root, bundled, path)
        };
        let dynamic = match syntax {
            Syntax::Literal => tail.contains("${"),
            Syntax::Posix | Syntax::PowerShell => {
                tail.contains(['$', '`', '*', '?', '[', ']', '{', '}', '~'])
            },
        };
        if tail.is_empty()
            || dynamic
            || tail.contains(['\n', '\r'])
            || tail.split('/').any(|part| part == "..")
        {
            return None;
        }
        let relative = normalize_from(base, tail)?;
        if excluded(self.file.ctx, &relative) {
            return None;
        }
        Some(ResolvedScript { relative, bundled })
    }

    pub(crate) fn inspect(
        &self,
        target: &str,
        syntax: Syntax,
        mode: RunMode,
        findings: &mut Vec<Finding>,
    ) {
        let Some(script) = self.resolve(target, syntax) else {
            return;
        };
        let mut visited = BTreeSet::new();
        self.read_script(&script, mode, &mut visited, findings);
    }

    pub(crate) fn read_script(
        &self,
        script: &ResolvedScript,
        mode: RunMode,
        visited: &mut BTreeSet<String>,
        findings: &mut Vec<Finding>,
    ) {
        if visited.len() >= 32 || !visited.insert(script.relative.clone()) {
            return;
        }
        let ctx = self.file.ctx;
        let (text, executable) = if let Some(assets) = &ctx.virtual_assets {
            if let Some(asset) = assets.get(&script.relative) {
                (asset.contents.clone(), asset.executable)
            } else {
                if script.bundled {
                    self.missing(script, findings);
                }
                return;
            }
        } else {
            let relative = Path::new(&script.relative);
            let metadata = match plain_metadata(&ctx.root, relative) {
                Ok(Some(metadata)) if metadata.is_file() => metadata,
                Ok(_) => {
                    self.missing(script, findings);
                    return;
                },
                Err(_) => return,
            };
            let text = (metadata.len() <= 1024 * 1024)
                .then(|| fs::read_to_string(ctx.root.join(relative)).ok())
                .flatten();
            (text, execute_mode(&metadata))
        };
        if matches!(mode, RunMode::Direct) && executable == Some(false) {
            let path = &script.relative;
            findings.push(
                self.file
                    .finding(
                        &WLH002,
                        self.subject,
                        format!("direct hook script `{path}` has no Unix execute bit"),
                    )
                    .with_related_path(path),
            );
        }
        let Some(text) = text else { return };
        if matches!(mode, RunMode::Interpreted(Shell::Posix))
            || (matches!(mode, RunMode::Direct) && posix_shebang(&text))
        {
            self.posix_text(&text, Some(&script.relative), findings);
            self.sourced(&text, visited, findings);
        } else if text
            .lines()
            .any(|line| emits_context(self.event, line.trim()))
        {
            self.warn(
                &WLH004,
                format!(
                    "script `{}` emits context that this compaction event does not inject",
                    script.relative
                ),
                findings,
            );
        }
    }

    pub(crate) fn missing(&self, script: &ResolvedScript, findings: &mut Vec<Finding>) {
        self.warn(
            &WLH002,
            format!("hook script `{}` is missing", script.relative),
            findings,
        );
    }
}

#[cfg(unix)]
fn execute_mode(metadata: &fs::Metadata) -> Option<bool> {
    use std::os::unix::fs::PermissionsExt as _;
    Some(metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn execute_mode(_: &fs::Metadata) -> Option<bool> {
    None
}

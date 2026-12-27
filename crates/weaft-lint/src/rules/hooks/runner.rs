//! Resolving and inspecting the script a hook command runs.

mod dependencies;

use self::dependencies::ScriptText;
use crate::file_kind::FileKind;
use crate::finding::Finding;
use crate::hosts::rules::{Rule, WLH002, WLH004};
use crate::hosts::{ANTIGRAVITY, CLAUDE, CODEX, CURSOR};
use crate::paths::normalize_from;
use crate::rules::hooks::HookFile;
use crate::rules::hooks::script::posix_warnings;
use crate::rules::hooks::shell::emits_context;
use crate::rules::hooks::shell::{RunMode, Shell, Syntax, posix_shebang, root_tail, simple_words};
use crate::rules::plain_files::{AssetRead, excluded, read_asset};
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::path::Path;

pub(super) struct Runner<'a> {
    pub(super) file: &'a HookFile<'a>,
    pub(super) event: &'a str,
    pub(super) subject: &'a str,
}

struct ResolvedScript {
    relative: String,
    bundled: bool,
}

impl Runner<'_> {
    pub(super) fn command(&self, handler: &Map<String, Value>, findings: &mut Vec<Finding>) {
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
            _ if cfg!(unix) && !self.file.ctx.evidence.is_compiled() => Shell::Posix,
            // Planned package hooks run under the host's POSIX command form at a known plugin root.
            _ if self.file.ctx.evidence.is_compiled()
                && self.file.plugin.is_some()
                && self.file.file.kind == FileKind::HookConfig =>
            {
                Shell::Posix
            },
            _ => Shell::Unknown,
        };
        self.shell_command(command, shell, findings);
    }

    fn warn(&self, rule: &'static Rule, message: impl AsRef<str>, findings: &mut Vec<Finding>) {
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
                        RunMode::Interpreted(Shell::Pwsh, None),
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

    fn invocation(
        &self,
        command: &str,
        args: &[&str],
        syntax: Syntax,
        findings: &mut Vec<Finding>,
    ) {
        let program = command.rsplit('/').next().unwrap_or(command);
        if matches!(syntax, Syntax::Posix) && matches!(program, "." | "source") {
            if let Some(path) = args.first().filter(|path| path.contains('/')) {
                self.inspect(
                    path,
                    syntax,
                    RunMode::Interpreted(Shell::Posix, None),
                    findings,
                );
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
                    self.inspect(
                        command,
                        syntax,
                        RunMode::Direct(args.first().copied()),
                        findings,
                    );
                }
                return;
            },
        };
        let Some(first) = args.first().copied() else {
            return;
        };
        if flags.contains(&first) {
            self.inline_interpreter(program, shell, args, findings);
            return;
        }
        let position = usize::from(first == "--" || first.eq_ignore_ascii_case("-File"));
        let target = args
            .get(position)
            .filter(|target| position == 1 || !target.starts_with('-'));
        if let Some(target) = target {
            let mode = match (shell, program) {
                (Some(shell), _) => RunMode::Interpreted(shell, args.get(position + 1).copied()),
                (None, "node") => RunMode::Node,
                _ => RunMode::Other,
            };
            self.inspect(target, syntax, mode, findings);
        }
    }

    fn cwd(&self) -> Option<(&str, bool)> {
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

    fn resolve(&self, path: &str, syntax: Syntax) -> Option<ResolvedScript> {
        let plugin_names: &[&str] = match self.file.host {
            CLAUDE => &["CLAUDE_PLUGIN_ROOT"],
            // Codex documents `PLUGIN_ROOT` and keeps the Claude spelling as an alias.
            CODEX => &["PLUGIN_ROOT", "CLAUDE_PLUGIN_ROOT"],
            ANTIGRAVITY => &[],
            _ => &["CURSOR_PLUGIN_ROOT"],
        };
        let (base, bundled, tail) = if Path::new(path).is_absolute() {
            // A compiled plan has no checkout to anchor an absolute path.
            if self.file.ctx.evidence.is_compiled() {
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

    fn inspect(
        &self,
        target: &str,
        syntax: Syntax,
        mode: RunMode<'_>,
        findings: &mut Vec<Finding>,
    ) {
        let Some(script) = self.resolve(target, syntax) else {
            return;
        };
        let mut visited = BTreeSet::new();
        self.read_script(&script, mode, &mut visited, findings);
    }

    fn read_script(
        &self,
        script: &ResolvedScript,
        mode: RunMode<'_>,
        visited: &mut BTreeSet<String>,
        findings: &mut Vec<Finding>,
    ) {
        if visited.len() >= 32 || !visited.insert(script.relative.clone()) {
            return;
        }
        let ctx = self.file.ctx;
        let (text, executable) = match read_asset(ctx, &script.relative) {
            AssetRead::Present { text, executable } => (text, executable),
            // A compiled plan only vouches for bundled scripts; a checkout vouches for every path.
            AssetRead::Absent => {
                if script.bundled || !ctx.evidence.is_compiled() {
                    self.missing(script, findings);
                }
                return;
            },
            AssetRead::Unreadable => return,
        };
        if matches!(mode, RunMode::Direct(_)) && executable == Some(false) {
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
        self.check_dependencies(
            ScriptText {
                resolved: script,
                text: &text,
            },
            mode,
            visited,
            findings,
        );
        if matches!(mode, RunMode::Interpreted(Shell::Posix, _))
            || (matches!(mode, RunMode::Direct(_)) && posix_shebang(&text))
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

    fn sourced(&self, text: &str, visited: &mut BTreeSet<String>, findings: &mut Vec<Finding>) {
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some(words) = simple_words(line) else {
                break;
            };
            let [program, args @ ..] = words.as_slice() else {
                continue;
            };
            match (program.text.as_str(), args) {
                ("source" | ".", [target])
                    if !target.literal_dollar
                        && (target.text.starts_with('$') || target.text.contains('/')) =>
                {
                    if let Some(script) = self.resolve(&target.text, Syntax::Posix) {
                        self.read_script(
                            &script,
                            RunMode::Interpreted(Shell::Posix, None),
                            visited,
                            findings,
                        );
                    }
                    // Sourced code can change directory or shell state.
                    break;
                },
                ("set" | "export" | "true", _) => {},
                _ => break,
            }
        }
    }

    fn posix_text(&self, text: &str, path: Option<&str>, findings: &mut Vec<Finding>) {
        let authoring = self.file.ctx.profiles.contains("authoring");
        for (rule, message) in posix_warnings(text, path, self.event, authoring) {
            self.warn(rule, message, findings);
        }
    }

    fn missing(&self, script: &ResolvedScript, findings: &mut Vec<Finding>) {
        self.warn(
            &WLH002,
            format!("hook script `{}` is missing", script.relative),
            findings,
        );
    }
}

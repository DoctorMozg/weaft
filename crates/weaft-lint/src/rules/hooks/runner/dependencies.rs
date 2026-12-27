//! Literal package dependencies of hook entry points.

use super::{ResolvedScript, Runner};
use crate::finding::Finding;
use crate::hosts::rules::{WLH002, WLH003};
use crate::paths::{has_extension, normalize_from, strip_layout_root};
use crate::rules::hooks::shell::{RunMode, Shell, Syntax};
use crate::rules::plain_files::{excluded, plain_metadata};
use std::collections::BTreeSet;
use std::path::Path;

enum ModuleProbe {
    Found(String),
    Missing,
    Unchecked,
}

#[derive(Clone, Copy)]
pub(super) struct ScriptText<'a> {
    pub(super) resolved: &'a ResolvedScript,
    pub(super) text: &'a str,
}

impl Runner<'_> {
    pub(super) fn inline_interpreter(
        &self,
        program: &str,
        shell: Option<Shell>,
        args: &[&str],
        findings: &mut Vec<Finding>,
    ) {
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
        if program == "node" {
            self.node_eval(args, findings);
        }
    }

    fn node_eval(&self, args: &[&str], findings: &mut Vec<Finding>) {
        let ["-e" | "--eval", code, argument, ..] = args else {
            return;
        };
        if let Some(variable) = eval_root(code).filter(|_| literal_path(argument)) {
            let path = format!("${{{variable}}}/{argument}");
            if let Some(script) = self.resolve(&path, Syntax::Literal) {
                match self.probe_module(&script.relative) {
                    ModuleProbe::Found(relative) => self.read_node_module(
                        &ResolvedScript { relative, ..script },
                        &mut BTreeSet::new(),
                        findings,
                    ),
                    ModuleProbe::Missing => self.missing(&script, findings),
                    ModuleProbe::Unchecked => self.unchecked(&script, argument, findings),
                }
            }
        }
    }

    pub(super) fn check_dependencies(
        &self,
        input: ScriptText<'_>,
        mode: RunMode<'_>,
        visited: &mut BTreeSet<String>,
        findings: &mut Vec<Finding>,
    ) {
        let ScriptText {
            resolved: script,
            text,
        } = input;
        if matches!(mode, RunMode::Node) {
            for line in node_statements(text) {
                if let Some(dependency) = require_path(line) {
                    self.check_module(script, dependency, visited, findings);
                } else if let Some(path) = node_worker_path(line) {
                    if let Some(relative) = self.script_relative(script, path) {
                        self.read_script(
                            &ResolvedScript {
                                relative,
                                bundled: script.bundled,
                            },
                            RunMode::Node,
                            visited,
                            findings,
                        );
                    }
                }
            }
        }
        if !uses_script_directory(text) {
            return;
        }
        if let RunMode::Direct(Some(argument))
        | RunMode::Interpreted(Shell::Posix, Some(argument)) = mode
        {
            self.check_wrapper(input, argument, visited, findings);
        }
        if text
            .lines()
            .any(|line| line.trim() == r#"PLUGIN_ROOT="${SCRIPT_DIR}/..""#)
        {
            for path in text.lines().filter_map(skill_path_assignment) {
                self.check_skill(script, path, findings);
            }
        }
    }

    fn check_wrapper(
        &self,
        input: ScriptText<'_>,
        argument: &str,
        visited: &mut BTreeSet<String>,
        findings: &mut Vec<Finding>,
    ) {
        let ScriptText {
            resolved: script,
            text,
        } = input;
        let launches_sibling = text.lines().any(|line| {
            line.trim().trim_start_matches(":;").trim()
                == r#"SCRIPT_NAME="$1"; shift; exec "$shell" "${SCRIPT_DIR}/${SCRIPT_NAME}" "$@""#
        });
        if !launches_sibling || !literal_path(argument) || argument.contains('/') {
            return;
        }
        if let Some(relative) = self.script_relative(script, argument) {
            self.read_script(
                &ResolvedScript {
                    relative,
                    bundled: script.bundled,
                },
                RunMode::Interpreted(Shell::Posix, None),
                visited,
                findings,
            );
        }
    }

    fn check_module(
        &self,
        script: &ResolvedScript,
        dependency: &str,
        visited: &mut BTreeSet<String>,
        findings: &mut Vec<Finding>,
    ) {
        let Some(relative) = self.script_relative(script, dependency) else {
            self.unchecked(script, dependency, findings);
            return;
        };
        match self.probe_module(&relative) {
            ModuleProbe::Found(relative) => self.read_node_module(
                &ResolvedScript {
                    relative,
                    bundled: script.bundled,
                },
                visited,
                findings,
            ),
            ModuleProbe::Missing => self.warn(
                &WLH002,
                format!(
                    "hook script `{}` requires missing module `{dependency}`",
                    script.relative
                ),
                findings,
            ),
            ModuleProbe::Unchecked => self.unchecked(script, dependency, findings),
        }
    }

    fn probe_module(&self, relative: &str) -> ModuleProbe {
        let package_manifest = format!("{relative}/package.json");
        let candidates = [
            relative.to_owned(),
            format!("{relative}.js"),
            format!("{relative}.json"),
            format!("{relative}.node"),
            package_manifest.clone(),
            format!("{relative}/index.js"),
            format!("{relative}/index.json"),
            format!("{relative}/index.node"),
        ];
        for candidate in candidates {
            match self.file_exists(&candidate) {
                Some(false) => {},
                Some(true) if candidate != package_manifest => {
                    return ModuleProbe::Found(candidate);
                },
                _ => return ModuleProbe::Unchecked,
            }
        }
        ModuleProbe::Missing
    }

    fn read_node_module(
        &self,
        script: &ResolvedScript,
        visited: &mut BTreeSet<String>,
        findings: &mut Vec<Finding>,
    ) {
        if !has_extension(&script.relative, &["json", "node"]) {
            self.read_script(script, RunMode::Node, visited, findings);
        }
    }

    fn check_skill(&self, script: &ResolvedScript, path: &str, findings: &mut Vec<Finding>) {
        let Some(relative) = self.script_relative(script, &format!("../{path}")) else {
            self.unchecked(script, path, findings);
            return;
        };
        match self.file_exists(&relative) {
            Some(false) => self.warn(
                &WLH002,
                format!(
                    "hook script `{}` references missing file `{relative}`",
                    script.relative
                ),
                findings,
            ),
            Some(true) => {},
            None => self.unchecked(script, path, findings),
        }
    }

    fn script_relative(&self, script: &ResolvedScript, reference: &str) -> Option<String> {
        let root = self.file.plugin.or(self.file.project)?;
        let path = strip_layout_root(&script.relative, root)?;
        let (parent, _) = path.rsplit_once('/').unwrap_or(("", path));
        let joined = if parent.is_empty() {
            reference.to_owned()
        } else {
            format!("{parent}/{reference}")
        };
        normalize_from(root, &joined)
    }

    fn file_exists(&self, relative: &str) -> Option<bool> {
        let ctx = self.file.ctx;
        if excluded(ctx, relative) {
            return None;
        }
        if let Some(compiled) = ctx.evidence.compiled() {
            return Some(
                compiled.paths.contains(relative) || compiled.assets.contains_key(relative),
            );
        }
        plain_metadata(&ctx.root, Path::new(relative))
            .ok()
            .map(|metadata| metadata.is_some_and(|metadata| metadata.is_file()))
    }

    fn unchecked(&self, script: &ResolvedScript, path: &str, findings: &mut Vec<Finding>) {
        if self.file.ctx.profiles.contains("authoring") {
            self.warn(
                &WLH003,
                format!(
                    "could not verify dependency `{path}` of hook script `{}`",
                    script.relative
                ),
                findings,
            );
        }
    }
}

fn eval_root(code: &str) -> Option<&'static str> {
    let code: String = code.split_ascii_whitespace().collect();
    let code = code
        .trim_matches(';')
        .trim_start_matches("/*'*/")
        .trim_end_matches("/*'*/");
    let expression = code
        .strip_prefix("require(path.join(process.env.")?
        .strip_suffix(",process.argv[1]))")?;
    let variable = expression
        .strip_suffix(".split(path.win32.sep).join(path.posix.sep)")
        .unwrap_or(expression);
    ["CLAUDE_PLUGIN_ROOT", "PLUGIN_ROOT"]
        .into_iter()
        .find(|root| *root == variable)
}

fn literal_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains([
            '\\', ':', '\0', '$', '`', '*', '?', '[', ']', '{', '}', '~', '\r', '\n',
        ])
}

fn node_statements(text: &str) -> impl Iterator<Item = &str> {
    let mut in_comment = false;
    let mut in_template = false;
    text.lines().map(str::trim).filter(move |line| {
        if in_comment || (!in_template && line.starts_with("/*")) {
            in_comment = !line.contains("*/");
            return false;
        }
        if in_template || line.contains('`') {
            let mut escaped = false;
            for character in line.chars() {
                if !escaped && character == '`' {
                    in_template = !in_template;
                }
                escaped = !escaped && character == '\\';
            }
            return false;
        }
        true
    })
}

fn require_path(line: &str) -> Option<&str> {
    let expression = if line.starts_with("require(") {
        line
    } else {
        let line = ["const ", "let ", "var "]
            .iter()
            .find_map(|prefix| line.strip_prefix(prefix))?;
        line.split_once('=')?.1.trim_start()
    };
    let (path, rest) = quoted_path(expression.strip_prefix("require(")?.trim_start())?;
    (rest.trim_start().starts_with(')') && (path.starts_with("./") || path.starts_with("../")))
        .then_some(path)
}

fn node_worker_path(line: &str) -> Option<&str> {
    let args = line.strip_prefix("spawn(")?.trim_start();
    let args = args
        .strip_prefix("process.execPath")?
        .trim_start()
        .strip_prefix(',')?
        .trim_start();
    let joined = args
        .strip_prefix('[')?
        .trim_start()
        .strip_prefix("path.join(")?
        .trim_start();
    let target = joined
        .strip_prefix("__dirname")?
        .trim_start()
        .strip_prefix(',')?
        .trim_start();
    let (path, rest) = quoted_path(target)?;
    (rest.trim_start().starts_with(')') && has_extension(path, &["js"])).then_some(path)
}

fn quoted_path(text: &str) -> Option<(&str, &str)> {
    let quote = text
        .chars()
        .next()
        .filter(|quote| matches!(quote, '\'' | '"'))?;
    let (path, rest) = text.strip_prefix(quote)?.split_once(quote)?;
    (literal_path(path) && !path.ends_with('/')).then_some((path, rest))
}

fn uses_script_directory(text: &str) -> bool {
    let mut known = false;
    for line in text
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
    {
        let Some((_, assignment)) = line.split_once("SCRIPT_DIR=") else {
            continue;
        };
        if assignment.starts_with(r#""${0%[/\\]*}""#) || assignment == r#""$(dirname "$0")""# {
            known = true;
        } else if !assignment.starts_with(r#""." "#) {
            return false;
        }
    }
    known
}

fn skill_path_assignment(line: &str) -> Option<&str> {
    let (variable, value) = line.trim().split_once('=')?;
    if variable.is_empty()
        || !variable
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        return None;
    }
    let path = value
        .strip_prefix(r#""${PLUGIN_ROOT}/"#)?
        .strip_suffix('"')?;
    (path.starts_with("skills/") && path.ends_with("/SKILL.md") && literal_path(path))
        .then_some(path)
}

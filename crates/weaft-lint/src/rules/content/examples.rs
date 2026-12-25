//! Shared fixtures for the spec examples of the Markdown content rules.

use crate::spec::Example;

pub(crate) const CLAUDE_AGENTS: &str = "https://code.claude.com/docs/en/sub-agents";

pub(crate) const CLAUDE_SKILLS: &str = "https://code.claude.com/docs/en/skills";

pub(crate) const CHECKED_ON: &str = "2026-12-13";

pub(crate) const AGENT: &str = ".claude/agents/review.md";

pub(crate) const SKILL: &str = ".claude/skills/review/SKILL.md";

pub(crate) const OPENCODE_AGENT: &str = ".opencode/agents/review.md";

pub(crate) const PLUGIN: &str = "plugins/review/.claude-plugin/plugin.json";

pub(crate) const PLUGIN_AGENT: &str = "plugins/review/agents/review.md";

pub(crate) const PLUGIN_SKILL: &str = "plugins/review/skills/review/SKILL.md";

pub(crate) const PLUGIN_JSON: &str = r#"{"name":"review"}"#;

const AUTHORING_CONFIG: &str = "version = 1\nprofiles = [\"authoring\"]\n";

macro_rules! prompt {
    ($fields:literal, $body:literal) => {
        concat!(
            "---\nname: review\ndescription: Reviews files.\n",
            $fields,
            "---\n",
            $body,
            "\n"
        )
    };
}

pub(crate) const fn example(files: &'static [(&'static str, &'static str)]) -> Example {
    Example { files, config: "" }
}

pub(crate) const fn authoring_example(files: &'static [(&'static str, &'static str)]) -> Example {
    Example {
        files,
        config: AUTHORING_CONFIG,
    }
}

pub(crate) const VALID_AGENT: Example =
    example(&[(AGENT, prompt!("tools: Read\n", "Review the files."))]);

pub(crate) const VALID_AUTHORING: Example =
    authoring_example(&[(SKILL, prompt!("", "Review the files."))]);

macro_rules! spec {
    ($rule:ident, $basis:ident, $hosts:expr, $source:expr, $trigger:literal, $pass:expr, $fail:expr) => {
        $crate::spec::RuleSpec {
            rule: &$rule,
            basis: $crate::spec::Basis::$basis,
            default: $crate::finding::Severity::Warning,
            trigger: $trigger,
            hosts: $hosts,
            source: $source,
            checked_on: $crate::rules::content::examples::CHECKED_ON,
            counterparts: &[],
            pass: $pass,
            fail: $fail,
        }
    };
}

pub(crate) use prompt;

pub(crate) use spec;

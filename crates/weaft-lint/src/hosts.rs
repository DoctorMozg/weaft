//! Adapter for the shared host and rule registries.

use weaft_hosts::budget::BudgetUnit;
use weaft_hosts::capability::{self, Tokenizer};

use crate::discovery::FileKind;

pub use weaft_hosts::capability::{Disposition, Tokenizer::Cl100kBase};
pub use weaft_hosts::kind::ArtifactKind;
pub use weaft_hosts::rules;
pub use weaft_hosts::serfmt::SerFormat;
pub use weaft_hosts::sourcemap::{SourceMap, SourceMapError, fnv1a64_hex};

/// Previously accepted host IDs and their canonical replacements.
pub const HOST_ALIASES: &[(&str, &str)] = &[];

/// Selectable IDs in registry order.
pub fn selectable_hosts() -> Vec<&'static str> {
    capability::known_ids()
}

/// Resolve an ID or its alias to a selectable canonical ID.
pub fn resolve_host(id: &str) -> Option<&'static str> {
    let canonical = HOST_ALIASES
        .iter()
        .find_map(|(alias, target)| (*alias == id).then_some(*target));
    capability::by_id(canonical.unwrap_or(id)).map(|host| host.id)
}

/// Whether the host's hook dialect runs handlers registered under this event.
pub(crate) fn hook_event_known(host: &str, event: &str) -> bool {
    capability::by_id(host)
        .and_then(|host| host.hook_dialect)
        .is_some_and(|dialect| dialect.event(event).is_some())
}

/// Read-side view of one compiler output layout.
pub struct EmittedLayout {
    pub kind: ArtifactKind,
    pub path_template: &'static str,
    pub disposition: Disposition,
    pub format: SerFormat,
}

/// Read the emitted layouts in matrix order, including cells folded into another output.
pub fn emitted_layouts(host: &str) -> impl Iterator<Item = EmittedLayout> {
    let layout_host = if host == "pi" {
        Some(&capability::PI_SUBAGENTS)
    } else {
        capability::by_id(host)
    };
    layout_host.into_iter().flat_map(|host| {
        ArtifactKind::all()
            .iter()
            .map(|kind| {
                let cell = host.kinds.get(*kind);
                EmittedLayout {
                    kind: cell.kind,
                    path_template: cell.layout.path_template,
                    disposition: cell.disposition,
                    format: cell.format,
                }
            })
            .filter(|layout| layout.disposition != Disposition::Drop)
    })
}

/// Match the matrix order so instructions win when skill placement folds into them.
pub(crate) fn emitted_project_kind(
    host: &str,
    rel: &str,
) -> Option<Result<FileKind, &'static str>> {
    if host == "pi" && rel.ends_with(".chain.md") {
        return None;
    }
    emitted_layouts(host).find_map(|layout| {
        matches_path(layout.path_template, rel)
            .then(|| classify_format(host, layout.kind, layout.format))
            .flatten()
    })
}

/// A placeholder can replace a whole component or the name within an extension.
fn matches_path(template: &str, path: &str) -> bool {
    let mut segments = path.split('/');
    template.split('/').all(|pattern| {
        segments.next().is_some_and(|segment| {
            pattern
                .split_once("{name}")
                .map_or(segment == pattern, |(prefix, suffix)| {
                    segment
                        .strip_prefix(prefix)
                        .and_then(|name| name.strip_suffix(suffix))
                        .is_some_and(|name| !name.is_empty())
                })
        })
    }) && segments.next().is_none()
}

/// Map formats to the existing rules for the host's installed file kind.
fn classify_format(
    host: &str,
    kind: ArtifactKind,
    format: SerFormat,
) -> Option<Result<FileKind, &'static str>> {
    use ArtifactKind::{Instruction, Skill, Subagent};
    use FileKind::{
        AgentSkill, AgentsMd, AntigravityAgent, AntigravityRule, ClaudeMemory, ClaudeSkill,
        ClaudeSubagent, CursorAgent, CursorRule, OpencodeAgent, OpencodeSkill, PiAgent, PiSkill,
    };
    use SerFormat::{Json, Mdc, PlainMarkdown, Toml, YamlFrontmatterMarkdown};

    Some(Ok(match (host, kind, format) {
        (_, _, Toml) => return Some(Err("TOML agent lint is unsupported")),
        (_, _, Json) => return Some(Err("JSON configuration lint is unsupported")),
        ("claude-code", Instruction, PlainMarkdown) => ClaudeMemory,
        ("agents-md" | "codex", Instruction, PlainMarkdown) => AgentsMd,
        ("claude-code", Skill, YamlFrontmatterMarkdown) => ClaudeSkill,
        ("codex" | "antigravity", Skill, YamlFrontmatterMarkdown) => AgentSkill,
        ("antigravity", Instruction, YamlFrontmatterMarkdown) => AntigravityRule,
        ("antigravity", Subagent, YamlFrontmatterMarkdown) => AntigravityAgent,
        ("pi", Skill, YamlFrontmatterMarkdown) => PiSkill,
        ("pi", Subagent, YamlFrontmatterMarkdown) => PiAgent,
        ("opencode", Skill, YamlFrontmatterMarkdown) => OpencodeSkill,
        ("cursor", Skill, Mdc) => CursorRule,
        ("claude-code", Subagent, YamlFrontmatterMarkdown) => ClaudeSubagent,
        ("cursor", Subagent, YamlFrontmatterMarkdown) => CursorAgent,
        ("opencode", Subagent, YamlFrontmatterMarkdown) => OpencodeAgent,
        _ => return None,
    }))
}

/// A token budget and its counting model from one capability cell.
pub struct TokenBudget {
    /// Maximum estimated tokens in the body.
    pub limit: usize,
    /// Tokenizer selected by the budget.
    pub tokenizer: Tokenizer,
}

impl TokenBudget {
    /// Tokenizer name to disclose alongside the estimate.
    pub fn tokenizer_name(&self) -> &'static str {
        match self.tokenizer {
            Cl100kBase | Tokenizer::GeminiApprox => "cl100k_base",
            Tokenizer::O200kBase => "o200k_base",
        }
    }
}

/// Map installed file kinds to the corresponding budget cells.
pub fn budget_kind(kind: FileKind) -> Option<ArtifactKind> {
    Some(match kind {
        FileKind::ClaudeSkill
        | FileKind::CursorRule
        | FileKind::OpencodeSkill
        | FileKind::AgentSkill
        | FileKind::PiSkill => ArtifactKind::Skill,
        FileKind::ClaudeSubagent
        | FileKind::CursorAgent
        | FileKind::OpencodeAgent
        | FileKind::AntigravityAgent
        | FileKind::PiAgent => ArtifactKind::Subagent,
        FileKind::ClaudeRule
        | FileKind::ClaudeMemory
        | FileKind::AgentsMd
        | FileKind::AgentsOverride
        | FileKind::AntigravityRule
        | FileKind::AntigravityMemory => ArtifactKind::Instruction,
        FileKind::ClaudeCommand | FileKind::CursorCommand => ArtifactKind::Command,
        FileKind::Prompt
        | FileKind::PluginManifest
        | FileKind::MarketplaceManifest
        | FileKind::HookConfig
        | FileKind::HostSettings => return None,
    })
}

/// Read token budgets from the registry, leaving byte caps to the Codex chain.
pub fn token_budget(host: &str, kind: ArtifactKind) -> Option<TokenBudget> {
    let budget = capability::by_id(host)?.kinds.get(kind).budget?;
    let BudgetUnit::Tokens(tokenizer) = budget.unit else {
        return None;
    };
    Some(TokenBudget {
        limit: budget.limit,
        tokenizer,
    })
}

/// Estimate the body size using the tokenizer named in the budget.
pub fn count_tokens(text: &str, tokenizer: Tokenizer) -> usize {
    weaft_hosts::tokens::count(text, tokenizer)
}

#[cfg(test)]
mod tests {
    use super::{HOST_ALIASES, resolve_host, selectable_hosts};
    use crate::discovery::{HOST_TARGET_LAYOUTS, PRECEDENCE, TABLE};
    use crate::rules::tables::keys::{KEYS, VALUES};
    use std::collections::BTreeSet;
    use weaft_hosts::capability;

    #[test]
    fn registry_ids_are_resolvable() {
        let known: BTreeSet<_> = capability::all().iter().map(|host| host.id).collect();
        let selectable = selectable_hosts();
        assert_eq!(selectable, capability::known_ids());

        for &host in &selectable {
            assert_eq!(resolve_host(host), Some(host));
        }
        for &(alias, target) in HOST_ALIASES {
            assert!(
                known.contains(target),
                "alias {alias} points to unknown {target}"
            );
            assert_eq!(resolve_host(alias), Some(target));
        }

        assert_eq!(resolve_host("unknown"), None);
    }

    fn is_valid_host_doc_url(source: &str) -> bool {
        let Some(rest) = source.strip_prefix("https://") else {
            return false;
        };
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        !authority.is_empty() && authority.contains('.') && !source.chars().any(char::is_whitespace)
    }

    fn assert_host_doc_source(label: &str, source: &str, checked_on: &str) {
        assert!(
            is_valid_host_doc_url(source),
            "{label}: expected https:// host doc URL with non-empty authority and no whitespace, got `{source}`"
        );
        assert!(
            !checked_on.trim().is_empty(),
            "{label}: checked_on must not be empty"
        );
    }

    #[test]
    fn host_doc_url_guard_rejects_empty_authority() {
        assert!(!is_valid_host_doc_url("https://"));
        assert!(!is_valid_host_doc_url("https:///path"));
        assert!(!is_valid_host_doc_url("https://?query"));
        assert!(!is_valid_host_doc_url("https://#frag"));
        assert!(!is_valid_host_doc_url("https://localhost/path"));
        assert!(!is_valid_host_doc_url("http://example.com/docs"));
        assert!(!is_valid_host_doc_url("https://example.com/has space"));
        assert!(is_valid_host_doc_url("https://opencode.ai/docs/skills/"));
    }

    #[test]
    fn discovery_host_ids_are_registered_and_sourced() {
        let known: BTreeSet<_> = capability::all().iter().map(|host| host.id).collect();
        for entry in TABLE.iter().chain(HOST_TARGET_LAYOUTS) {
            assert_host_doc_source(entry.pattern, entry.source, entry.checked_on);
            if let Some(host) = entry.primary {
                assert!(known.contains(host), "unknown primary {host}");
            }
            for reader in entry.readers {
                assert!(
                    known.contains(reader.host),
                    "unknown reader {}",
                    reader.host
                );
                assert_host_doc_source(
                    &format!("{} reader {}", entry.pattern, reader.host),
                    reader.source,
                    reader.checked_on,
                );
            }
        }
        for precedence in PRECEDENCE {
            assert!(
                known.contains(precedence.host),
                "unknown precedence host {}",
                precedence.host
            );
            assert_host_doc_source(
                &format!("precedence {}", precedence.host),
                precedence.source,
                precedence.checked_on,
            );
        }
    }

    #[test]
    fn read_side_key_and_value_tables_cite_https_host_docs() {
        let known: BTreeSet<_> = capability::all().iter().map(|host| host.id).collect();
        for row in KEYS {
            assert!(known.contains(row.host), "unknown key host {}", row.host);
            assert_host_doc_source(
                &format!("KEYS {} {} {}", row.host, row.kind.as_str(), row.key),
                row.source,
                row.checked_on,
            );
        }
        for row in VALUES {
            assert!(known.contains(row.host), "unknown value host {}", row.host);
            assert_host_doc_source(
                &format!("VALUES {} {}", row.host, row.key),
                row.source,
                row.checked_on,
            );
        }
    }
}

//! Read-side layout metadata, independent of compiler emission paths.

use std::collections::{BTreeMap, BTreeSet};
use std::str::RSplit;

use crate::context::{CheckedFile, entry_reads, entry_reads_path};
use crate::hosts::{emitted_project_kind, resolve_host};
use serde_json::Value;

/// Installed file kind reported by the linter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileKind {
    ClaudeSkill,
    ClaudeSubagent,
    ClaudeCommand,
    ClaudeRule,
    ClaudeMemory,
    AgentsMd,
    AgentsOverride,
    CursorRule,
    CursorAgent,
    CursorCommand,
    OpencodeSkill,
    OpencodeAgent,
    AgentSkill,
    AntigravityRule,
    AntigravityMemory,
    AntigravityAgent,
    PiSkill,
    PiAgent,
    Prompt,
    PluginManifest,
    MarketplaceManifest,
    HookConfig,
    HostSettings,
}

impl FileKind {
    /// Whether this input uses JSON rather than Markdown.
    pub(crate) fn is_json(self) -> bool {
        matches!(
            self,
            Self::PluginManifest
                | Self::MarketplaceManifest
                | Self::HookConfig
                | Self::HostSettings
        )
    }

    /// Stable kebab-case name used in reports.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ClaudeSkill => "claude-skill",
            Self::ClaudeSubagent => "claude-subagent",
            Self::ClaudeCommand => "claude-command",
            Self::ClaudeRule => "claude-rule",
            Self::ClaudeMemory => "claude-memory",
            Self::AgentsMd => "agents-md",
            Self::AgentsOverride => "agents-override",
            Self::CursorRule => "cursor-rule",
            Self::CursorAgent => "cursor-agent",
            Self::CursorCommand => "cursor-command",
            Self::OpencodeSkill => "opencode-skill",
            Self::OpencodeAgent => "opencode-agent",
            Self::AgentSkill => "agent-skill",
            Self::AntigravityRule => "antigravity-rule",
            Self::AntigravityMemory => "antigravity-memory",
            Self::AntigravityAgent => "antigravity-agent",
            Self::PiSkill => "pi-skill",
            Self::PiAgent => "pi-agent",
            Self::Prompt => "prompt",
            Self::PluginManifest => "plugin-manifest",
            Self::MarketplaceManifest => "marketplace-manifest",
            Self::HookConfig => "hook-config",
            Self::HostSettings => "host-settings",
        }
    }
}

/// A host that also reads a layout whose primary host is different.
#[derive(Clone, Copy)]
pub struct Reader {
    pub host: &'static str,
    pub source: &'static str,
    pub checked_on: &'static str,
}

/// One read-side layout and the evidence for how hosts use it.
pub struct Entry {
    pub pattern: &'static str,
    pub kind: FileKind,
    pub primary: Option<&'static str>,
    pub readers: &'static [Reader],
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "retained as discovery provenance")
    )]
    pub source: &'static str,
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "retained as discovery provenance")
    )]
    pub checked_on: &'static str,
}

const CLAUDE_SKILLS: &str = "https://code.claude.com/docs/en/skills";
const CLAUDE_AGENTS: &str = "https://code.claude.com/docs/en/sub-agents";
const CLAUDE_MEMORY: &str = "https://code.claude.com/docs/en/memory";
const CURSOR_RULES: &str = "https://docs.grok.com/build/agents-window/rules";
const CURSOR_AGENTS: &str = "https://docs.grok.com/build/agents-window/subagents";
const OPENCODE_RULES: &str = "https://opencode.ai/docs/rules/";
const OPENCODE_INSTRUCTIONS: &str = "https://opencode.ai/docs/instructions/#claudemd-fallback";
const OPENCODE_SKILLS: &str = "https://opencode.ai/docs/skills#discovery";
const OPENCODE_AGENTS: &str = "https://opencode.ai/docs/migrate-v1/#agent-files";
const AGENT_SKILLS_SPEC: &str =
    "https://agentskills.io/client-implementation/adding-skills-support#where-to-scan";
const CODEX_AGENTS: &str = "https://learn.chatgpt.com/docs/agent-configuration/agents-md";
pub(crate) const ANTIGRAVITY_RULES: &str = "https://antigravity.google/docs/rules/";
pub(crate) const ANTIGRAVITY_AGENTS: &str = "https://antigravity.google/docs/subagents/";
pub(crate) const PI_AGENTS: &str =
    "https://github.com/nicobailon/pi-subagents/blob/v0.90.0/docs/agents.md";
const PI_CONTEXT: &str =
    "https://github.com/earendil-works/pi/blob/v1.7.0/packages/coding-agent/docs/configuration.md";
pub(crate) const PI_SKILLS: &str =
    "https://github.com/earendil-works/pi/blob/v1.7.0/packages/coding-agent/docs/skills.md";
pub(crate) const ANTIGRAVITY_SKILLS: &str = "https://antigravity.google/docs/skills/";
const HOST_TARGETS_CHECKED_ON: &str = "2026-12-13";
const CHECKED_ON: &str = "2026-12-10";
const SHARED_SKILL_READERS_CHECKED_ON: &str = "2026-12-11";
const OPENCODE_CHECKED_ON: &str = "2026-12-13";
const AGENT_SKILLS_CHECKED_ON: &str = "2026-12-13";

/// The boundary within which a host chooses between installed layouts.
pub enum PrecedenceScope {
    ProjectSubagents,
    DirectoryInstructions,
}

/// A documented order over discovered kinds for one host.
pub struct Precedence {
    pub host: &'static str,
    pub scope: PrecedenceScope,
    pub order: &'static [FileKind],
    pub source: &'static str,
    pub checked_on: &'static str,
}

pub const CURSOR_SUBAGENT_PRECEDENCE: Precedence = Precedence {
    host: "cursor",
    scope: PrecedenceScope::ProjectSubagents,
    order: &[FileKind::CursorAgent, FileKind::ClaudeSubagent],
    source: CURSOR_AGENTS,
    checked_on: CHECKED_ON,
};

pub const OPENCODE_INSTRUCTION_PRECEDENCE: Precedence = Precedence {
    host: "opencode",
    scope: PrecedenceScope::DirectoryInstructions,
    order: &[FileKind::AgentsMd, FileKind::ClaudeMemory],
    source: OPENCODE_INSTRUCTIONS,
    checked_on: "2026-12-12",
};

/// First kind wins within the scope, using the reader layouts in `TABLE`.
pub static PRECEDENCE: &[Precedence] =
    &[CURSOR_SUBAGENT_PRECEDENCE, OPENCODE_INSTRUCTION_PRECEDENCE];

const AGENTS_MD_READERS: &[Reader] = &[
    Reader {
        host: "claude-code",
        source: CLAUDE_MEMORY,
        checked_on: CHECKED_ON,
    },
    Reader {
        host: "codex",
        source: CODEX_AGENTS,
        checked_on: CHECKED_ON,
    },
    Reader {
        host: "cursor",
        source: CURSOR_RULES,
        checked_on: CHECKED_ON,
    },
    Reader {
        host: "opencode",
        source: OPENCODE_RULES,
        checked_on: CHECKED_ON,
    },
    Reader {
        host: "antigravity",
        source: ANTIGRAVITY_RULES,
        checked_on: HOST_TARGETS_CHECKED_ON,
    },
    Reader {
        host: "pi",
        source: PI_CONTEXT,
        checked_on: HOST_TARGETS_CHECKED_ON,
    },
];

const CLAUDE_FALLBACK_READERS: &[Reader] = &[Reader {
    host: OPENCODE_INSTRUCTION_PRECEDENCE.host,
    source: OPENCODE_INSTRUCTION_PRECEDENCE.source,
    checked_on: OPENCODE_INSTRUCTION_PRECEDENCE.checked_on,
}];

const SHARED_SKILL_READERS: &[Reader] = &[
    Reader {
        host: "codex",
        source: "https://learn.chatgpt.com/docs/build-skills#where-codex-loads-local-skills",
        checked_on: SHARED_SKILL_READERS_CHECKED_ON,
    },
    Reader {
        host: "cursor",
        // Project-level discovery is documented for Agents Window.
        source: "https://docs.grok.com/build/agents-window/skills#skill-directories",
        checked_on: SHARED_SKILL_READERS_CHECKED_ON,
    },
    Reader {
        host: "opencode",
        source: "https://opencode.ai/docs/skills#discovery",
        checked_on: SHARED_SKILL_READERS_CHECKED_ON,
    },
    Reader {
        host: "antigravity",
        source: ANTIGRAVITY_SKILLS,
        checked_on: HOST_TARGETS_CHECKED_ON,
    },
    Reader {
        host: "pi",
        source: PI_SKILLS,
        checked_on: HOST_TARGETS_CHECKED_ON,
    },
];

/// Specific memory layouts precede the generic filename suffix.
pub static TABLE: &[Entry] = &[
    Entry {
        pattern: ".claude/skills/*/SKILL.md",
        kind: FileKind::ClaudeSkill,
        primary: Some("claude-code"),
        readers: &[],
        source: CLAUDE_SKILLS,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: ".claude/agents/**/*.md",
        kind: FileKind::ClaudeSubagent,
        primary: Some("claude-code"),
        readers: &[Reader {
            host: "cursor",
            source: CURSOR_AGENTS,
            checked_on: CHECKED_ON,
        }],
        source: CLAUDE_AGENTS,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: ".claude/commands/**/*.md",
        kind: FileKind::ClaudeCommand,
        primary: Some("claude-code"),
        readers: &[],
        source: CLAUDE_SKILLS,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: ".claude/rules/**/*.md",
        kind: FileKind::ClaudeRule,
        primary: Some("claude-code"),
        readers: &[],
        source: CLAUDE_MEMORY,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: ".claude/CLAUDE.md",
        kind: FileKind::ClaudeMemory,
        primary: Some("claude-code"),
        readers: &[],
        source: CLAUDE_MEMORY,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: "*/**/CLAUDE.md",
        kind: FileKind::ClaudeMemory,
        primary: Some("claude-code"),
        readers: CLAUDE_FALLBACK_READERS,
        source: CLAUDE_MEMORY,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: "CLAUDE.md",
        kind: FileKind::ClaudeMemory,
        primary: Some("claude-code"),
        readers: CLAUDE_FALLBACK_READERS,
        source: CLAUDE_MEMORY,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: "CLAUDE.local.md",
        kind: FileKind::ClaudeMemory,
        primary: Some("claude-code"),
        readers: &[],
        source: CLAUDE_MEMORY,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: "AGENTS.md",
        kind: FileKind::AgentsMd,
        primary: Some("agents-md"),
        readers: AGENTS_MD_READERS,
        source: "https://agents.md/",
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: "AGENTS.override.md",
        kind: FileKind::AgentsOverride,
        primary: Some("codex"),
        readers: &[],
        source: CODEX_AGENTS,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: ".cursor/rules/**/*.mdc",
        kind: FileKind::CursorRule,
        primary: Some("cursor"),
        readers: &[],
        source: CURSOR_RULES,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: ".cursor/agents/*.md",
        kind: FileKind::CursorAgent,
        primary: Some("cursor"),
        readers: &[],
        source: CURSOR_AGENTS,
        checked_on: CHECKED_ON,
    },
    Entry {
        pattern: ".opencode/skills/*/SKILL.md",
        kind: FileKind::OpencodeSkill,
        primary: Some("opencode"),
        readers: &[],
        source: OPENCODE_SKILLS,
        checked_on: OPENCODE_CHECKED_ON,
    },
    Entry {
        pattern: ".opencode/agent/*.md",
        kind: FileKind::OpencodeAgent,
        primary: Some("opencode"),
        readers: &[],
        source: OPENCODE_AGENTS,
        checked_on: OPENCODE_CHECKED_ON,
    },
    Entry {
        pattern: ".agents/skills/*/SKILL.md",
        kind: FileKind::AgentSkill,
        primary: Some("agents-md"),
        readers: SHARED_SKILL_READERS,
        source: AGENT_SKILLS_SPEC,
        checked_on: AGENT_SKILLS_CHECKED_ON,
    },
];

/// Find the first entry whose pattern matches the slash-separated path suffix.
pub fn classify(rel: &str) -> Option<&'static Entry> {
    classify_suffix(TABLE, rel)
}

fn classify_suffix(entries: &'static [Entry], rel: &str) -> Option<&'static Entry> {
    let path: Vec<_> = rel
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    entries
        .iter()
        .find(|entry| matches_suffix(entry.pattern.rsplit('/'), &path))
}

/// Classify installed paths before consulting package evidence.
pub(crate) fn classify_installed(rel: &str) -> Option<Discovered> {
    classify(rel)
        .map(|entry| Discovered {
            entry,
            automatic: false,
        })
        .or_else(|| {
            native_target_layout(rel).map(|entry| Discovered {
                entry,
                automatic: true,
            })
        })
}

fn native_target_layout(rel: &str) -> Option<&'static Entry> {
    classify_suffix(HOST_TARGET_LAYOUTS, rel)
        .filter(|entry| entry.kind != FileKind::PiAgent || !rel.ends_with(".chain.md"))
}

/// Match from the end so only complete path components can satisfy a pattern.
fn matches_suffix(mut pattern: RSplit<'_, char>, mut path: &[&str]) -> bool {
    while let Some(part) = pattern.next() {
        if part == "**" {
            return (0..=path.len())
                .rev()
                .any(|remaining| matches_suffix(pattern.clone(), &path[..remaining]));
        }

        let Some((name, prefix)) = path.split_last() else {
            return false;
        };
        let matches = match part.strip_prefix('*') {
            Some(suffix) => name.ends_with(suffix),
            None => *name == part,
        };
        if !matches {
            return false;
        }
        path = prefix;
    }
    true
}

const PACKAGE_DISCOVERY_CHECKED_ON: &str = "2026-12-13";

const CLAUDE_PACKAGE: Reader = Reader {
    host: "claude-code",
    source: "https://code.claude.com/docs/en/plugins/manifest-reference",
    checked_on: PACKAGE_DISCOVERY_CHECKED_ON,
};
const CURSOR_PACKAGE: Reader = Reader {
    host: "cursor",
    source: "https://docs.grok.com/build/agents-window/reference/plugins",
    checked_on: PACKAGE_DISCOVERY_CHECKED_ON,
};
const CODEX_PACKAGE: Reader = Reader {
    host: "codex",
    source: "https://developers.openai.com/plugins/build/plugins",
    checked_on: PACKAGE_DISCOVERY_CHECKED_ON,
};
const ANTIGRAVITY_PACKAGE: Reader = Reader {
    host: "antigravity",
    source: "https://antigravity.google/docs/build-plugins/",
    checked_on: "2026-12-14",
};

const fn layout(
    pattern: &'static str,
    kind: FileKind,
    primary: Reader,
    readers: &'static [Reader],
) -> Entry {
    Entry {
        pattern,
        kind,
        primary: Some(primary.host),
        readers,
        source: primary.source,
        checked_on: primary.checked_on,
    }
}

const fn host_layout(
    host: &'static str,
    pattern: &'static str,
    kind: FileKind,
    source: &'static str,
) -> Entry {
    layout(
        pattern,
        kind,
        Reader {
            host,
            source,
            checked_on: HOST_TARGETS_CHECKED_ON,
        },
        &[],
    )
}

const ANTIGRAVITY_AGENT_READER: Reader = Reader {
    host: "antigravity",
    source: ANTIGRAVITY_AGENTS,
    checked_on: HOST_TARGETS_CHECKED_ON,
};
const PI_LEGACY_AGENT_READERS: &[Reader] = &[Reader {
    host: "pi",
    source: PI_AGENTS,
    checked_on: HOST_TARGETS_CHECKED_ON,
}];

pub(crate) static HOST_TARGET_LAYOUTS: &[Entry] = &[
    host_layout(
        "antigravity",
        ".agents/rules/*.md",
        FileKind::AntigravityRule,
        ANTIGRAVITY_RULES,
    ),
    host_layout(
        "antigravity",
        "GEMINI.md",
        FileKind::AntigravityMemory,
        ANTIGRAVITY_RULES,
    ),
    layout(
        ".agents/agents/*.md",
        FileKind::AntigravityAgent,
        ANTIGRAVITY_AGENT_READER,
        PI_LEGACY_AGENT_READERS,
    ),
    layout(
        ".agents/agents/*/agent.md",
        FileKind::AntigravityAgent,
        ANTIGRAVITY_AGENT_READER,
        PI_LEGACY_AGENT_READERS,
    ),
    host_layout(
        "pi",
        ".pi/skills/*/**/SKILL.md",
        FileKind::PiSkill,
        PI_SKILLS,
    ),
    host_layout("pi", ".pi/agents/**/*.md", FileKind::PiAgent, PI_AGENTS),
];

const CLAUDE_MANIFEST: &str = ".claude-plugin/plugin.json";
const CURSOR_MANIFEST: &str = ".cursor-plugin/plugin.json";
const CODEX_MANIFEST: &str = ".codex-plugin/plugin.json";
const ANTIGRAVITY_VENDOR_MANIFEST: &str = ".antigravity-plugin/plugin.json";
const ANTIGRAVITY_ROOT_MANIFEST: &str = "plugin.json";
const ANTIGRAVITY_MANIFEST_SCHEMA: &str = "https://antigravity.google/schemas/v1/plugin.json";
const CLAUDE_MARKET: &str = ".claude-plugin/marketplace.json";
const CURSOR_MARKET: &str = ".cursor-plugin/marketplace.json";
const CODEX_MARKET: &str = ".agents/plugins/marketplace.json";

/// Evidence files normally stored at the plugin or marketplace root.
pub(crate) const EVIDENCE_PATHS: &[&str] = &[
    CLAUDE_MANIFEST,
    CURSOR_MANIFEST,
    CODEX_MANIFEST,
    ANTIGRAVITY_VENDOR_MANIFEST,
    ANTIGRAVITY_ROOT_MANIFEST,
    CLAUDE_MARKET,
    CURSOR_MARKET,
    CODEX_MARKET,
];

static CLAUDE_PLUGIN: Entry = layout(
    CLAUDE_MANIFEST,
    FileKind::PluginManifest,
    CLAUDE_PACKAGE,
    &[],
);
static CURSOR_PLUGIN: Entry = layout(
    CURSOR_MANIFEST,
    FileKind::PluginManifest,
    CURSOR_PACKAGE,
    &[],
);
static CODEX_PLUGIN: Entry = layout(CODEX_MANIFEST, FileKind::PluginManifest, CODEX_PACKAGE, &[]);
static ANTIGRAVITY_VENDOR_PLUGIN: Entry = layout(
    ANTIGRAVITY_VENDOR_MANIFEST,
    FileKind::PluginManifest,
    ANTIGRAVITY_PACKAGE,
    &[],
);
static ANTIGRAVITY_ROOT_PLUGIN: Entry = layout(
    ANTIGRAVITY_ROOT_MANIFEST,
    FileKind::PluginManifest,
    ANTIGRAVITY_PACKAGE,
    &[],
);
static CLAUDE_MARKETPLACE: Entry = layout(
    CLAUDE_MARKET,
    FileKind::MarketplaceManifest,
    CLAUDE_PACKAGE,
    &[],
);
static CURSOR_MARKETPLACE: Entry = layout(
    CURSOR_MARKET,
    FileKind::MarketplaceManifest,
    CURSOR_PACKAGE,
    &[],
);
static CODEX_MARKETPLACE: Entry = layout(
    CODEX_MARKET,
    FileKind::MarketplaceManifest,
    CODEX_PACKAGE,
    &[],
);
static LEGACY_CODEX_MARKETPLACE: Entry = layout(
    CLAUDE_MARKET,
    FileKind::MarketplaceManifest,
    CODEX_PACKAGE,
    &[],
);
static CLAUDE_SETTINGS: Entry = layout(
    ".claude/settings.json",
    FileKind::HostSettings,
    CLAUDE_PACKAGE,
    &[],
);
static CLAUDE_LOCAL_SETTINGS: Entry = layout(
    ".claude/settings.local.json",
    FileKind::HostSettings,
    CLAUDE_PACKAGE,
    &[],
);
static CURSOR_PROJECT_HOOKS: Entry = layout(
    ".cursor/hooks.json",
    FileKind::HookConfig,
    CURSOR_PACKAGE,
    &[],
);
static CODEX_PROJECT_HOOKS: Entry = layout(
    ".codex/hooks.json",
    FileKind::HookConfig,
    CODEX_PACKAGE,
    &[],
);
static OPENCODE_AGENTS_PLURAL: Entry = layout(
    ".opencode/agents/*.md",
    FileKind::OpencodeAgent,
    Reader {
        host: "opencode",
        source: OPENCODE_AGENTS,
        checked_on: OPENCODE_CHECKED_ON,
    },
    &[],
);

static ANTIGRAVITY_NESTED_AGENT: Entry = layout(
    "agents/*/agent.md",
    FileKind::AntigravityAgent,
    ANTIGRAVITY_PACKAGE,
    &[],
);
const PACKAGE_AGENT_READERS: [Reader; 3] = [CLAUDE_PACKAGE, CURSOR_PACKAGE, ANTIGRAVITY_PACKAGE];
const PACKAGE_AGENT_KINDS: [FileKind; 3] = [
    FileKind::ClaudeSubagent,
    FileKind::CursorAgent,
    FileKind::AntigravityAgent,
];
const AGENT_READERS: [[Reader; 3]; 7] = reader_subsets(PACKAGE_AGENT_READERS);
const PACKAGE_READERS: [[Reader; 4]; 15] = reader_subsets([
    CLAUDE_PACKAGE,
    CURSOR_PACKAGE,
    CODEX_PACKAGE,
    ANTIGRAVITY_PACKAGE,
]);
static PACKAGE_AGENTS: [Entry; 7] =
    shared_layout(&AGENT_READERS, "agents/*.md", PACKAGE_AGENT_KINDS);
static CLAUDE_COMMAND: Entry = layout(
    "commands/*.md",
    FileKind::ClaudeCommand,
    CLAUDE_PACKAGE,
    &[],
);
static SHARED_COMMANDS: Entry = layout(
    "commands/*.md",
    FileKind::ClaudeCommand,
    CLAUDE_PACKAGE,
    &[CURSOR_PACKAGE],
);
static CURSOR_RULE: Entry = layout("rules/**/*.mdc", FileKind::CursorRule, CURSOR_PACKAGE, &[]);
static CURSOR_COMMAND: Entry = layout("commands/*", FileKind::CursorCommand, CURSOR_PACKAGE, &[]);

const PACKAGE_SKILL_PATH: &str = "skills/*/SKILL.md";
const ANTIGRAVITY_HOOK_PATH: &str = "hooks.json";
static PACKAGE_SKILLS: [Entry; 15] = shared_layout(
    &PACKAGE_READERS,
    PACKAGE_SKILL_PATH,
    [
        FileKind::ClaudeSkill,
        FileKind::AgentSkill,
        FileKind::AgentSkill,
        FileKind::AgentSkill,
    ],
);
static PACKAGE_HOOKS: [Entry; 15] =
    shared_layout(&PACKAGE_READERS, "**/*.json", [FileKind::HookConfig; 4]);

const fn reader_subsets<const N: usize, const COUNT: usize>(
    readers: [Reader; N],
) -> [[Reader; N]; COUNT] {
    let mut subsets = [[readers[0]; N]; COUNT];
    let mut mask = 1;
    while mask <= COUNT {
        let mut bit = 0;
        let mut next = 0;
        while bit < N {
            if mask & (1 << bit) != 0 {
                subsets[mask - 1][next] = readers[bit];
                next += 1;
            }
            bit += 1;
        }
        mask += 1;
    }
    subsets
}

const fn shared_layout<const N: usize, const COUNT: usize>(
    subsets: &'static [[Reader; N]; COUNT],
    pattern: &'static str,
    kinds: [FileKind; N],
) -> [Entry; COUNT] {
    let mut layouts = [const { layout("", FileKind::Prompt, CLAUDE_PACKAGE, &[]) }; COUNT];
    let mut mask = 1_usize;
    while mask <= COUNT {
        let (readers, _) = subsets[mask - 1].split_at(mask.count_ones() as usize);
        let (primary, additional) = readers.split_at(1);
        layouts[mask - 1] = layout(
            pattern,
            kinds[mask.trailing_zeros() as usize],
            primary[0],
            additional,
        );
        mask += 1;
    }
    layouts
}

/// Registry order picks the primary host. The other set bits are additional readers.
fn shared_entry(entries: &'static [Entry], readers: &[bool]) -> Option<&'static Entry> {
    let host_mask = readers
        .iter()
        .enumerate()
        .fold(0, |mask, (bit, &reads)| mask | (usize::from(reads) << bit));
    entries.get(host_mask.checked_sub(1)?)
}

/// A discovered entry and whether previous standalone releases checked its input path.
pub(crate) struct Discovered {
    pub entry: &'static Entry,
    pub automatic: bool,
}

/// Evidence local to one inventory. A root records only the hosts evidenced for that package.
#[derive(Default)]
pub(crate) struct Discovery {
    plugins: BTreeMap<String, PluginScope>,
    indexes: BTreeMap<String, &'static Entry>,
    emitted_host: Option<&'static str>,
    native_links: BTreeSet<String>,
    nested_checkouts: BTreeSet<String>,
}

#[derive(Default)]
struct PluginScope {
    hosts: BTreeSet<&'static str>,
    hooks: BTreeMap<&'static str, BTreeSet<String>>,
    antigravity_manifest: Option<&'static str>,
}

impl PluginScope {
    fn add_antigravity_manifest(&mut self, manifest: &Entry) {
        self.hosts.insert(ANTIGRAVITY_PACKAGE.host);
        self.antigravity_manifest.get_or_insert(manifest.pattern);
    }

    fn add_host(&mut self, host: &'static str, manifest: Option<&Value>) {
        self.hosts.insert(host);
        let Some(hooks) = manifest.and_then(|doc| doc.get("hooks")) else {
            return;
        };
        let paths = hooks
            .as_array()
            .map_or_else(|| std::slice::from_ref(hooks), Vec::as_slice);
        let paths = paths.iter().filter_map(Value::as_str).filter_map(|path| {
            normalize_from("", path).filter(|path| has_extension(path, &["json"]))
        });
        if host == "claude-code" {
            self.hooks.entry(host).or_default().extend(paths);
        } else {
            // Manifests precede marketplace entries for hosts whose field replaces the default.
            self.hooks.entry(host).or_insert_with(|| paths.collect());
        }
    }

    fn reads_hook(&self, host: &str, component: &str) -> bool {
        if !self.hosts.contains(host) {
            return false;
        }
        if host == ANTIGRAVITY_PACKAGE.host {
            return component == ANTIGRAVITY_HOOK_PATH;
        }
        let default = component == "hooks/hooks.json";
        self.hooks.get(host).map_or(default, |paths| {
            (host == "claude-code" && default) || paths.contains(component)
        })
    }
}

impl Discovery {
    /// Build from installed relative paths and the text of any readable evidence files.
    pub fn new<'a>(
        files: impl IntoIterator<Item = (&'a str, Option<&'a str>)>,
        emitted_host: Option<&str>,
    ) -> Self {
        Self {
            emitted_host: emitted_host.and_then(resolve_host),
            ..Self::default()
        }
        .with_evidence(files, |_, _, _| false)
    }

    pub(crate) fn native<'a>(
        files: impl IntoIterator<Item = (&'a str, Option<&'a str>)>,
        nested_checkouts: BTreeSet<String>,
        skill_payload: impl Fn(&str, &str, &str) -> bool,
    ) -> Self {
        Self {
            nested_checkouts,
            ..Self::default()
        }
        .with_evidence(files, skill_payload)
    }

    fn with_evidence<'a>(
        mut self,
        files: impl IntoIterator<Item = (&'a str, Option<&'a str>)>,
        skill_payload: impl Fn(&str, &str, &str) -> bool,
    ) -> Self {
        let evidence: Vec<_> = files
            .into_iter()
            .filter(|(path, _)| is_evidence(path))
            .filter(|(path, _)| supported_path(path))
            .collect();
        let mut bare_antigravity_roots = BTreeSet::new();
        for &(path, contents) in &evidence {
            let Some((root, entry)) = self.local_manifest(path) else {
                continue;
            };
            let Some(host) = entry.primary else { continue };
            if !self.accepts(entry)
                || (host == ANTIGRAVITY_PACKAGE.host
                    && self.emitted_host.is_some()
                    && !emitted_package_root(root))
            {
                continue;
            }
            match entry.pattern {
                ANTIGRAVITY_ROOT_MANIFEST => {
                    if self.emitted_host.is_some() || native_bare_antigravity(contents) {
                        bare_antigravity_roots.insert(root);
                    }
                },
                ANTIGRAVITY_VENDOR_MANIFEST => self
                    .plugins
                    .entry(root.to_owned())
                    .or_default()
                    .add_antigravity_manifest(entry),
                _ => {
                    let document = contents.and_then(parse_json);
                    self.plugins
                        .entry(root.to_owned())
                        .or_default()
                        .add_host(host, document.as_ref());
                },
            }
        }
        // Vendor evidence wins at the same root. Visit bare parents before their skill payloads.
        for root in bare_antigravity_roots {
            if !self.in_antigravity_skill(root, &skill_payload) {
                self.plugins
                    .entry(root.to_owned())
                    .or_default()
                    .add_antigravity_manifest(&ANTIGRAVITY_ROOT_PLUGIN);
            }
        }
        for (path, contents) in evidence {
            self.add_marketplace(path, contents);
        }
        self
    }

    fn in_antigravity_skill(
        &self,
        root: &str,
        skill_payload: &impl Fn(&str, &str, &str) -> bool,
    ) -> bool {
        let Some(parent) = self.plugin_root(ANTIGRAVITY_PACKAGE.host, root) else {
            return false;
        };
        strip_layout_root(root, parent)
            .and_then(|component| component.strip_prefix("skills/"))
            .and_then(|skills| skills.split('/').next())
            .is_some_and(|name| skill_payload(self.checkout_root(root), parent, name))
    }

    fn add_marketplace(&mut self, path: &str, contents: Option<&str>) {
        let Some((root, mut entry)) = self.local_marketplace(path) else {
            return;
        };
        let document = contents.and_then(parse_json);
        let document = document.as_ref();
        if entry.primary == Some("claude-code")
            && (self.emitted_host == Some("codex")
                || document.is_some_and(codex_marketplace)
                || self.matches_codex_sources(root, document))
        {
            entry = &LEGACY_CODEX_MARKETPLACE;
        }
        let Some(host) = entry.primary else { return };
        if !self.accepts(entry) {
            return;
        }
        self.indexes.insert(path.to_owned(), entry);
        let prefix = document
            .filter(|_| host == "cursor")
            .and_then(|doc| doc.pointer("/metadata/pluginRoot"))
            .and_then(Value::as_str);
        let market_root = match prefix {
            Some(prefix) => normalize_from(root, prefix),
            None => Some(root.to_owned()),
        };
        let Some(market_root) = market_root else {
            return;
        };
        for plugin in marketplace_plugins(document) {
            let Some(plugin_root) = marketplace_source(host, plugin)
                .and_then(|relative| normalize_from(&market_root, relative))
            else {
                continue;
            };
            if self.checkout_root(root) != self.checkout_root(&plugin_root) {
                continue;
            }
            self.plugins
                .entry(plugin_root)
                .or_default()
                .add_host(host, Some(plugin));
        }
    }

    pub(crate) fn record_symlinks(&mut self, links: BTreeSet<String>) {
        self.native_links = links;
    }

    fn checkout_root(&self, rel: &str) -> &str {
        std::iter::successors(Some(rel), |path| {
            path.rsplit_once('/').map(|(parent, _)| parent)
        })
        .find_map(|path| self.nested_checkouts.get(path))
        .map_or("", String::as_str)
    }

    /// Selected native symlinks, including unresolved targets.
    pub(crate) fn symlinks(&self) -> impl Iterator<Item = &str> {
        self.native_links.iter().map(String::as_str)
    }

    /// Use the first enclosing package boundary, even when it proves another host.
    pub fn plugin_root(&self, host: &str, rel: &str) -> Option<&str> {
        let (root, scope) = self.enclosing_plugin(rel)?;
        scope.hosts.contains(host).then_some(root)
    }

    fn enclosing_plugin(&self, rel: &str) -> Option<(&str, &PluginScope)> {
        let boundary = self.checkout_root(rel);
        if rel == boundary || !supported_path(rel) {
            return None;
        }
        let mut child = rel;
        loop {
            let directory = child
                .rsplit_once('/')
                .map_or("", |(directory, _)| directory);
            if let Some((root, hosts)) = self.plugins.get_key_value(directory) {
                return Some((root, hosts));
            }
            if directory == boundary {
                return None;
            }
            child = directory;
        }
    }

    fn matches_codex_sources(&self, root: &str, document: Option<&Value>) -> bool {
        marketplace_plugins(document).any(|plugin| {
            let Some(path) = marketplace_source("codex", plugin)
                .and_then(|relative| normalize_from(root, relative))
            else {
                return false;
            };
            self.checkout_root(root) == self.checkout_root(&path)
                && self.plugins.get(&path).is_some_and(|scope| {
                    scope.hosts.contains("codex") && !scope.hosts.contains("claude-code")
                })
        })
    }

    /// Find the stable primary kind and all documented readers for a relative path.
    pub fn classify(&self, rel: &str) -> Option<Discovered> {
        if self.emitted_host.is_none() {
            let local = strip_layout_root(rel, self.checkout_root(rel)).unwrap_or(rel);
            if let Some(found) = classify_installed(local) {
                return Some(found);
            }
        }
        if supported_path(rel) {
            if let Some(entry) = self.new_layout(rel) {
                return Some(Discovered {
                    entry,
                    automatic: true,
                });
            }
        }
        let host = self.emitted_host?;
        let kind = emitted_project_kind(host, rel)?.ok()?;
        let entry = TABLE
            .iter()
            .chain(HOST_TARGET_LAYOUTS)
            .find(|entry| entry.kind == kind && entry_reads(host, entry))?;
        Some(Discovered {
            entry,
            automatic: matches!(host, "antigravity" | "pi"),
        })
    }

    /// Package co-readers use their agent dialect alongside installed layouts.
    pub(crate) fn additional_target_layouts(
        &self,
        rel: &str,
        kind: FileKind,
    ) -> impl Iterator<Item = (&'static str, FileKind)> + Clone {
        let supported = self.emitted_host.is_none() && supported_path(rel);
        let package = supported
            .then(|| self.package_entry(rel))
            .flatten()
            .filter(|entry| {
                matches!(
                    entry.kind,
                    FileKind::AntigravityAgent | FileKind::ClaudeSubagent | FileKind::CursorAgent
                ) && entry_reads(ANTIGRAVITY_PACKAGE.host, entry)
            })
            .into_iter()
            .flat_map(|entry| {
                PACKAGE_AGENT_READERS
                    .into_iter()
                    .zip(PACKAGE_AGENT_KINDS)
                    .filter_map(move |(reader, kind)| {
                        entry_reads(reader.host, entry).then_some((reader.host, kind))
                    })
            });
        let installed = supported
            .then(|| strip_layout_root(rel, self.checkout_root(rel)))
            .flatten()
            .and_then(native_target_layout)
            .filter(|entry| entry.kind != kind)
            .and_then(|entry| Some((entry.primary?, entry.kind)));
        package.chain(installed)
    }

    pub(crate) fn reads_native_layout(&self, host: &str, entry: &Entry, rel: &str) -> bool {
        entry_reads_path(host, entry, rel)
            || (host == "cursor" && self.is_native_cursor_package_agent(rel))
            || self
                .additional_target_layouts(rel, entry.kind)
                .any(|(reader, _)| reader == host)
    }

    pub(crate) fn native_alternate_kind(&self, host: &str, file: &CheckedFile) -> Option<FileKind> {
        self.additional_target_layouts(&file.rel, file.kind)
            .find_map(|(reader, kind)| (reader == host).then_some(kind))
    }

    /// Cursor package agents can have a separate installed inventory layout.
    pub(crate) fn is_native_cursor_package_agent(&self, rel: &str) -> bool {
        self.emitted_host.is_none()
            && self.package_entry(rel).is_some_and(|entry| {
                matches!(entry.kind, FileKind::CursorAgent | FileKind::ClaudeSubagent)
                    && entry_reads("cursor", entry)
            })
    }

    fn package_entry(&self, rel: &str) -> Option<&'static Entry> {
        let (root, scope) = self.enclosing_plugin(rel)?;
        plugin_component(strip_layout_root(rel, root)?, scope)
    }

    fn new_layout(&self, rel: &str) -> Option<&'static Entry> {
        if let Some(entry) = self.indexes.get(rel) {
            return Some(entry);
        }
        if let Some((root, entry)) = self.local_manifest(rel) {
            if entry.primary != Some(ANTIGRAVITY_PACKAGE.host) {
                return self.accepts(entry).then_some(entry);
            }
            if self
                .plugins
                .get(root)
                .and_then(|scope| scope.antigravity_manifest)
                == Some(entry.pattern)
            {
                return Some(entry);
            }
        }
        if let Some(entry) = self.package_entry(rel) {
            return Some(entry);
        }
        [
            &CLAUDE_SETTINGS,
            &CLAUDE_LOCAL_SETTINGS,
            &CURSOR_PROJECT_HOOKS,
            &CODEX_PROJECT_HOOKS,
            &OPENCODE_AGENTS_PLURAL,
        ]
        .into_iter()
        .filter(|entry| self.accepts(entry))
        .find(|entry| {
            if self.emitted_host.is_some() {
                return !entry.pattern.contains('*') && rel == entry.pattern;
            }
            let local = strip_layout_root(rel, self.checkout_root(rel)).unwrap_or(rel);
            let path: Vec<_> = local.split('/').collect();
            matches_suffix(entry.pattern.rsplit('/'), &path)
        })
    }

    fn local_manifest<'a>(&self, path: &'a str) -> Option<(&'a str, &'static Entry)> {
        manifest(path).filter(|(root, _)| self.checkout_root(path) == self.checkout_root(root))
    }

    pub(crate) fn local_marketplace<'a>(&self, path: &'a str) -> Option<(&'a str, &'static Entry)> {
        marketplace(path).filter(|(root, _)| {
            supported_path(path) && self.checkout_root(path) == self.checkout_root(root)
        })
    }

    fn accepts(&self, entry: &Entry) -> bool {
        self.emitted_host
            .is_none_or(|host| entry.primary == Some(host))
    }
}

fn plugin_component(component: &str, scope: &PluginScope) -> Option<&'static Entry> {
    let claude = scope.hosts.contains("claude-code");
    let cursor = scope.hosts.contains("cursor");
    let codex = scope.hosts.contains("codex");
    let antigravity = scope.hosts.contains(ANTIGRAVITY_PACKAGE.host);
    if has_extension(component, &["json"]) {
        return shared_entry(
            &PACKAGE_HOOKS,
            &[
                scope.reads_hook("claude-code", component),
                scope.reads_hook("cursor", component),
                scope.reads_hook("codex", component),
                scope.reads_hook(ANTIGRAVITY_PACKAGE.host, component),
            ],
        );
    }

    let parts: Vec<_> = component.split('/').collect();
    if matches!(parts.as_slice(), ["skills", _, "SKILL.md"]) {
        return shared_entry(&PACKAGE_SKILLS, &[claude, cursor, codex, antigravity]);
    }
    match parts.as_slice() {
        ["agents", name] => {
            let markdown = has_extension(name, &["md"]);
            shared_entry(
                &PACKAGE_AGENTS,
                &[
                    claude && markdown,
                    cursor && cursor_markdown(name),
                    antigravity && markdown,
                ],
            )
        },
        ["agents", _, "agent.md"] if antigravity => Some(&ANTIGRAVITY_NESTED_AGENT),
        ["commands", name] if claude && has_extension(name, &["md"]) => {
            if cursor {
                Some(&SHARED_COMMANDS)
            } else {
                Some(&CLAUDE_COMMAND)
            }
        },
        ["commands", name]
            if cursor && (cursor_markdown(name) || has_extension(name, &["txt"])) =>
        {
            Some(&CURSOR_COMMAND)
        },
        ["rules", tail @ ..] if cursor && tail.last().is_some_and(|name| cursor_markdown(name)) => {
            Some(&CURSOR_RULE)
        },
        _ => None,
    }
}

fn cursor_markdown(name: &str) -> bool {
    has_extension(name, &["md", "mdc", "markdown"])
}

fn has_extension(name: &str, extensions: &[&str]) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(stem, extension)| !stem.is_empty() && extensions.contains(&extension))
}

fn emitted_package_root(root: &str) -> bool {
    root.is_empty()
        || matches!(root.split_once('/'), Some(("plugins", name)) if !name.contains('/'))
}

fn native_bare_antigravity(contents: Option<&str>) -> bool {
    contents
        .and_then(parse_json)
        .as_ref()
        .and_then(|doc| doc.get("$schema"))
        .and_then(Value::as_str)
        == Some(ANTIGRAVITY_MANIFEST_SCHEMA)
}

fn manifest(path: &str) -> Option<(&str, &'static Entry)> {
    evidence_layout(
        path,
        &[
            &CLAUDE_PLUGIN,
            &CURSOR_PLUGIN,
            &CODEX_PLUGIN,
            &ANTIGRAVITY_VENDOR_PLUGIN,
        ],
    )
    .or_else(|| {
        let (root, entry) = evidence_layout(path, &[&ANTIGRAVITY_ROOT_PLUGIN])?;
        (!root
            .split('/')
            .any(|dir| dir.starts_with('.') && dir.ends_with("-plugin")))
        .then_some((root, entry))
    })
}

fn marketplace(path: &str) -> Option<(&str, &'static Entry)> {
    evidence_layout(
        path,
        &[&CLAUDE_MARKETPLACE, &CURSOR_MARKETPLACE, &CODEX_MARKETPLACE],
    )
}

fn evidence_layout<'a>(
    path: &'a str,
    entries: &[&'static Entry],
) -> Option<(&'a str, &'static Entry)> {
    entries.iter().find_map(|entry| {
        let root = path.strip_suffix(entry.pattern)?;
        if root.is_empty() {
            Some((root, *entry))
        } else {
            Some((root.strip_suffix('/')?, *entry))
        }
    })
}

pub(crate) fn is_evidence(path: &str) -> bool {
    manifest(path).is_some() || marketplace(path).is_some()
}

fn parse_json(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok()
}

fn marketplace_plugins(document: Option<&Value>) -> impl Iterator<Item = &Value> {
    document
        .and_then(|doc| doc.get("plugins"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn codex_marketplace(document: &Value) -> bool {
    marketplace_plugins(Some(document)).any(|plugin| {
        let source = plugin.pointer("/source/source").and_then(Value::as_str);
        source == Some("local") || (source.is_some() && plugin.get("policy").is_some())
    })
}

fn marketplace_source<'a>(host: &str, plugin: &'a Value) -> Option<&'a str> {
    let source = plugin.get("source")?;
    match source.as_str() {
        Some(path) if host == "cursor" || path == "." || path.starts_with("./") => Some(path),
        None if host == "cursor" => source.get("path")?.as_str(),
        None if host == "codex" && source.get("source")?.as_str()? == "local" => {
            source.get("path")?.as_str()
        },
        Some(_) | None => None,
    }
}

/// Resolve an installed reference below its declaring root.
pub(crate) fn normalize_from(root: &str, relative: &str) -> Option<String> {
    if relative.is_empty() || relative.starts_with('/') || relative.contains(['\\', ':', '\0']) {
        return None;
    }
    let mut parts = Vec::new();
    for part in relative.split('/') {
        match part {
            "" | "." => {},
            ".." => {
                parts.pop()?;
            },
            name => parts.push(name),
        }
    }
    let child = parts.join("/");
    if root.is_empty() || child.is_empty() {
        return Some(format!("{root}{child}"));
    }
    Some(format!("{root}/{child}"))
}

fn supported_path(rel: &str) -> bool {
    !rel.contains(['\\', '\0']) && rel.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn strip_layout_root<'a>(path: &'a str, root: &str) -> Option<&'a str> {
    if root.is_empty() {
        Some(path)
    } else {
        path.strip_prefix(root)?.strip_prefix('/')
    }
}

/// Infer selectable hosts from primary layouts only.
pub fn infer_hosts(files: &[CheckedFile]) -> BTreeSet<&'static str> {
    files
        .iter()
        .filter_map(|file| file.entry?.primary)
        .filter_map(resolve_host)
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{Discovery, FileKind, TABLE, classify};
    use std::collections::BTreeSet;

    /// The approved read-side rows, in report order for this fixture tree.
    pub(crate) const FIXTURES: &[(&str, FileKind, &str, &[&str])] = &[
        (
            ".agents/skills/x/SKILL.md",
            FileKind::AgentSkill,
            "agents-md",
            &["antigravity", "codex", "cursor", "opencode", "pi"],
        ),
        (
            ".claude/CLAUDE.md",
            FileKind::ClaudeMemory,
            "claude-code",
            &[],
        ),
        (
            ".claude/agents/nested/review.md",
            FileKind::ClaudeSubagent,
            "claude-code",
            &["cursor"],
        ),
        (
            ".claude/commands/a.md",
            FileKind::ClaudeCommand,
            "claude-code",
            &[],
        ),
        (
            ".claude/rules/nested/a.md",
            FileKind::ClaudeRule,
            "claude-code",
            &[],
        ),
        (
            ".claude/skills/dist/SKILL.md",
            FileKind::ClaudeSkill,
            "claude-code",
            &[],
        ),
        (".cursor/agents/a.md", FileKind::CursorAgent, "cursor", &[]),
        (
            ".opencode/agent/a.md",
            FileKind::OpencodeAgent,
            "opencode",
            &[],
        ),
        (
            ".opencode/skills/a/SKILL.md",
            FileKind::OpencodeSkill,
            "opencode",
            &[],
        ),
        (
            "AGENTS.md",
            FileKind::AgentsMd,
            "agents-md",
            &[
                "antigravity",
                "claude-code",
                "codex",
                "cursor",
                "opencode",
                "pi",
            ],
        ),
        (
            "CLAUDE.local.md",
            FileKind::ClaudeMemory,
            "claude-code",
            &[],
        ),
        (
            "CLAUDE.md",
            FileKind::ClaudeMemory,
            "claude-code",
            &["opencode"],
        ),
        (
            "pkg/AGENTS.md",
            FileKind::AgentsMd,
            "agents-md",
            &[
                "antigravity",
                "claude-code",
                "codex",
                "cursor",
                "opencode",
                "pi",
            ],
        ),
        (
            "pkg/CLAUDE.md",
            FileKind::ClaudeMemory,
            "claude-code",
            &["opencode"],
        ),
        (
            "some/dir/.cursor/rules/nested/a.mdc",
            FileKind::CursorRule,
            "cursor",
            &[],
        ),
        (
            "some/dir/AGENTS.override.md",
            FileKind::AgentsOverride,
            "codex",
            &[],
        ),
    ];

    #[test]
    fn discovery_rows_identify_their_primary_and_readers() {
        let mut covered_patterns = BTreeSet::new();
        for (path, kind, primary, readers) in FIXTURES {
            let entry = classify(path).unwrap_or_else(|| panic!("unrecognized path {path}"));
            covered_patterns.insert(entry.pattern);
            let mut actual_readers: Vec<_> =
                entry.readers.iter().map(|reader| reader.host).collect();
            actual_readers.sort_unstable();

            assert_eq!(entry.kind, *kind, "{path}");
            assert_eq!(entry.primary, Some(*primary), "{path}");
            assert_eq!(actual_readers.as_slice(), *readers, "{path}");
        }
        assert_eq!(covered_patterns.len(), TABLE.len());
    }

    #[test]
    fn discovery_matches_suffixes_at_component_boundaries() {
        for path in [".claude/agents/a.md", "pkg/.claude/agents/team/a.md"] {
            assert_eq!(
                classify(path).map(|entry| entry.kind),
                Some(FileKind::ClaudeSubagent)
            );
        }
        for path in [
            "pkg/not.claude/agents/a.md",
            ".claude/skills/team/a/SKILL.md",
            ".cursor/agents/team/a.md",
            ".cursor/rules/a.md",
            ".opencode/agent/team/a.md",
            ".claude/agents/a.md/README.txt",
        ] {
            assert!(classify(path).is_none(), "matched {path}");
        }
    }

    #[test]
    fn codex_legacy_marketplace_does_not_imply_claude_hooks() {
        let market = r#"{"plugins":[{"name":"review","source":{"source":"local","path":"./plugins/review"},"policy":{}}]}"#;
        let discovery = Discovery::new([(".claude-plugin/marketplace.json", Some(market))], None);
        let path = "plugins/review/hooks/hooks.json";

        let index = discovery
            .classify(".claude-plugin/marketplace.json")
            .unwrap();
        assert_eq!(index.entry.kind, FileKind::MarketplaceManifest);
        assert_eq!(index.entry.primary, Some("codex"));
        assert_eq!(
            discovery.classify(path).unwrap().entry.primary,
            Some("codex")
        );
        assert_eq!(discovery.plugin_root("codex", path), Some("plugins/review"));
        assert_eq!(discovery.plugin_root("claude-code", path), None);
    }

    #[test]
    fn custom_hook_paths_respect_host_overrides_and_package_boundaries() {
        let discovery = Discovery::new(
            [
                (
                    "outer/.claude-plugin/plugin.json",
                    Some(r#"{"hooks":["./hooks/../extra.json","../unrelated.json"]}"#),
                ),
                (
                    "outer/.cursor-plugin/plugin.json",
                    Some(r#"{"hooks":"./extra.json"}"#),
                ),
                (
                    "outer/nested/.codex-plugin/plugin.json",
                    Some(r#"{"hooks":"./codex.json"}"#),
                ),
            ],
            None,
        );
        let hooks = |path| {
            discovery.classify(path).map(|found| {
                (
                    found.entry.primary,
                    found
                        .entry
                        .readers
                        .iter()
                        .map(|reader| reader.host)
                        .collect::<Vec<_>>(),
                )
            })
        };

        assert_eq!(
            hooks("outer/extra.json"),
            Some((Some("claude-code"), vec!["cursor"]))
        );
        assert_eq!(
            hooks("outer/hooks/hooks.json"),
            Some((Some("claude-code"), vec![]))
        );
        assert_eq!(
            hooks("outer/nested/codex.json"),
            Some((Some("codex"), vec![]))
        );
        assert_eq!(hooks("outer/nested/hooks/hooks.json"), None);
        assert_eq!(hooks("unrelated.json"), None);
    }

    #[test]
    fn cursor_marketplace_sources_stay_below_the_index_and_prefix() {
        let market = r#"{
            "metadata":{"pluginRoot":"./packages"},
            "plugins":[
                {"source":"review"},
                {"source":{"path":"./lint"}},
                {"source":{"path":"../outside"}},
                {"source":"https://example.test/repo"}
            ]
        }"#;
        let discovery = Discovery::new(
            [("nested/.cursor-plugin/marketplace.json", Some(market))],
            None,
        );
        assert_eq!(
            discovery
                .classify("nested/packages/review/rules/format.mdc")
                .unwrap()
                .entry
                .kind,
            FileKind::CursorRule
        );
        assert_eq!(
            discovery
                .classify("nested/packages/lint/agents/check.markdown")
                .unwrap()
                .entry
                .kind,
            FileKind::CursorAgent
        );
        assert!(
            discovery
                .classify("nested/outside/hooks/hooks.json")
                .is_none()
        );
    }

    #[test]
    fn compiler_source_manifests_cannot_enable_package_discovery() {
        let files = [("plugins/example/plugin.yaml", Some("name: example"))];
        let root = "plugins/example";
        let discovery = Discovery::new(files, None);

        assert_eq!(
            discovery.plugin_root("claude-code", &format!("{root}/agents/check.md")),
            None
        );
        assert!(
            discovery
                .classify(&format!("{root}/hooks/hooks.json"))
                .is_none()
        );
        let plural = discovery
            .classify("module/.opencode/agents/check.md")
            .unwrap();
        assert!(plural.automatic);
        assert_eq!(plural.entry.kind, FileKind::OpencodeAgent);
    }

    #[test]
    fn kinds_have_kebab_case_report_names() {
        assert_eq!(FileKind::AgentsOverride.as_str(), "agents-override");
        assert_eq!(FileKind::Prompt.as_str(), "prompt");
    }
}

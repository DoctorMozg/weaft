//! Installed layouts for host targets and plugin packages, with their manifest evidence.

use super::table::{
    ANTIGRAVITY_AGENTS, ANTIGRAVITY_RULES, Entry, HOST_TARGETS_CHECKED_ON, OPENCODE_AGENTS,
    OPENCODE_CHECKED_ON, PI_AGENTS, PI_SKILLS, Reader,
};
use crate::file_kind::FileKind;

pub(super) const PACKAGE_DISCOVERY_CHECKED_ON: &str = "2026-12-13";

pub(super) const CLAUDE_PACKAGE: Reader = Reader {
    host: "claude-code",
    source: "https://code.claude.com/docs/en/plugins/manifest-reference",
    checked_on: PACKAGE_DISCOVERY_CHECKED_ON,
};
pub(super) const CURSOR_PACKAGE: Reader = Reader {
    host: "cursor",
    source: "https://docs.grok.com/build/agents-window/reference/plugins",
    checked_on: PACKAGE_DISCOVERY_CHECKED_ON,
};
pub(super) const CODEX_PACKAGE: Reader = Reader {
    host: "codex",
    source: "https://developers.openai.com/plugins/build/plugins",
    checked_on: PACKAGE_DISCOVERY_CHECKED_ON,
};
pub(super) const ANTIGRAVITY_PACKAGE: Reader = Reader {
    host: "antigravity",
    source: "https://antigravity.google/docs/build-plugins/",
    checked_on: "2026-12-14",
};

pub(super) const fn layout(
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

pub(super) const fn host_layout(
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

pub(super) const ANTIGRAVITY_AGENT_READER: Reader = Reader {
    host: "antigravity",
    source: ANTIGRAVITY_AGENTS,
    checked_on: HOST_TARGETS_CHECKED_ON,
};
pub(super) const PI_LEGACY_AGENT_READERS: &[Reader] = &[Reader {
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

pub(super) const CLAUDE_MANIFEST: &str = ".claude-plugin/plugin.json";
pub(super) const CURSOR_MANIFEST: &str = ".cursor-plugin/plugin.json";
pub(super) const CODEX_MANIFEST: &str = ".codex-plugin/plugin.json";
pub(super) const ANTIGRAVITY_VENDOR_MANIFEST: &str = ".antigravity-plugin/plugin.json";
pub(super) const ANTIGRAVITY_ROOT_MANIFEST: &str = "plugin.json";
pub(super) const ANTIGRAVITY_MANIFEST_SCHEMA: &str =
    "https://antigravity.google/schemas/v1/plugin.json";
pub(super) const CLAUDE_MARKET: &str = ".claude-plugin/marketplace.json";
pub(super) const CURSOR_MARKET: &str = ".cursor-plugin/marketplace.json";
pub(super) const CODEX_MARKET: &str = ".agents/plugins/marketplace.json";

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

pub(super) static CLAUDE_PLUGIN: Entry = layout(
    CLAUDE_MANIFEST,
    FileKind::PluginManifest,
    CLAUDE_PACKAGE,
    &[],
);
pub(super) static CURSOR_PLUGIN: Entry = layout(
    CURSOR_MANIFEST,
    FileKind::PluginManifest,
    CURSOR_PACKAGE,
    &[],
);
pub(super) static CODEX_PLUGIN: Entry =
    layout(CODEX_MANIFEST, FileKind::PluginManifest, CODEX_PACKAGE, &[]);
pub(super) static ANTIGRAVITY_VENDOR_PLUGIN: Entry = layout(
    ANTIGRAVITY_VENDOR_MANIFEST,
    FileKind::PluginManifest,
    ANTIGRAVITY_PACKAGE,
    &[],
);
pub(super) static ANTIGRAVITY_ROOT_PLUGIN: Entry = layout(
    ANTIGRAVITY_ROOT_MANIFEST,
    FileKind::PluginManifest,
    ANTIGRAVITY_PACKAGE,
    &[],
);
pub(super) static CLAUDE_MARKETPLACE: Entry = layout(
    CLAUDE_MARKET,
    FileKind::MarketplaceManifest,
    CLAUDE_PACKAGE,
    &[],
);
pub(super) static CURSOR_MARKETPLACE: Entry = layout(
    CURSOR_MARKET,
    FileKind::MarketplaceManifest,
    CURSOR_PACKAGE,
    &[],
);
pub(super) static CODEX_MARKETPLACE: Entry = layout(
    CODEX_MARKET,
    FileKind::MarketplaceManifest,
    CODEX_PACKAGE,
    &[],
);
pub(super) static LEGACY_CODEX_MARKETPLACE: Entry = layout(
    CLAUDE_MARKET,
    FileKind::MarketplaceManifest,
    CODEX_PACKAGE,
    &[],
);
pub(super) static CLAUDE_SETTINGS: Entry = layout(
    ".claude/settings.json",
    FileKind::HostSettings,
    CLAUDE_PACKAGE,
    &[],
);
pub(super) static CLAUDE_LOCAL_SETTINGS: Entry = layout(
    ".claude/settings.local.json",
    FileKind::HostSettings,
    CLAUDE_PACKAGE,
    &[],
);
pub(super) static CURSOR_PROJECT_HOOKS: Entry = layout(
    ".cursor/hooks.json",
    FileKind::HookConfig,
    CURSOR_PACKAGE,
    &[],
);
pub(super) static CODEX_PROJECT_HOOKS: Entry = layout(
    ".codex/hooks.json",
    FileKind::HookConfig,
    CODEX_PACKAGE,
    &[],
);
pub(super) static OPENCODE_AGENTS_PLURAL: Entry = layout(
    ".opencode/agents/*.md",
    FileKind::OpencodeAgent,
    Reader {
        host: "opencode",
        source: OPENCODE_AGENTS,
        checked_on: OPENCODE_CHECKED_ON,
    },
    &[],
);

pub(super) static ANTIGRAVITY_NESTED_AGENT: Entry = layout(
    "agents/*/agent.md",
    FileKind::AntigravityAgent,
    ANTIGRAVITY_PACKAGE,
    &[],
);
pub(super) const PACKAGE_AGENT_READERS: [Reader; 3] =
    [CLAUDE_PACKAGE, CURSOR_PACKAGE, ANTIGRAVITY_PACKAGE];
pub(super) const PACKAGE_AGENT_KINDS: [FileKind; 3] = [
    FileKind::ClaudeSubagent,
    FileKind::CursorAgent,
    FileKind::AntigravityAgent,
];
pub(super) const AGENT_READERS: [[Reader; 3]; 7] = reader_subsets(PACKAGE_AGENT_READERS);
pub(super) const PACKAGE_READERS: [[Reader; 4]; 15] = reader_subsets([
    CLAUDE_PACKAGE,
    CURSOR_PACKAGE,
    CODEX_PACKAGE,
    ANTIGRAVITY_PACKAGE,
]);
pub(super) static PACKAGE_AGENTS: [Entry; 7] =
    shared_layout(&AGENT_READERS, "agents/*.md", PACKAGE_AGENT_KINDS);
pub(super) static CLAUDE_COMMAND: Entry = layout(
    "commands/*.md",
    FileKind::ClaudeCommand,
    CLAUDE_PACKAGE,
    &[],
);
pub(super) static SHARED_COMMANDS: Entry = layout(
    "commands/*.md",
    FileKind::ClaudeCommand,
    CLAUDE_PACKAGE,
    &[CURSOR_PACKAGE],
);
pub(super) static CURSOR_RULE: Entry =
    layout("rules/**/*.mdc", FileKind::CursorRule, CURSOR_PACKAGE, &[]);
pub(super) static CURSOR_COMMAND: Entry =
    layout("commands/*", FileKind::CursorCommand, CURSOR_PACKAGE, &[]);

pub(super) const PACKAGE_SKILL_PATH: &str = "skills/*/SKILL.md";
pub(super) const ANTIGRAVITY_HOOK_PATH: &str = "hooks.json";
pub(super) static PACKAGE_SKILLS: [Entry; 15] = shared_layout(
    &PACKAGE_READERS,
    PACKAGE_SKILL_PATH,
    [
        FileKind::ClaudeSkill,
        FileKind::AgentSkill,
        FileKind::AgentSkill,
        FileKind::AgentSkill,
    ],
);
pub(super) static PACKAGE_HOOKS: [Entry; 15] =
    shared_layout(&PACKAGE_READERS, "**/*.json", [FileKind::HookConfig; 4]);

pub(super) const fn reader_subsets<const N: usize, const COUNT: usize>(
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

pub(super) const fn shared_layout<const N: usize, const COUNT: usize>(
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
pub(super) fn shared_entry(entries: &'static [Entry], readers: &[bool]) -> Option<&'static Entry> {
    let host_mask = readers
        .iter()
        .enumerate()
        .fold(0, |mask, (bit, &reads)| mask | (usize::from(reads) << bit));
    entries.get(host_mask.checked_sub(1)?)
}

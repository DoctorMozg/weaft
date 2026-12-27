//! The rule registry: one `declare_rules!` table, so typed handles and the list share rows.

use super::{Category, Owner, Rule, Status};

/// Emits typed handles and their table from the same rows.
macro_rules! declare_rules {
    (@embedded) => { false };
    (@embedded embedded) => { true };
    (
        $table:ident;
        $($code:ident, $name:literal, $category:ident, $owner:ident, $status:expr,
            $configurable:literal, $escalates:literal $(, $scope:ident)?;)+
    ) => {
        $(
            #[doc = $name]
            pub static $code: Rule = Rule {
                code: stringify!($code),
                name: $name,
                category: Category::$category,
                owner: Owner::$owner,
                status: $status,
                configurable: $configurable,
                escalates: $escalates,
                embedded: declare_rules!(@embedded $($scope)?),
            };
        )+

        /// Returns the rules in declaration order.
        pub fn $table() -> &'static [&'static Rule] {
            static RULES: &[&Rule] = &[$(&$code),+];
            RULES
        }
    };
}

declare_rules! {
    all;
    WLB001, "token-budget", Budget, Weaft, Status::Live, true, true;
    WLB002, "token-budget-near", Budget, Weaft, Status::Live, true, false;
    WLB003, "hard-bytes", Budget, Weaft, Status::Live, false, false;
    WLB004, "codex-chain-size", Budget, WeaftLint, Status::Live, true, true;
    WLB005, "host-token-budget", Budget, WeaftLint, Status::Live, true, true;
    WLC001, "dropped", Capability, Weaft, Status::Live, true, false;
    WLC002, "empty-intersection", Capability, Weaft, Status::Live, true, false;
    WLC003, "field-not-represented", Capability, Weaft, Status::Live, true, false;
    WLC004, "field-partly-represented", Capability, Weaft, Status::Live, true, false;
    WLC005, "field-unknown", Capability, Weaft, Status::Live, true, false;
    WLC006, "ask-user-unsupported", Capability, Weaft, Status::Live, true, false;
    WLC007, "ask-user-in-subagent", Capability, Weaft, Status::Live, true, false;
    WLC008, "key-ignored-by-host", Capability, WeaftLint, Status::Live, true, true, embedded;
    WLC009, "key-rejected-by-host", Capability, WeaftLint, Status::Live, true, true, embedded;
    WLC010, "plugin-agent-key-ignored", Capability, WeaftLint, Status::Live, true, false, embedded;
    WLC011, "deprecated-host-key", Capability, WeaftLint, Status::Live, true, false, embedded;
    WLC012, "unknown-or-stripped-tool", Capability, WeaftLint, Status::Live, true, false, embedded;
    WLC013, "ungranted-tool-reference", Capability, WeaftLint, Status::Live, true, false, embedded;
    WLC014, "unscoped-bash-grant", Capability, WeaftLint, Status::Live, true, false, embedded;
    WLC015, "companion-skipped", Capability, Weaft, Status::Live, true, false;
    WLC016, "conditional-override", Capability, Weaft, Status::Live, false, false;
    WLC017, "model-value-unmapped", Capability, Weaft, Status::Live, true, false;
    WLC018, "antigravity-restriction", Capability, Weaft, Status::Live, false, false;
    WLC019, "guard-not-enforced", Capability, Weaft, Status::Live, true, false;
    WLS001, "required-field", Schema, Weaft, Status::Live, false, false;
    WLS002, "invalid-name", Schema, Weaft, Status::Live, false, false;
    WLS003, "missing-skill-md", Schema, Weaft, Status::Live, false, false;
    WLS004, "yaml-parse", Schema, WeaftLint, Status::Live, true, true;
    WLS005, "codex-config-invalid", Schema, WeaftLint, Status::Live, true, true;
    WLS006, "required-frontmatter", Schema, WeaftLint, Status::Live, true, true;
    WLS007, "agent-name-format", Schema, WeaftLint, Status::Live, true, true, embedded;
    WLS008, "invalid-enum-value", Schema, WeaftLint, Status::Live, true, true, embedded;
    WLS009, "description-listing-cap", Schema, WeaftLint, Status::Live, true, true, embedded;
    WLS010, "duplicate-yaml-key", Schema, WeaftLint, Status::Live, true, false, embedded;
    WLS011, "invalid-field-type", Schema, WeaftLint, Status::Live, true, false, embedded;
    WLS012, "agent-name-filename-mismatch", Schema, WeaftLint, Status::Live, true, false, embedded;
    WLS014, "unclosed-code-fence", Schema, WeaftLint, Status::Live, true, false, embedded;
    WLS015, "main-agent-type", Schema, Weaft, Status::Live, false, false;
    WLX001, "duplicate-name", Conflict, Weaft, Status::Live, false, false;
    WLX002, "duplicate-skill", Conflict, Weaft, Status::Live, false, true;
    WLX003, "same-name-subagent", Conflict, WeaftLint, Status::Live, true, true;
    WLX004, "instruction-shadowed", Conflict, WeaftLint, Status::Live, true, true;
    WLX005, "codex-doc-unreadable", Conflict, WeaftLint, Status::Live, true, true;
    WLX006, "broken-artifact-path", Conflict, WeaftLint, Status::Live, true, false, embedded;
    WLX007, "unknown-dispatched-agent", Conflict, WeaftLint, Status::Live, true, false, embedded;
    WLX008, "same-name-claude-command", Conflict, WeaftLint, Status::Live, true, false, embedded;
    WLT001, "render", Template, Weaft, Status::Live, false, false;
    WLT002, "unused-parameter", Template, Weaft, Status::Live, true, false;
    WLT003, "empty-render", Template, Weaft, Status::Live, true, false;
    WLT004, "dynamic-include", Template, Weaft, Status::Live, true, false;
    WLT005, "conditional-include", Template, Weaft, Status::Live, true, false;
    WLT006, "operation-fallback", Template, Weaft, Status::Live, true, false;
    WLT007, "prefer-portable-operation", Template, Weaft, Status::Live, true, false;
    WLF001, "lint-config", Config, Weaft, Status::Live, false, false;
    WLF002, "invalid-target-id", Config, Weaft, Status::Live, false, false;
    WLF003, "config-notice", Config, WeaftLint, Status::Live, false, false;
    WLF004, "lint-config-notice", Config, Weaft, Status::Live, false, false;
    WLP001, "outside-package", Plugin, Weaft, Status::Live, true, false;
    WLP002, "clash", Plugin, Weaft, Status::Live, false, false;
    WLP003, "bare-reference", Plugin, Weaft, Status::Live, true, false;
    WLP004, "opencode-pending", Plugin, Weaft, Status::Live, true, false;
    WLP005, "manifest-field", Plugin, Weaft, Status::Live, false, false;
    WLP006, "manifest-value", Plugin, Weaft, Status::Live, false, false;
    WLP007, "marketplace", Plugin, Weaft, Status::Live, false, false;
    WLP008, "shape-changed", Plugin, Weaft, Status::Live, true, false;
    WLP009, "skipped-dir", Plugin, Weaft, Status::Live, true, false;
    WLP010, "unused-identity", Plugin, Weaft, Status::Live, true, false;
    WLP011, "missing-plugins-dir", Plugin, Weaft, Status::Live, true, false;
    WLP012, "target-skipped", Plugin, Weaft, Status::Live, true, false;
    WLP013, "index-skipped", Plugin, Weaft, Status::Live, true, false;
    WLP014, "inline-assets", Plugin, Weaft, Status::Live, true, false;
    WLP015, "duplicate", Plugin, Weaft, Status::Live, false, false;
    WLP016, "undeclared-plugin-dependency", Plugin, WeaftLint, Status::Live, true, false, embedded;
    WLP017, "plugin-symlink", Plugin, WeaftLint, Status::Live, true, false, embedded;
    WLP018, "version-drift", Plugin, WeaftLint, Status::Live, true, false, embedded;
    WLP019, "malformed-variant-name", Plugin, Weaft, Status::Live, false, false;
    WLP020, "missing-variant-fallback", Plugin, Weaft, Status::Live, true, false;
    WLP021, "plugin-entry-skipped", Plugin, Weaft, Status::Live, true, false;
    WLP022, "plugin-files-skipped", Plugin, Weaft, Status::Live, true, false;
    WLP023, "manifest-metadata-skipped", Plugin, Weaft, Status::Live, true, false;
    WLA001, "portable-unknown-key", AgentSkills, WeaftLint, Status::Live, true, true, embedded;
    WLA002, "portable-required", AgentSkills, WeaftLint, Status::Live, true, true, embedded;
    WLA003, "portable-name-format", AgentSkills, WeaftLint, Status::Live, true, true, embedded;
    WLA004, "portable-name-dir-mismatch", AgentSkills, WeaftLint, Status::Live, true, true, embedded;
    WLA005, "portable-description-length", AgentSkills, WeaftLint, Status::Live, true, true, embedded;
    WLA006, "portable-compatibility-length", AgentSkills, WeaftLint, Status::Live, true, true, embedded;
    WLA007, "portable-yaml-parse", AgentSkills, WeaftLint, Status::Live, true, true, embedded;
    WLM001, "prompt-frontmatter-parse", Prompt, WeaftLint, Status::Live, true, true;
    WLM002, "prompt-size", Prompt, WeaftLint, Status::Live, true, true;
    WLH001, "hook-schema-invalid", Hooks, WeaftLint, Status::Live, true, false, embedded;
    WLH002, "hook-script-missing-or-not-exec", Hooks, WeaftLint, Status::Live, true, false, embedded;
    WLH003, "hook-computed-or-inline-command", Hooks, WeaftLint, Status::Live, true, false, embedded;
    WLH004, "hook-shell-safety", Hooks, WeaftLint, Status::Live, true, false, embedded;
    WLH005, "hook-route", Hooks, Weaft, Status::Live, false, false;
    WLH006, "hook-translation-failed", Hooks, Weaft, Status::Live, false, false;
    WLH007, "hook-empty", Hooks, Weaft, Status::Live, true, false;
    WLH008, "hook-output-unsafe", Hooks, Weaft, Status::Live, false, false;
    WLG001, "all-caps-emphasis", Guidelines, WeaftLint, Status::Live, true, false, embedded;
    WLG002, "explicit-agent-contract", Guidelines, WeaftLint, Status::Live, true, false, embedded;
    WLG003, "description-hygiene", Guidelines, WeaftLint, Status::Live, true, false, embedded;
    WLG004, "ask-header-length", Guidelines, WeaftLint, Status::Live, true, false, embedded;
    WLG005, "skill-file-structure", Guidelines, WeaftLint, Status::Live, true, false, embedded;
    WLG006, "guideline-number-citation", Guidelines, WeaftLint, Status::Live, true, false, embedded;
    WLG007, "skill-description-xml", Guidelines, WeaftLint, Status::Live, true, false, embedded;
}

/// Looks up an exact ID, including retired IDs and redirects.
pub fn by_code(code: &str) -> Option<&'static Rule> {
    find_rule(all(), code)
}

/// Looks up a code within the caller's table.
pub(super) fn find_rule(table: &[&'static Rule], code: &str) -> Option<&'static Rule> {
    table.iter().copied().find(|rule| rule.code() == code)
}

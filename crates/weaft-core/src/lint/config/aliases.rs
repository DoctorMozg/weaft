//! Lint rule aliases accepted in the manifest.

use weaft_hosts::rules::Alias;

pub(super) const EMPTY_RENDER_ALIAS: &str = "empty_render";

/// Compiler aliases, including legacy names accepted until 1.0.
pub(super) const ALIASES: &[Alias] = &[
    Alias {
        name: "dropped",
        codes: &["WLC001"],
    },
    Alias {
        name: "empty_intersection",
        codes: &["WLC002"],
    },
    Alias {
        name: "ask_user_in_subagent",
        codes: &["WLC007"],
    },
    Alias {
        name: "ask_user_unsupported",
        codes: &["WLC006"],
    },
    Alias {
        name: "token_budget",
        codes: &["WLB001", "WLB002"],
    },
    Alias {
        name: "unused_parameter",
        codes: &["WLT002"],
    },
    Alias {
        name: "field_not_represented",
        codes: &["WLC003"],
    },
    Alias {
        name: "field_partly_represented",
        codes: &["WLC004"],
    },
    Alias {
        name: "field_unknown",
        codes: &["WLC005"],
    },
    Alias {
        name: EMPTY_RENDER_ALIAS,
        codes: &["WLT003"],
    },
    Alias {
        name: "render",
        codes: &["WLT001"],
    },
    Alias {
        name: "required",
        codes: &["WLS001"],
    },
    Alias {
        name: "duplicate_name",
        codes: &["WLX001"],
    },
    Alias {
        name: "invalid_name",
        codes: &["WLS002"],
    },
    Alias {
        name: "duplicate_skill",
        codes: &["WLX002"],
    },
    Alias {
        name: "missing_skill_md",
        codes: &["WLS003"],
    },
    Alias {
        name: "invalid_target_id",
        codes: &["WLF002"],
    },
    Alias {
        name: "config",
        codes: &["WLF001"],
    },
];

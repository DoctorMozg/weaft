//! `weaft targets` — print the host capability matrix.
//!
//! Three views: the host-wide feature table, the per-kind disposition matrix and the plugin-scope
//! placement matrix; `--operations` adds the portable operation tables. A disposition cell shows
//! `native`, `fold→<kind>` or `drop`, tagged `·tok` or `·byte` when it carries a budget. The
//! honesty footer (budgets are heuristics, token counts approximate) must stay verbatim
//! (C-BUDGET-HONESTY).

use crate::console::{out, outln};
use std::process::ExitCode;
use weaft_hosts::budget::BudgetUnit;
use weaft_hosts::capability::{
    self, AgentLayout, AskUserSupport, Disposition, KindCapabilities, PluginDisposition,
};
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::operations;

#[derive(clap::Args)]
pub struct Args {
    /// Include portable operation support by host and calling context.
    #[arg(long)]
    operations: bool,
}

pub fn run(args: &Args) -> miette::Result<ExitCode> {
    print_host_features();
    outln!();
    print_kind_dispositions();
    outln!();
    print_plugin_dispositions();
    outln!(
        "\nbudgets are weaft heuristics; token counts use approximate tokenizers (·tok = token \
         budget, ·byte = hard byte limit)."
    );
    outln!(
        "Pi shows its base profile. Set targets.pi.subagents: {} in weaft.yaml to enable Pi subagents.",
        capability::PI_SUBAGENTS_VERSION
    );
    if args.operations {
        outln!("\nportable operations (static host profiles; live tool access may vary)");
        print_operations(false);
        outln!();
        print_operations(true);
    }
    Ok(ExitCode::SUCCESS)
}

fn print_operations(in_agent: bool) {
    let context = if in_agent {
        "subagent context"
    } else {
        "top-level context"
    };
    outln!("{context}:");
    out!("{:<19}", "OPERATION");
    for host in capability::all() {
        out!(" {:<13}", host.id);
    }
    outln!();
    for operation in operations::OPERATIONS {
        out!("{operation:<19}");
        for host in capability::all() {
            let support = operations::support(host, operation, in_agent)
                .expect("listed operation must have a support status");
            out!(" {:<13}", support.as_str());
        }
        outln!();
    }
}

/// The host-wide feature table: one row per host with the cross-kind capability flags.
fn print_host_features() {
    outln!(
        "{}",
        feature_row([
            "ID",
            "NAME",
            "SUBAGENTS",
            "ASSETS",
            "TOOLS",
            "ASK",
            "BUDGET"
        ])
    );
    for host in capability::all() {
        let subagents = match (host.agent_layout, host.subagent_tool) {
            (AgentLayout::None, _) => "no".to_string(),
            (_, Some(tool)) => format!("yes ({tool})"),
            (_, None) => "yes".to_string(),
        };
        let budget = host
            .max_skill_tokens
            .map_or_else(|| "—".to_string(), |b| b.to_string());
        let ask = match host.ask_user_support {
            AskUserSupport::Structured => "structured",
            AskUserSupport::NonBlocking => "non-blocking",
            AskUserSupport::None => "no",
        };
        outln!(
            "{}",
            feature_row([
                host.id,
                host.display_name,
                &subagents,
                yn(host.supports_assets),
                yn(host.supports_tool_allowlist),
                ask,
                &budget,
            ])
        );
    }
}

/// The per-kind disposition matrix: rows are artifact kinds, columns are hosts, each cell is
/// the host's disposition for that kind (`native` / `fold→<kind>` / `drop`), budget-unit tagged.
fn print_kind_dispositions() {
    outln!("per-kind disposition (native / fold→<kind> / drop):");
    out!("{:<12}", "KIND");
    for host in capability::all() {
        out!(" {:<13}", host.id);
    }
    outln!();
    for kind in ArtifactKind::all() {
        out!("{:<12}", kind.serde_name());
        for host in capability::all() {
            out!(" {:<13}", disposition_cell(host.kinds.get(*kind)));
        }
        outln!();
    }
}

/// Render one `(host, kind)` cell as a compact disposition token, tagged with the budget unit
/// when the cell carries a budget (so the budget axis is visible per kind, C-BUDGET-HONESTY).
fn disposition_cell(cell: &KindCapabilities) -> String {
    let disposition = match cell.disposition {
        Disposition::Native => "native".to_string(),
        Disposition::Fold { into } => format!("fold→{}", into.serde_name()),
        Disposition::Drop => "drop".to_string(),
    };
    match cell.budget.map(|b| b.unit) {
        Some(BudgetUnit::Tokens(_)) => format!("{disposition}·tok"),
        Some(BudgetUnit::Bytes) => format!("{disposition}·byte"),
        None => disposition,
    }
}

fn print_plugin_dispositions() {
    outln!(
        "plugin-scope disposition (package / opt-in / fold→reference-file / project / inline / pending / drop):"
    );
    out!("{:<12}", "KIND");
    for host in capability::all() {
        out!(" {:<13}", host.id);
    }
    outln!();
    for kind in ArtifactKind::all() {
        out!("{:<12}", kind.serde_name());
        for host in capability::all() {
            out!(" {:<13}", plugin_disposition_cell(host.kinds.get(*kind)));
        }
        outln!();
    }
}

fn plugin_disposition_cell(cell: &KindCapabilities) -> String {
    if cell.plugin.pending {
        return "pending".to_string();
    }
    match cell.plugin.disposition {
        PluginDisposition::Native => "package".to_string(),
        PluginDisposition::NativeOptIn => "opt-in".to_string(),
        PluginDisposition::Fold { into } => format!("fold→{}", into.serde_name()),
        PluginDisposition::ReferenceFile => "fold→reference-file".to_string(),
        PluginDisposition::Inline => "inline".to_string(),
        PluginDisposition::Project => "project".to_string(),
        PluginDisposition::Drop => "drop".to_string(),
    }
}

fn feature_row(cols: [&str; 7]) -> String {
    let [id, name, sub, assets, tools, ask, budget] = cols;
    format!("{id:<12} {name:<20} {sub:<11} {assets:<8} {tools:<8} {ask:<13} {budget}")
}

fn yn(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

#[cfg(test)]
#[path = "targets_tests.rs"]
mod tests;

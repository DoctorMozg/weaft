//! Per-plugin fences inside merged files (`AGENTS.md`, `CLAUDE.md`).
//!
//! A merged file in a collection keeps its untagged (project-level) sections first, joined as
//! always, then one fenced group per plugin, sorted by name:
//!
//! ```text
//! <!-- weaft:plugin alpha -->
//! # Plugin: alpha
//!
//! ...alpha's sections...
//! <!-- weaft:end plugin -->
//! ```

use std::collections::BTreeMap;

/// Join a merged file's sections. All-untagged input joins with `"\n"`, byte-identical to the
/// flat merge; tagged sections group into per-plugin fences after the untagged text.
pub(crate) fn join_sections(sections: Vec<(Option<String>, String)>) -> String {
    let mut untagged = Vec::new();
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (plugin, text) in sections {
        match plugin {
            Some(plugin) => groups.entry(plugin).or_default().push(text),
            None => untagged.push(text),
        }
    }

    let mut out = untagged.join("\n");
    if groups.is_empty() {
        return out;
    }
    if !untagged.is_empty() {
        out.push('\n');
    }
    let fenced: Vec<String> = groups
        .into_iter()
        .map(|(plugin, texts)| fence(&plugin, &texts.join("\n")))
        .collect();
    out.push_str(&fenced.join("\n"));
    out
}

/// One plugin's fenced group; adds a newline before the end marker when `group` lacks one.
fn fence(plugin: &str, group: &str) -> String {
    let nl = if group.ends_with('\n') { "" } else { "\n" };
    format!(
        "<!-- weaft:plugin {plugin} -->\n# Plugin: {plugin}\n\n{group}{nl}<!-- weaft:end plugin -->\n"
    )
}

#[cfg(test)]
#[path = "fence_tests.rs"]
mod tests;

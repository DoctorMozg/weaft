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
mod tests {
    use super::join_sections;

    fn tagged(plugin: &str, text: &str) -> (Option<String>, String) {
        (Some(plugin.to_owned()), text.to_owned())
    }

    #[test]
    fn fence_join_golden() {
        let joined = join_sections(vec![
            tagged("beta", "## B rule\n"),
            tagged("alpha", "# A heading\ntext\n"),
            tagged("alpha", "second\n"),
        ]);
        assert_eq!(
            joined,
            "<!-- weaft:plugin alpha -->\n# Plugin: alpha\n\n# A heading\ntext\n\nsecond\n\
             <!-- weaft:end plugin -->\n\n<!-- weaft:plugin beta -->\n# Plugin: beta\n\n\
             ## B rule\n<!-- weaft:end plugin -->\n"
        );
    }

    #[test]
    fn fence_adds_newline_when_missing() {
        assert_eq!(
            join_sections(vec![tagged("a", "x")]),
            "<!-- weaft:plugin a -->\n# Plugin: a\n\nx\n<!-- weaft:end plugin -->\n"
        );
    }

    #[test]
    fn untagged_join_unchanged() {
        let sections = ["first\n", "second", "third\n"];
        let joined = join_sections(sections.iter().map(|s| (None, (*s).to_owned())).collect());
        assert_eq!(joined, sections.join("\n"));
    }

    #[test]
    fn untagged_text_precedes_the_first_group() {
        assert_eq!(
            join_sections(vec![tagged("a", "x\n"), (None, "top\n".to_owned())]),
            "top\n\n<!-- weaft:plugin a -->\n# Plugin: a\n\nx\n<!-- weaft:end plugin -->\n"
        );
    }
}

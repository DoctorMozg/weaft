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

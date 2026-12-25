//! Repeated frontmatter keys inside lists and under non-string keys.

#![allow(clippy::unwrap_used)]

#[expect(
    dead_code,
    reason = "this suite only uses a subset of the shared fixture"
)]
mod common;
mod pin;

use pin::{repo, scan};

const SKILL: &str = "plugins/inspect/skills/s/SKILL.md";

/// `(case, extra frontmatter after the description line, line, column, key path)`
const ROWS: &[(&str, &str, usize, usize, &str)] = &[
    (
        "mapping inside a list item",
        "metadata:\n  items:\n    - a: 1\n      a: 2\n",
        7,
        7,
        "metadata.items[0].a",
    ),
    (
        "mapping inside a nested list",
        "items:\n  - - x: 1\n      x: 2\n",
        6,
        7,
        "items[0][0].x",
    ),
    (
        "boolean key",
        "metadata:\n  true: 1\n  true: 2\n",
        6,
        3,
        "metadata.true",
    ),
    (
        "integer key",
        "metadata:\n  5: x\n  5: y\n",
        6,
        3,
        "metadata.5",
    ),
    (
        "float key",
        "metadata:\n  1.5: a\n  1.5: b\n",
        6,
        3,
        "metadata.1.5",
    ),
    (
        "null key",
        "metadata:\n  null: a\n  null: b\n",
        6,
        3,
        "metadata.null",
    ),
    (
        "tilde null key",
        "metadata:\n  ~: a\n  ~: b\n",
        6,
        3,
        "metadata.null",
    ),
    (
        "sequence key",
        "metadata:\n  ? [a, b]\n  : 1\n  ? [a, b]\n  : 2\n",
        7,
        5,
        "metadata.[complex key]",
    ),
    (
        "boolean key in a flow mapping",
        "metadata: {true: 1, true: 2}\n",
        4,
        21,
        "metadata.true",
    ),
    (
        "integer key in a flow mapping",
        "metadata: {5: 1, 5: 2}\n",
        4,
        18,
        "metadata.5",
    ),
    (
        "string key",
        "metadata:\n  a: 1\n  a: 2\n",
        6,
        3,
        "metadata.a",
    ),
];

fn finding(line: usize, column: usize, key: &str) -> String {
    format!("WLS010 warning claude-code {SKILL}:{line}:{column}: YAML mapping repeats key `{key}`")
}

#[test]
fn each_repeated_key_is_located_at_its_second_occurrence() {
    for (case, extra, line, column, key) in ROWS {
        let tree = repo();
        tree.file(
            "plugins/inspect/.claude-plugin/plugin.json",
            r#"{"name": "inspect"}"#,
        );
        tree.file(
            SKILL,
            format!("---\nname: s\ndescription: Does it.\n{extra}---\nBody.\n"),
        );
        let (code, lines) = scan(&tree, &[]);
        assert_eq!(
            (code, lines),
            (0, vec![finding(*line, *column, key)]),
            "{case}"
        );
    }
}

#[test]
fn every_repeat_in_separate_list_items_is_reported() {
    let tree = repo();
    tree.file(
        "plugins/inspect/.claude-plugin/plugin.json",
        r#"{"name": "inspect"}"#,
    );
    tree.file(
        SKILL,
        "---\nname: s\ndescription: Does it.\nitems:\n  - k: 1\n    k: 2\n  - j: 1\n    j: 2\n---\nBody.\n",
    );
    let expected = vec![
        "WLS010 warning claude-code plugins/inspect/skills/s/SKILL.md:6:5: YAML mapping repeats key `items[0].k`".to_owned(),
        "WLS010 warning claude-code plugins/inspect/skills/s/SKILL.md:8:5: YAML mapping repeats key `items[1].j`".to_owned(),
    ];
    assert_eq!(scan(&tree, &[]), (0, expected));
}

use crate::diag::WeftError;
use crate::ir::TemplateImport;
use crate::template_imports::check;
use std::path::Path;

/// Static rules must fail before any file is touched, so this root never exists.
const NO_ROOT: &str = "/nonexistent/weaft-template-imports-root";

fn entry(from: &str, names: &[&str]) -> TemplateImport {
    TemplateImport {
        from: from.to_owned(),
        names: names.iter().map(ToString::to_string).collect(),
    }
}

fn rejected(imports: &[TemplateImport]) -> (usize, String) {
    match check(Path::new(NO_ROOT), imports) {
        Err(WeftError::TemplateImport { entry, message }) => (entry, message),
        other => panic!("expected a template_imports error for {imports:?}, got {other:?}"),
    }
}

#[test]
fn rejects_malformed_entries() {
    assert_eq!(
        rejected(&[entry("fragments/a.j2", &[])]),
        (0, "`names` is empty for `fragments/a.j2`".to_owned())
    );
    for name in ["a-b", "1x", "é", ""] {
        assert_eq!(
            rejected(&[entry("fragments/a.j2", &[name])]),
            (0, format!("invalid name `{name}`")),
            "{name:?}"
        );
    }
}

const RESERVED_IMPORTS: &[&str] = &["ask", "dispatch"];
const CONTEXT_NAMES: &[&str] = &["skill", "agent", "project", "host", "params", "plugin"];
const RESERVED_WORDS: &[&str] = &[
    "caller", "loop", "self", "super", "varargs", "kwargs", "true", "false", "none", "True",
    "False", "None", "in", "not", "and", "or", "is", "if", "else",
];
const COMPILER_GLOBALS: &[&str] = &[
    "debug",
    "dict",
    "namespace",
    "range",
    "host_is",
    "weaft_codex_dispatch",
];

#[test]
fn name_rule_precedence() {
    let mut cases = vec![("_x".to_owned(), "private name `_x`".to_owned())];
    for (names, label) in [
        (RESERVED_IMPORTS, "reserved import"),
        (CONTEXT_NAMES, "context name"),
        (RESERVED_WORDS, "reserved word"),
        (COMPILER_GLOBALS, "compiler global"),
    ] {
        cases.extend(
            names
                .iter()
                .map(|name| (name.to_string(), format!("{label} `{name}`"))),
        );
    }
    // Every MiniJinja default global is reserved, not only the ones the plan lists.
    for (name, _) in minijinja::Environment::new().globals() {
        if !COMPILER_GLOBALS.contains(&name) {
            cases.push((name.to_owned(), format!("compiler global `{name}`")));
        }
    }
    // The fragments entry shows the ops allowlist is not what rejects these names.
    for from in ["weaft/ops.j2", "fragments/a.j2"] {
        for (name, message) in &cases {
            assert_eq!(
                rejected(&[entry(from, &[name])]),
                (0, message.clone()),
                "{name} from {from}"
            );
        }
    }
}

#[test]
fn ops_names_limited_to_public_allowlist() {
    assert_eq!(
        rejected(&[entry("weaft/ops.j2", &["_approval"])]).1,
        "private name `_approval`"
    );
    assert_eq!(
        rejected(&[entry("weaft/ops.j2", &["ask"])]).1,
        "reserved import `ask`"
    );
    assert_eq!(
        rejected(&[entry("weaft/ops.j2", &["nonexistent"])]).1,
        "`nonexistent` is not a public operation of `weaft/ops.j2`"
    );
    check(Path::new(NO_ROOT), &[entry("weaft/ops.j2", &["confirm"])])
        .expect("a public operation needs no file access");
}

#[test]
fn rejects_duplicates() {
    assert_eq!(
        rejected(&[entry("weaft/ops.j2", &["confirm", "confirm"])]),
        (
            0,
            "duplicate name `confirm` (first declared in entry 0)".to_owned()
        )
    );
    assert_eq!(
        rejected(&[
            entry("weaft/ops.j2", &["confirm"]),
            entry("fragments/a.j2", &["confirm"]),
        ]),
        (
            1,
            "duplicate name `confirm` (first declared in entry 0)".to_owned()
        )
    );
    assert_eq!(
        rejected(&[
            entry("fragments/a.j2", &["x"]),
            entry("fragments/a.j2", &["y"]),
        ]),
        (
            1,
            "duplicate `from` `fragments/a.j2` (first declared in entry 0)".to_owned()
        )
    );
}

#[test]
fn rejects_bad_from_before_io() {
    for from in [
        "fragments/../x.j2",
        "/abs.j2",
        r"fragments\x.j2",
        "phases/x.md",
        "fragments//x.j2",
        "fragments/a\"b.j2",
        "fragments/{x}.j2",
        "fragments/./x.j2",
        "",
        "weaft/other.j2",
        "fragments/a b.j2",
        "fragments/a%b.j2",
        "fragments/a#b.j2",
        "fragments/é.j2",
    ] {
        let (index, message) = rejected(&[entry(from, &["x"])]);
        assert_eq!(index, 0, "{from}");
        assert_eq!(message, format!("invalid `from` `{from}`"));
    }
    for from in [
        "fragments/a##codex.j2",
        "fragments/a##b/../c.j2",
        "weaft/ops.j2##x",
    ] {
        assert_eq!(
            rejected(&[entry(from, &["x"])]),
            (0, format!("raw variant: {from}"))
        );
    }
}

#[test]
fn static_rules_precede_file_checks() {
    assert_eq!(
        rejected(&[
            entry("fragments/missing.j2", &["a"]),
            entry("fragments/other.j2", &["_x"]),
        ]),
        (1, "private name `_x`".to_owned())
    );
}

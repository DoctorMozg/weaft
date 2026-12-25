//! Tests of the scanner and of the layer check on sample tables.

use crate::scanner::{CRATE_ROOT, PARENT, inline_modules, violations};
use crate::tables::Layers;

#[test]
fn inline_modules_are_told_from_declarations() {
    for (text, expected) in [
        ("mod a;\npub(crate) mod b;", vec![]),
        ("pub(super) mod a { fn f() {} }", vec!["a"]),
        ("mod /* c */ a // d\n{\n}", vec!["a"]),
        ("fn modulo() {} struct Amod {}", vec![]),
        ("mod r#hidden {} mod café {}", vec!["hidden", "café"]),
        ("mod cafe\u{301} {}", vec!["cafe\u{301}"]),
        ("mod\u{2028}apart {}", vec!["apart"]),
        ("mod\u{200E}apart\u{200F}{}", vec!["apart"]),
        ("mod\u{200F}apart {}", vec!["apart"]),
        ("accepts! { r#mod fake {} }", vec![]),
        ("// mod a {}\n/* mod b {} */ \"mod c {}\"", vec![]),
        (
            r##"r#"" mod a {}"# b"\" mod b {}" br"\" mod c {}"##,
            vec!["c"],
        ),
        (
            r#"fn f<'a>(c: char) { c == '"' } mod a {} '\'' "mod b {}""#,
            vec!["a"],
        ),
    ] {
        assert_eq!(inline_modules(text), expected, "{text}");
    }
}

const SAMPLE: Layers = &[("low", &[]), ("mid", &["low"]), ("high", &["low", "mid"])];

fn sample_violations(module: &str, text: &str) -> Vec<String> {
    let module: Vec<String> = module.split("::").map(String::from).collect();
    violations(&module, text, &[], SAMPLE)
}

#[test]
fn the_check_accepts_lower_and_own_modules() {
    for (case, module, text) in [
        ("lower layer", "mid", "use crate::low::A;"),
        ("own module", "mid::child", "use super::B;"),
        ("own child", "mid", "use self::child::C;"),
        (
            "own parent under an alias",
            "mid::child",
            "use super as mid;",
        ),
        ("longer word", "mid", "use my_crate::high::A;"),
        ("trailing comma", "mid", "use crate::{low::A,};"),
        ("cast of self", "mid", "fn f(self) -> u8 { self as u8 }"),
        ("visibility", "mid", "pub(crate) fn f() {}"),
        ("comment", "mid", "/// See [`crate::high::A`].\nfn f() {}"),
        ("string", "mid", "const S: &str = \"crate::high::A\";"),
        ("direction mark", "mid", "// note\u{200E}crate::high::A"),
    ] {
        assert_eq!(sample_violations(module, text), [""; 0], "{case}");
    }
}

#[test]
fn the_check_sees_every_way_to_name_a_higher_module() {
    let lines = "use crate::{\n    low::{\n        A,\n        B,\n    },\n    high::C,\n};";
    for (case, module, text, named) in [
        ("direct", "mid", "use crate::high::A;", "high"),
        ("inline path", "mid", "fn f(_: &crate::high::A) {}", "high"),
        ("top-level super", "mid", "use super::high::A;", "high"),
        (
            "super chain",
            "mid::child",
            "use super::super::high::A;",
            "high",
        ),
        (
            "nested group",
            "mid",
            "use crate::{low::{A}, high::B};",
            "high",
        ),
        ("group over several lines", "mid", lines, "high"),
        ("glob", "mid", "use crate::*;", "*"),
        ("root facade", "mid", "use crate::Facade;", "Facade"),
        ("aliased crate", "mid", "use crate as root;", CRATE_ROOT),
        ("aliased parent", "mid", "use super as root;", CRATE_ROOT),
        (
            "alias in a group",
            "mid",
            "use crate::{self as root};",
            CRATE_ROOT,
        ),
        (
            "extern crate alias",
            "mid",
            "extern crate self as root;",
            CRATE_ROOT,
        ),
    ] {
        let expected = [format!("{module} names {named}")];
        assert_eq!(sample_violations(module, text), expected, "{case}");
    }
}

#[test]
fn comments_do_not_hide_a_higher_module() {
    for (case, text, named) in [
        (
            "comment before an alias",
            "use crate /* c */ as root;",
            CRATE_ROOT,
        ),
        (
            "nested comment before an alias",
            "use crate /* a /* b */ c */ as root;",
            CRATE_ROOT,
        ),
        (
            "braces in a group's comment",
            "use crate::{low::A, /* } */ high::B};",
            "high",
        ),
        (
            "comments inside a path",
            "use crate // c\n    :: /* c */ high::A;",
            "high",
        ),
    ] {
        let expected = [format!("mid names {named}")];
        assert_eq!(sample_violations("mid", text), expected, "{case}");
    }
}

#[test]
fn the_check_rejects_a_module_missing_from_the_table() {
    let expected = ["new: not listed in the layer table"];
    assert_eq!(sample_violations("new", ""), expected);
}

#[test]
fn a_nested_table_checks_names_below_its_parent() {
    for (case, text, named) in [
        ("sibling by super", "use super::high::A;", Some("high")),
        (
            "sibling by crate",
            "use crate::outer::high::A;",
            Some("high"),
        ),
        ("aliased parent", "use super as outer;", Some(PARENT)),
        ("lower sibling", "use super::low::A;", None),
        ("visibility", "pub(in crate::outer) fn f() {}", None),
        (
            "visibility with trivia",
            "pub ( in /* scope */\n crate::outer) fn f() {}",
            None,
        ),
        (
            "import behind a visibility",
            "pub(in crate::outer) use super::high::A;",
            Some("high"),
        ),
        ("outside the parent", "use crate::high::A;", None),
    ] {
        let module = ["outer", "mid"].map(String::from);
        let expected: Vec<String> = named
            .map(|name| format!("outer::mid names {name}"))
            .into_iter()
            .collect();
        assert_eq!(
            violations(&module, text, &["outer"], SAMPLE),
            expected,
            "{case}"
        );
    }
}

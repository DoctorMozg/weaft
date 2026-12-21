use super::{is_callable, prelude, register};
use crate::template_imports::TemplateImport;
use minijinja::value::Value;
use minijinja::{Environment, Error, ErrorKind, UndefinedBehavior, context};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const BASE: &str = "{% macro confirm(q) %}[{{ q }}{% if caller is defined %} -> {{ caller() }}{% endif %}]{% endmacro %}";
const WRAPPER: &str = concat!(
    "{%- from \"base.j2\" import confirm as _base -%}",
    "{%- macro approve_plan() -%}{% if t3 %}T3 {% endif %}",
    "{% if caller is defined %}{{ _base('Approve?', caller=caller) }}",
    "{% else %}{{ _base('Approve?') }}{% endif %}{%- endmacro -%}",
);
const FIRST: &str = "{% macro first() %}FIRST{% endmacro %}";
const SECOND: &str = concat!(
    "{% set seen = first is defined %}{% set seen_m = _weaft_module is defined %}",
    "{% macro second() %}seen={{ seen }} m={{ seen_m }}{% endmacro %}",
);

fn entry(from: &str, names: &[&str]) -> TemplateImport {
    TemplateImport {
        from: from.to_owned(),
        names: names.iter().map(ToString::to_string).collect(),
    }
}

fn env(templates: &[(&str, &str)], imports: &[TemplateImport]) -> Environment<'static> {
    let mut env = Environment::new();
    env.set_undefined_behavior(UndefinedBehavior::Strict);
    env.add_function("myfn", || "F");
    for (name, source) in templates {
        env.add_template_owned((*name).to_owned(), (*source).to_owned())
            .unwrap();
    }
    register(&mut env, imports);
    env
}

fn render(env: &Environment<'_>, imports: &[TemplateImport], body: &str) -> Result<String, Error> {
    env.render_str(
        &format!("{}{body}", prelude(imports)),
        context! { t3 => false },
    )
}

fn invalid(result: Result<String, Error>) -> String {
    let error = result.expect_err("the render must fail");
    assert_eq!(error.kind(), ErrorKind::InvalidOperation, "{error:?}");
    error.detail().unwrap_or_default().to_owned()
}

fn approvals() -> (Environment<'static>, Vec<TemplateImport>) {
    let imports = vec![
        entry("base.j2", &["confirm"]),
        entry("w.j2", &["approve_plan"]),
    ];
    let env = env(
        &[
            ("base.j2", BASE),
            ("w.j2", WRAPPER),
            ("other.j2", "{% macro other() %}o{% endmacro %}"),
            ("part.j2", "{{ confirm('In') }}"),
        ],
        &imports,
    );
    (env, imports)
}

#[test]
fn callable_predicate() {
    let mut env = env(
        &[
            ("src.j2", "{% macro m2() %}{% endmacro %}"),
            ("spoof.j2", "{% set name = \"x\" %}<macro x>"),
            ("blank.j2", "<macro >"),
            (
                "probe.j2",
                concat!(
                    "{% macro m() %}{% endmacro %}",
                    "{% set f = myfn %}",
                    "{% from \"src.j2\" import m2 %}",
                    "{% from \"src.j2\" import m2 as alias %}",
                    "{% set s = \"<macro s>\" %}",
                    "{% set d = {'name': 'd', 'arguments': [], 'caller': false} %}",
                    "{% set ns = namespace(name='ns') %}",
                    "{% set l = [1] %}",
                    "{% set n = 1 %}",
                    "{% import \"spoof.j2\" as fake %}",
                    "{% import \"blank.j2\" as blank %}",
                ),
            ),
        ],
        &[],
    );
    let seen = Arc::new(Mutex::new(BTreeMap::new()));
    let sink = Arc::clone(&seen);
    env.add_function("probe", move |module: Value| {
        let mut seen = sink.lock().unwrap();
        for name in [
            "m", "f", "m2", "alias", "s", "d", "ns", "l", "n", "fake", "blank",
        ] {
            let value = module.get_attr(name).unwrap();
            assert!(!value.is_undefined(), "probe.j2 must export {name}");
            seen.insert(name, is_callable(&value));
        }
        String::new()
    });
    env.render_str("{% import \"probe.j2\" as p %}{{ probe(p) }}", ())
        .unwrap();
    let seen = seen.lock().unwrap();
    let callable: Vec<_> = seen
        .iter()
        .filter(|(_, ok)| **ok)
        .map(|(n, _)| *n)
        .collect();
    assert_eq!(callable, ["alias", "f", "m", "m2"]);
    assert_eq!(seen.len(), 11);
}

#[test]
fn prelude_shape() {
    assert_eq!(prelude(&[]), "");
    let text = prelude(&[entry("a.j2", &["first"]), entry("b.j2", &["second"])]);
    assert!(!text.contains('\n'));
    assert_eq!(
        text,
        concat!(
            "{%- with -%}{%- import \"a.j2\" as _weaft_module -%}",
            "{{- _weaft_import(0, _weaft_module) -}}{%- endwith -%}",
            "{%- with -%}{%- import \"b.j2\" as _weaft_module -%}",
            "{{- _weaft_import(1, _weaft_module) -}}{%- endwith -%}",
            "{%- set first = _weaft_bind(0, \"first\") -%}",
            "{%- set second = _weaft_bind(1, \"second\") -%}",
        )
    );
}

#[test]
fn modules_evaluated_in_isolation_both_orders() {
    for order in [
        [entry("a.j2", &["first"]), entry("b.j2", &["second"])],
        [entry("b.j2", &["second"]), entry("a.j2", &["first"])],
    ] {
        let mut env = env(&[], &order);
        let runs = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&runs);
        env.add_function("tick", move || {
            counter.fetch_add(1, Ordering::Relaxed);
            String::new()
        });
        env.add_template_owned("a.j2", format!("{{{{ tick() }}}}{FIRST}"))
            .unwrap();
        env.add_template_owned("b.j2", format!("{{{{ tick() }}}}{SECOND}"))
            .unwrap();
        assert_eq!(
            render(&env, &order, "{{ second() }} {{ first() }}").unwrap(),
            "seen=False m=False FIRST",
            "{order:?}"
        );
        assert_eq!(runs.load(Ordering::Relaxed), 2, "each module runs once");
    }
}

#[test]
fn bare_call_and_caller_forwarding() {
    let (env, imports) = approvals();
    let body =
        "{{ confirm('Go?') }}|{{ approve_plan() }}|{% call approve_plan() %}merge{% endcall %}";
    let source = format!("{}{body}", prelude(&imports));
    assert_eq!(
        env.render_str(&source, context! { t3 => false }).unwrap(),
        "[Go?]|[Approve?]|[Approve? -> merge]"
    );
    assert_eq!(
        env.render_str(&source, context! { t3 => true }).unwrap(),
        "[Go?]|T3 [Approve?]|T3 [Approve? -> merge]"
    );
}

#[test]
fn explicit_import_takes_precedence() {
    let (env, imports) = approvals();
    let body = "{% from \"base.j2\" import confirm as approve_plan %}{{ approve_plan('X') }}";
    assert_eq!(render(&env, &imports, body).unwrap(), "[X]");
}

#[test]
fn explicit_import_of_missing_name_keeps_prelude_binding() {
    let (env, imports) = approvals();
    let body = "{% from \"other.j2\" import confirm %}{{ confirm('Go?') }}";
    assert_eq!(render(&env, &imports, body).unwrap(), "[Go?]");
}

#[test]
fn no_namespace_leakage() {
    let (env, imports) = approvals();
    let body = "{{ _weaft_module is defined }} {{ _base is defined }}";
    assert_eq!(render(&env, &imports, body).unwrap(), "False False");
}

#[test]
fn nested_include_sees_bindings() {
    let (env, imports) = approvals();
    assert_eq!(
        render(&env, &imports, "{% include \"part.j2\" %}").unwrap(),
        "[In]"
    );
}

#[test]
fn keyword_like_names_bind() {
    let imports = [entry("k.j2", &["import", "recursive", "endfor"])];
    let env = env(
        &[(
            "k.j2",
            "{% set import = myfn %}{% set recursive = myfn %}{% set endfor = myfn %}",
        )],
        &imports,
    );
    assert_eq!(
        render(
            &env,
            &imports,
            "{{ import() }}{{ recursive() }}{{ endfor() }}"
        )
        .unwrap(),
        "FFF"
    );
}

#[test]
fn missing_export_fails_even_when_unused() {
    let imports = [entry("x.j2", &["confirm"])];
    let env = env(&[("x.j2", "{% macro other() %}o{% endmacro %}")], &imports);
    assert_eq!(
        invalid(render(&env, &imports, "Plain")),
        "template_imports[0]: `confirm` is not exported by `x.j2`"
    );
}

#[test]
fn exports_ignore_other_modules() {
    let imports = [entry("a.j2", &["other"]), entry("b.j2", &["helper"])];
    let env = env(
        &[
            (
                "a.j2",
                "{% macro other() %}o{% endmacro %}{% macro helper() %}h{% endmacro %}",
            ),
            ("b.j2", "{% macro unrelated() %}u{% endmacro %}"),
        ],
        &imports,
    );
    assert_eq!(
        invalid(render(&env, &imports, "Plain")),
        "template_imports[1]: `helper` is not exported by `b.j2`"
    );
}

#[test]
fn non_callable_export_fails() {
    for source in [
        "{% set val = \"<macro val>\" %}",
        "{% set val = {'name': 'val', 'arguments': [], 'caller': false} %}",
        "{% set val = namespace(name='val') %}",
        "{% set val = [1, 2] %}",
        "{% import \"spoof.j2\" as val %}",
    ] {
        let imports = [entry("nc.j2", &["val"])];
        let env = env(
            &[
                ("nc.j2", source),
                ("spoof.j2", "{% set name = \"val\" %}<macro val>"),
            ],
            &imports,
        );
        assert_eq!(
            invalid(render(&env, &imports, "Plain")),
            "template_imports[0]: `val` from `nc.j2` is not callable",
            "{source}"
        );
    }
}

#[test]
fn helpers_reject_bad_state() {
    let imports = [entry("a.j2", &["first"])];
    let env = env(&[("a.j2", FIRST)], &imports);
    assert_eq!(
        invalid(env.render_str("{{ _weaft_bind(0, \"x\") }}", ())),
        "template_imports[0]: not imported"
    );
    assert_eq!(
        invalid(env.render_str("{{ _weaft_import(5, none) }}", ())),
        "template_imports[5]: no such entry"
    );
}

#[test]
fn line_number_unchanged() {
    let imports = [entry("a.j2", &["first"])];
    let env = env(&[("a.j2", FIRST)], &imports);
    let body = "a\nb\n{{ nope }}";
    for source in [
        body.to_owned(),
        format!("{}{{# #}}{body}", prelude(&imports)),
    ] {
        let error = env.render_str(&source, ()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::UndefinedError, "{source}");
        assert_eq!(error.line(), Some(3), "{source}");
    }
}

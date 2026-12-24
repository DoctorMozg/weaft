use super::*;

fn called(source: &str) -> Vec<&str> {
    bare_calls(source)
        .into_iter()
        .map(|call| &source[call])
        .collect()
}

#[test]
fn finds_calls_in_every_tag_form() {
    for source in [
        "{{ notify('x') }}",
        "{{- notify ( 'x' ) -}}",
        "{{ notify\n('x') }}",
        "{% if not notify('x') %}{% endif %}",
        "{% call notify('x') %}{% endcall %}",
        "{% call(row) notify('x') %}{% endcall %}",
        "{% set text = notify('x') %}",
        "{% with text = notify('x'), other = 1 %}{% endwith %}",
        "{% for line in notify('x') %}{% endfor %}",
        "{% macro m(text=notify('x')) %}{% endmacro %}",
        "{% include notify('x') %}",
        "{{ [1, notify('x')] | join }}",
    ] {
        assert_eq!(called(source), ["notify"], "{source}");
    }
    assert_eq!(
        called("{{ choose(tool('read'), [model()]) }}"),
        ["choose", "tool", "model"]
    );
}

#[test]
fn ignores_text_and_other_uses_of_a_name() {
    for source in [
        "notify('x')",
        "{{ \"notify('x')\" }}",
        "{{ 'it\\'s notify(1)' }}",
        "{# {{ notify('x') }} #}",
        "{% raw %}{{ notify('x') }}{% endraw %}",
        "{{ item.notify('x') }}",
        "{{ item | notify('x') }}",
        "{% filter notify('x') %}{% endfilter %}",
        "{{ 1 is notify('x') }}",
        "{{ 1 is not notify('x') }}",
        "{{ notify }}{{ notify is defined }}{{ notify | default('x') }}",
        "{{ renotify('x') }}{{ notify_all('x') }}",
    ] {
        assert!(called(source).is_empty(), "{source}");
        assert!(
            matches!(resolve_calls(source), Cow::Borrowed(_)),
            "{source}"
        );
    }
}

#[test]
fn a_file_keeps_its_own_names() {
    for definition in [
        "{% macro notify(x) %}{% endmacro %}",
        "{% macro m(a, notify) %}{% endmacro %}",
        "{% set notify = 1 %}",
        "{% set notify %}text{% endset %}",
        "{% set a, notify = [1, 2] %}",
        "{% with a = f(b=1), notify = 2 %}{% endwith %}",
        "{% for a, notify in rows %}{% endfor %}",
        "{% call(notify) m() %}{% endcall %}",
        "{% from 'x' import notify %}",
        "{% from 'x' import other as notify %}",
        "{% import 'x' as notify %}",
    ] {
        let source = format!("{{{{ notify('x') }}}}{definition}{{{{ tool('read') }}}}");
        assert_eq!(called(&source), ["tool"], "{definition}");
    }
}

#[test]
fn keyword_arguments_are_not_definitions() {
    for source in [
        "{% with a = delegate(model='x') %}{{ model() }}{% endwith %}",
        "{% set a = delegate(model='x') %}{{ model() }}",
    ] {
        assert_eq!(called(source), ["delegate", "model"], "{source}");
    }
}

#[test]
fn rewriting_keeps_text_and_lines() {
    assert_eq!(
        resolve_calls("é {{ notify('é') }}\n{{ tool(\"read\") }} end"),
        "é {{ __weaft_operation(notify, \"notify\")('é') }}\n\
         {{ __weaft_operation(tool, \"tool\")(\"read\") }} end"
    );
}

#[test]
fn project_helpers_and_automatic_macros_are_not_public_operations() {
    let import = |from: &str| {
        [TemplateImport {
            from: from.into(),
            names: vec!["notify".into()],
        }]
    };
    let body = "{{ notify('x') }}";
    assert!(calls_public_operation(body, &[]));
    assert!(calls_public_operation(body, &import(OPS_MODULE)));
    assert!(!calls_public_operation(body, &import("fragments/own.j2")));
    assert!(!calls_public_operation(
        "{{ ask('x') }}{{ dispatch('r') }}",
        &[]
    ));
}

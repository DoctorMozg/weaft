//! Operations called without an import (ADR-0046), through the `weaft` binary.

use std::fs;

use crate::support::template_imports::{Fixture, flat_stderr, stderr, stdout, tree, weaft};

use weaft_core::template_imports::OPS_PUBLIC;

const HEAD: &str = "name: d\nversion: 0.1.0\n";

const FAILS_TODAY: &str = "value of type undefined is not callable";

/// One call per operation, with arguments that reach its real output where a host allows it.
const CALLS: &[(&str, &str)] = &[
    ("approve_plan", "approve_plan()"),
    ("arguments", "arguments()"),
    ("ask", "ask('Which?', options=['a', 'b'])"),
    ("ask_many", "ask_many(['One?', 'Two?'])"),
    ("asset_path", "asset_path('note.md')"),
    ("available", "available('subagent', 'helper')"),
    ("background", "background('helper', 'work')"),
    ("cancel_agent", "cancel_agent('helper')"),
    ("checkpoint", "checkpoint('state.md')"),
    ("choose", "choose('Which?', ['a', 'b'], recommended='a')"),
    ("confirm", "confirm('Go?')"),
    ("delegate", "delegate('helper', 'work')"),
    ("discover_tool", "discover_tool('search')"),
    ("dispatch", "dispatch('helper')"),
    ("enter_plan_mode", "enter_plan_mode()"),
    ("handoff", "handoff('helper', 'context')"),
    ("instructions_path", "instructions_path()"),
    ("invoke_command", "invoke_command('ship')"),
    ("invoke_skill", "invoke_skill('other')"),
    ("launch_mode", "launch_mode('foreground')"),
    ("mcp_tool", "mcp_tool('server', 'name')"),
    ("memory_dir", "memory_dir()"),
    ("model", "model()"),
    ("model_tier", "model_tier('helper')"),
    ("notify", "notify('done')"),
    ("parallel", "parallel(['a', 'b'], fallback='sequential')"),
    ("plan", "plan('goal')"),
    ("plugin_manifest", "plugin_manifest()"),
    ("plugin_root", "plugin_root()"),
    ("read_asset", "read_asset('note.md', fallback='embed')"),
    ("read_companion", "read_companion('note.md')"),
    ("readonly", "readonly()"),
    ("reasoning_effort", "reasoning_effort('helper')"),
    ("remember", "remember('detail')"),
    ("require_approval", "require_approval('deploy')"),
    ("require_mcp", "require_mcp('server')"),
    ("require_tool", "require_tool('read_file')"),
    ("restore_context", "restore_context('state.md')"),
    ("restrict_tools", "restrict_tools(['read_file'])"),
    ("resume_agent", "resume_agent('helper', 'go on')"),
    ("rules_dir", "rules_dir()"),
    ("run_script", "run_script('note.md')"),
    ("save_context", "save_context('state.md')"),
    ("send_message", "send_message('helper', 'hi')"),
    ("skill_dir", "skill_dir()"),
    ("skill_path", "skill_path('other')"),
    ("skills_dir", "skills_dir()"),
    ("summarize_context", "summarize_context()"),
    ("supports", "supports('ask')"),
    ("task_blocked", "task_blocked('t', 'why')"),
    ("task_create", "task_create('t')"),
    ("task_done", "task_done('t')"),
    ("task_get", "task_get('t')"),
    ("task_list", "task_list()"),
    ("task_start", "task_start('t')"),
    ("task_stop", "task_stop('t')"),
    ("task_update", "task_update('t', 'detail')"),
    ("tool", "tool('read_file')"),
    ("tool_label", "tool_label('read_file')"),
    ("wait", "wait(['helper'])"),
];

fn prose(name: &str, body: &str) -> String {
    format!("---\nname: {name}\ndescription: d\n---\n{body}\n")
}

/// Builds for Claude Code; `Ok` holds every output file, `Err` the flattened diagnostics.
fn build(fx: &Fixture) -> Result<Vec<(String, String)>, String> {
    let dist = fx.root().join("dist");
    if dist.exists() {
        fs::remove_dir_all(&dist).unwrap();
    }
    let out = weaft(
        fx.root(),
        &["build", "--target", "claude-code", "--out", "dist"],
    );
    if !out.status.success() {
        // A render failure is a reported error (exit 1), never a crash.
        assert_eq!(out.status.code(), Some(1), "{}", flat_stderr(&out));
        return Err(flat_stderr(&out));
    }
    Ok(tree(&dist)
        .into_iter()
        .map(|(path, bytes)| (path, String::from_utf8(bytes).unwrap()))
        .collect())
}

/// Renders `body` as a skill beside `fragments`, returning its body or the build error.
fn skill(manifest: &str, body: &str, fragments: &[(&str, &str)]) -> Result<String, String> {
    let fx = Fixture::new();
    fx.write("weaft.yaml", &format!("{HEAD}{manifest}"));
    fx.write("skills/s.md", &prose("s", body));
    for (path, text) in fragments {
        fx.write(path, text);
    }
    build(&fx).map(|files| {
        let (_, text) = files
            .iter()
            .find(|(path, _)| path.ends_with("SKILL.md"))
            .unwrap();
        text.rsplit("---\n").next().unwrap().trim().to_owned()
    })
}

/// A project, or a collection with one plugin, holding everything `CALLS` refers to.
fn operations_fixture(plugin: bool) -> Fixture {
    let fx = Fixture::new();
    let base = if plugin { "plugins/p/" } else { "" };
    let tail = if plugin {
        "plugins_dir: plugins\nmarketplace: {name: m, owner: {name: o}}\n"
    } else {
        "mcp_servers: {server: {command: run}}\n"
    };
    fx.write("weaft.yaml", &format!("{HEAD}{tail}"));
    if plugin {
        fx.write(
            "plugins/p/plugin.yaml",
            "version: 1.0.0\ndescription: d\nauthor: {name: a}\n",
        );
    }
    if !plugin {
        fx.write("assets/note.md", "note\n");
    }
    fx.write(&format!("{base}skills/s/SKILL.md"), &prose("s", "Main."));
    fx.write(&format!("{base}skills/other.md"), &prose("other", "Other."));
    fx.write(
        &format!("{base}agents/helper.md"),
        &prose("helper", "Help."),
    );
    fx.write(&format!("{base}commands/ship.md"), &prose("ship", "Ship."));
    fx
}

#[test]
fn every_operation_matches_its_explicit_import_in_every_kind() {
    let names: Vec<_> = CALLS.iter().map(|(name, _)| *name).collect();
    let mut expected: Vec<_> = OPS_PUBLIC
        .iter()
        .copied()
        .chain(["ask", "dispatch"])
        .collect();
    expected.sort_unstable();
    assert_eq!(names, expected);

    let mut counts = Vec::new();
    for (site, plugin) in [
        ("skills/s/SKILL.md", false),
        ("agents/a.md", false),
        ("instructions/i.md", false),
        ("skills/s/references/r.md", false),
        ("plugins/p/README.md.j2", true),
    ] {
        let fx = operations_fixture(plugin);
        let mut rendered = 0;
        for (name, call) in CALLS {
            let mut outcomes = [
                format!("{{{{ {call} }}}}"),
                format!("{{% from \"weaft/ops.j2\" import {name} %}}{{{{ {call} }}}}"),
            ]
            .map(|body| {
                let text = if site.contains("references/") || plugin {
                    format!("{body}\n")
                } else {
                    prose(
                        site.rsplit('/').next().unwrap().trim_end_matches(".md"),
                        &body,
                    )
                    .replace("name: SKILL", "name: s")
                };
                fx.write(site, &text);
                build(&fx)
            })
            .into_iter();
            let (direct, imported) = (outcomes.next().unwrap(), outcomes.next().unwrap());
            assert_eq!(direct, imported, "{name} in {site}");
            rendered += usize::from(direct.is_ok());
        }
        counts.push((site, rendered));
    }
    // Operations that render at each site; the rest fail identically with and without the import.
    assert_eq!(
        counts,
        [
            ("skills/s/SKILL.md", 50),
            ("agents/a.md", 46),
            ("instructions/i.md", 47),
            ("skills/s/references/r.md", 50),
            ("plugins/p/README.md.j2", 46),
        ]
    );
}

#[test]
fn calls_work_in_fragments_however_they_are_reached() {
    let include = "{{ notify('done') }}";
    let module = "{% macro m() %}{{ notify('done') }}{% endmacro %}";
    for (body, fragment) in [
        ("{% include 'fragments/f.j2' %}", include),
        (
            "{% set f = 'fragments/' ~ 'f.j2' %}{% include f %}",
            include,
        ),
        (
            "{% macro run() %}{% include 'fragments/f.j2' %}{% endmacro %}{{ run() }}",
            include,
        ),
        ("{% from 'fragments/f.j2' import m %}{{ m() }}", module),
        ("{% import 'fragments/f.j2' as f %}{{ f.m() }}", module),
    ] {
        assert_eq!(
            skill("", body, &[("fragments/f.j2", fragment)]).as_deref(),
            Ok("Tell the user: \"done\"."),
            "{body}"
        );
    }
    let block = skill("", "{% call confirm('Go?') %}inner{% endcall %}", &[]).unwrap();
    assert!(block.contains("Only after approval:\n\ninner"), "{block}");
}

#[test]
fn other_uses_of_an_operation_name_are_unchanged() {
    let checks = "{{ model is defined }} {{ model | default('none') }} {{ [model] | \
                  select('undefined') | list | length }} {{ 'confirm(1)' }}";
    let expected = "false none 1 confirm(1)";
    assert_eq!(skill("", checks, &[]).as_deref(), Ok(expected));
    assert_eq!(
        skill("", &format!("{{{{ notify('x') }}}} {checks}"), &[]).unwrap(),
        format!("Tell the user: \"x\". {expected}")
    );
    let error = skill("", "{{ notify('x') }}{{ model }}", &[]).unwrap_err();
    assert!(error.contains("undefined value"), "{error}");
}

#[test]
fn a_file_that_defines_a_name_never_gets_the_built_in() {
    let own = "{% macro notify(x) %}MINE{% endmacro %}";
    for (body, expected) in [
        (format!("{own}{{{{ notify(1) }}}}"), "MINE"),
        (
            "{% from 'fragments/f.j2' import own as notify %}{{ notify(1) }}".into(),
            "FRAGMENT",
        ),
        (
            "{% for x in [1] recursive %}{% set confirm = loop %}{{ x }}{% if x == 1 %}\
             {{ confirm([2]) }}{% endif %}{% endfor %}"
                .into(),
            "12",
        ),
        (format!("{own}{{% include 'fragments/calls.j2' %}}"), "MINE"),
    ] {
        let fragments = [
            ("fragments/f.j2", "{% macro own(x) %}FRAGMENT{% endmacro %}"),
            ("fragments/calls.j2", "{{ notify('x') }}"),
        ];
        assert_eq!(
            skill("", &body, &fragments).as_deref(),
            Ok(expected),
            "{body}"
        );
    }

    for (body, message) in [
        (format!("{{{{ notify(1) }}}}{own}"), "notify is unknown"),
        (
            format!("{{% if false %}}{own}{{% endif %}}{{{{ notify(1) }}}}"),
            "notify is unknown",
        ),
        (
            "{% macro m(notify) %}{{ notify(1) }}{% endmacro %}{{ m() }}".into(),
            FAILS_TODAY,
        ),
        (
            "{% from 'fragments/f.j2' import notify %}{{ notify(1) }}".into(),
            FAILS_TODAY,
        ),
    ] {
        let error = skill("", &body, &[("fragments/f.j2", "{% set other = 1 %}")]).unwrap_err();
        assert!(error.contains(message), "{body}: {error}");
    }
}

#[test]
fn a_clash_between_two_files_reaches_the_built_in() {
    for (body, fragment) in [
        (
            "{% from 'fragments/f.j2' import m %}{% macro notify(x) %}MINE{% endmacro %}{{ m() }}",
            "{% macro m() %}{{ notify('x') }}{% endmacro %}",
        ),
        (
            "{% from 'fragments/empty.j2' import notify %}{% include 'fragments/f.j2' %}",
            "{{ notify('x') }}",
        ),
    ] {
        let fragments = [("fragments/f.j2", fragment), ("fragments/empty.j2", "\n")];
        assert_eq!(
            skill("", body, &fragments).as_deref(),
            Ok("Tell the user: \"x\"."),
            "{body}"
        );
    }
}

#[test]
fn declared_fragments_reach_built_ins_but_not_each_others_helpers() {
    let calls = "{% macro helper() %}{{ notify('x') }}{% endmacro %}";
    let helper = "  - {from: fragments/g.j2, names: [helper]}\n";
    for declared in ["", "  - {from: weaft/ops.j2, names: [notify]}\n"] {
        assert_eq!(
            skill(
                &format!("template_imports:\n{helper}{declared}"),
                "{{ helper() }}",
                &[("fragments/g.j2", calls)]
            )
            .as_deref(),
            Ok("Tell the user: \"x\".")
        );
    }
    let error = skill(
        &format!("template_imports:\n  - {{from: fragments/f.j2, names: [notify]}}\n{helper}"),
        "{{ helper() }}",
        &[
            (
                "fragments/f.j2",
                "{% macro notify(x) %}PROJECT{% endmacro %}",
            ),
            ("fragments/g.j2", calls),
        ],
    )
    .unwrap_err();
    assert!(error.contains(FAILS_TODAY), "{error}");
}

#[test]
fn bare_ask_accepts_a_fallback() {
    let fx = Fixture::new();
    fx.write("weaft.yaml", HEAD);
    fx.write(
        "agents/a.md",
        &prose("a", "{{ ask('Q?', fallback='chat') }}"),
    );
    let files = build(&fx).unwrap();
    assert!(
        files[0].1.contains("Ask the user in chat: \"Q?\"."),
        "{files:?}"
    );

    fx.write(
        "agents/a.md",
        &prose("a", "{{ ask('Q?', fallback='error') }}"),
    );
    let error = build(&fx).unwrap_err();
    assert!(error.contains("structured question unavailable"), "{error}");
}

#[test]
fn skill_dir_outside_a_skill_names_the_operation() {
    let fx = Fixture::new();
    fx.write("weaft.yaml", HEAD);
    fx.write("agents/a.md", &prose("a", "{{ skill_dir() }}"));
    let error = build(&fx).unwrap_err();
    assert!(error.contains("skill_dir() needs a skill"), "{error}");
}

#[test]
fn a_dispatched_role_reports_its_warning_once() {
    let fx = Fixture::new();
    fx.write("weaft.yaml", HEAD);
    fx.write(
        "agents/r.md",
        &prose("r", "{{ parallel(['x'], fallback='sequential') }}"),
    );
    fx.write(
        "skills/s.md",
        &prose("s", "{{ dispatch('r') }}\n{{ confirm('Go?') }}"),
    );
    let out = weaft(fx.root(), &["build", "--target", "codex", "--out", "dist"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).matches("WLT006").count(),
        1,
        "{}",
        stderr(&out)
    );
}

#[test]
fn a_bare_call_opts_the_body_in_to_wlt007() {
    let fx = Fixture::new();
    let lint = |manifest: &str, body: &str| {
        fx.write(
            "weaft.yaml",
            &format!("{HEAD}targets: {{supported: [claude-code, opencode]}}\n{manifest}"),
        );
        fx.write("fragments/own.j2", "{% macro notify(x) %}{% endmacro %}");
        fx.write("skills/s.md", &prose("s", body));
        let out = weaft(fx.root(), &["lint"]);
        assert!(out.status.success(), "{}", stderr(&out));
        flat_stderr(&out)
    };
    let log = lint("", "Use `Read`.\n{{ notify('x') }}");
    assert!(log.contains("WLT007"), "{log}");
    assert!(log.contains("use `{{ tool(\"read_file\") }}`"), "{log}");
    for (manifest, body) in [
        ("", "Use `Read`."),
        ("", "Use `Read`.\n{{ ask('x') }}"),
        (
            "",
            "Use `Read`.\n{% macro notify(x) %}{% endmacro %}{{ notify('x') }}",
        ),
        (
            "template_imports:\n  - {from: fragments/own.j2, names: [notify]}\n",
            "Use `Read`.\n{{ notify('x') }}",
        ),
    ] {
        let log = lint(manifest, body);
        assert!(!log.contains("WLT007"), "{body}: {log}");
    }
}

#[test]
fn every_command_accepts_bare_calls() {
    let fx = Fixture::new();
    fx.write("weaft.yaml", HEAD);
    fx.write("skills/s.md", &prose("s", "{{ notify('x') }}"));
    let tell = "Tell the user: \"x\".";
    for args in [
        &["build", "--out", "dist"][..],
        &["preview", "--target", "claude-code"],
        &["lint"],
        &["tokens"],
    ] {
        let out = weaft(fx.root(), args);
        assert!(out.status.success(), "{args:?}: {}", stderr(&out));
        if args[0] == "preview" {
            assert!(stdout(&out).contains(tell), "{}", stdout(&out));
        }
    }
    let built = fs::read_to_string(fx.root().join("dist/claude-code/skills/s/SKILL.md")).unwrap();
    assert!(built.contains(tell), "{built}");
}

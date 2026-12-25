//! `read_companion(path)` (ADR-0047): a reference where companions ship, a copy elsewhere.

use std::fs;

use crate::support::template_imports::{Fixture, flat_stderr, stderr, stdout, tree, weaft};

const HEAD: &str = "name: d\nversion: 0.1.0\n";

const SKILL: &str = "skills/s/SKILL.md";

const FILE: &str = "phases/research.md";

const REFERENCE: &str = "Read `phases/research.md` in this skill's directory.";

/// Whether each host ships a directory skill's companions.
const HOSTS: &[(&str, bool)] = &[
    ("claude-code", true),
    ("codex", true),
    ("antigravity", true),
    ("pi", true),
    ("cursor", false),
    ("opencode", false),
    ("agents-md", false),
];

fn prose(name: &str, body: &str) -> String {
    format!("---\nname: {name}\ndescription: d\n---\n{body}\n")
}

/// A directory skill `s` with `files` beside its `SKILL.md`.
fn project(manifest: &str, body: &str, files: &[(&str, &str)]) -> Fixture {
    let fx = Fixture::new();
    fx.write("weaft.yaml", &format!("{HEAD}{manifest}"));
    fx.write(SKILL, &prose("s", body));
    for (path, text) in files {
        fx.write(&format!("skills/s/{path}"), text);
    }
    fx
}

fn call(path: &str) -> String {
    format!("{{{{ read_companion(\"{path}\") }}}}")
}

/// Stderr, then each output file's path and text.
type Built = (String, Vec<(String, String)>);

/// Builds one host. `Ok` holds stderr and the output files, `Err` the flattened diagnostics.
fn build(fx: &Fixture, host: &str) -> Result<Built, String> {
    let dist = fx.root().join("dist");
    if dist.exists() {
        fs::remove_dir_all(&dist).unwrap();
    }
    let out = weaft(fx.root(), &["build", "--target", host, "--out", "dist"]);
    if !out.status.success() {
        // A render failure is a reported error (exit 1), never a crash.
        assert_eq!(out.status.code(), Some(1), "{}", flat_stderr(&out));
        return Err(flat_stderr(&out));
    }
    let files = tree(&dist.join(host))
        .into_iter()
        .map(|(path, bytes)| (path, String::from_utf8(bytes).unwrap()))
        .collect();
    Ok((stderr(&out), files))
}

fn output(fx: &Fixture, host: &str) -> Built {
    build(fx, host).unwrap_or_else(|error| panic!("build {host}: {error}"))
}

/// The one output file that holds the skill.
fn skill_text(files: &[(String, String)]) -> &str {
    files
        .iter()
        .find(|(path, _)| {
            path.ends_with("s/SKILL.md")
                || path.ends_with("s.mdc")
                || path.ends_with("s.md")
                || path == "AGENTS.md"
        })
        .map_or_else(
            || panic!("no skill in {files:?}"),
            |(_, text)| text.as_str(),
        )
}

fn companion<'a>(files: &'a [(String, String)], path: &str) -> Option<&'a str> {
    files
        .iter()
        .find(|(output, _)| output.ends_with(path))
        .map(|(_, text)| text.as_str())
}

#[test]
fn hosts_that_ship_the_file_refer_to_it_and_the_rest_copy_it() {
    let fx = project("", &call(FILE), &[(FILE, "Look at `a < b` first.\n")]);
    for &(host, ships) in HOSTS {
        let (log, files) = output(&fx, host);
        let text = skill_text(&files);
        assert_eq!(text.contains(REFERENCE), ships, "{host}: {text}");
        assert_eq!(text.contains("Look at `a < b` first."), !ships, "{host}");
        assert_eq!(
            companion(&files, FILE).is_some(),
            ships,
            "{host}: {files:?}"
        );
        assert!(!log.contains("WL"), "{host}: {log}");
    }
}

#[test]
fn the_copy_matches_the_companion_shipped_for_the_same_text() {
    // Nothing here depends on the host, so the file shipped by Claude Code is the expected copy.
    let source = "{% if params.deep %}Deep{% endif %} work on {{ skill.name }}.\n\n\
                  {{ confirm(\"Go?\") if false else \"Done\" }} & <b>\n  indented\n";
    let manifest = "parameters:\n  deep: {type: bool, default: true}\n";
    let fx = project(
        manifest,
        &format!("START\n{}\nEND", call(FILE)),
        &[(FILE, source)],
    );
    let (_, shipped) = output(&fx, "claude-code");
    let shipped = companion(&shipped, FILE).unwrap();
    assert!(shipped.starts_with("Deep work on s."), "{shipped}");
    for host in ["cursor", "opencode", "agents-md"] {
        let (_, files) = output(&fx, host);
        let text = skill_text(&files);
        assert!(
            text.contains(&format!("START\n{shipped}END")),
            "{host}: {text}"
        );
    }
}

#[test]
fn a_copy_uses_the_receiving_host_and_hides_the_skills_variables() {
    let fx = project(
        "",
        &format!("{{% set mine = 'x' %}}{}", call(FILE)),
        &[(FILE, "For {{ host.id }}: {{ mine is defined }}.\n")],
    );
    let (_, files) = output(&fx, "cursor");
    assert!(
        skill_text(&files).contains("For cursor: false."),
        "{files:?}"
    );
    let (_, files) = output(&fx, "codex");
    assert_eq!(companion(&files, FILE), Some("For codex: false.\n"));
}

#[test]
fn computed_paths_fragments_and_nested_calls_resolve_from_the_skill_directory() {
    let body = "{% for p in ['a', 'b'] %}{{ read_companion('phases/' ~ p ~ '.md') }}\n{% endfor %}\
                {% include 'fragments/more.md' %}";
    let nested = format!("Outer {}\n", call("phases/deep/inner.md"));
    let files = [
        ("phases/a.md", "Phase A.\n"),
        ("phases/b.md", nested.as_str()),
        ("phases/deep/inner.md", "Inner.\n"),
        ("references/c.md", "From a fragment.\n"),
    ];
    let fx = project("", body, &files);
    fx.write("fragments/more.md", &call("references/c.md"));

    let (_, out) = output(&fx, "cursor");
    let text = skill_text(&out);
    for part in ["Phase A.\nOuter Inner.\n", "From a fragment."] {
        assert!(text.contains(part), "{text}");
    }
    let (_, out) = output(&fx, "claude-code");
    let text = skill_text(&out);
    for path in ["phases/a.md", "phases/b.md", "references/c.md"] {
        assert!(text.contains(&format!("Read `{path}` in this skill's directory.")));
    }
    assert_eq!(
        companion(&out, "phases/b.md"),
        Some("Outer Read `phases/deep/inner.md` in this skill's directory.\n")
    );
}

#[test]
fn the_plain_name_picks_the_hosts_variant() {
    let files = [
        (FILE, "Everyone.\n"),
        ("phases/research##cursor.md", "Cursor only.\n"),
        ("phases/research##codex.md", "Codex only.\n"),
    ];
    let fx = project("", &call(FILE), &files);
    let (_, out) = output(&fx, "cursor");
    assert!(skill_text(&out).contains("Cursor only."));
    let (_, out) = output(&fx, "agents-md");
    assert!(skill_text(&out).contains("Everyone."));
    let (_, out) = output(&fx, "codex");
    assert!(skill_text(&out).contains(REFERENCE));
    assert_eq!(companion(&out, FILE), Some("Codex only.\n"));
}

/// Every host that renders the call must reject it with a message containing `reason`.
fn rejected(fx: &Fixture, reason: &str) {
    for host in ["claude-code", "cursor"] {
        let error = build(fx, host).expect_err(host);
        assert!(error.contains(reason), "{host}: {error}");
        for command in [&["preview", "--target", host][..], &["lint"], &["tokens"]] {
            let out = weaft(fx.root(), command);
            let log = format!("{}{}", stdout(&out), flat_stderr(&out));
            assert_eq!(out.status.code(), Some(1), "{command:?}: {log}");
            assert!(log.contains(reason), "{command:?}: {log}");
        }
    }
}

#[test]
fn a_path_that_names_no_markdown_companion_fails_on_every_host() {
    let files = [(FILE, "x\n"), ("scripts/run.sh", "true\n")];
    for (path, reason) in [
        (
            "phases/reserch.md",
            "no companion `phases/reserch.md` in skill `s`",
        ),
        (
            "scripts/run.sh",
            "companion `scripts/run.sh` is not a Markdown file",
        ),
        (
            "../s/phases/research.md",
            "is not a path inside the skill's directory",
        ),
        (
            "/etc/hosts.md",
            "is not a path inside the skill's directory",
        ),
        ("SKILL.md", "no companion `SKILL.md`"),
    ] {
        rejected(&project("", &call(path), &files), reason);
    }
}

#[test]
fn a_missing_variant_fails_only_on_the_host_without_one() {
    let fx = project(
        "",
        &call(FILE),
        &[("phases/research##codex.md", "Codex.\n")],
    );
    output(&fx, "codex");
    let error = build(&fx, "cursor").unwrap_err();
    assert!(error.contains("has no variant for this host"), "{error}");
}

#[test]
fn a_false_condition_fails_unless_the_call_shares_it() {
    let guarded = "---\nwhen: host_is(\"cursor\")\n---\nCursor steps.\n";
    let bare = project("", &call(FILE), &[(FILE, guarded)]);
    assert!(skill_text(&output(&bare, "cursor").1).contains("Cursor steps."));
    for host in ["claude-code", "agents-md"] {
        let error = build(&bare, host).unwrap_err();
        assert!(
            error.contains("put the call behind the same condition"),
            "{error}"
        );
    }
    let body = format!("{{% if host_is('cursor') %}}{}{{% endif %}}", call(FILE));
    let shared = project("", &body, &[(FILE, guarded)]);
    for &(host, _) in HOSTS {
        let (_, files) = output(&shared, host);
        let text = skill_text(&files);
        assert_eq!(
            text.contains("Cursor steps."),
            host == "cursor",
            "{host}: {text}"
        );
        assert!(!text.contains(REFERENCE), "{host}: {text}");
    }
}

#[test]
fn a_file_that_is_also_included_fails_on_every_host() {
    let body = format!("{}\n{{% include '{FILE}' %}}", call(FILE));
    rejected(
        &project("", &body, &[(FILE, "x\n")]),
        "also the target of an",
    );
}

#[test]
fn a_loop_fails_where_text_is_copied_and_names_the_chain() {
    let files = [
        ("phases/a.md", "{{ read_companion('phases/b.md') }}\n"),
        ("phases/b.md", "{{ read_companion('phases/a.md') }}\n"),
    ];
    let fx = project("", &call("phases/a.md"), &files);
    let error = build(&fx, "cursor").unwrap_err();
    assert!(
        error.contains("phases/a.md -> phases/b.md -> phases/a.md"),
        "{error}"
    );
    output(&fx, "claude-code");
}

#[test]
fn an_error_inside_a_copied_companion_names_the_companion() {
    let fx = project("", &call(FILE), &[(FILE, "{{ nope }}\n")]);
    let error = build(&fx, "cursor").unwrap_err();
    assert!(
        error.contains("in companion `phases/research.md`"),
        "{error}"
    );
    let lint = flat_stderr(&weaft(fx.root(), &["lint"]));
    assert!(lint.contains("in companion `phases/research.md`"), "{lint}");
}

#[test]
fn a_call_outside_a_directory_skill_fails() {
    let reason = "works only in a directory skill";
    let flat = Fixture::new();
    flat.write("weaft.yaml", HEAD);
    flat.write("skills/s.md", &prose("s", &call(FILE)));
    let agent = Fixture::new();
    agent.write("weaft.yaml", HEAD);
    agent.write("agents/a.md", &prose("a", &call(FILE)));
    let instruction = Fixture::new();
    instruction.write("weaft.yaml", HEAD);
    instruction.write("instructions/i.md", &prose("i", &call(FILE)));
    let plugin = collection("Plain.");
    plugin.write("plugins/p/references/r.md", &call(FILE));
    for (name, fx) in [
        ("flat skill", flat),
        ("subagent", agent),
        ("instruction", instruction),
        ("plugin Markdown", plugin),
    ] {
        let error = build(&fx, "claude-code").expect_err(name);
        assert!(error.contains(reason), "{name}: {error}");
    }
}

#[test]
fn supports_is_true_only_where_the_call_refers() {
    let body = "R={{ supports('read_companion') }}";
    let fx = project("", body, &[]);
    fx.write("skills/flat.md", &prose("flat", body));
    fx.write("agents/a.md", &prose("a", body));
    for &(host, ships) in HOSTS {
        let (_, files) = output(&fx, host);
        let text = skill_text(&files);
        assert!(text.contains(&format!("R={ships}")), "{host}: {text}");
    }
    let (_, files) = output(&fx, "claude-code");
    for path in ["flat/SKILL.md", "agents/a.md"] {
        assert!(
            companion(&files, path).unwrap().contains("R=false"),
            "{path}"
        );
    }
}

#[test]
fn only_companions_that_were_not_copied_count_as_skipped() {
    let files = [(FILE, "Copied.\n"), ("references/other.md", "Left out.\n")];
    let (log, _) = output(&project("", &call(FILE), &files), "cursor");
    let line = "warning[WLC015 companion-skipped]: skill `s`: host `cursor` skipped 1 companion file(s) (s → cursor)";
    assert!(log.lines().any(|found| found == line), "{log}");
}

#[test]
fn a_copied_companion_that_renders_blank_is_reported() {
    let blank = "{% if false %}x{% endif %}\n";
    let (log, _) = output(&project("", &call(FILE), &[(FILE, blank)]), "cursor");
    let line = "warning[WLT003 empty-render]: cursor: s/phases/research.md rendered as whitespace; use `when:` for an intentional omission (s → cursor)";
    assert!(log.lines().any(|found| found == line), "{log}");
}

#[test]
fn copied_text_counts_toward_the_skills_tokens_and_a_referred_file_does_not() {
    let long = "alpha beta gamma delta\n".repeat(2_500);
    let fx = project("", &call(FILE), &[(FILE, &long)]);
    let lint = |host: &str| {
        fx.write(
            "weaft.yaml",
            &format!("{HEAD}targets: {{supported: [{host}]}}\n"),
        );
        weaft(fx.root(), &["lint"])
    };
    let copied = lint("cursor");
    assert_eq!(copied.status.code(), Some(0), "{}", stderr(&copied));
    assert!(
        stderr(&copied).contains(
            "warning[WLB001 token-budget]: 12500/6000 tokens (208%) — over the cursor budget (s → cursor)"
        ),
        "{}",
        stderr(&copied)
    );
    let referred = lint("claude-code");
    assert_eq!(referred.status.code(), Some(0), "{}", stderr(&referred));
    assert!(!stderr(&referred).contains("WLB"), "{}", stderr(&referred));
    let tokens = weaft(fx.root(), &["tokens"]);
    assert!(tokens.status.success(), "{}", stderr(&tokens));
    assert!(stdout(&tokens).contains("s:"), "{}", stdout(&tokens));
}

#[test]
fn parameters_in_a_skills_companions_count_as_used_when_it_reads_companions() {
    let manifest =
        "targets: {supported: [cursor]}\nparameters:\n  deep: {type: string, default: x}\n";
    let files = [(FILE, "{{ params.deep }}\n")];
    let unused = |fx: &Fixture| {
        let out = weaft(fx.root(), &["lint"]);
        assert!(out.status.success(), "{}", stderr(&out));
        stderr(&out).contains("warning[WLT002 unused-parameter]: parameter `deep` is declared")
    };
    assert!(unused(&project(manifest, "No call.", &files)));
    assert!(!unused(&project(manifest, &call(FILE), &files)));
    let through_fragment = project(manifest, "{% include 'fragments/go.md' %}", &files);
    through_fragment.write("fragments/go.md", &call(FILE));
    assert!(!unused(&through_fragment));
    let unrelated = project(manifest, "No call.", &files);
    unrelated.write("fragments/go.md", &call(FILE));
    assert!(unused(&unrelated));
}

/// A collection with one plugin `p` holding the directory skill `s`.
fn collection(body: &str) -> Fixture {
    let fx = Fixture::new();
    fx.write(
        "weaft.yaml",
        &format!("{HEAD}plugins_dir: plugins\nmarketplace: {{name: m, owner: {{name: O}}}}\n"),
    );
    fx.write(
        "plugins/p/plugin.yaml",
        "description: P.\nversion: 0.1.0\nauthor: {name: O}\n",
    );
    fx.write("plugins/p/skills/s/SKILL.md", &prose("s", body));
    fx.write(&format!("plugins/p/skills/s/{FILE}"), "Plugin steps.\n");
    fx
}

#[test]
fn plugin_skills_follow_the_same_rule() {
    let fx = collection(&call(FILE));
    for (host, ships) in [
        ("claude-code", true),
        ("codex", true),
        ("cursor", false),
        ("opencode", false),
        ("agents-md", false),
    ] {
        let (_, files) = output(&fx, host);
        let holds = |needle: &str| files.iter().any(|(_, text)| text.contains(needle));
        assert_eq!(
            holds("in this skill's directory."),
            ships,
            "{host}: {files:?}"
        );
        assert_eq!(companion(&files, FILE).is_some(), ships, "{host}");
        assert!(holds("Plugin steps."), "{host}: {files:?}");
    }
    for command in [
        &["lint"][..],
        &["tokens"],
        &["preview", "--target", "cursor"],
    ] {
        let out = weaft(fx.root(), command);
        assert!(out.status.success(), "{command:?}: {}", stderr(&out));
    }
}

#[test]
fn a_bad_call_in_an_opencode_plugin_skill_is_reported() {
    let fx = collection(&call("phases/nope.md"));
    for command in [&["build", "--target", "opencode"][..], &["lint"]] {
        let out = weaft(fx.root(), command);
        let log = format!("{}{}", stdout(&out), flat_stderr(&out));
        assert_eq!(out.status.code(), Some(1), "{command:?}: {log}");
        assert!(
            log.contains("no companion `phases/nope.md`"),
            "{command:?}: {log}"
        );
    }
}

#[test]
fn a_projects_own_helper_of_the_same_name_wins() {
    let fx = project(
        "",
        "{% macro read_companion(p) %}MINE {{ p }}{% endmacro %}{{ read_companion('x') }}",
        &[],
    );
    assert!(skill_text(&output(&fx, "cursor").1).contains("MINE x"));
}

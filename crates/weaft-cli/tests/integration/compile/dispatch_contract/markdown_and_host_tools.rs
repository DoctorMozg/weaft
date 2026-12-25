use super::*;

fn markdown(output: CompanionRender) -> String {
    let CompanionRender::Emitted { bytes, .. } = output else {
        panic!("dispatch Markdown must render")
    };
    String::from_utf8(bytes).unwrap()
}

fn scoped_markdown_fixture() -> CollectionFixture {
    let fixture = CollectionFixture::new();
    fixture.skill("Primary skill.\n");
    fixture.role(
        "alpha",
        "reviewer",
        "targets: {codex: {model: fixture-review-model, model_reasoning_effort: high}}\n",
        "Review prompt.\n",
    );
    fixture.file(
        "plugins/alpha/skills/entry/local.j2",
        "Companion loader root.\n",
    );
    fixture.file("plugins/alpha/local.j2", "Plugin Markdown loader root.\n");
    fixture.file(
        "plugins/alpha/skills/entry/references/step.md",
        "{{ skill.name }}\n{% include 'local.j2' %}\n\
             {{ ask('Companion question?') }}\n{{ dispatch('reviewer') }}\n",
    );
    fixture.file(
        "plugins/alpha/shared/procedure.md",
        "{%- from 'weaft/ask.j2' import ask -%}\n\
             {{ plugin.name }}\n{% include 'local.j2' %}\n\
             {{ ask('Plugin question?') }}\n{{ dispatch('reviewer') }}\n",
    );
    fixture.file(
        "plugins/alpha/shared/no-import.md",
        "{{ ask('No implicit plugin import?') }}\n",
    );
    fixture
}

fn assert_scoped_companion_dispatch(unit: Unit<'_>, ctx: &RenderCtx<'_>) {
    let owner = entry(unit);
    let companion_lookup = RoleLookup::new(unit, ctx.host, ctx.params, &[]);
    let ctx = companion_lookup.ctx();

    let discovery = companions::discover(owner, unit).unwrap();
    let (_, companion) = discovery
        .variants
        .select(ctx.host.id)
        .find(|(path, _)| *path == Path::new("references/step.md"))
        .unwrap();
    let rendered =
        markdown(render::render_companion_scoped(owner, companion.unwrap(), &ctx).unwrap());
    let launch = rendered
        .strip_prefix(
            "entry\nCompanion loader root.\n\n\
                 Ask the user before crossing the sandbox boundary; Codex gates approvals itself. \
                 Ask the user: \"Companion question?\".\n",
        )
        .unwrap_or_else(|| panic!("wrong companion content: {rendered}"));
    assert_codex_dispatch(
        launch,
        LaunchRoute::ContainingSkill("reviewer"),
        Some("fixture-review-model"),
        Some("high"),
    );
    assert_eq!(companion_lookup.reached().len(), 1);
    assert_eq!(companion_lookup.reached()[0].identity.name, "reviewer");
}

#[test]
fn markdown_guards_cannot_dispatch_roles_or_evaluate_prompts() {
    let fixture = CollectionFixture::new();
    fixture.skill("Primary skill.\n");
    fixture.role(
        "alpha",
        "guard-role",
        "targets: {codex: {model: ' rejected-model '}}\n",
        "Guard prompt.\n",
    );
    fixture.role("alpha", "broken-role", "", "{{ unevaluated_prompt }}");
    fixture.file(
        "plugins/alpha/plugin.yaml",
        "parameters: {show: {type: bool, default: false}}\n",
    );
    let host = package_codex();
    for (guard, omitted) in [
        ("host.id == 'codex' and params.show", true),
        (
            "weaft_codex_dispatch is defined and weaft_codex_dispatch('guard-role') is none",
            true,
        ),
        ("weaft_codex_dispatch('broken-role') is none", false),
    ] {
        let source = format!("---\nwhen: {guard}\n---\n{{{{ dispatch('broken-role') }}}}\n");
        fixture.file("plugins/alpha/skills/entry/references/guard.md", &source);
        fixture.file("plugins/alpha/shared/guard.md", &source);
        let project = fixture.load();
        let unit = alpha(&project);
        let params = params::resolve(&unit.info().parameters, &[]).unwrap();
        let lookup = RoleLookup::new(unit, &host, &params, &[]);
        let ctx = lookup.ctx();
        let owner = entry(unit);
        let companions = companions::discover(owner, unit).unwrap();
        let (_, companion) = companions.variants.select(host.id).next().unwrap();
        let plugin_files = &unit.plugin.unwrap().root_files.files;
        let (_, plugin_file) = plugin_files.select(host.id).next().unwrap();
        for result in [
            render::render_companion_scoped(owner, companion.unwrap(), &ctx),
            render::render_plugin_markdown_scoped(plugin_file.unwrap(), &ctx),
        ] {
            if omitted {
                assert!(
                    matches!(result.unwrap(), CompanionRender::Omitted { when } if when == guard)
                );
            } else {
                let message = describe_dispatch_error(&result.unwrap_err());
                assert!(
                    message.contains("weaft_codex_dispatch is unknown"),
                    "{message}"
                );
                assert!(!message.contains("unevaluated_prompt"), "{message}");
            }
        }
        assert!(lookup.reached().is_empty(), "{guard}");
        assert!(lookup.findings().is_empty(), "{guard}");
    }
}

#[test]
fn companion_and_plugin_markdown_share_dispatch_without_losing_local_context() {
    let fixture = scoped_markdown_fixture();
    let project = fixture.load();
    let unit = alpha(&project);
    let host = package_codex();
    let params = defaults(&project);
    let plugin_lookup = RoleLookup::new(unit, &host, &params, &[]);
    let ctx = plugin_lookup.ctx();
    let plugin_files = &unit.plugin.unwrap().root_files.files;
    let get_plugin_markdown = |name| {
        plugin_files
            .select(host.id)
            .find(|(path, _)| *path == Path::new(name))
            .and_then(|(_, file)| file)
            .unwrap()
    };
    let rendered = markdown(
        render::render_plugin_markdown_scoped(get_plugin_markdown("shared/procedure.md"), &ctx)
            .unwrap(),
    );
    let launch = rendered
        .strip_prefix(
            "alpha\nPlugin Markdown loader root.\n\n\
                 Ask the user before crossing the sandbox boundary; Codex gates approvals itself. \
                 Ask the user: \"Plugin question?\".\n",
        )
        .unwrap_or_else(|| panic!("wrong plugin Markdown content: {rendered}"));
    assert_codex_dispatch(
        launch,
        LaunchRoute::Handoff("reviewer"),
        Some("fixture-review-model"),
        Some("high"),
    );
    assert_eq!(plugin_lookup.reached().len(), 1);
    assert_eq!(plugin_lookup.reached()[0].identity.name, "reviewer");

    let rendered = markdown(
        render::render_plugin_markdown_scoped(get_plugin_markdown("shared/no-import.md"), &ctx)
            .unwrap(),
    );
    assert!(
        rendered.contains("Ask the user: \"No implicit plugin import?\""),
        "{rendered}"
    );
    assert_scoped_companion_dispatch(unit, &ctx);
}

#[test]
fn native_dispatch_keeps_host_tools_and_unsupported_dispatch_keeps_drop_diagnostic() {
    let (_scratch, project) = newline_fixture(
        "{{ dispatch('reviewer') }}\n",
        &[(
            "agents/reviewer.md",
            "---\nname: reviewer\ndescription: Test role.\n---\nReview prompt.\n",
        )],
    );
    let unit = project.units()[0];
    let params = defaults(&project);
    let skill = find_artifact(&project, ArtifactKind::Skill, "newlines");

    for (host, expected) in [
        (
            &capability::CLAUDE_CODE,
            "Use `Task` to delegate the task to the `reviewer` subagent.",
        ),
        (
            &capability::ANTIGRAVITY,
            "Use `invoke_subagent` to delegate the task to the `reviewer` subagent.",
        ),
    ] {
        let lookup = RoleLookup::new(unit, host, &params, &[]);
        let ctx = lookup.ctx();
        let rendered = render::render_scoped(skill, &ctx).unwrap();
        assert_eq!(rendered.trim_end_matches('\n'), expected);
    }

    let lookup = RoleLookup::new(unit, &AGENTS_MD, &params, &[]);
    let ctx = lookup.ctx();
    let rendered = render::render_scoped(skill, &ctx).unwrap();
    assert_eq!(
        rendered.trim_end_matches('\n'),
        "Subagent dispatch is unavailable on agents-md."
    );
    assert!(
        weaft_core::lint::run(&project, false, &|_| true)
            .iter()
            .any(|diag| diag.rule() == &WLC001
                && diag.message.contains(AGENTS_MD.id)
                && diag
                    .artifact
                    .as_ref()
                    .is_some_and(|artifact| artifact.name == "reviewer"))
    );
}

#[test]
fn targets_plugin_scope_legend_names_reference_file_disposition() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_weaft"))
        .arg("targets")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "weaft targets failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let legend = stdout
        .lines()
        .find_map(|line| {
            line.strip_prefix("plugin-scope disposition (")
                .and_then(|line| line.strip_suffix("):"))
        })
        .expect("weaft targets must print the plugin-scope disposition legend");
    assert!(
        legend
            .split(" / ")
            .any(|label| label == "fold→reference-file"),
        "{legend}"
    );
}

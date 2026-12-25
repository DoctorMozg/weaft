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

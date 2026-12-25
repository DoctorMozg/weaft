use super::*;

fn rendered_walk_fixture() -> CollectionFixture {
    let fixture = CollectionFixture::new();
    fixture.file(
            "plugins/alpha/plugin.yaml",
            "dependencies: [beta@local-market]\nparameters: {caller_mode: {type: string, default: caller-default}}\n",
        );
    fixture.file(
        "plugins/beta/plugin.yaml",
        "dependencies: [gamma]\nparameters: {mode: {type: string, default: dependency-default}}\n",
    );
    fixture.file("plugins/alpha/fragments/origin.j2", "Wrong fragment.\n");
    fixture.file("plugins/beta/fragments/origin.j2", "Source fragment.\n");
    fixture.skill(
        "{% set own = 'first' %}{{ dispatch(own) }}\n\
             {% if false %}{{ dispatch('beta:unused') }}{% endif %}\n\
             Next entry dispatch.\n\
             {{ dispatch('ahead') }}\n\
             Next entry dispatch.\n\
             {{ dispatch('beta@local-market:second') }}\n",
    );
    fixture.role(
        "alpha",
        "first",
        "",
        "Own installed prompt.\nCaller mode: {{ params.caller_mode }}.\n\
             {{ ask('Role clarification?') }}\n{{ dispatch('beta:second') }}\n",
    );
    fixture.role("alpha", "ahead", "", "Independent sibling prompt.\n");
    fixture.role(
        "beta",
        "second",
        "",
        "{{ plugin.name }}/{{ params.mode }}/{{ agent.name }}\n\
             {% include 'fragments/origin.j2' %}\n{{ dispatch('gamma:third') }}\n",
    );
    fixture.role("gamma", "third", "", "End of walk.\n");
    fixture.role(
        "beta",
        "unused",
        "targets: {codex: {model: ' rejected-model '}}\n",
        "{{ unreachable_template }}",
    );
    fixture
}

fn assert_transitive_role_is_not_directly_visible(
    fixture: &CollectionFixture,
    caller_ctx: &RenderCtx<'_>,
    flags: &[(String, String)],
) {
    let host = caller_ctx.host;
    let params = caller_ctx.params;
    // Keep the same dependency edges and role files, changing only Alpha's entry call.
    for requested in ["third", "gamma:third"] {
        fixture.skill(&format!("{{{{ dispatch('{requested}') }}}}\n"));
        let project = fixture.load();
        let unit = alpha(&project);
        let lookup = RoleLookup::new(unit, host, params, flags);
        let ctx = lookup.ctx();
        let error = render::render_scoped(entry(unit), &ctx)
            .expect_err("Alpha cannot directly dispatch a dependency declared only by Beta");
        let message = describe_dispatch_error(&error).replace('\\', "/");
        for detail in ["codex", requested, "plugins/alpha/skills/entry/SKILL.md"] {
            assert!(message.contains(detail), "{message}");
        }
        assert!(lookup.reached().is_empty(), "{message}");
    }
}

fn assert_rejected_package_role(fixture: &CollectionFixture, requested: &str, reason: &str) {
    fixture.skill(&format!("{{{{ dispatch('{requested}') }}}}\n"));
    let project = fixture.load();
    let unit = alpha(&project);
    let host = package_codex();
    let params = defaults(&project);
    let lookup = RoleLookup::new(unit, &host, &params, &[]);
    let ctx = lookup.ctx();
    assert!(
        !lookup.claims().is_empty(),
        "{requested}: no eligible roles to check"
    );
    for role in lookup.claims() {
        assert!(
            !matches!(
                role.name,
                "local-only" | "host-only" | "hidden" | "remote-lookalike"
            ),
            "ineligible role {:?} cannot claim a path",
            role.name
        );
    }
    let mut caller = entry(unit).clone();
    caller.frontmatter.name = "lookup-caller".into();
    let error = render::render_scoped(&caller, &ctx)
        .expect_err("unresolved role must fail the dispatch site");
    let message = describe_dispatch_error(&error).replace('\\', "/");
    for detail in ["codex", "skills/entry/SKILL.md", "lookup-caller", requested] {
        assert!(message.contains(detail), "{requested}: {message}");
    }
    assert!(message.contains(reason), "{message}");
    assert!(lookup.reached().is_empty(), "{requested}: {message}");
}

#[test]
fn project_codex_dispatch_uses_native_role_and_signed_spawn_controls() {
    let (_scratch, project) = newline_fixture(
        "{{ dispatch('reviewer') }}\n",
        &[(
            "agents/reviewer.md",
            "---\nname: reviewer\ndescription: Test role.\n---\nReview the change.\n",
        )],
    );
    let unit = project.units()[0];
    let params = defaults(&project);
    let lookup = RoleLookup::new(unit, &CODEX, &params, &[]);
    let ctx = lookup.ctx();
    let skill = find_artifact(&project, ArtifactKind::Skill, "newlines");
    let rendered = render::render_scoped(skill, &ctx).unwrap();
    assert_codex_dispatch(&rendered, LaunchRoute::Native("reviewer"), None, None);
}

#[test]
fn project_codex_dispatch_preserves_both_effective_native_pins() {
    let (_scratch, project) = newline_fixture(
        "{{ dispatch('reviewer') }}\n",
        &[
            (
                "weaft.yaml",
                "name: native-fixture\nversion: 0.1.0\nparameters: {deep: {type: bool, default: true}}\n",
            ),
            (
                "agents/reviewer.md",
                "---\nname: reviewer\ndescription: Test role.\n\
                     targets: {codex: {model: \"fixture`-native-\\\"model\\\\path\\u0001end\", model_reasoning_effort: low, when: {deep: {model_reasoning_effort: high}}}}\n\
                     ---\nReview the change.\n",
            ),
        ],
    );
    let unit = project.units()[0];
    let params = defaults(&project);
    let lookup = RoleLookup::new(unit, &CODEX, &params, &[]);
    let ctx = lookup.ctx();
    let skill = find_artifact(&project, ArtifactKind::Skill, "newlines");

    let rendered = render::render_scoped(skill, &ctx).unwrap();

    assert_codex_dispatch(
        &rendered,
        LaunchRoute::Native("reviewer"),
        Some("fixture`-native-\"model\\path\u{1}end"),
        Some("high"),
    );
}

#[test]
fn project_codex_lookup_rejects_missing_native_role_with_caller_context() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    for (path, contents) in [
        (
            "weaft.yaml",
            "name: native-lookup-fixture\nversion: 0.1.0\ntargets: {supported: [codex]}\n",
        ),
        (
            "agents/reviewer.md",
            "---\nname: reviewer\ndescription: Test role.\n---\nReview the change.\n",
        ),
        (
            "skills/native-lookup.md",
            "---\nname: project-lookup-caller\ndescription: Dispatch fixture.\n---\n\
                 {{ dispatch('reviewer') }}\n",
        ),
    ] {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
    }
    let project = parse::load_project(root).unwrap();
    let unit = project.units()[0];
    let params = defaults(&project);
    let lookup = RoleLookup::new(unit, &CODEX, &params, &[]);
    let ctx = lookup.ctx();
    let mut caller = find_artifact(&project, ArtifactKind::Skill, "project-lookup-caller").clone();

    let rendered = render::render_scoped(&caller, &ctx).unwrap();
    assert_codex_dispatch(&rendered, LaunchRoute::Native("reviewer"), None, None);

    caller.body = "{{ dispatch('unregistered-review-role') }}\n".into();

    let error = render::render_scoped(&caller, &ctx)
        .expect_err("the native role must be declared on the project");
    let message = describe_dispatch_error(&error).replace('\\', "/");
    for detail in [
        "codex",
        "skills/native-lookup.md",
        "project-lookup-caller",
        "unregistered-review-role",
    ] {
        assert!(message.contains(detail), "{message}");
    }
    assert!(
        message.contains(
            "unknown role \"unregistered-review-role\" in this unit or its declared local dependencies"
        ),
        "{message}"
    );
}

#[test]
fn package_walks_rendered_calls_in_order_and_preserves_source_and_beneficiary() {
    let fixture = rendered_walk_fixture();
    let project = fixture.load();
    let unit = alpha(&project);
    let flags = [params::parse_override("caller_mode=caller-selected").unwrap()];
    let params = params::resolve(&unit.info().parameters, &flags).unwrap();
    let host = package_codex();
    let lookup = RoleLookup::new(unit, &host, &params, &flags);
    let ctx = lookup.ctx();

    let claims = lookup.claims();
    assert!(claims.iter().any(|role| role.name == "unused"));
    let gamma_source = fixture.0.path().join("plugins/gamma/agents/third.md");
    assert!(
        claims.iter().any(|role| {
            role.owner == Some("gamma") && role.name == "third" && role.source_path == gamma_source
        }),
        "missing transitive Gamma claim for {gamma_source:?}"
    );
    assert!(lookup.reached().is_empty(), "claiming paths must stay lazy");
    assert!(lookup.findings().is_empty());

    let rendered = render::render_scoped(entry(unit), &ctx).unwrap();
    let stages: Vec<_> = rendered.split("Next entry dispatch.").collect();
    let [first, sibling, second] = stages.as_slice() else {
        panic!("expected three distinct entry dispatches: {rendered}");
    };
    for (instructions, role) in [(first, "first"), (sibling, "ahead"), (second, "second")] {
        assert_codex_dispatch(instructions, LaunchRoute::ContainingSkill(role), None, None);
    }
    assert!(lookup.findings().is_empty());

    let reached = lookup.reached();
    let order: Vec<_> = reached.iter().map(|role| role.identity.name).collect();
    assert_eq!(order, ["first", "second", "third", "ahead"]);
    let first_prompt = &reached[0].body;
    let first_launch = first_prompt
        .strip_prefix(
            "Own installed prompt.\nCaller mode: caller-selected.\n\
                 Ask the user before crossing the sandbox boundary; Codex gates approvals itself. \
                 Ask the user: \"Role clarification?\".\n",
        )
        .unwrap_or_else(|| panic!("wrong caller prompt: {first_prompt}"));
    assert_codex_dispatch(first_launch, LaunchRoute::Handoff("second"), None, None);
    let dependency = &reached[1];
    assert_eq!(dependency.identity.owner, Some("beta"));
    assert_eq!(dependency.beneficiary, Some("alpha"));
    assert_eq!(
        dependency.identity.source_path,
        fixture.0.path().join("plugins/beta/agents/second.md")
    );
    let nested_launch = dependency
        .body
        .strip_prefix("beta/dependency-default/second\nSource fragment.\n\n")
        .unwrap_or_else(|| panic!("wrong dependency prompt: {}", dependency.body));
    assert_codex_dispatch(nested_launch, LaunchRoute::Handoff("third"), None, None);
    assert_eq!(reached[2].identity.owner, Some("gamma"));
    assert_eq!(reached[2].body, "End of walk.\n");

    assert_transitive_role_is_not_directly_visible(&fixture, &ctx, &flags);
}

#[test]
fn own_role_wins_but_a_qualified_declared_dependency_can_be_selected() {
    let fixture = CollectionFixture::new();
    fixture.file("plugins/alpha/plugin.yaml", "dependencies: [beta]\n");
    fixture.role("alpha", "reviewer", "", "Own prompt.\n");
    fixture.role("beta", "reviewer", "", "Dependency prompt.\n");
    fixture.role(
        "alpha",
        "fallback-role",
        "targets: {supported: [claude-code]}\n",
        "Excluded own prompt.\n",
    );
    fixture.role("beta", "fallback-role", "", "Fallback prompt.\n");

    for (requested, owner, body) in [
        ("reviewer", "alpha", "Own prompt.\n"),
        ("beta:reviewer", "beta", "Dependency prompt.\n"),
        ("beta@local-market:reviewer", "beta", "Dependency prompt.\n"),
        ("fallback-role", "beta", "Fallback prompt.\n"),
    ] {
        fixture.skill(&format!("{{{{ dispatch('{requested}') }}}}\n"));
        let project = fixture.load();
        let unit = alpha(&project);
        let params = defaults(&project);
        let host = package_codex();
        let lookup = RoleLookup::new(unit, &host, &params, &[]);
        let ctx = lookup.ctx();
        render::render_scoped(entry(unit), &ctx).unwrap();
        let reached = lookup.reached();
        assert_eq!(reached.len(), 1);
        assert_eq!(reached[0].identity.owner, Some(owner));
        assert_eq!(reached[0].body, body);
    }
}

#[test]
fn package_rejects_missing_excluded_undeclared_and_ambiguous_roles() {
    let fixture = CollectionFixture::new();
    fixture.file(
        "plugins/alpha/plugin.yaml",
        "dependencies: [beta, gamma, held, shadow@remote-market]\n",
    );
    fixture.file(
        "plugins/held/plugin.yaml",
        "targets: {supported: [claude-code]}\n",
    );
    fixture.role(
        "alpha",
        "local-only",
        "targets: {supported: [claude-code]}\n",
        "Local.\n",
    );
    fixture.role("beta", "shared-role", "", "Beta prompt.\n");
    fixture.role("gamma", "shared-role", "", "Gamma prompt.\n");
    fixture.role("held", "host-only", "", "Host-excluded prompt.\n");
    fixture.role("undeclared", "hidden", "", "Undeclared prompt.\n");
    fixture.role("shadow", "remote-lookalike", "", "Local namesake prompt.\n");

    let unknown = " in this unit or its declared local dependencies";
    let excluded = " is excluded for codex";
    for (requested, reason, suffix) in [
        ("does-not-exist", "unknown role", unknown),
        ("local-only", "role", excluded),
        ("held:host-only", "role", excluded),
        ("undeclared:hidden", "unknown role", unknown),
        (
            "beta@remote-market:shared-role",
            "role",
            " names a nonlocal marketplace",
        ),
        ("remote-lookalike", "unknown role", unknown),
        ("shadow:remote-lookalike", "unknown role", unknown),
        (
            "shadow@local-market:remote-lookalike",
            "unknown role",
            unknown,
        ),
        (
            "shared-role",
            "ambiguous role",
            ": beta:shared-role, gamma:shared-role",
        ),
    ] {
        assert_rejected_package_role(
            &fixture,
            requested,
            &format!("{reason} {requested:?}{suffix}"),
        );
    }
}

#[test]
fn package_rejects_a_rendered_cycle_with_both_roles_named() {
    let fixture = CollectionFixture::new();
    fixture.file("plugins/alpha/plugin.yaml", "dependencies: [beta]\n");
    fixture.file("plugins/beta/plugin.yaml", "dependencies: [alpha]\n");
    fixture.skill("{{ dispatch('first') }}\n");
    fixture.role("alpha", "first", "", "{{ dispatch('beta:second') }}\n");
    fixture.role("beta", "second", "", "{{ dispatch('alpha:first') }}\n");
    let project = fixture.load();
    let unit = alpha(&project);
    let host = package_codex();
    let params = defaults(&project);
    let lookup = RoleLookup::new(unit, &host, &params, &[]);
    let ctx = lookup.ctx();
    let error = render::render_scoped(entry(unit), &ctx).unwrap_err();
    let message = describe_dispatch_error(&error).replace('\\', "/");
    for detail in ["codex", "cycle", "first", "second", "beta/agents/second.md"] {
        assert!(message.contains(detail), "{message}");
    }
}

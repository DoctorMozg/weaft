//! A package render reaches roles in call order and keeps each role's source and beneficiary.

use super::dispatch_fixtures::{
    CollectionFixture, LaunchRoute, alpha, assert_codex_dispatch, entry, package_codex,
};
use super::fixtures::describe_dispatch_error;
use crate::render::{RenderCtx, RoleLookup};
use crate::{params, render};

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
    let gamma_source = fixture.root().join("plugins/gamma/agents/third.md");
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
        fixture.root().join("plugins/beta/agents/second.md")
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

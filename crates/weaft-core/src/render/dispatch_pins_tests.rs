//! Dispatched roles keep their own pins, and rejected pins keep the findings of the evaluated role.

use super::dispatch_fixtures::{
    CollectionFixture, LaunchRoute, alpha, assert_codex_dispatch, entry, package_codex,
};
use super::fixtures::{defaults, describe_dispatch_error};
use crate::pipeline::overrides::select;
use crate::render::{RenderCtx, RoleLookup};
use crate::{params, render};
use weaft_hosts::rules::WLC017;

fn conditional_dependency_fixture() -> CollectionFixture {
    let fixture = CollectionFixture::new();
    fixture.file(
            "plugins/alpha/plugin.yaml",
            "dependencies: [beta, unused]\nparameters: {deep: {type: string, default: alpha-default}}\n",
        );
    fixture.file(
        "plugins/beta/plugin.yaml",
        "parameters: {deep: {type: bool, default: false}}\n",
    );
    fixture.file(
        "plugins/unused/plugin.yaml",
        "parameters: {deep: {type: int, default: 0}}\n",
    );
    fixture.role("unused", "unused", "", "{{ undefined_in_unused_role }}");
    fixture.role(
            "beta",
            "reviewer",
            "targets: {codex: {model: default-model, model_reasoning_effort: low, when: {deep: {model: 'flag`model', model_reasoning_effort: high}}}}\n",
            "Source selection: {{ params.deep }}.\n",
        );
    fixture.skill("{{ dispatch('reviewer') }}\n");
    fixture
}

fn assert_pin_finding_after_failed_render(calls: &str, role: &str, reason: &str) {
    let fixture = CollectionFixture::new();
    fixture.file("plugins/alpha/plugin.yaml", "dependencies: [beta]\n");
    fixture.role(
        "beta",
        "completed",
        "targets: {codex: {model: ' rejected-model '}}\n",
        "Renderable prompt.\n",
    );
    fixture.role(
        "beta",
        "broken",
        "targets: {codex: {model: ' rejected-model '}}\n",
        "{% include 'missing-role-fragment.j2' %}\n",
    );
    fixture.skill(calls);
    let project = fixture.load();
    let unit = alpha(&project);
    let host = package_codex();
    let params = defaults(&project);
    let lookup = RoleLookup::new(unit, &host, &params, &[]);
    let ctx = lookup.ctx();
    assert!(lookup.findings().is_empty());
    for _ in 0..2 {
        let error = render::render_scoped(entry(unit), &ctx).unwrap_err();
        let error = describe_dispatch_error(&error);
        assert!(error.contains(reason), "{error}");
        assert!(
            lookup.reached().is_empty(),
            "failed render must withhold role copies"
        );
        assert_beta_model_finding(&lookup, role);
    }
}

fn assert_beta_model_finding(lookup: &RoleLookup<'_>, role: &str) {
    let findings = lookup.findings();
    let [finding] = findings.as_slice() else {
        panic!("expected one evaluated pin finding for {role}, got {findings:?}");
    };
    assert_eq!(finding.beneficiary, Some("alpha"));
    let finding = &finding.diagnostic;
    assert_eq!(finding.rule(), &WLC017);
    assert_eq!(finding.host.as_deref(), Some("codex"));
    assert_eq!(finding.plugin.as_deref(), Some("beta"));
    assert_eq!(finding.artifact.as_ref().unwrap().name, role);
    let source = finding.location.as_ref().unwrap().replace('\\', "/");
    assert_eq!(source, format!("plugins/beta/agents/{role}.md"));
    assert!(finding.message.contains("targets.codex.model"));
    assert!(finding.message.contains(" rejected-model "));
}

#[test]
fn pin_findings_survive_missing_later_dispatch() {
    assert_pin_finding_after_failed_render(
        "{{ dispatch('completed') }}{{ dispatch('unknown-later') }}",
        "completed",
        "unknown role \"unknown-later\"",
    );
}

#[test]
fn pin_findings_survive_reached_body_failure() {
    assert_pin_finding_after_failed_render(
        "{{ dispatch('broken') }}",
        "broken",
        "missing-role-fragment.j2",
    );
}

#[test]
fn rejected_source_parameter_retains_only_independent_pin_finding() {
    let fixture = conditional_dependency_fixture();
    fixture.role(
            "beta",
            "reviewer",
            "targets: {codex: {model: ' rejected-model ', model_reasoning_effort: rejected-effort, when: {deep: {model_reasoning_effort: high}}}}\n",
            "{{ unevaluated_prompt }}",
        );
    let project = fixture.load();
    let unit = alpha(&project);
    let host = package_codex();
    let flags = [params::parse_override("deep=alpha-selected").unwrap()];
    let params = params::resolve(&unit.info().parameters, &flags).unwrap();
    let lookup = RoleLookup::new(unit, &host, &params, &flags);
    let ctx = lookup.ctx();
    let claims = lookup.claims();
    assert!(claims.iter().any(|role| role.name == "reviewer"));
    assert!(lookup.reached().is_empty());
    assert!(lookup.findings().is_empty());

    for _ in 0..2 {
        let error = render::render_scoped(entry(unit), &ctx).unwrap_err();
        let message = describe_dispatch_error(&error);
        for detail in [
            "parameters for beta:reviewer",
            "deep",
            "bool",
            "alpha-selected",
        ] {
            assert!(message.contains(detail), "{message}");
        }
        assert!(!message.contains("unevaluated_prompt"), "{message}");
        assert!(lookup.reached().is_empty());
        assert_eq!(lookup.claims(), claims);
        assert_beta_model_finding(&lookup, "reviewer");
    }
}

#[test]
fn rejected_source_parameter_retains_model_finding_with_conflicting_effort() {
    let fixture = conditional_dependency_fixture();
    fixture.file(
            "plugins/beta/plugin.yaml",
            "parameters:\n  deep: {type: bool, default: false}\n  first: {type: bool, default: true}\n  second: {type: bool, default: false}\n",
        );
    fixture.role("alpha", "completed", "", "Renderable prompt.\n");
    fixture.skill("{{ dispatch('completed') }}{{ dispatch('reviewer') }}");
    fixture.role(
            "beta",
            "reviewer",
            "targets:\n  codex:\n    model: ' rejected-model '\n    when:\n      first: {model_reasoning_effort: low}\n      second: {model_reasoning_effort: rejected-effort}\n",
            "{{ unevaluated_prompt }}",
        );
    let project = fixture.load();
    let unit = alpha(&project);
    let host = package_codex();

    for second in ["second=false", "second=true"] {
        let flags = [
            params::parse_override("deep=alpha-selected").unwrap(),
            params::parse_override(second).unwrap(),
        ];
        let params = params::resolve(&unit.info().parameters, &flags).unwrap();
        let lookup = RoleLookup::new(unit, &host, &params, &flags);
        let ctx = lookup.ctx();

        let error = render::render_scoped(entry(unit), &ctx).unwrap_err();
        let message = describe_dispatch_error(&error);
        for detail in [
            "parameters for beta:reviewer",
            "deep",
            "bool",
            "alpha-selected",
        ] {
            assert!(message.contains(detail), "{second}: {message}");
        }
        assert!(
            !message.contains("unevaluated_prompt"),
            "{second}: {message}"
        );
        assert!(
            lookup.reached().is_empty(),
            "{second}: failed render must withhold even the completed role"
        );
        assert_beta_model_finding(&lookup, "reviewer");
    }
}

fn independent_pins_fixture() -> CollectionFixture {
    let fixture = CollectionFixture::new();
    fixture.file("plugins/alpha/plugin.yaml", "dependencies: [beta]\n");
    fixture.file(
        "plugins/beta/plugin.yaml",
        "parameters: {deep: {type: bool, default: true}}\n",
    );
    fixture.role(
        "beta",
        "model-only",
        "targets: {codex: {model: gpt-6.2-sol}}\n",
        "Model prompt.\n",
    );
    fixture.role(
        "beta",
        "effort-only",
        "model: opus\ntargets:\n  codex:\n    when:\n      deep: {model_reasoning_effort: xhigh}\n",
        "Effort prompt.\n",
    );
    fixture.role(
            "beta",
            "both-pins",
            "targets: {codex: {model: fixture-review-model, model_reasoning_effort: low, when: {deep: {model_reasoning_effort: medium}}}}\n",
            "Both pins prompt.\n",
        );
    fixture.skill(
        "{{ dispatch('model-only') }}\nSplit here.\n{{ dispatch('effort-only') }}\n\
             Split here.\n{{ dispatch('both-pins') }}\n",
    );
    fixture
}

#[test]
fn dependency_dispatch_resolves_explicit_pins_like_independent_source_selection() {
    let fixture = conditional_dependency_fixture();
    let project = fixture.load();
    let beneficiary = alpha(&project);
    let beta = project
        .units()
        .into_iter()
        .find(|unit| unit.plugin_name() == Some("beta"))
        .unwrap();
    let role = &beta.artifacts()[0];
    let host = package_codex();
    let overrides = [params::parse_override("deep=yes").unwrap()];

    for (flags, model, effort, deep) in [
        (&[][..], "default-model", "low", "false"),
        (&overrides[..], "flag`model", "high", "true"),
    ] {
        let caller_params = params::resolve(&beneficiary.info().parameters, flags).unwrap();
        let lookup = RoleLookup::new(beneficiary, &host, &caller_params, flags);
        assert!(
            lookup
                .claims()
                .iter()
                .any(|claim| claim.owner == Some("unused"))
        );
        assert!(lookup.reached().is_empty());
        assert!(lookup.findings().is_empty());

        let rendered = render::render_scoped(entry(beneficiary), &lookup.ctx()).unwrap();
        let reached = lookup.reached();
        let [copy] = reached.as_slice() else {
            panic!("expected only the reached Beta role");
        };

        let source_params = params::resolve(&beta.info().parameters, flags).unwrap();
        let source_ctx = RenderCtx::for_unit(beta, &host, &source_params);
        let view = select(role, host.id, &beta.info().parameters, &source_params).unwrap();
        assert_eq!(copy.body, render::render(role, &source_ctx).unwrap());
        assert_eq!(copy.body, format!("Source selection: {deep}.\n"));
        for (key, pin, value) in [
            ("model", &copy.pins.model, model),
            ("model_reasoning_effort", &copy.pins.effort, effort),
        ] {
            let pin = pin.as_ref().unwrap();
            assert_eq!(pin.value, value);
            assert_eq!(pin.authored.as_ref().unwrap(), view.leaf(key).unwrap());
        }
        assert_codex_dispatch(
            &rendered,
            LaunchRoute::ContainingSkill("reviewer"),
            Some(model),
            Some(effort),
        );
        assert!(lookup.findings().is_empty());
    }
}

#[test]
fn package_dispatch_propagates_independent_effective_pins_with_authored_paths() {
    let fixture = independent_pins_fixture();
    let project = fixture.load();
    let unit = alpha(&project);
    let host = package_codex();
    let params = defaults(&project);
    let lookup = RoleLookup::new(unit, &host, &params, &[]);
    let ctx = lookup.ctx();
    let rendered = render::render_scoped(entry(unit), &ctx).unwrap();
    let reached = lookup.reached();
    let launches: Vec<_> = rendered.split("Split here.").collect();
    let expected = [
        ("model-only", Some("gpt-6.2-sol"), None),
        ("effort-only", None, Some("xhigh")),
        ("both-pins", Some("fixture-review-model"), Some("medium")),
    ];
    assert_eq!(reached.len(), expected.len());
    assert_eq!(launches.len(), expected.len(), "{rendered}");
    for ((copy, instructions), (role, model, effort)) in reached.iter().zip(launches).zip(expected)
    {
        assert_eq!(copy.identity.name, role);
        assert_eq!(copy.identity.owner, Some("beta"));
        assert_eq!(
            copy.identity.source_path,
            fixture
                .root()
                .join(format!("plugins/beta/agents/{role}.md"))
        );
        for (pin, expected, path) in [
            (&copy.pins.model, model, "targets.codex.model"),
            (
                &copy.pins.effort,
                effort,
                "targets.codex.when.deep.model_reasoning_effort",
            ),
        ] {
            assert_eq!(pin.as_ref().map(|pin| pin.value.as_str()), expected);
            if let Some(pin) = pin {
                assert_eq!(pin.authored.as_ref().unwrap().path, path);
                assert_eq!(pin.authored.as_ref().unwrap().value.as_str(), expected);
            }
        }
        assert_codex_dispatch(
            instructions,
            LaunchRoute::ContainingSkill(role),
            model,
            effort,
        );
    }
}

#[test]
fn reached_dependency_retains_its_rejected_pin_finding_and_valid_effort() {
    let fixture = CollectionFixture::new();
    fixture.file("plugins/alpha/plugin.yaml", "dependencies: [beta]\n");
    fixture.role(
        "beta",
        "reviewer",
        "targets: {codex: {model: ' rejected-model ', model_reasoning_effort: low}}\n",
        "Dependency prompt.\n",
    );
    fixture.skill(
        "{{ dispatch('beta:reviewer') }}\n\nSecond dispatch.\n\n{{ dispatch('beta:reviewer') }}\n",
    );
    let project = fixture.load();
    let unit = alpha(&project);
    let host = package_codex();
    let params = defaults(&project);
    let lookup = RoleLookup::new(unit, &host, &params, &[]);
    let ctx = lookup.ctx();

    let rendered = render::render_scoped(entry(unit), &ctx).unwrap();
    let (first, second) = rendered.split_once("Second dispatch.").unwrap();
    for instructions in [first, second] {
        assert_codex_dispatch(
            instructions,
            LaunchRoute::ContainingSkill("reviewer"),
            None,
            Some("low"),
        );
    }
    assert!(!rendered.contains("rejected-model"), "{rendered}");
    let reached = lookup.reached();
    let [role] = reached.as_slice() else {
        panic!("repeated calls must reach a single source role");
    };
    assert_eq!(role.identity.owner, Some("beta"));
    assert_eq!(role.beneficiary, Some("alpha"));
    assert!(role.pins.model.is_none());
    assert_eq!(role.pins.effort.as_ref().unwrap().value, "low");

    assert_beta_model_finding(&lookup, "reviewer");
}

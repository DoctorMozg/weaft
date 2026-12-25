mod excluded_plugin_conditions;
mod rejected_effort_survival;

use super::*;

const COLLECTION: &str = "plugins_dir: plugins\ntargets: {supported: [codex, claude-code]}\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n";

const PLUGIN: &str = "description: Demo.\nversion: 0.1.0\nauthor: {name: Fixture}\n";

fn filtered(fixture: &Fixture, command: &str, plugin: &str) -> Run {
    let mut command = if command == "build" {
        fixture.build("dist")
    } else {
        fixture.cmd(command)
    };
    command.args(["--plugin", plugin]);
    run(command)
}

const VALID_VARIANT: &str = "plugins/a/scripts/run##codex.sh";

const MALFORMED_VARIANT: &str = "plugins/a/scripts/run##cdoex.sh";

const FAST_PARAM: &str = "parameters:\n  fast: {type: bool, default: false}\n";

const HELD_EFFORT: &str = "targets:\n  codex: {model_reasoning_effort: ultra}\n";

const FAST_ERROR: &str = "parameter `fast` expects a bool value, got `maybe`";

const B_REVIEWER_ROLE: &str = "dist/codex/plugins/b/roles/reviewer.md";

/// Plugin `a` carries a root variant file; plugin `b` a Codex role with a held effort.
fn root_variant_fixture(tag: &str) -> Fixture {
    let fixture = Fixture::new(
        tag,
        "plugins_dir: plugins\ntargets: {supported: [codex]}\nmarketplace: {name: fixture-market, owner: {name: Fixture}}\n",
    );
    fixture.write("plugins/a/plugin.yaml", PLUGIN);
    fixture.write("plugins/b/plugin.yaml", PLUGIN);
    fixture.write(VALID_VARIANT, "echo run\n");
    fixture.source(
        "plugins/b/agents/reviewer.md",
        "Reviews files.",
        HELD_EFFORT,
        "REVIEW-BODY",
    );
    fixture
}

fn published_root_variant_fixture(tag: &str) -> Fixture {
    let fixture = root_variant_fixture(tag);
    fixture.source(
        "plugins/b/skills/review.md",
        "Reviews files.",
        "",
        "Review.",
    );
    fixture
}

pub(super) fn codex_commands(fixture: &Fixture, build: Command) -> [(&'static str, Command); 3] {
    [
        ("build", build),
        ("zip", fixture.codex_zip()),
        ("preview", fixture.cmd("preview")),
    ]
}

pub(super) fn assert_fast_error(command: &str, stderr: &str) {
    assert_eq!(
        lines_with(stderr, FAST_ERROR).len(),
        1,
        "{command}: {stderr}"
    );
}

/// One WLP019 for `a`'s malformed variant beside `b`'s unchanged `held` WLC017 line.
fn assert_variant_and_effort(command: &str, stderr: &str, held: &str) {
    let variant = lines_with(stderr, "WLP019");
    assert_eq!(variant.len(), 1, "{command}: {stderr}");
    assert!(
        variant[0].starts_with("error[")
            && variant[0].contains("[a] `codex`")
            && variant[0].contains(MALFORMED_VARIANT),
        "{command}: {stderr}"
    );
    assert_eq!(lines_with(stderr, "WLC017"), [held], "{command}");
}

/// A clean build's one held-effort line for `b`, after which the Codex ZIP also exists.
fn held_effort_control(fixture: &Fixture, build: Command) -> String {
    let control = run(build);
    assert!(control.success, "{}", control.stderr);
    assert!(!control.stderr.contains("WLP019"), "{}", control.stderr);
    assert!(run(fixture.codex_zip()).success);
    held_effort_line(&control.stderr).to_owned()
}

fn held_effort_line(stderr: &str) -> &str {
    let held = effort_line(
        stderr,
        "model_reasoning_effort",
        "plugins/b/agents/reviewer.md",
    );
    assert!(held.contains("[b]"), "{stderr}");
    held
}

fn effort_line<'a>(stderr: &'a str, field: &str, source: &str) -> &'a str {
    let held = lines_with(stderr, "WLC017");
    assert_eq!(held.len(), 1, "{stderr}");
    assert!(
        held[0].contains(&format!("`targets.codex.{field}` rejected value `ultra`"))
            && held[0]
                .replace('\\', "/")
                .contains(&format!("reviewer → codex, {source}")),
        "{stderr}"
    );
    held[0]
}

fn shape_line<'a>(stderr: &'a str, field: &str, host: &str) -> &'a str {
    let shape = lines_with(stderr, "WLC016");
    assert_eq!(shape.len(), 1, "{stderr}");
    assert!(
        shape[0].contains(&format!("`targets.{host}.{field}`"))
            && shape[0].contains(&format!("reviewer → {host}")),
        "{stderr}"
    );
    shape[0]
}

//! The Mozg pipeline shapes, written once with `template_imports` and once with explicit imports.

use std::fs;
use std::path::Path;

pub const WRAPPER: &str = concat!(
    "{%- from \"weaft/ops.j2\" import approve_plan as _base -%}\n",
    "{%- macro approve_plan(question=\"Approve this plan?\", action=\"\") -%}\n",
    "{%- if params.t3 -%}\n",
    "Show the plan with `{{ \"mcp__t3-code__send_to_user\" if host.id == \"claude-code\" else \"send_to_user\" }}` before asking.\n",
    "{% endif -%}\n",
    "{%- if caller is defined -%}{{ _base(question, caller=caller) }}{%- else -%}{{ _base(question, action) }}{%- endif -%}\n",
    "{%- endmacro -%}\n",
);

const DECLARATION: &str = concat!(
    "template_imports:\n",
    "  - {from: weaft/ops.j2, names: [delegate, parallel, plugin_root, memory_dir, remember, supports]}\n",
    "  - {from: fragments/approvals.j2, names: [approve_plan]}\n",
);

const EXPLICIT: &str = concat!(
    "{%- from \"weaft/ops.j2\" import delegate, parallel, plugin_root, memory_dir, remember, supports -%}",
    "{%- from \"fragments/approvals.j2\" import approve_plan -%}{# #}",
);

const BUILD: &str = "{{ approve_plan() }}\n{% call delegate(\"pipeline-coder\", fallback=\"inline\") %}Implement WU-1.{% endcall %}";
const ORCHESTRATE: &str = "{% call parallel(fallback=\"sequential\") %}Run unit A.{% endcall %}\nScripts: `{{ plugin_root() }}/scripts`.";
const MEMORY_NOTE: &str = "{% if supports(\"memory_dir\") %}{{ remember(\"the decision\", path=memory_dir() ~ \"/MEMORY.md\") }}{% else %}{{ remember(\"the decision\") }}{% endif %}";
const CODER: &str = "Implement the unit.";
const EDIT_PROBE: &str = "Use `{{ \"Edit\" if host.id == \"claude-code\" else \"apply_patch\" }}`.";
const INSPECT_PROBE: &str =
    "Use `{{ \"Read\" if host.id == \"claude-code\" else \"read_file\" }}`.";

/// Workflow sources that must stay free of imports and host or T3 branching.
pub const WORKFLOWS: &[&str] = &[
    "plugins/mz-dev-pipe/skills/build/SKILL.md",
    "plugins/mz-dev-pipe/agents/pipeline-coder.md",
    "plugins/mz-orchestrate/skills/orchestrate/SKILL.md",
    "plugins/mz-memory/skills/memory-note/SKILL.md",
];
pub const FLAT_WORKFLOWS: &[&str] = &[
    "skills/build/SKILL.md",
    "skills/memory-note/SKILL.md",
    "agents/pipeline-coder.md",
];

/// The Mozg collection: three plugins on Claude Code and Codex.
pub fn mozg(root: &Path, declared: bool) {
    write(
        root,
        "weaft.yaml",
        &format!(
            "{}plugins_dir: plugins\ntargets: {{supported: [claude-code, codex]}}\nmarketplace: {{name: mozg, owner: {{name: mozg}}}}\n",
            manifest(declared)
        ),
    );
    write(root, "fragments/approvals.j2", WRAPPER);
    for plugin in ["mz-dev-pipe", "mz-orchestrate", "mz-memory"] {
        write(
            root,
            &format!("plugins/{plugin}/plugin.yaml"),
            &format!("description: {plugin}\nversion: 1.0.0\nauthor: {{name: mozg}}\n"),
        );
    }
    let wrap = |text: &str| body(declared, text);
    write(root, WORKFLOWS[0], &skill("build", "", &wrap(BUILD)));
    write(root, WORKFLOWS[1], &coder(&wrap(CODER)));
    write(
        root,
        WORKFLOWS[2],
        &skill("orchestrate", "", &wrap(ORCHESTRATE)),
    );
    write(
        root,
        WORKFLOWS[3],
        &skill("memory-note", "", &wrap(MEMORY_NOTE)),
    );
    write(
        root,
        "plugins/mz-dev-pipe/skills/edit/SKILL.md",
        &skill(
            "edit",
            "targets: { supported: [claude-code, codex] }\n",
            &wrap(EDIT_PROBE),
        ),
    );
}

/// The flat Mozg project on Claude Code, Codex and Antigravity.
pub fn flat_mozg(root: &Path, declared: bool) {
    write(
        root,
        "weaft.yaml",
        &format!(
            "{}targets: {{supported: [claude-code, codex, antigravity]}}\n",
            manifest(declared)
        ),
    );
    write(root, "fragments/approvals.j2", WRAPPER);
    let wrap = |text: &str| body(declared, text);
    write(root, FLAT_WORKFLOWS[0], &skill("build", "", &wrap(BUILD)));
    write(
        root,
        FLAT_WORKFLOWS[1],
        &skill("memory-note", "", &wrap(MEMORY_NOTE)),
    );
    write(root, FLAT_WORKFLOWS[2], &coder(&wrap(CODER)));
    write(
        root,
        "skills/inspect/SKILL.md",
        &skill(
            "inspect",
            "targets: { supported: [claude-code, antigravity] }\n",
            &wrap(INSPECT_PROBE),
        ),
    );
}

fn manifest(declared: bool) -> String {
    let mut text = String::from(
        "name: mozg\nversion: 0.1.0\nparameters: {t3: {type: bool, default: false, description: Use T3.}}\n",
    );
    if declared {
        text.push_str(DECLARATION);
    }
    text
}

fn body(declared: bool, text: &str) -> String {
    if declared {
        text.to_owned()
    } else {
        format!("{EXPLICIT}{text}")
    }
}

fn skill(name: &str, extra: &str, body: &str) -> String {
    format!("---\nname: {name}\ndescription: d\n{extra}---\n{body}")
}

fn coder(body: &str) -> String {
    format!("---\nname: pipeline-coder\ndescription: Implements units.\n---\n{body}")
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

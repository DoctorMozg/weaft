//! A two-plugin collection fixture for the dispatch tests.

use crate::ir::{Artifact, Project, Unit};
use crate::test_support::Tree;
use std::sync::atomic::{AtomicUsize, Ordering};
use weaft_hosts::capability::{CODEX, HostCapabilities, PluginCell};
use weaft_hosts::kind::ArtifactKind;

pub(super) struct CollectionFixture(Tree);

impl CollectionFixture {
    pub(super) fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let tag = format!("dispatch-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        Self(Tree::new(
            &tag,
            "plugins_dir: plugins\n\
                 targets: {supported: [codex, claude-code]}\n\
                 marketplace: {name: local-market, owner: {name: Test}}\n",
        ))
    }

    pub(super) fn file(&self, path: &str, contents: &str) {
        self.0.file(path, contents);
    }

    pub(super) fn skill(&self, body: &str) {
        self.file(
            "plugins/alpha/skills/entry/SKILL.md",
            &format!("---\nname: entry\ndescription: Dispatch fixture.\n---\n{body}"),
        );
    }

    pub(super) fn role(&self, owner: &str, name: &str, extra_metadata: &str, body: &str) {
        self.file(
            &format!("plugins/{owner}/agents/{name}.md"),
            &format!("---\nname: {name}\ndescription: Test role.\n{extra_metadata}---\n{body}"),
        );
    }

    pub(super) fn load(&self) -> Project {
        self.0.load().unwrap()
    }
}

pub(super) fn package_codex() -> HostCapabilities {
    let mut host = CODEX;
    host.kinds.0[ArtifactKind::Subagent.index()].plugin =
        PluginCell::reference_file("roles/{name}.md");
    host
}

pub(super) fn alpha(project: &Project) -> Unit<'_> {
    project
        .units()
        .into_iter()
        .find(|unit| unit.plugin_name() == Some("alpha"))
        .unwrap()
}

pub(super) fn entry(unit: Unit<'_>) -> &Artifact {
    unit.artifacts()
        .iter()
        .find(|artifact| artifact.frontmatter.name == "entry")
        .unwrap()
}

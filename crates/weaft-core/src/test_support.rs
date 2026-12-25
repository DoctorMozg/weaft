//! Builders shared by the unit tests of this crate.

use crate::diag::WeftError;
use crate::ir::{Artifact, Project, ProjectInfo};
use crate::parse::load_project;
use crate::plugin::{Collection, Plugin, PluginManifest};
use std::fs;
use std::path::{Path, PathBuf};

/// A temp project tree, removed on drop.
pub(crate) struct Tree(PathBuf);

impl Tree {
    /// A project named `d` with `manifest_tail` appended to its `weaft.yaml`.
    pub(crate) fn new(tag: &str, manifest_tail: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("weaft-plugin-tree-{tag}-{}", std::process::id()));
        drop(fs::remove_dir_all(&root));
        fs::create_dir_all(&root).unwrap();
        let tree = Self(root);
        tree.file(
            "weaft.yaml",
            &format!("name: d\nversion: 0.1.0\n{manifest_tail}"),
        );
        tree
    }

    /// The default collection: `plugins_dir: plugins` plus `manifest_tail`.
    pub(crate) fn collection(tag: &str, manifest_tail: &str) -> Self {
        Self::new(tag, &format!("plugins_dir: plugins\n{manifest_tail}"))
    }

    pub(crate) fn root(&self) -> &Path {
        &self.0
    }

    pub(crate) fn file(&self, rel: &str, contents: &str) -> &Self {
        let path = self.0.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
        self
    }

    pub(crate) fn dir(&self, rel: &str) -> &Self {
        fs::create_dir_all(self.0.join(rel)).unwrap();
        self
    }

    /// A prose file with valid frontmatter named after its stem.
    pub(crate) fn prose(&self, rel: &str) -> &Self {
        let stem = Path::new(rel).file_stem().unwrap().to_str().unwrap();
        let stem = if stem == "SKILL" {
            Path::new(rel)
                .parent()
                .and_then(Path::file_name)
                .and_then(|s| s.to_str())
                .unwrap()
        } else {
            stem
        };
        self.file(
            rel,
            &format!("---\nname: {stem}\ndescription: About {stem}.\n---\nBody of {stem}.\n"),
        )
    }

    pub(crate) fn load(&self) -> Result<Project, WeftError> {
        load_project(&self.0)
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.0));
    }
}

/// A prose artifact with `frontmatter` YAML (beyond `name`/`description`) and `body`.
pub(crate) fn prose(
    kind: weaft_hosts::kind::ArtifactKind,
    name: &str,
    frontmatter: &str,
    body: &str,
) -> Artifact {
    Artifact {
        kind,
        frontmatter: yaml_serde::from_str(&format!(
            "name: {name}\ndescription: {name} description\n{frontmatter}"
        ))
        .expect("valid fixture frontmatter"),
        body: body.to_owned(),
        source_path: format!("{name}.md").into(),
    }
}

/// A collection rooted at `root` with `plugins_dir: plugins` and the given plugins, each with a
/// default `plugin.yaml` and the project's info minus the project-only singletons.
pub(crate) fn collection_project(root: &Path, plugins: &[(&str, Vec<Artifact>)]) -> Project {
    let info: ProjectInfo =
        yaml_serde::from_str("name: fx\nversion: 0.1.0\nplugins_dir: plugins\n")
            .expect("valid fixture manifest");
    let mut plugins: Vec<Plugin> = plugins
        .iter()
        .map(|(name, artifacts)| Plugin {
            name: (*name).to_owned(),
            dir: root.join("plugins").join(name),
            manifest: PluginManifest::default(),
            info: ProjectInfo {
                settings: None,
                ignore: Vec::new(),
                plugin: None,
                ..info.clone()
            },
            artifacts: artifacts.clone(),
            shadowed_skills: Vec::new(),
            root_files: Default::default(),
        })
        .collect();
    plugins.sort_by(|a, b| a.name.cmp(&b.name));
    Project {
        info,
        artifacts: Vec::new(),
        root: root.to_path_buf(),
        collection: Some(Collection {
            plugins_dir: root.join("plugins"),
            marketplace: None,
            shared_resources: Vec::new(),
            plugins,
        }),
        warnings: Vec::new(),
    }
}

/// A file-backed artifact with a name, a description and nothing else.
pub(crate) fn artifact(kind: weaft_hosts::kind::ArtifactKind, name: &str) -> Artifact {
    Artifact {
        source_path: format!("{}/{name}.md", kind.as_str()).into(),
        ..prose(kind, name, "", "")
    }
}

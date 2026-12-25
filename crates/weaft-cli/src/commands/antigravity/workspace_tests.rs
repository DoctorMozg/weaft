use super::*;
use std::fs;

fn write(root: &Path, relative: &str, text: &str) {
    let file = root.join(relative);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

#[test]
fn projection_requires_the_qualified_role_and_all_three_skills() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    write(
        &root,
        "weaft.yaml",
        "name: mozg-pipelines\nversion: 0.0.0\nplugins_dir: plugins\n",
    );
    write(
        &root,
        "plugins/mz-workspace/plugin.yaml",
        "version: 0.0.0\n",
    );
    write(&root, "plugins/other/plugin.yaml", "version: 0.0.0\n");
    for (name, path) in SKILLS {
        write(
            &root,
            path,
            &format!("---\nname: {name}\ndescription: Fixture skill\n---\nBody\n"),
        );
    }
    write(
        &root,
        ROLE_FILE,
        &format!("---\nname: {ROLE}\ndescription: Fixture agent\n---\nBody\n"),
    );

    let project = crate::compile::load(&root).unwrap();
    let projected = project_workspace(project).unwrap();
    assert_eq!(projected.units().len(), 2);
    assert_eq!(projected.units()[1].artifacts().len(), 4);

    write(
        &root,
        "plugins/mz-workspace/agents/other.md",
        "---\nname: other\ndescription: An unapproved role\n---\nBody\n",
    );
    let project = crate::compile::load(&root).unwrap();
    let error = project_workspace(project).unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "expected exactly the qualified workspace skills and child worker"
    );

    fs::remove_file(root.join("plugins/mz-workspace/agents/other.md")).unwrap();
    fs::rename(
        root.join(ROLE_FILE),
        root.join("plugins/mz-workspace/agents/different-origin.md"),
    )
    .unwrap();
    let project = crate::compile::load(&root).unwrap();
    let error = project_workspace(project).unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "expected exactly the qualified workspace skills and child worker"
    );
}

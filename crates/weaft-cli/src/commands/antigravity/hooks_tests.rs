use super::{
    Approval, COMMAND_ADAPTER, Members, PackageApproval, collect_packages, inventory, stage,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

const SOURCE: &str = r#"{"hooks":{"SessionStart":[{"matcher":"startup|clear|compact","hooks":[{"type":"command","command":"${CLAUDE_PLUGIN_ROOT}/scripts/start.sh","targets":{"antigravity":{"adapt":true}}}]}]}}"#;
const GENERATED: &str = r#"{
  "review-kit": {
    "SessionStart": [
      {
        "type": "command",
        "command": "python3 \"./scripts/weaft-adapter.py\" antigravity 'SessionStart' 'startup|clear|compact' 'scripts/start.sh' 600",
        "timeout": 601
      }
    ]
  }
}
"#;
const SCRIPT: &[u8] = b"#!/bin/sh\nexit 0\n";
const HELPER: &[u8] = b"#!/bin/sh\n# helper\n";

fn write(root: &Path, path: &str, data: impl AsRef<[u8]>) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, data).unwrap();
}

fn sha(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn fixture(root: &Path) -> Approval {
    write(
        root,
        "weaft.yaml",
        "name: fixture\nversion: 1.0.0\nplugins_dir: plugins\n",
    );
    write(root, "plugins/review-kit/plugin.yaml", "version: 1.0.0\n");
    write(root, "plugins/review-kit/hooks/hooks.json", SOURCE);
    write(root, "plugins/review-kit/scripts/start.sh", SCRIPT);
    write(root, "plugins/review-kit/scripts/lib/helper.sh", HELPER);
    let members = Members::from([
        ("hooks.json".into(), GENERATED.as_bytes().into()),
        ("scripts/start.sh".into(), SCRIPT.into()),
        ("scripts/lib/helper.sh".into(), HELPER.into()),
        ("scripts/weaft-adapter.py".into(), COMMAND_ADAPTER.into()),
    ]);
    Approval {
        adapter_sha256: sha(COMMAND_ADAPTER),
        packages: BTreeMap::from([(
            "review-kit".into(),
            PackageApproval {
                hook_source: sha(SOURCE.as_bytes()),
                emitted_hooks: sha(GENERATED.as_bytes()),
                replay_files: sha(inventory(&members).as_bytes()),
            },
        )]),
    }
}

#[test]
fn packages_only_pinned_members_in_a_fresh_directory() {
    let root = tempfile::tempdir().unwrap();
    let approval = fixture(root.path());
    write(
        root.path(),
        "plugins/review-kit/agents/restricted.md",
        "---\nname: restricted\ndescription: Restricted role.\ntools: [Read]\n---\nRead only.\n",
    );
    write(
        root.path(),
        "plugins/review-kit/README.md",
        "Unrelated file.",
    );
    let project = crate::compile::load(root.path()).unwrap();
    let members = collect_packages(&project, &approval).unwrap();
    assert_eq!(members.len(), 5);
    let out = root.path().join("stage");
    stage(&out, &members).unwrap();
    let plugin = out.join("plugins/review-kit");
    assert_eq!(
        std::fs::read_to_string(plugin.join("hooks.json")).unwrap(),
        GENERATED
    );
    assert!(!plugin.join("agents").exists());
    assert!(!plugin.join("README.md").exists());
    assert!(
        stage(&out, &members)
            .unwrap_err()
            .to_string()
            .contains("output already exists")
    );
}

#[test]
fn rejects_modified_source_adapter_command_and_selected_scripts() {
    let root = tempfile::tempdir().unwrap();
    let mut approval = fixture(root.path());
    let project = crate::compile::load(root.path()).unwrap();
    approval.adapter_sha256 = sha(b"changed adapter");
    assert!(
        collect_packages(&project, &approval)
            .unwrap_err()
            .to_string()
            .contains("command adapter")
    );

    approval.adapter_sha256 = sha(COMMAND_ADAPTER);
    approval
        .packages
        .get_mut("review-kit")
        .unwrap()
        .emitted_hooks = sha(b"changed commands");
    let error = collect_packages(&project, &approval).unwrap_err();
    assert!(format!("{error:?}").contains("generated hooks.json"));

    let approval = fixture(root.path());
    write(
        root.path(),
        "plugins/review-kit/scripts/lib/helper##antigravity.sh",
        b"changed helper",
    );
    let project = crate::compile::load(root.path()).unwrap();
    let error = collect_packages(&project, &approval).unwrap_err();
    assert!(format!("{error:?}").contains("installed hooks and script inventory"));

    write(
        root.path(),
        "plugins/review-kit/hooks/hooks.json",
        format!("{SOURCE}\n"),
    );
    let error = collect_packages(&project, &approval).unwrap_err();
    assert!(format!("{error:?}").contains("authored hook source"));
}

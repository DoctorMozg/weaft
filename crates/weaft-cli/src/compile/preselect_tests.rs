use super::unit_params;
use std::collections::BTreeMap;
use std::path::PathBuf;
use weaft_core::ir::{Collection, Plugin, PluginManifest};
use weaft_core::ir::{Parameter, Project, ProjectInfo, Targets, Unit};
use weaft_core::params::ParamValue;

fn info(parameters: BTreeMap<String, Parameter>) -> ProjectInfo {
    ProjectInfo {
        name: "fx".into(),
        version: "0.1.0".into(),
        description: String::new(),
        meta: Default::default(),
        targets: Targets::default(),
        parameters,
        model_profiles: BTreeMap::new(),
        template_imports: Vec::new(),
        shared_resources: Vec::new(),
        settings: None,
        mcp_servers: BTreeMap::new(),
        ignore: Vec::new(),
        plugin: None,
        lint: None,
        plugins_dir: None,
        marketplace: None,
    }
}

#[test]
fn unit_params_override_wins() {
    let strictness = Parameter::String {
        default: Some("high".into()),
        description: None,
    };
    let alpha = Plugin {
        name: "alpha".into(),
        dir: PathBuf::from("/r/plugins/alpha"),
        manifest: PluginManifest::default(),
        info: info(BTreeMap::from([("strictness".to_owned(), strictness)])),
        artifacts: Vec::new(),
        shadowed_skills: Vec::new(),
        root_files: Default::default(),
    };
    let project = Project {
        info: info(BTreeMap::new()),
        artifacts: Vec::new(),
        root: PathBuf::from("/r"),
        collection: Some(Collection {
            plugins_dir: PathBuf::from("/r/plugins"),
            marketplace: None,
            shared_resources: Vec::new(),
            plugins: vec![alpha],
        }),
        warnings: Vec::new(),
    };
    let unit: Unit<'_> = project.units()[1];
    let string = |s: &str| ParamValue::String(s.to_owned());

    let defaults = unit_params(unit, &[]).unwrap();
    assert_eq!(defaults.get("strictness"), Some(&string("high")));

    let low = unit_params(unit, &[("strictness".into(), "low".into())]).unwrap();
    assert_eq!(low.get("strictness"), Some(&string("low")));

    let extra = unit_params(unit, &[("mode".into(), "fast".into())]).unwrap();
    assert_eq!(extra.get("mode"), Some(&string("fast")));
    assert_eq!(extra.get("strictness"), Some(&string("high")));
}

use super::*;

fn decl() -> BTreeMap<String, Parameter> {
    let mut m = BTreeMap::new();
    m.insert(
        "project_name".to_string(),
        Parameter::String {
            default: Some("unknown".to_string()),
            description: None,
        },
    );
    m.insert(
        "strict".to_string(),
        Parameter::Bool {
            default: Some(false),
            description: None,
        },
    );
    m
}

#[test]
fn defaults_applied() {
    let r = resolve(&decl(), &[]).unwrap();
    assert_eq!(r["project_name"], ParamValue::String("unknown".into()));
    assert_eq!(r["strict"], ParamValue::Bool(false));
}

#[test]
fn override_coerces_bool() {
    let ov = vec![("strict".to_string(), "true".to_string())];
    let r = resolve(&decl(), &ov).unwrap();
    assert_eq!(r["strict"], ParamValue::Bool(true));
}

#[test]
fn bad_bool_errors() {
    let ov = vec![("strict".to_string(), "maybe".to_string())];
    let err = resolve(&decl(), &ov).unwrap_err();
    assert!(
        matches!(&err, WeftError::ParamType { name, expected: "bool", got }
            if name == "strict" && got == "maybe"),
        "{err:?}"
    );
}

#[test]
fn parse_override_splits() {
    assert_eq!(
        parse_override("a=b=c").unwrap(),
        ("a".to_string(), "b=c".to_string())
    );
    let err = parse_override("nokey").unwrap_err();
    assert!(
        matches!(&err, WeftError::BadParam { raw } if raw == "nokey"),
        "{err:?}"
    );
}

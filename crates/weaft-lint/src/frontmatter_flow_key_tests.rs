use super::parse;

#[test]
fn root_flow_keys_have_locations_but_nested_keys_and_scalar_text_do_not() {
    let compact = parse(
        "---\n{details: {shadow: hidden}, prose: 'fake: text, stray', name: top, 'description': example}\n---\n",
    )
    .expect("leading frontmatter");
    assert_eq!(compact.key_line("name"), Some(2));
    assert_eq!(compact.key_line("description"), Some(2));
    for non_key in ["shadow", "fake", "stray"] {
        assert_eq!(compact.key_line(non_key), None);
    }

    let shorthand = parse(concat!(
        "---\n",
        "{\n",
        "  details: {name: hidden},\n",
        "  prose: 'name, other',\n",
        "  name # plain shorthand\n",
        "  , 'other' # quoted shorthand\n",
        "}\n",
        "---\n",
    ))
    .expect("leading frontmatter");
    assert_eq!(shorthand.key_line("name"), Some(5));
    assert_eq!(shorthand.key_line("other"), Some(6));
}

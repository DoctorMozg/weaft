use super::*;

const CLAUDE_INDEX: &str = "claude-code/.claude-plugin/marketplace.json";

const REVIEW_LISTING: &str = "\
category: shared-category
display_name: Manifest Review
keywords: [manifest]
marketplace_entry:
  description: Listing description.
  display_name: Listing Review
  category: listing-category
  author: {name: Listing Author, url: https://example.com/author}
  homepage: https://example.com/home
  repository: https://example.com/source
  license: MIT
  keywords: []
  tags: [workflow, review]
  strict: false
  default_enabled: false
";

#[test]
fn distinct_claude_listing_keeps_strict_false_with_packaged_skill() {
    let project = Collection::new("claude-code, codex", "");
    project.plugin("review", REVIEW_LISTING, true);
    project.plugin("helper", "marketplace_entry: {strict: true}\n", true);
    let diagnostics = approved(&project.run("build", &[]));
    assert_eq!(
        project.json(CLAUDE_INDEX),
        json!({
            "name": "fixture-market",
            "owner": {"name": "Fixture"},
            "plugins": [
                {
                    "name": "helper", "description": "Reviews files.",
                    "source": "./plugins/helper", "version": "1.0.0", "strict": true
                },
                {
                    "name": "review", "description": "Listing description.",
                    "displayName": "Listing Review", "category": "listing-category",
                    "author": {"name": "Listing Author", "url": "https://example.com/author"},
                    "homepage": "https://example.com/home", "repository": "https://example.com/source",
                    "license": "MIT", "keywords": [], "tags": ["workflow", "review"],
                    "strict": false, "defaultEnabled": false,
                    "source": "./plugins/review", "version": "1.0.0"
                }
            ]
        })
    );
    assert_eq!(
        project.json(CLAUDE_MANIFEST),
        json!({
            "name": "review", "version": "1.0.0", "description": "Reviews files.",
            "displayName": "Manifest Review", "keywords": ["manifest"], "author": {"name": "Fixture"}
        })
    );
    assert!(
        project
            .out("claude-code/plugins/review/skills/review/SKILL.md")
            .is_file()
    );
    assert_eq!(
        project.json(CODEX_INDEX)["plugins"][1],
        json!({
            "name": "review", "description": "Reviews files.", "version": "1.0.0",
            "source": {"path": "./plugins/review", "source": "local"}
        })
    );
    assert!(
        diagnostics.lines().any(|line| line.contains(DROP_LINE)
            && line.contains("codex")
            && line.contains("marketplace_entry.strict")
            && line.contains("`helper`, `review`")),
        "{diagnostics}"
    );
}

#[test]
fn claude_listing_rejects_component_fields_and_untyped_values() {
    let project = Collection::new("claude-code", "");
    for (key, value) in [
        ("source", "./another-package"),
        ("commands", "[]"),
        ("agents", "[]"),
        ("skills", "[]"),
        ("hooks", "{}"),
        ("outputStyles", "[]"),
        ("themes", "[]"),
        ("description", "12"),
        ("keywords", "[true]"),
        ("tags", "'a single string'"),
        ("strict", "'false'"),
        ("default_enabled", "12"),
    ] {
        project.plugin(
            "review",
            &format!("marketplace_entry: {{ {key}: {value} }}\n"),
            true,
        );
        let outcome = project.run("build", &[]);
        let diagnostics = log(&outcome);
        assert!(!outcome.status.success(), "{key}: {diagnostics}");
        assert!(
            diagnostics.contains("marketplace_entry") && diagnostics.contains(key),
            "{key}: {diagnostics}"
        );
        assert!(!project.out(CLAUDE_INDEX).exists());
    }
}

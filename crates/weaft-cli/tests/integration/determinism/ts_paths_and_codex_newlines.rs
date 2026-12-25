use super::*;

/// Verify a generated `.ts` file embeds no raw backslashes outside JSON string literals,
/// no invalid JSON escapes, and no decoded backslashes (e.g. escaped Windows paths) inside
/// double-quoted JSON string literals.
fn check_ts_backslashes(text: &str) -> Result<(), String> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                if bytes[i] == b'\\' {
                    return Err(format!("raw backslash in TS line comment at byte {i}"));
                }
                i += 1;
            }
        } else if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i < bytes.len() {
                if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                    i += 2;
                    break;
                }
                if bytes[i] == b'\\' {
                    return Err(format!("raw backslash in TS block comment at byte {i}"));
                }
                i += 1;
            }
        } else if bytes[i] == b'"' {
            i = scan_ts_json_string(text, i)?;
        } else if bytes[i] == b'\\' {
            return Err(format!(
                "raw backslash outside TS string literal at byte {i}"
            ));
        } else {
            i += 1;
        }
    }
    Ok(())
}

/// Scan a double-quoted JSON string literal starting at `start`, validate its JSON escapes,
/// reject any decoded backslash, and return the byte index immediately after the closing quote.
fn scan_ts_json_string(text: &str, start: usize) -> Result<usize, String> {
    let bytes = text.as_bytes();
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                if i + 1 >= bytes.len() {
                    return Err(format!(
                        "unterminated escape in TS string literal at byte {start}"
                    ));
                }
                i += 2;
            },
            b'"' => {
                let slice = &text[start..=i];
                let decoded: String = serde_json::from_str(slice).map_err(|err| {
                    format!("invalid JSON string literal `{slice}` at byte {start}: {err}")
                })?;
                if decoded.contains('\\') {
                    return Err(format!(
                        "TS string literal `{slice}` decodes to contain a backslash"
                    ));
                }
                return Ok(i + 1);
            },
            b'\n' | b'\r' => {
                return Err(format!("unterminated TS string literal at byte {start}"));
            },
            _ => i += 1,
        }
    }
    Err(format!("unterminated TS string literal at byte {start}"))
}

const REVIEW_AGENT_PHASE_FIXTURE: &str = concat!(
    "---\nname: review\ndescription: Review changes.\n---\n",
    "Review changes.\n",
    "{% set phase %}{% include 'phases/check.md' %}{% endset %}",
    "Captured: {{ phase | length }}",
);

fn write_agent_newline_fixture(root: &Path) {
    use std::fs;

    let plugin = root.join("plugins/reviewer");
    fs::create_dir_all(plugin.join("agents")).unwrap();
    fs::create_dir_all(plugin.join("phases")).unwrap();
    fs::create_dir_all(plugin.join("skills")).unwrap();
    fs::write(
        plugin.join("skills/check.md"),
        "---\nname: check\ndescription: Check changes.\n---\nCheck changes.\n",
    )
    .unwrap();
    fs::write(
        root.join("weaft.yaml"),
        "name: newline-fixture\nversion: 0.1.0\nplugins_dir: plugins\ntargets:\n  supported: [codex, opencode]\nmarketplace: {name: newline-test, owner: {name: Tester}}\n",
    )
    .unwrap();
    fs::write(
        plugin.join("plugin.yaml"),
        "description: Reviewer plugin.\nversion: 1.0.0\nauthor:\n  name: Reviewer\n",
    )
    .unwrap();
}

#[test]
fn two_plugin_build_is_deterministic() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugin-collection");
    let out_a = unique_out("plugin-collection-a");
    let out_b = unique_out("plugin-collection-b");

    for out in [&out_a, &out_b] {
        weaft()
            .args(["build", "--manifest-path"])
            .arg(&fixture)
            .arg("--out")
            .arg(out)
            .assert()
            .success();
    }

    let tree_a = collect_tree(&out_a);
    let tree_b = collect_tree(&out_b);
    assert!(!tree_a.is_empty());
    assert_eq!(tree_a, tree_b, "two builds must be byte-identical");

    for (rel, bytes) in &tree_a {
        let text = String::from_utf8(bytes.clone())
            .unwrap_or_else(|_| panic!("emitted `{rel}` must be valid UTF-8"));
        assert!(!text.contains("/home/"), "`{rel}` embeds /home/");
        assert!(
            !text.contains(&out_a.to_string_lossy().to_string()),
            "`{rel}` embeds --out dir"
        );
        assert!(
            !contains_windows_drive_letter(&text),
            "`{rel}` embeds Windows drive letter"
        );
        if Path::new(rel)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ts"))
        {
            if let Err(reason) = check_ts_backslashes(&text) {
                panic!("`{rel}` failed TS backslash check: {reason}");
            }
        } else {
            assert!(!text.contains('\\'), "`{rel}` embeds backslash");
        }
        assert!(
            first_iso_date(&text).is_none(),
            "`{rel}` embeds ISO date: {:?}",
            first_iso_date(&text)
        );
    }

    drop(std::fs::remove_dir_all(&out_a));
    drop(std::fs::remove_dir_all(&out_b));
}

#[test]
fn ts_backslash_check_rejects_raw_windows_path_in_comment() {
    let ts = "// generated\\new\\reports\nexport default {};\n";
    assert_eq!(
        check_ts_backslashes(ts),
        Err("raw backslash in TS line comment at byte 12".to_owned())
    );

    let block = "/* generated\\new\\reports */\nexport default {};\n";
    assert_eq!(
        check_ts_backslashes(block),
        Err("raw backslash in TS block comment at byte 12".to_owned())
    );
}

#[test]
fn ts_backslash_check_accepts_valid_json_escapes() {
    let ts = "// Generated by weaft.\nconst msg = \"line1\\n\\\"quoted\\\"\\r\\t\\u0001\";\n";
    assert_eq!(check_ts_backslashes(ts), Ok(()));
}

#[test]
fn ts_backslash_check_rejects_escaped_windows_path_in_string() {
    let ts = "const path = \"foo\\\\bar\";\n";
    assert_eq!(
        check_ts_backslashes(ts),
        Err("TS string literal `\"foo\\\\bar\"` decodes to contain a backslash".to_owned())
    );

    let invalid_escape = "const bad = \"foo\\qbar\";\n";
    let error = check_ts_backslashes(invalid_escape).unwrap_err();
    assert!(
        error.starts_with("invalid JSON string literal `\"foo\\qbar\"` at byte 12: "),
        "{error}"
    );
}

#[test]
fn encoded_agent_prompts_and_sourcemap_match_across_line_endings() {
    use std::fs;
    use weaft_hosts::sourcemap::{SourceMap, fnv1a64_hex, sidecar_path};

    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    write_agent_newline_fixture(root);
    let plugin = root.join("plugins/reviewer");
    let build = |ending: &str, output_name: &str| {
        fs::write(plugin.join("phases/check.md"), format!("Phase{ending}")).unwrap();
        fs::write(
            plugin.join("agents/review.md"),
            format!("{REVIEW_AGENT_PHASE_FIXTURE}{ending}"),
        )
        .unwrap();
        let out = root.join(output_name);
        weaft()
            .args(["build", "--sourcemap", "--manifest-path"])
            .arg(root)
            .arg("--out")
            .arg(&out)
            .assert()
            .success();
        out
    };
    let lf = build("\n", "lf");
    let crlf = build("\r\n", "crlf");

    let codex_path = "codex/plugins/reviewer/roles/review.md";
    let codex_lf = fs::read_to_string(lf.join(codex_path)).unwrap();
    let codex_crlf = fs::read_to_string(crlf.join(codex_path)).unwrap();
    assert_eq!(codex_lf, "Review changes.\nCaptured: 6\n");
    assert_eq!(codex_crlf, codex_lf);

    let opencode_path = "opencode/plugins/reviewer/index.ts";
    let opencode_lf = fs::read_to_string(lf.join(opencode_path)).unwrap();
    let opencode_crlf = fs::read_to_string(crlf.join(opencode_path)).unwrap();
    assert!(opencode_lf.contains(r#"system: "Review changes.\nCaptured: 6\n""#));
    assert_eq!(opencode_crlf, opencode_lf);

    let read_map = |out| {
        SourceMap::from_json(&fs::read_to_string(sidecar_path(out, "codex")).unwrap()).unwrap()
    };
    let map = read_map(&lf);
    let agent = map
        .files
        .iter()
        .find(|file| file.path == "plugins/reviewer/roles/review.md")
        .unwrap();
    assert_eq!(agent.fnv1a64, fnv1a64_hex(codex_lf.as_bytes()));
    assert_eq!(read_map(&crlf), map);
}

#[test]
fn codex_merged_sections_with_newlines_pass_one_byte_below_cap() {
    assert_codex_newline_boundary(32_767);
}

#[test]
fn codex_merged_sections_with_newlines_pass_at_cap() {
    assert_codex_newline_boundary(32_768);
}

#[test]
fn codex_frontmatter_blank_line_keeps_lf_and_crlf_at_cap() {
    let body = "x".repeat(32_767);
    let expected = format!("{body}\n");
    for ending in ["\n", "\r\n"] {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path();
        std::fs::create_dir(root.join("instructions")).unwrap();
        let source = [
            "---",
            "name: boundary",
            "description: Boundary section.",
            "---",
            "",
            &body,
            "",
        ]
        .join(ending);
        std::fs::write(root.join("instructions/boundary.md"), source).unwrap();
        assert_newline_boundary(root, "codex", "AGENTS.md", &expected, 32_768);
    }
}

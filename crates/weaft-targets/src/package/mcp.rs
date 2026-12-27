//! The verified subset of Codex package MCP declarations.

use super::syntax::is_valid_mcp_url;
use weaft_core::diag::Diagnostic;
use weaft_core::ir::{Artifact, SINGLETON_KEY};
use weaft_core::pipeline::map::MappedFields;
use weaft_hosts::rules::WLP006;
use yaml_serde::{Mapping, Value};

pub(crate) fn preflight(artifact: &Artifact) -> Vec<Diagnostic> {
    let servers = artifact.frontmatter.fields[SINGLETON_KEY]["mcpServers"]
        .as_mapping()
        .expect("the MCP singleton contains a server map");
    servers
        .iter()
        .filter_map(|(name, entry)| {
            let name = name.as_str().expect("server names are strings");
            validate(name, entry).err().map(|reason| {
                Diagnostic::error(
                    &WLP006,
                    format!("cannot emit `mcp_servers.{name}` in a Codex package: {reason}"),
                )
                .with_host("codex")
            })
        })
        .collect()
}

fn validate(name: &str, entry: &Value) -> Result<(), String> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err("expected a server identifier".into());
    }
    let fields = entry
        .as_mapping()
        .ok_or_else(|| "expected a server object".to_owned())?;
    let remote = match fields.get("type") {
        None => fields.contains_key("url"),
        Some(value) if value.as_str() == Some("stdio") => false,
        Some(value) if value.as_str() == Some("http") => true,
        Some(_) => return Err("`type` must be stdio or http".into()),
    };
    for key in fields.keys() {
        let key = key
            .as_str()
            .ok_or_else(|| "expected string field names".to_owned())?;
        let supported = if remote {
            matches!(key, "type" | "url")
        } else {
            matches!(key, "type" | "command" | "args" | "env")
        };
        if !supported {
            return Err(format!("unsupported field `{key}`"));
        }
    }
    if remote {
        if !fields
            .get("url")
            .and_then(literal)
            .is_some_and(is_valid_mcp_url)
        {
            return Err("`url` must be a literal HTTP(S) URL without credentials".into());
        }
    } else {
        validate_stdio(fields)?;
    }
    Ok(())
}

fn validate_stdio(fields: &Mapping) -> Result<(), String> {
    if fields
        .get("command")
        .and_then(literal)
        .is_none_or(|command| command.trim().is_empty())
    {
        return Err("`command` must be a nonempty literal string".into());
    }
    if fields.get("args").is_some_and(|args| {
        !args
            .as_sequence()
            .is_some_and(|args| args.iter().all(|arg| literal(arg).is_some()))
    }) {
        return Err("`args` must be a list of literal strings".into());
    }
    if fields.get("env").is_some_and(|env| {
        !env.as_mapping().is_some_and(|env| {
            env.iter().all(|(key, value)| {
                key.as_str()
                    .is_some_and(|key| !key.is_empty() && !key.contains(['\0', '=']))
                    && literal(value).is_some()
            })
        })
    }) {
        return Err("`env` must map names to literal strings".into());
    }
    Ok(())
}

fn literal(value: &Value) -> Option<&str> {
    value
        .as_str()
        .filter(|text| !text.contains("${") && !text.contains('\0'))
}

pub(crate) fn remove_transport_type(fields: &mut MappedFields) {
    for (field, value) in fields {
        if field == "mcpServers" {
            for server in value
                .as_mapping_mut()
                .expect("validated server map")
                .values_mut()
            {
                server
                    .as_mapping_mut()
                    .expect("validated server object")
                    .remove("type");
            }
        }
    }
}

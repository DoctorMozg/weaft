use super::{Document, Omission, paths};
use miette::{Result, bail, miette};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

const HOOKS_PATH: &str = "hooks/hooks.json";
const MCP_PATH: &str = ".mcp.json";

pub(super) fn hooks(
    root: &Path,
    manifest: Option<&Map<String, Value>>,
    entry: Option<&Map<String, Value>>,
    omissions: &mut Vec<Omission>,
) -> Result<(Vec<Document>, Vec<PathBuf>)> {
    let mut defaults = Vec::new();
    if let Some(value) = paths::optional_object(root, Path::new(HOOKS_PATH))? {
        defaults.extend(hook_file(HOOKS_PATH.into(), value, omissions)?);
    }
    let explicit = manifest.and_then(|value| value.get("hooks"));
    let mut documents = Vec::new();
    for value in forms(explicit) {
        match value {
            Value::String(raw) if raw.contains("://") => {
                omissions.push(Omission::field(
                    "hooks",
                    "remote hook files are unsupported",
                ));
            },
            Value::String(raw) => {
                let path = paths::declared(raw, "hooks")?;
                if defaults
                    .iter()
                    .chain(&documents)
                    .any(|doc: &Document| doc.path.as_ref() == Some(&path))
                {
                    continue;
                }
                let value = required_object(root, &path, "hooks")?;
                documents.extend(hook_file(path, value, omissions)?);
            },
            Value::Object(events) => {
                check_events(events, "manifest hooks")?;
                documents.extend(inline_hooks(events.clone()));
            },
            _ => omissions.push(Omission::field(
                "hooks",
                "expected a local JSON path or event map",
            )),
        }
    }
    let mut materialized_sources = Vec::new();
    if let Some(events) = entry
        .and_then(|entry| entry.get("hooks"))
        .and_then(Value::as_object)
    {
        check_events(events, "marketplace entry hooks")?;
        if !events.is_empty() {
            documents = merge_entry_hooks(documents, events, &mut materialized_sources, omissions)
                .into_iter()
                .collect();
        }
    }
    defaults.extend(documents);
    Ok((defaults, materialized_sources))
}

fn merge_entry_hooks(
    documents: Vec<Document>,
    overrides: &Map<String, Value>,
    materialized_sources: &mut Vec<PathBuf>,
    omissions: &mut Vec<Omission>,
) -> Option<Document> {
    let mut events = Map::new();
    for doc in documents {
        let Value::Object(mut body) = doc.value else {
            unreachable!("validated hook document");
        };
        if let Some(Value::Object(config)) = body.remove("hooks") {
            for (event, matchers) in config {
                let Value::Array(mut matchers) = matchers else {
                    unreachable!("validated hook matcher array");
                };
                events
                    .entry(event)
                    .or_insert_with(|| Value::Array(Vec::new()))
                    .as_array_mut()
                    .expect("collection contains matcher arrays")
                    .append(&mut matchers);
            }
        }
        if let Some(path) = doc.path {
            for field in body
                .keys()
                .filter(|field| !matches!(field.as_str(), "description" | "$schema"))
            {
                omissions.push(Omission {
                    path: Some(path.clone()),
                    field: format!("hooks.{field}"),
                    reason:
                        "hook file metadata has no mapping when combining marketplace overrides"
                            .to_owned(),
                });
            }
            materialized_sources.push(path);
        }
    }
    events.extend(overrides.clone());
    inline_hooks(events)
}

fn hook_file(
    path: PathBuf,
    mut body: Map<String, Value>,
    omissions: &mut Vec<Omission>,
) -> Result<Option<Document>> {
    if body
        .get("modules")
        .and_then(Value::as_array)
        .is_some_and(Vec::is_empty)
    {
        body.remove("modules");
        omissions.push(Omission {
            path: Some(path.clone()),
            field: "hooks.modules".to_owned(),
            reason: "empty module list registers no hooks".to_owned(),
        });
        if !body.contains_key("hooks") {
            return Ok(None);
        }
    }
    match body.get("hooks") {
        Some(Value::Object(events)) => check_events(events, &path.display().to_string())?,
        None if body.contains_key("modules") => {},
        _ => bail!("`{}` must contain a hooks event map", path.display()),
    }
    Ok(Some(Document {
        path: Some(path),
        value: Value::Object(body),
    }))
}

fn check_events(events: &Map<String, Value>, source: &str) -> Result<()> {
    if let Some((event, _)) = events.iter().find(|(_, value)| !value.is_array()) {
        bail!("{source}: hooks for `{event}` must be a matcher array");
    }
    Ok(())
}

fn inline_hooks(mut events: Map<String, Value>) -> Option<Document> {
    events.retain(|_, matchers| matchers.as_array().is_some_and(|items| !items.is_empty()));
    (!events.is_empty()).then(|| Document {
        path: None,
        value: Value::Object(Map::from_iter([(
            "hooks".to_owned(),
            Value::Object(events),
        )])),
    })
}

pub(super) fn mcp(
    root: &Path,
    explicit: Option<&Value>,
    omissions: &mut Vec<Omission>,
) -> Result<Vec<Document>> {
    let mut docs = Vec::new();
    if let Some(value) = paths::optional_object(root, Path::new(MCP_PATH))? {
        docs.push(mcp_file(MCP_PATH.into(), value)?);
    }
    for value in forms(explicit) {
        match value {
            Value::String(raw) if raw.contains("://") => omissions.push(Omission::field(
                "mcpServers",
                "remote MCP bundles are unsupported",
            )),
            Value::String(raw) => {
                let path = paths::declared(raw, "mcpServers")?;
                if path
                    .extension()
                    .is_some_and(|ext| ext == "mcpb" || ext == "dxt")
                {
                    if !paths::inspect(root, &path)?.is_some_and(|kind| kind.is_file()) {
                        bail!("MCP bundle `{}` must be a regular file", path.display());
                    }
                    omissions.push(Omission {
                        path: Some(path),
                        field: "mcpServers".to_owned(),
                        reason: "local MCP bundles are unsupported".to_owned(),
                    });
                } else {
                    let value = required_object(root, &path, "mcpServers")?;
                    docs.push(mcp_file(path, value)?);
                }
            },
            Value::Object(_) => docs.push(Document {
                path: None,
                value: value.clone(),
            }),
            _ => omissions.push(Omission::field(
                "mcpServers",
                "expected a local JSON path or server map",
            )),
        }
    }
    Ok(docs)
}

fn mcp_file(path: PathBuf, mut value: Map<String, Value>) -> Result<Document> {
    let servers = match value.remove("mcpServers") {
        Some(Value::Object(servers)) => servers,
        Some(_) => bail!("`{}` must contain an mcpServers object", path.display()),
        None => value,
    };
    Ok(Document {
        path: Some(path),
        value: Value::Object(servers),
    })
}

fn required_object(root: &Path, path: &Path, field: &str) -> Result<Map<String, Value>> {
    if path.extension().is_none_or(|ext| ext != "json") {
        bail!(
            "{field} path `{}` must identify a .json file",
            path.display()
        );
    }
    paths::optional_object(root, path)?
        .ok_or_else(|| miette!("{field} path `{}` does not exist", path.display()))
}

fn forms(value: Option<&Value>) -> &[Value] {
    match value {
        Some(Value::Array(items)) => items,
        Some(value) => std::slice::from_ref(value),
        None => &[],
    }
}

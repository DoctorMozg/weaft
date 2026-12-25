use super::model::{HookAdvisory, HookAdvisoryKind, HookDocument, HookEvent, HookGroup};
use crate::diag::HookSourceError;
use crate::ir::{Artifact, SINGLETON_KEY};
use std::path::Path;
use weaft_hosts::hooks::CLAUDE_CODE_HOOKS;
use weaft_hosts::kind::ArtifactKind;
use weaft_hosts::ordered_json::{JsonValue, decode_json, pointer_push};

impl HookDocument {
    /// Decode and validate one hooks.json source. `path` is used in errors and advisories.
    pub fn parse(
        path: &Path,
        src: &str,
    ) -> Result<(HookDocument, Vec<HookAdvisory>), HookSourceError> {
        let parsed = Self::parse_source(path, src)?;
        Ok((parsed.document, parsed.advisories))
    }

    pub(super) fn parse_source(
        path: &Path,
        src: &str,
    ) -> Result<ParsedHookSource, HookSourceError> {
        let value = decode_json(src).map_err(|e| HookSourceError {
            path: path.to_path_buf(),
            pointer: e.pointer,
            message: e.message,
        })?;
        let mut parser = Parser {
            path,
            advisories: Vec::new(),
            when: None,
        };
        let document = parser.document(&value)?;
        Ok(ParsedHookSource {
            document,
            advisories: parser.advisories,
            when: parser.when,
        })
    }

    /// Rebuild the typed document from a Hook artifact's packed payload (None for other kinds).
    #[must_use]
    pub fn from_artifact(artifact: &Artifact) -> Option<HookDocument> {
        if artifact.kind != ArtifactKind::Hook {
            return None;
        }
        let Some(yaml_serde::Value::String(src)) = artifact.frontmatter.fields.get(SINGLETON_KEY)
        else {
            return None;
        };
        let (document, _) = Self::parse(&artifact.source_path, src)
            .expect("a packed hook source was validated when it was loaded");
        Some(document)
    }
}

pub(super) struct ParsedHookSource {
    pub(super) document: HookDocument,
    pub(super) advisories: Vec<HookAdvisory>,
    pub(super) when: Option<String>,
}

pub(super) struct Parser<'a> {
    path: &'a Path,
    advisories: Vec<HookAdvisory>,
    when: Option<String>,
}

pub(super) type Members = [(String, JsonValue)];

impl Parser<'_> {
    pub(super) fn error(&self, pointer: &str, message: impl Into<String>) -> HookSourceError {
        HookSourceError {
            path: self.path.to_path_buf(),
            pointer: pointer.to_owned(),
            message: message.into(),
        }
    }

    pub(super) fn misplaced_targets(&self, pointer: &str) -> HookSourceError {
        self.error(pointer, "`targets` belongs on a handler, not here")
    }

    pub(super) fn advise(&mut self, pointer: String, kind: HookAdvisoryKind) {
        self.advisories.push(HookAdvisory {
            path: self.path.to_path_buf(),
            pointer,
            kind,
        });
    }

    pub(super) fn object<'v>(
        &self,
        value: &'v JsonValue,
        pointer: &str,
        what: &str,
    ) -> Result<&'v Members, HookSourceError> {
        match value {
            JsonValue::Object(members) => Ok(members),
            _ => Err(self.error(pointer, format!("{what} must be a JSON object"))),
        }
    }

    pub(super) fn string<'v>(
        &self,
        value: &'v JsonValue,
        pointer: &str,
        what: &str,
    ) -> Result<&'v str, HookSourceError> {
        match value {
            JsonValue::String(s) => Ok(s),
            _ => Err(self.error(pointer, format!("{what} must be a string"))),
        }
    }

    fn document(&mut self, value: &JsonValue) -> Result<HookDocument, HookSourceError> {
        let members = self.object(value, "", "the hooks.json document")?;
        let mut document = HookDocument {
            description: None,
            extra: Vec::new(),
            events: Vec::new(),
            member_order: Vec::new(),
        };
        let mut hooks = None;
        for (key, member) in members {
            let pointer = pointer_push("", key);
            match key.as_str() {
                "description" => {
                    document.description =
                        Some(self.string(member, &pointer, "`description`")?.to_owned());
                },
                "when" => {
                    self.when = Some(self.string(member, &pointer, "`when`")?.to_owned());
                    continue;
                },
                "hooks" => hooks = Some(self.object(member, &pointer, "`hooks`")?),
                "targets" => return Err(self.misplaced_targets(&pointer)),
                _ => {
                    document.extra.push((key.clone(), member.clone()));
                    self.advise(
                        pointer,
                        HookAdvisoryKind::UnknownMember { key: key.clone() },
                    );
                },
            }
            document.member_order.push(key.clone());
        }
        let hooks = hooks.ok_or_else(|| self.error("", "missing the `hooks` object"))?;
        for (name, groups) in hooks {
            document.events.push(self.event(name, groups)?);
        }
        Ok(document)
    }

    fn event(&mut self, name: &str, groups: &JsonValue) -> Result<HookEvent, HookSourceError> {
        let pointer = pointer_push("/hooks", name);
        let JsonValue::Array(items) = groups else {
            return Err(self.error(
                &pointer,
                format!("event `{name}` must be an array of groups"),
            ));
        };
        if CLAUDE_CODE_HOOKS.event(name).is_none() {
            self.advise(
                pointer.clone(),
                HookAdvisoryKind::UnknownEvent {
                    event: name.to_owned(),
                },
            );
        }
        let groups = items
            .iter()
            .enumerate()
            .map(|(i, item)| self.group(item, &pointer_push(&pointer, &i.to_string())))
            .collect::<Result<_, _>>()?;
        Ok(HookEvent {
            name: name.to_owned(),
            groups,
        })
    }

    fn group(&mut self, value: &JsonValue, pointer: &str) -> Result<HookGroup, HookSourceError> {
        let members = self.object(value, pointer, "a hook group")?;
        let mut group = HookGroup {
            matcher: None,
            extra: Vec::new(),
            handlers: Vec::new(),
            member_order: Vec::new(),
        };
        let mut handlers = None;
        for (key, member) in members {
            let member_pointer = pointer_push(pointer, key);
            match key.as_str() {
                "matcher" => {
                    group.matcher = Some(
                        self.string(member, &member_pointer, "`matcher`")?
                            .to_owned(),
                    );
                },
                "hooks" => match member {
                    JsonValue::Array(items) => handlers = Some((items, member_pointer)),
                    _ => {
                        return Err(
                            self.error(&member_pointer, "`hooks` must be an array of handlers")
                        );
                    },
                },
                "targets" => return Err(self.misplaced_targets(&member_pointer)),
                _ => {
                    group.extra.push((key.clone(), member.clone()));
                    self.advise(
                        member_pointer,
                        HookAdvisoryKind::UnknownMember { key: key.clone() },
                    );
                },
            }
            group.member_order.push(key.clone());
        }
        let (items, hooks_pointer) =
            handlers.ok_or_else(|| self.error(pointer, "a hook group needs a `hooks` array"))?;
        for (i, item) in items.iter().enumerate() {
            let handler = self.handler(item, &pointer_push(&hooks_pointer, &i.to_string()))?;
            group.handlers.push(handler);
        }
        Ok(group)
    }
}

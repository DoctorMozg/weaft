//! The output document: events and groups in emission order, then the host envelope.

use super::handler::Fields;
use super::report::Report;
use weaft_core::hooks::{HookDocument, HookGroup, HookHandler, JsonValue};
use weaft_hosts::hooks::{HookDialect, HookEnvelope, HookEventRule, HookGrouping};

/// One member of an output group, in emission order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum GroupMember {
    Matcher(String),
    Hooks,
    Extra(String, JsonValue),
}

/// The source group (and routed handler) an output group came from; merges compare it.
type Source<'d> = (&'d HookGroup, Option<&'d HookHandler>);

/// An output group's position: event index, then group index.
pub(super) type Slot = (usize, usize);

struct OutGroup<'d> {
    layout: Vec<GroupMember>,
    handlers: Vec<Fields>,
    source: Source<'d>,
}

struct OutEvent<'d> {
    name: String,
    flat: bool,
    groups: Vec<OutGroup<'d>>,
}

#[derive(Default)]
pub(super) struct Output<'d> {
    events: Vec<OutEvent<'d>>,
}

impl<'d> Output<'d> {
    /// The output event named `name`, appended on first contribution.
    fn event_index(&mut self, name: &str, flat: bool) -> usize {
        if let Some(i) = self.events.iter().position(|e| e.name == name) {
            return i;
        }
        self.events.push(OutEvent {
            name: name.to_owned(),
            flat,
            groups: Vec::new(),
        });
        self.events.len() - 1
    }

    /// Reserve the slot of a source group before its routed handlers; empty slots are pruned.
    pub(super) fn open_group(&mut self, name: &str, flat: bool, group: &'d HookGroup) -> Slot {
        let e = self.event_index(name, flat);
        self.events[e].groups.push(OutGroup {
            layout: Vec::new(),
            handlers: Vec::new(),
            source: (group, None),
        });
        (e, self.events[e].groups.len() - 1)
    }

    pub(super) fn set_layout(&mut self, (e, g): Slot, layout: Vec<GroupMember>) {
        self.events[e].groups[g].layout = layout;
    }

    pub(super) fn push_handler(&mut self, (e, g): Slot, fields: Fields) {
        self.events[e].groups[g].handlers.push(fields);
    }

    /// Append a routed handler as its own group on the destination event.
    pub(super) fn push_routed(
        &mut self,
        rule: &HookEventRule,
        matcher: Option<String>,
        fields: Fields,
        source: Source<'d>,
    ) {
        let flat = rule.grouping == HookGrouping::Flat;
        let mut layout: Vec<GroupMember> = matcher.into_iter().map(GroupMember::Matcher).collect();
        layout.push(GroupMember::Hooks);
        let e = self.event_index(rule.name, flat);
        self.events[e].groups.push(OutGroup {
            layout,
            handlers: vec![fields],
            source,
        });
    }

    /// Prune empty groups and events, merge groups translation made equal, and build the
    /// events object (rule 10). `None` when no handler survived.
    pub(super) fn into_events_object(self) -> Option<JsonValue> {
        let mut out = Vec::new();
        for event in self.events {
            let mut kept: Vec<OutGroup<'_>> = Vec::new();
            for group in event.groups.into_iter().filter(|g| !g.handlers.is_empty()) {
                let merged = !event.flat
                    && kept.iter().any(|k| {
                        k.layout == group.layout
                            && k.handlers == group.handlers
                            && k.source != group.source
                    });
                if !merged {
                    kept.push(group);
                }
            }
            if kept.is_empty() {
                continue;
            }
            let items = if event.flat {
                kept.into_iter()
                    .flat_map(|g| g.handlers)
                    .map(JsonValue::Object)
                    .collect()
            } else {
                kept.into_iter().map(group_object).collect()
            };
            out.push((event.name, JsonValue::Array(items)));
        }
        (!out.is_empty()).then_some(JsonValue::Object(out))
    }
}

fn group_object(group: OutGroup<'_>) -> JsonValue {
    let mut handlers = Some(group.handlers);
    let members = group
        .layout
        .into_iter()
        .map(|member| match member {
            GroupMember::Matcher(m) => ("matcher".to_owned(), JsonValue::String(m)),
            GroupMember::Extra(key, value) => (key, value),
            GroupMember::Hooks => (
                "hooks".to_owned(),
                JsonValue::Array(
                    handlers
                        .take()
                        .unwrap_or_default()
                        .into_iter()
                        .map(JsonValue::Object)
                        .collect(),
                ),
            ),
        })
        .collect();
    JsonValue::Object(members)
}

/// Claude identity: every group member in source order, values verbatim.
pub(super) fn native_layout(group: &HookGroup) -> Vec<GroupMember> {
    group
        .member_order
        .iter()
        .filter_map(|key| match key.as_str() {
            "matcher" => group.matcher.clone().map(GroupMember::Matcher),
            "hooks" => Some(GroupMember::Hooks),
            _ => group
                .extra
                .iter()
                .find(|(k, _)| k == key)
                .map(|(k, v)| GroupMember::Extra(k.clone(), v.clone())),
        })
        .collect()
}

/// Non-native identity: `matcher` and `hooks` in source order; extras are not emitted.
pub(super) fn source_layout(group: &HookGroup, matcher: Option<String>) -> Vec<GroupMember> {
    let mut matcher = matcher;
    group
        .member_order
        .iter()
        .filter_map(|key| match key.as_str() {
            "matcher" => matcher.take().map(GroupMember::Matcher),
            "hooks" => Some(GroupMember::Hooks),
            _ => None,
        })
        .collect()
}

/// Wrap the events object in the host envelope (rule 11).
pub(super) fn envelope(
    events: JsonValue,
    doc: &HookDocument,
    dialect: &HookDialect,
    plugin: Option<&str>,
    report: &mut Report<'_>,
) -> Option<JsonValue> {
    match dialect.envelope {
        HookEnvelope::HooksWrapper if dialect.native_source => {
            let members = doc
                .member_order
                .iter()
                .filter_map(|key| {
                    let value = match key.as_str() {
                        "description" => JsonValue::String(doc.description.clone()?),
                        "hooks" => events.clone(),
                        _ => doc.extra.iter().find(|(k, _)| k == key)?.1.clone(),
                    };
                    Some((key.clone(), value))
                })
                .collect();
            Some(JsonValue::Object(members))
        },
        HookEnvelope::HooksWrapper => {
            let description = doc
                .description
                .clone()
                .map(|d| ("description".to_owned(), JsonValue::String(d)));
            let hooks = ("hooks".to_owned(), events);
            Some(JsonValue::Object(
                description.into_iter().chain([hooks]).collect(),
            ))
        },
        HookEnvelope::PluginGroup => {
            if doc.description.is_some() {
                report.omitted_cosmetic("/description".to_owned(), "description".to_owned());
            }
            Some(JsonValue::Object(vec![(plugin?.to_owned(), events)]))
        },
    }
}

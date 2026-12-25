//! Shared setup for the hook translation tests.

use super::{
    HookContext, HookRouteNotice, HookTranslation, HookTranslationAdvisory, HookTranslationError,
    translate,
};
use std::path::{Path, PathBuf};
use weaft_core::hooks::HookDocument;
use weaft_hosts::capability;
use weaft_hosts::ordered_json::{decode_json, encode_json};

pub(super) const SRC: &str = "plugins/p/hooks/hooks.json";
pub(super) const H: &str = "/hooks/Stop/0/hooks/0";

pub(super) const MZ_MEMORY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/structured_hooks/mz-memory.json"
));
pub(super) const MZ_KNOWLEDGE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/structured_hooks/mz-knowledge.json"
));
pub(super) const MZ_HANDOFF: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/structured_hooks/mz-handoff.json"
));
pub(super) const MZ_MEMORY_CODEX_ROUTES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/structured_hooks/mz-memory-codex-routes.json"
));
pub(super) const ANTIGRAVITY_QUALIFIED: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/structured_hooks/antigravity-qualified.json"
));

pub(super) fn doc(src: &str) -> HookDocument {
    match HookDocument::parse(Path::new(SRC), src) {
        Ok((doc, _)) => doc,
        Err(e) => panic!("fixture must parse: {e}"),
    }
}

pub(super) fn run(
    host: &str,
    plugin: Option<&str>,
    src: &str,
) -> Result<HookTranslation, Vec<HookTranslationError>> {
    let caps = capability::by_id(host).unwrap();
    let dialect = caps.hook_dialect.expect("host has a hook dialect");
    let ctx = HookContext {
        host: caps.id,
        plugin,
        source_path: Path::new(SRC),
    };
    translate(&doc(src), dialect, &ctx)
}

pub(super) fn ok(host: &str, plugin: Option<&str>, src: &str) -> HookTranslation {
    match run(host, plugin, src) {
        Ok(t) => t,
        Err(errors) => panic!(
            "{host} translation failed:\n{}",
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n")
        ),
    }
}

pub(super) fn errors(host: &str, plugin: Option<&str>, src: &str) -> Vec<HookTranslationError> {
    match run(host, plugin, src) {
        Ok(t) => panic!(
            "{host} translation must fail, got {}",
            t.output.map(|o| o.to_json()).unwrap_or_default()
        ),
        Err(errors) => {
            assert!(!errors.is_empty(), "Err must carry at least one error");
            errors
        },
    }
}

pub(super) fn json(t: &HookTranslation) -> String {
    t.output.as_ref().expect("translation has output").to_json()
}

/// Canonical pretty bytes of a compact JSON literal.
pub(super) fn pretty(compact: &str) -> String {
    encode_json(&decode_json(compact).expect("expected JSON literal is valid"))
}

/// A document with one `event` group (members `group` then `hooks`) holding `handlers`.
pub(super) fn one(event: &str, group: &str, handlers: &str) -> String {
    format!(r#"{{"hooks": {{"{event}": [{{{group}"hooks": [{handlers}]}}]}}}}"#)
}

pub(super) fn within(pointer: &str, prefix: &str) -> bool {
    pointer == prefix || pointer.starts_with(&format!("{prefix}/"))
}

pub(super) fn error_within<'a>(
    errors: &'a [HookTranslationError],
    prefix: &str,
    reason: &str,
) -> &'a HookTranslationError {
    errors
        .iter()
        .find(|e| within(&e.pointer, prefix) && e.reason == reason)
        .unwrap_or_else(|| {
            panic!(
                "no error `{reason}` within `{prefix}`: {:?}",
                errors
                    .iter()
                    .map(|e| (e.pointer.as_str(), e.reason.as_str()))
                    .collect::<Vec<_>>()
            )
        })
}

pub(super) fn unverified_control(key: &str, host: &str) -> String {
    format!("`{key}` is an execution control {host} does not verify; drop or route this handler")
}

pub(super) fn assert_single_notice<'a>(
    t: &'a HookTranslation,
    host: &str,
    event: &str,
    matcher: Option<&str>,
) -> &'a HookRouteNotice {
    assert_eq!(t.notices.len(), 1, "exactly one route notice");
    let n = &t.notices[0];
    assert_eq!(n.host, host);
    assert_eq!(n.source_path, PathBuf::from(SRC));
    assert_eq!(n.event, event);
    assert_eq!(n.matcher.as_deref(), matcher);
    n
}

pub(super) fn has_empty_advisory(t: &HookTranslation) -> bool {
    t.advisories
        .iter()
        .any(|a| matches!(a, HookTranslationAdvisory::Empty))
}

pub(super) fn omitted(t: &HookTranslation, key: &str) -> bool {
    t.advisories
        .iter()
        .any(|a| matches!(a, HookTranslationAdvisory::OmittedCosmetic { key: k, .. } if k == key))
}

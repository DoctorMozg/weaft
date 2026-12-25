use super::*;

#[test]
fn by_id_roundtrips_every_host() {
    for host in all() {
        assert_eq!(by_id(host.id).map(|h| h.id), Some(host.id));
    }
}

#[test]
fn unknown_id_is_none() {
    assert!(by_id("gemini").is_none());
}

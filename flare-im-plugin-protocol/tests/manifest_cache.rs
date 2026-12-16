use flare_im_plugin_sdk_protocol::runtime::{ManifestCache, digest_bytes};
use serde_json::{Value, json};
use std::sync::Arc;

/// A distinct manifest per `patch`, with its digest.
fn manifest(patch: usize) -> (String, Vec<u8>) {
    let mut manifest: Value =
        serde_json::from_str(include_str!("fixtures/plugin-ui-manifest.json")).unwrap();
    manifest["version"] = json!(format!("0.1.{patch}"));
    let raw = serde_json::to_vec(&manifest).unwrap();
    (digest_bytes(&raw), raw)
}

#[test]
fn a_hit_returns_the_parsed_manifest_without_parsing_again() {
    let cache = ManifestCache::default();
    let (digest, raw) = manifest(0);
    assert!(cache.get(&digest).is_none());
    let inserted = cache.insert(&digest, &raw).unwrap();
    assert_eq!(inserted.version, "0.1.0");
    assert!(Arc::ptr_eq(&inserted, &cache.get(&digest).unwrap()));
}

#[test]
fn bytes_that_do_not_hash_to_the_digest_are_refused() {
    let cache = ManifestCache::default();
    let (digest, _) = manifest(0);
    let (_, other) = manifest(1);
    assert!(cache.insert(&digest, &other).is_err());
    assert!(cache.get(&digest).is_none());
}

#[test]
fn a_full_cache_drops_the_least_recently_used() {
    let cache = ManifestCache::default();
    let entries: Vec<_> = (0..=ManifestCache::CAPACITY).map(manifest).collect();
    for (digest, raw) in &entries[..ManifestCache::CAPACITY] {
        cache.insert(digest, raw).unwrap();
    }
    // The first is used again, so the second is now the least recent.
    assert!(cache.get(&entries[0].0).is_some());
    let (digest, raw) = &entries[ManifestCache::CAPACITY];
    cache.insert(digest, raw).unwrap();

    assert!(cache.get(&entries[1].0).is_none(), "least recently used");
    for (digest, _) in entries.iter().filter(|(d, _)| *d != entries[1].0) {
        assert!(cache.get(digest).is_some(), "{digest} kept");
    }
    // Inserting a digest already held replaces it in place and drops nothing.
    let (again, raw) = &entries[2];
    cache.insert(again, raw).unwrap();
    for (digest, _) in entries.iter().filter(|(d, _)| *d != entries[1].0) {
        assert!(
            cache.get(digest).is_some(),
            "{digest} kept after a re-insert"
        );
    }
}

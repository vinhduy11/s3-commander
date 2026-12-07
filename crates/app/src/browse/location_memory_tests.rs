use super::*;
use crate::browse::prefs_store::MemoryPrefsStore;
use serde_json::{Value, json};
use std::sync::Arc;

fn parse(raw: &str) -> Memory {
    parse_memory(Some(raw))
}
fn as_json(memory: &Memory) -> Value {
    serde_json::from_str(&memory.to_json()).unwrap()
}

#[test]
fn null_empty_non_json_and_wrong_shapes_give_the_empty_memory() {
    assert_eq!(parse_memory(None), Memory::empty());
    for raw in ["", "{", "[]", "42", "\"x\"", "null", r#"{"v":2}"#, r#"{"v":1,"sides":5}"#] {
        assert_eq!(parse(raw), Memory::empty(), "{raw:?}");
    }
}

#[test]
fn round_trips_a_valid_value() {
    let value = json!({
        "v": 1, "active": "right", "kinds": { "left": "local", "right": "server" },
        "local": { "left": "/Users/me/a", "right": "/tmp" },
        "servers": { "p1": { "left": { "bucket": "alpha", "prefix": "x/" }, "right": { "bucket": "beta", "prefix": "" } } },
        "recents": { "local": ["/a", "/b"], "server": ["s3://alpha/x/"] },
    });
    assert_eq!(as_json(&parse(&value.to_string())), value);
}

#[test]
fn drops_invalid_parts_one_by_one_and_keeps_the_valid_ones() {
    let raw = json!({
        "v": 1, "active": "middle", "kinds": { "left": "floppy", "right": "local" },
        "local": { "left": 5, "right": "/ok", "extra": "/x" },
        "servers": { "p1": { "left": { "bucket": "", "prefix": "x/" }, "right": { "bucket": "b", "prefix": 7 } }, "p2": { "left": { "bucket": "b", "prefix": "p/" } } },
        "recents": { "local": ["/a", 3, "", "/b"], "server": "nope" },
    });
    let expected = json!({
        "v": 1, "active": "left", "kinds": { "right": "local" }, "local": { "right": "/ok" },
        "servers": { "p2": { "left": { "bucket": "b", "prefix": "p/" } } }, "recents": { "local": ["/a", "/b"], "server": [] },
    });
    assert_eq!(as_json(&parse(&raw.to_string())), expected);
}

#[test]
fn clamps_lengths_and_counts() {
    let long_path = format!("/{}", "a".repeat(MAX_PATH_CHARS));
    let servers: serde_json::Map<String, Value> = (0..MAX_PROFILES + 5).map(|idx| (format!("p{idx}"), json!({ "left": { "bucket": "b", "prefix": "" } }))).collect();
    let mut recents: Vec<Value> = vec![json!(long_path)];
    recents.extend((0..RECENT_CAP + 10).map(|idx| json!(format!("/r{idx}"))));
    let raw = json!({ "v": 1, "local": { "left": long_path }, "servers": servers, "recents": { "local": recents, "server": [] } });
    let parsed = parse(&raw.to_string());
    assert_eq!(parsed.local.left, None);
    assert_eq!(parsed.servers.len(), MAX_PROFILES);
    assert_eq!(parsed.recents.local.len(), RECENT_CAP);
    assert_eq!(parsed.recents.local[0], "/r0");
}

#[test]
fn ignores_prototype_pollution_keys() {
    let parsed = parse(r#"{"v":1,"servers":{"__proto__":{"left":{"bucket":"b","prefix":""}},"p":{"left":{"bucket":"b","prefix":""}}}}"#);
    let keys: Vec<_> = parsed.servers.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(keys, ["p"]);
}

#[test]
fn push_recent_puts_the_newest_first_removes_the_duplicate_and_caps_at_20() {
    let list = |items: &[&str]| items.iter().map(|item| item.to_string()).collect::<Vec<_>>();
    assert_eq!(push_recent(&list(&["/a", "/b"]), "/b"), list(&["/b", "/a"]));
    assert_eq!(push_recent(&list(&["/a"]), "/c"), list(&["/c", "/a"]));
    let mut recents = Vec::new();
    for idx in 0..30 {
        recents = push_recent(&recents, &format!("/p{idx}"));
    }
    assert_eq!(recents.len(), RECENT_CAP);
    assert_eq!(recents[0], "/p29");
    assert_eq!(recents[RECENT_CAP - 1], "/p10");
}

fn handle() -> (Arc<MemoryPrefsStore>, LocationMemory) {
    let store = Arc::new(MemoryPrefsStore::default());
    let memory = LocationMemory::new(store.clone());
    (store, memory)
}
fn set_active_right(memory: &mut LocationMemory, now: u64) {
    memory.update(|before| Memory { active: Side::Right, ..before }, now);
}

#[test]
fn reads_garbage_storage_as_empty() {
    let store = Arc::new(MemoryPrefsStore::default());
    store.put(LOCATION_KEY, "{{{");
    assert_eq!(*LocationMemory::new(store).memory(), Memory::empty());
}

#[test]
fn saves_once_after_the_delay_not_on_every_update() {
    let (store, mut memory) = handle();
    set_active_right(&mut memory, 0);
    memory.update(|mut before| { before.local.left = Some("/a".into()); before }, 10);
    assert_eq!(store.write_count(), 0);
    assert!(!memory.poll(SAVE_DELAY_MS - 1));
    assert_eq!(store.write_count(), 0);
    assert!(memory.poll(SAVE_DELAY_MS));
    assert_eq!(store.write_count(), 1);
    let saved = parse_memory(store.read(LOCATION_KEY).as_deref());
    assert_eq!((saved.active, saved.local.left.as_deref()), (Side::Right, Some("/a")));
    assert!(!memory.poll(SAVE_DELAY_MS * 5), "nothing changed since");
    assert_eq!(store.write_count(), 1);
}

#[test]
fn flush_writes_immediately_and_cancels_the_timer() {
    let (store, mut memory) = handle();
    set_active_right(&mut memory, 0);
    memory.flush();
    assert_eq!(parse_memory(store.read(LOCATION_KEY).as_deref()).active, Side::Right);
    assert_eq!(store.write_count(), 1);
    assert!(!memory.poll(5000));
    assert_eq!(store.write_count(), 1);
}

#[test]
fn works_with_storage_unavailable() {
    let (store, mut memory) = handle();
    store.set_unavailable(true);
    assert_eq!(*memory.memory(), Memory::empty());
    set_active_right(&mut memory, 0);
    memory.poll(SAVE_DELAY_MS);
    assert_eq!(memory.memory().active, Side::Right, "still held in memory");
}

#[test]
fn stores_only_names_no_endpoint_key_or_url_fields() {
    let (store, mut memory) = handle();
    memory.update(|mut before| { before.servers.push(("p1".into(), PerSide { left: Some(ServerLocation { bucket: "alpha".into(), prefix: "x/".into() }), right: None })); before }, 0);
    memory.flush();
    let raw = store.read(LOCATION_KEY).unwrap().to_lowercase();
    for word in ["secret", "password", "endpoint", "http"] {
        assert!(!raw.contains(word), "{word}");
    }
}

#[test]
fn reset_cache_forgets_the_in_memory_copy() {
    let (store, mut memory) = handle();
    set_active_right(&mut memory, 0);
    memory.reset_cache();
    assert_eq!(*memory.memory(), Memory::empty());
    assert_eq!(store.write_count(), 0);
}

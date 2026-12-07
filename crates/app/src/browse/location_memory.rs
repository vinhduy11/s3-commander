//! What the browser remembers between launches: the last folder of each panel, the active panel and
//! the recent locations of the path field. Names only (source kind, bucket, path strings): never
//! credentials, endpoints, URLs or file contents. Kept through `PrefsStore` under a versioned key.
//! Every read value is validated and clamped, every write may fail, and the current value is also
//! held in memory, so the app works the same with storage blocked.

use std::sync::Arc;

use serde_json::{Map, Value, json};

use super::prefs_store::PrefsStore;
use super::types::Side;

pub const LOCATION_KEY: &str = "s3c.last-location.v1";
pub const SAVE_DELAY_MS: u64 = 400;
pub const RECENT_CAP: usize = 20;
pub const MAX_PATH_CHARS: usize = 2048;
pub const MAX_PROFILES: usize = 50;
const MAX_ID_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    Local,
    Server,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerLocation {
    pub bucket: String,
    pub prefix: String,
}

/// A value per panel side, either optional.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerSide<T> {
    pub left: Option<T>,
    pub right: Option<T>,
}

impl<T> Default for PerSide<T> {
    fn default() -> Self {
        Self { left: None, right: None }
    }
}

impl<T> PerSide<T> {
    pub fn get(&self, side: Side) -> Option<&T> {
        if side == Side::Left { self.left.as_ref() } else { self.right.as_ref() }
    }

    pub fn set(&mut self, side: Side, value: T) {
        if side == Side::Left { self.left = Some(value) } else { self.right = Some(value) }
    }

    fn is_empty(&self) -> bool {
        self.left.is_none() && self.right.is_none()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recents {
    pub local: Vec<String>,
    pub server: Vec<String>,
}

impl Recents {
    pub fn get(&self, kind: PanelKind) -> &Vec<String> {
        if kind == PanelKind::Local { &self.local } else { &self.server }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Memory {
    pub active: Side,
    /// Which kind of source each panel had.
    pub kinds: PerSide<PanelKind>,
    /// Local panels: absolute folder.
    pub local: PerSide<String>,
    /// Server panels: bucket and prefix per profile id, oldest profile first.
    pub servers: Vec<(String, PerSide<ServerLocation>)>,
    /// Recent locations of the path field per panel kind, newest first.
    pub recents: Recents,
}

impl Memory {
    pub fn empty() -> Self {
        Self { active: Side::Left, kinds: PerSide::default(), local: PerSide::default(), servers: Vec::new(), recents: Recents::default() }
    }

    pub fn server_of(&self, profile_id: &str) -> Option<&PerSide<ServerLocation>> {
        self.servers.iter().find(|(id, _)| id == profile_id).map(|(_, sides)| sides)
    }

    /// The JSON written to storage (version 1).
    pub fn to_json(&self) -> String {
        let side_map = |sides: &PerSide<Value>| {
            let mut map = Map::new();
            for (name, value) in [("left", &sides.left), ("right", &sides.right)] {
                if let Some(value) = value {
                    map.insert(name.into(), value.clone());
                }
            }
            Value::Object(map)
        };
        let kinds = side_map(&PerSide {
            left: self.kinds.left.map(|kind| json!(kind_name(kind))),
            right: self.kinds.right.map(|kind| json!(kind_name(kind))),
        });
        let local = side_map(&PerSide { left: self.local.left.as_ref().map(|path| json!(path)), right: self.local.right.as_ref().map(|path| json!(path)) });
        let location = |location: &ServerLocation| json!({ "bucket": location.bucket, "prefix": location.prefix });
        let servers: Map<String, Value> = self
            .servers
            .iter()
            .map(|(id, sides)| (id.clone(), side_map(&PerSide { left: sides.left.as_ref().map(location), right: sides.right.as_ref().map(location) })))
            .collect();
        json!({
            "v": 1,
            "active": if self.active == Side::Right { "right" } else { "left" },
            "kinds": kinds,
            "local": local,
            "servers": servers,
            "recents": { "local": self.recents.local, "server": self.recents.server },
        })
        .to_string()
    }
}

fn kind_name(kind: PanelKind) -> &'static str {
    if kind == PanelKind::Local { "local" } else { "server" }
}

/// A string of 1..=`max` UTF-16 units (the unit the old UI counted in).
fn name_of(value: Option<&Value>, max: usize) -> Option<String> {
    let text = value?.as_str()?;
    let units = text.encode_utf16().count();
    (units > 0 && units <= max).then(|| text.to_string())
}

fn by_side<T>(value: Option<&Value>, read: impl Fn(Option<&Value>) -> Option<T>) -> PerSide<T> {
    let Some(object) = value.and_then(Value::as_object) else { return PerSide::default() };
    PerSide { left: read(object.get("left")), right: read(object.get("right")) }
}

fn read_location(item: Option<&Value>) -> Option<ServerLocation> {
    let object = item?.as_object()?;
    let bucket = name_of(object.get("bucket"), MAX_ID_CHARS)?;
    let prefix = object.get("prefix")?.as_str().filter(|prefix| prefix.encode_utf16().count() <= MAX_PATH_CHARS)?;
    Some(ServerLocation { bucket, prefix: prefix.to_string() })
}

fn read_servers(value: Option<&Value>) -> Vec<(String, PerSide<ServerLocation>)> {
    let mut out = Vec::new();
    let Some(object) = value.and_then(Value::as_object) else { return out };
    for (profile_id, sides) in object {
        if out.len() >= MAX_PROFILES {
            break;
        }
        if matches!(profile_id.as_str(), "__proto__" | "constructor" | "prototype") || name_of(Some(&Value::String(profile_id.clone())), MAX_ID_CHARS).is_none() {
            continue;
        }
        let locations = by_side(Some(sides), read_location);
        if !locations.is_empty() {
            out.push((profile_id.clone(), locations));
        }
    }
    out
}

fn read_recents(value: Option<&Value>) -> Vec<String> {
    value.and_then(Value::as_array).map_or_else(Vec::new, |items| items.iter().filter_map(|item| name_of(Some(item), MAX_PATH_CHARS)).take(RECENT_CAP).collect())
}

pub fn parse_memory(raw: Option<&str>) -> Memory {
    let Some(parsed) = raw.filter(|raw| !raw.is_empty()).and_then(|raw| serde_json::from_str::<Value>(raw).ok()) else { return Memory::empty() };
    let Some(object) = parsed.as_object().filter(|object| object.get("v").and_then(Value::as_f64) == Some(1.0)) else { return Memory::empty() };
    let recents = object.get("recents").and_then(Value::as_object);
    Memory {
        active: if object.get("active").and_then(Value::as_str) == Some("right") { Side::Right } else { Side::Left },
        kinds: by_side(object.get("kinds"), |item| match item?.as_str()? {
            "local" => Some(PanelKind::Local),
            "server" => Some(PanelKind::Server),
            _ => None,
        }),
        local: by_side(object.get("local"), |item| name_of(item, MAX_PATH_CHARS)),
        servers: read_servers(object.get("servers")),
        recents: Recents { local: read_recents(recents.and_then(|recents| recents.get("local"))), server: read_recents(recents.and_then(|recents| recents.get("server"))) },
    }
}

/// `entry` on top, an earlier copy removed, at most `RECENT_CAP` kept.
pub fn push_recent(list: &[String], entry: &str) -> Vec<String> {
    std::iter::once(entry.to_string()).chain(list.iter().filter(|item| item.as_str() != entry).cloned()).take(RECENT_CAP).collect()
}

/// A save that has been decided but not yet written.
pub struct PendingWrite {
    store: Arc<dyn PrefsStore>,
    json: String,
}

impl PendingWrite {
    /// A failed write keeps the value in memory only (storage unavailable or full).
    pub fn run(self) {
        let _ = self.store.write(LOCATION_KEY, &self.json);
    }
}

/// The remembered value with its delayed, batched save. Time comes in as milliseconds, so a timer
/// is the caller's `poll` loop, not something hidden here.
pub struct LocationMemory {
    store: Arc<dyn PrefsStore>,
    current: Option<Memory>,
    dirty: bool,
    save_due: Option<u64>,
}

impl LocationMemory {
    pub fn new(store: Arc<dyn PrefsStore>) -> Self {
        Self { store, current: None, dirty: false, save_due: None }
    }

    pub fn memory(&mut self) -> &Memory {
        let store = &self.store;
        self.current.get_or_insert_with(|| parse_memory(store.read(LOCATION_KEY).as_deref()))
    }

    /// Write now (a failed write keeps the value in memory only); a pending delayed write is cancelled. Nothing is written when nothing changed.
    pub fn flush(&mut self) {
        if let Some(write) = self.take_write() {
            write.run();
        }
    }

    /// Like `flush`, but hands the write back so the caller can run it outside its own lock.
    pub fn take_write(&mut self) -> Option<PendingWrite> {
        self.save_due = None;
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        let json = self.current.as_ref()?.to_json();
        Some(PendingWrite { store: self.store.clone(), json })
    }

    /// Replace the value and schedule one delayed write (a burst of updates is one write).
    pub fn update(&mut self, change: impl FnOnce(Memory) -> Memory, now_ms: u64) {
        let before = self.memory().clone();
        self.current = Some(change(before));
        self.dirty = true;
        self.save_due.get_or_insert(now_ms + SAVE_DELAY_MS);
    }

    /// Writes when the delay has passed; true when it did.
    pub fn poll(&mut self, now_ms: u64) -> bool {
        if let Some(write) = self.poll_write(now_ms) {
            write.run();
            return true;
        }
        false
    }

    /// `poll` with the write handed back; `Some` when the delay has passed (even if nothing was dirty it is `None`).
    pub fn poll_write(&mut self, now_ms: u64) -> Option<PendingWrite> {
        if self.save_due.is_some_and(|due| now_ms >= due) { self.take_write() } else { None }
    }

    /// Forget the in-memory copy so the next read goes to storage again (tests).
    pub fn reset_cache(&mut self) {
        self.current = None;
        self.dirty = false;
        self.save_due = None;
    }
}

#[cfg(test)]
#[path = "location_memory_tests.rs"]
mod tests;

//! Test support: a scripted `BrowseApi` (immediate handlers, or deferred answers a test releases
//! when it wants to), and a store wired to it with in-memory preferences and a manual clock.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use s3_commander_core::unlock_throttle::Clock;
use tokio::sync::oneshot;

use super::browse_api::{ApiFuture, BrowseApi, DirPage, LocalListing};
use super::browse_store::BrowseStore;
use super::prefs_store::MemoryPrefsStore;
use super::types::PanelEntry;

type Handler<A, T> = Box<dyn FnMut(&A) -> Result<T, String> + Send>;

pub struct Script<A, T> {
    handler: Mutex<Handler<A, T>>,
    deferred: Mutex<VecDeque<oneshot::Receiver<Result<T, String>>>>,
    pub calls: Mutex<Vec<A>>,
}

impl<A: Clone + Send + 'static, T: Send + 'static> Script<A, T> {
    pub(crate) fn new(default: Handler<A, T>) -> Self {
        Self { handler: Mutex::new(default), deferred: Mutex::new(VecDeque::new()), calls: Mutex::new(Vec::new()) }
    }

    /// Every call from now on is answered by `handler` (unless a deferred answer is queued).
    pub fn answer(&self, handler: impl FnMut(&A) -> Result<T, String> + Send + 'static) {
        *self.handler.lock().unwrap() = Box::new(handler);
    }

    /// The next call waits until the returned sender answers it.
    pub fn defer(&self) -> oneshot::Sender<Result<T, String>> {
        let (sender, receiver) = oneshot::channel();
        self.deferred.lock().unwrap().push_back(receiver);
        sender
    }

    pub fn calls(&self) -> Vec<A> {
        self.calls.lock().unwrap().clone()
    }

    pub(crate) fn run(&self, args: A) -> ApiFuture<T> {
        self.calls.lock().unwrap().push(args.clone());
        let waiting = self.deferred.lock().unwrap().pop_front();
        match waiting {
            Some(receiver) => Box::pin(async move { receiver.await.unwrap_or_else(|_| Err("answer dropped".into())) }),
            None => {
                let answer = (self.handler.lock().unwrap())(&args);
                Box::pin(async move { answer })
            }
        }
    }
}

pub type BucketArgs = (String, String, String, Option<String>);

pub struct FakeApi {
    pub local: Script<String, LocalListing>,
    pub bucket: Script<BucketArgs, DirPage>,
    pub buckets: Script<String, Vec<String>>,
    pub home: Script<(), String>,
}

impl FakeApi {
    pub fn new() -> Self {
        Self {
            local: Script::new(Box::new(|_| Err("no such directory".into()))),
            bucket: Script::new(Box::new(|_| Err("no such bucket".into()))),
            buckets: Script::new(Box::new(|_| Ok(Vec::new()))),
            home: Script::new(Box::new(|_| Ok("/Users/me".into()))),
        }
    }
}

impl BrowseApi for Arc<FakeApi> {
    fn list_local_dir(&self, path: String) -> ApiFuture<LocalListing> {
        self.local.run(path)
    }

    fn list_bucket_dir(&self, profile_id: String, bucket: String, prefix: String, token: Option<String>) -> ApiFuture<DirPage> {
        self.bucket.run((profile_id, bucket, prefix, token))
    }

    fn list_buckets(&self, profile_id: String) -> ApiFuture<Vec<String>> {
        self.buckets.run(profile_id)
    }

    fn home_dir(&self) -> ApiFuture<String> {
        self.home.run(())
    }
}

#[derive(Default)]
pub struct ManualClock(AtomicU64);

impl ManualClock {
    pub fn set(&self, ms: u64) {
        self.0.store(ms, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

pub struct Rig {
    pub api: Arc<FakeApi>,
    pub prefs: Arc<MemoryPrefsStore>,
    pub clock: Arc<ManualClock>,
    pub store: BrowseStore,
}

pub fn rig() -> Rig {
    rig_with(|_| {})
}

/// `prepare` runs on the preferences before the store reads them (the launch state).
pub fn rig_with(prepare: impl FnOnce(&MemoryPrefsStore)) -> Rig {
    let api = Arc::new(FakeApi::new());
    let prefs = Arc::new(MemoryPrefsStore::default());
    prepare(&prefs);
    let clock = Arc::new(ManualClock::default());
    let store = BrowseStore::with_clock(Arc::new(api.clone()), prefs.clone(), clock.clone());
    Rig { api, prefs, clock, store }
}

pub fn listing(path: &str, entries: Vec<PanelEntry>) -> LocalListing {
    LocalListing { path: path.into(), entries }
}

pub fn page(entries: Vec<PanelEntry>, next_token: Option<&str>) -> DirPage {
    DirPage { entries, next_token: next_token.map(String::from) }
}

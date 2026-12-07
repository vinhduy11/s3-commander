//! A value behind a lock with a change listener and a change counter: the shape `BrowseStore` has, for the
//! small stores of phase 4 (dialog, queue, toast). A GPUI view sets the listener to `cx.notify` and re-reads.
//! Cheap to clone (a handle); the listener runs after the lock is released.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub type ChangeListener = Arc<dyn Fn() + Send + Sync>;

struct Inner<T> {
    value: Mutex<T>,
    listener: Mutex<Option<ChangeListener>>,
    version: AtomicU64,
}

pub struct Observable<T>(Arc<Inner<T>>);

impl<T> Clone for Observable<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Default> Default for Observable<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T> Observable<T> {
    pub fn new(value: T) -> Self {
        Self(Arc::new(Inner { value: Mutex::new(value), listener: Mutex::new(None), version: AtomicU64::new(0) }))
    }

    fn lock(&self) -> MutexGuard<'_, T> {
        self.0.value.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads without copying. Do not call this store from inside `f`.
    pub fn read<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        f(&self.lock())
    }

    /// Changes the value, then tells the listener. Do not call this store from inside `f`.
    pub fn update<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let result = f(&mut self.lock());
        self.0.version.fetch_add(1, Ordering::SeqCst);
        let listener = self.0.listener.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(listener) = listener {
            listener();
        }
        result
    }

    /// Calls `listener` after every change; replaces an earlier one.
    pub fn set_listener(&self, listener: ChangeListener) {
        *self.0.listener.lock().unwrap_or_else(PoisonError::into_inner) = Some(listener);
    }

    /// Counts the changes so far.
    pub fn version(&self) -> u64 {
        self.0.version.load(Ordering::SeqCst)
    }
}

impl<T: Clone> Observable<T> {
    pub fn snapshot(&self) -> T {
        self.read(T::clone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn an_update_changes_the_value_counts_and_tells_the_listener() {
        let store = Observable::new(1);
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = calls.clone();
        store.set_listener(Arc::new(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        }));
        assert_eq!(store.update(|value| { *value += 1; *value }), 2);
        assert_eq!((store.snapshot(), store.version(), calls.load(Ordering::SeqCst)), (2, 1, 1));
        assert_eq!(store.read(|value| *value), 2);
    }

    #[test]
    fn the_listener_may_read_the_store() {
        let store = Observable::new(5);
        let again = store.clone();
        store.set_listener(Arc::new(move || assert_eq!(again.read(|value| *value), 6)));
        store.update(|value| *value = 6);
    }
}

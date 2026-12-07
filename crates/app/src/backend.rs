//! Runs `AppState` calls off the UI thread. The core is blocking (Argon2, file and keychain access)
//! or async on tokio (S3), so the app owns one tokio runtime and awaits its join handles from GPUI tasks.

use std::future::Future;
use std::sync::Arc;

use s3_commander_core::app_state::AppState;
use tokio::task::JoinHandle;

pub struct Backend {
    pub state: Arc<AppState>,
    runtime: tokio::runtime::Runtime,
}

impl Backend {
    pub fn new(state: Arc<AppState>) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio runtime");
        Self { state, runtime }
    }

    /// A blocking call (unlock, profile save, keychain) on a helper thread.
    pub fn blocking<T: Send + 'static>(&self, action: impl FnOnce(Arc<AppState>) -> T + Send + 'static) -> JoinHandle<T> {
        let state = self.state.clone();
        self.runtime.spawn_blocking(move || action(state))
    }

    /// An async call (S3, lock) on the runtime.
    pub fn run<F>(&self, action: impl FnOnce(Arc<AppState>) -> F) -> JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.runtime.spawn(action(self.state.clone()))
    }
}

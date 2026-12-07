//! Runs a detached async task: the flows that a sync caller starts (an F-key, a finished job refreshing
//! the panels) need somewhere to run. The real one uses the app's tokio runtime; tests collect the tasks
//! and run them when they say so, which keeps every test deterministic.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::backend::Backend;

pub type Task = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

pub trait Spawner: Send + Sync {
    fn spawn(&self, task: Task);
}

/// Tasks on the backend's tokio runtime.
pub struct BackendSpawner(pub Arc<Backend>);

impl Spawner for BackendSpawner {
    fn spawn(&self, task: Task) {
        drop(self.0.run(|_| task)); // detached: nobody awaits it
    }
}

#[cfg(test)]
pub mod manual {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    /// Holds spawned tasks until `run_all` awaits them in spawn order (tasks they spawn run too).
    #[derive(Default)]
    pub struct ManualSpawner {
        tasks: Mutex<VecDeque<Task>>,
    }

    impl ManualSpawner {
        pub fn pending(&self) -> usize {
            self.tasks.lock().unwrap().len()
        }

        pub async fn run_all(&self) {
            loop {
                let next = self.tasks.lock().unwrap().pop_front();
                match next {
                    Some(task) => task.await,
                    None => return,
                }
            }
        }
    }

    impl Spawner for ManualSpawner {
        fn spawn(&self, task: Task) {
            self.tasks.lock().unwrap().push_back(task);
        }
    }
}

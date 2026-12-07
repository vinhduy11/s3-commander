//! The native "save as" path dialog as a trait (`chooseSavePath` / `chooseCopyPath`): the viewer's Save as
//! copy and the presigned URL list use it. The real implementation (gpui `prompt_for_new_path`) comes with the
//! phase 5b views; tests use `fake::FakeChooser`.

use crate::browse::browse_api::ApiFuture;

pub trait SavePathChooser: Send + Sync {
    /// The path the user chose, or `None` when they cancel. `default_path` is a suggestion (a full path or a
    /// bare file name).
    fn choose_save_path(&self, default_path: String) -> ApiFuture<Option<String>>;

    /// True when the dialog itself asks before replacing an existing file, so a path it returns may be
    /// overwritten without asking again. The default is false: the core then refuses to replace a file.
    fn confirms_overwrite(&self) -> bool {
        false
    }
}

#[cfg(test)]
pub mod fake {
    use std::sync::Arc;

    use super::*;
    use crate::browse::fake_api::Script;

    /// Scripted dialog: every call is recorded in `choose.calls()`; by default the user cancels.
    pub struct FakeChooser {
        pub choose: Script<String, Option<String>>,
        /// What `confirms_overwrite` answers (default false, like a dialog that does not ask).
        pub confirms: std::sync::atomic::AtomicBool,
    }

    impl FakeChooser {
        pub fn new() -> Arc<Self> {
            Arc::new(Self { choose: Script::new(Box::new(|_| Ok(None))), confirms: Default::default() })
        }
    }

    impl SavePathChooser for FakeChooser {
        fn choose_save_path(&self, default_path: String) -> ApiFuture<Option<String>> {
            self.choose.run(default_path)
        }
        fn confirms_overwrite(&self) -> bool {
            self.confirms.load(std::sync::atomic::Ordering::SeqCst)
        }
    }
}

//! Copy text to the clipboard (`clipboard.ts`) as a trait: the presigned URL dialogs and the About details use
//! it. The real implementation writes through gpui (`cx.write_to_clipboard`) and comes with the phase 5b views;
//! tests use `fake::FakeClipboard`. The WebView's selection fallback has no counterpart: a native clipboard
//! write either works or the implementation says it did not.

pub trait Clipboard: Send + Sync {
    /// Whether the text reached the clipboard.
    fn copy_text(&self, text: &str) -> bool;
}

#[cfg(test)]
pub mod fake {
    use std::sync::Mutex;

    use super::*;

    /// Remembers every copy; `refuse()` makes the next copies fail.
    #[derive(Default)]
    pub struct FakeClipboard {
        copied: Mutex<Vec<String>>,
        refusing: Mutex<bool>,
    }

    impl FakeClipboard {
        pub fn refuse(&self) {
            *self.refusing.lock().unwrap() = true;
        }

        pub fn copied(&self) -> Vec<String> {
            self.copied.lock().unwrap().clone()
        }
    }

    impl Clipboard for FakeClipboard {
        fn copy_text(&self, text: &str) -> bool {
            if *self.refusing.lock().unwrap() {
                return false;
            }
            self.copied.lock().unwrap().push(text.to_string());
            true
        }
    }
}

//! The GPUI side of the two platform pieces the flows take as traits: the clipboard and the native "save as"
//! dialog. Both need an `App` context, which a `Send + Sync` trait object cannot hold, so the flows talk to a
//! queue and a view drains it on the UI thread (`GpuiClipboard::flush`, `serve_save_requests`).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use gpui::{App, AsyncApp, ClipboardItem};
use tokio::sync::{mpsc, oneshot};

use crate::browse::browse_api::ApiFuture;
use crate::ops::clipboard::Clipboard;
use crate::ops::save_chooser::SavePathChooser;

/// Texts waiting for the UI thread to put them on the system clipboard.
#[derive(Default)]
pub struct GpuiClipboard {
    pending: Mutex<Vec<String>>,
}

impl Clipboard for GpuiClipboard {
    /// Queued, so `true` means "will be copied by the next `flush`"; a view flushes right after the call.
    fn copy_text(&self, text: &str) -> bool {
        self.pending.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).push(text.to_string());
        true
    }
}

impl GpuiClipboard {
    /// Writes the queued texts to the clipboard in order; returns how many.
    pub fn flush(&self, cx: &mut App) -> usize {
        let texts = std::mem::take(&mut *self.pending.lock().unwrap_or_else(|poisoned| poisoned.into_inner()));
        let count = texts.len();
        for text in texts {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        count
    }
}

pub struct SaveRequest {
    pub default_path: String,
    pub reply: oneshot::Sender<Result<Option<String>, String>>,
}

/// Asks the UI thread for gpui's `prompt_for_new_path`.
pub struct GpuiSavePathChooser(mpsc::UnboundedSender<SaveRequest>);

pub fn save_channel() -> (GpuiSavePathChooser, mpsc::UnboundedReceiver<SaveRequest>) {
    let (tx, rx) = mpsc::unbounded_channel();
    (GpuiSavePathChooser(tx), rx)
}

impl SavePathChooser for GpuiSavePathChooser {
    /// The native save panel asks before it replaces an existing file (macOS NSSavePanel, the Windows and GTK dialogs).
    fn confirms_overwrite(&self) -> bool {
        true
    }

    fn choose_save_path(&self, default_path: String) -> ApiFuture<Option<String>> {
        let (reply, answer) = oneshot::channel();
        let sent = self.0.send(SaveRequest { default_path, reply });
        Box::pin(async move {
            sent.map_err(|_| "The save dialog is not available".to_string())?;
            answer.await.map_err(|_| "The save dialog was closed".to_string())?
        })
    }
}

/// A suggestion ("/a/b/c.txt" or "c.txt") as the folder the dialog opens in and the proposed file name.
pub fn split_default(default_path: &str, fallback_dir: Option<PathBuf>) -> (PathBuf, String) {
    let path = Path::new(default_path);
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    match path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        Some(parent) => (parent.to_path_buf(), name),
        None => (fallback_dir.unwrap_or_else(|| PathBuf::from(".")), name),
    }
}

/// Runs on the UI thread for the life of the window: one native dialog per request.
pub async fn serve_save_requests(mut requests: mpsc::UnboundedReceiver<SaveRequest>, cx: &AsyncApp) {
    while let Some(request) = requests.recv().await {
        let (dir, name) = split_default(&request.default_path, dirs::download_dir().or_else(dirs::home_dir));
        let asked = cx.update(|app| app.prompt_for_new_path(&dir, Some(&name)));
        let answer = match asked {
            Ok(receiver) => match receiver.await {
                Ok(Ok(chosen)) => Ok(chosen.map(|path| path.to_string_lossy().into_owned())),
                Ok(Err(err)) => Err(err.to_string()),
                Err(_) => Ok(None),
            },
            Err(err) => Err(err.to_string()),
        };
        let _ = request.reply.send(answer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clipboard_queues_texts_in_order_and_says_yes() {
        let clipboard = GpuiClipboard::default();
        assert!(clipboard.copy_text("a"));
        assert!(clipboard.copy_text("b"));
        assert_eq!(*clipboard.pending.lock().unwrap(), vec!["a", "b"]);
    }

    #[test]
    fn a_suggestion_splits_into_folder_and_name() {
        assert_eq!(split_default("/h/docs/a.txt", None), (PathBuf::from("/h/docs"), "a.txt".to_string()));
        assert_eq!(split_default("presigned-urls.txt", Some(PathBuf::from("/dl"))), (PathBuf::from("/dl"), "presigned-urls.txt".to_string()));
    }

    #[tokio::test]
    async fn a_request_reaches_the_ui_side_and_its_answer_comes_back() {
        let (chooser, mut requests) = save_channel();
        let asking = tokio::spawn(chooser.choose_save_path("x.txt".into()));
        let request = requests.recv().await.expect("request");
        assert_eq!(request.default_path, "x.txt");
        request.reply.send(Ok(Some("/t/x.txt".into()))).unwrap();
        assert_eq!(asking.await.unwrap(), Ok(Some("/t/x.txt".to_string())));
    }

    #[tokio::test]
    async fn a_gone_ui_side_is_an_error_not_a_hang() {
        let (chooser, requests) = save_channel();
        drop(requests);
        assert!(chooser.choose_save_path("x".into()).await.is_err());
    }
}

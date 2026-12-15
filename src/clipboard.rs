use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

const CF_UNICODETEXT: u32 = 13;
const MAX_HISTORY_ITEMS: usize = 4;
const MAX_ITEM_BYTES: usize = 2_048;
const MAX_CLIPBOARD_UNITS: usize = MAX_ITEM_BYTES / 2;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ClipboardSnapshot {
    pub enabled: bool,
    pub items: Vec<String>,
}

enum WorkerCommand {
    Capture,
    Shutdown,
}

pub struct ClipboardClient {
    sender: Sender<WorkerCommand>,
    enabled: Arc<AtomicBool>,
    capture_queued: Arc<AtomicBool>,
    capture_gate: Arc<Mutex<()>>,
    history: Arc<Mutex<VecDeque<String>>>,
}

impl ClipboardClient {
    #[cfg(test)]
    pub fn start(enabled: bool) -> (Self, JoinHandle<()>) {
        Self::start_with_notify(enabled, 0, 0)
    }

    pub fn start_with_notify(
        enabled: bool,
        notify_hwnd: isize,
        notify_message: u32,
    ) -> (Self, JoinHandle<()>) {
        let (sender, receiver) = mpsc::channel();
        let enabled = Arc::new(AtomicBool::new(enabled));
        let capture_queued = Arc::new(AtomicBool::new(false));
        let capture_gate = Arc::new(Mutex::new(()));
        let history = Arc::new(Mutex::new(VecDeque::new()));
        let worker_enabled = Arc::clone(&enabled);
        let worker_queued = Arc::clone(&capture_queued);
        let worker_gate = Arc::clone(&capture_gate);
        let worker_history = Arc::clone(&history);

        let worker = thread::spawn(move || {
            while let Ok(command) = receiver.recv() {
                match command {
                    WorkerCommand::Capture => {
                        worker_queued.store(false, Ordering::SeqCst);
                        let captured = capture_if_enabled(
                            &worker_enabled,
                            &worker_gate,
                            &worker_history,
                            || unsafe { read_clipboard_text() },
                        );
                        if captured {
                            crate::modules::notify_window(notify_hwnd, notify_message);
                        }
                    }
                    WorkerCommand::Shutdown => break,
                }
            }
        });

        (
            Self {
                sender,
                enabled,
                capture_queued,
                capture_gate,
                history,
            },
            worker,
        )
    }

    pub fn snapshot(&self) -> ClipboardSnapshot {
        ClipboardSnapshot {
            enabled: self.enabled.load(Ordering::SeqCst),
            items: self
                .history
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .iter()
                .cloned()
                .collect(),
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        let _capture_guard = self
            .capture_gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.enabled.store(enabled, Ordering::SeqCst);
        if !enabled {
            self.clear_history();
        }
    }

    pub fn clipboard_changed(&self) {
        if !self.enabled.load(Ordering::SeqCst)
            || self
                .capture_queued
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
        {
            return;
        }
        if self.sender.send(WorkerCommand::Capture).is_err() {
            self.capture_queued.store(false, Ordering::SeqCst);
        }
    }

    pub fn delete(&self, index: usize) {
        let _capture_guard = self
            .capture_gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut history = self
            .history
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if index < history.len() {
            history.remove(index);
        }
    }

    pub fn clear(&self) {
        let _capture_guard = self
            .capture_gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.clear_history();
    }

    fn clear_history(&self) {
        self.history
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
    }

    pub fn shutdown(&self) {
        let _ = self.sender.send(WorkerCommand::Shutdown);
    }
}

fn capture_if_enabled(
    enabled: &AtomicBool,
    capture_gate: &Mutex<()>,
    history: &Mutex<VecDeque<String>>,
    read: impl FnOnce() -> Option<String>,
) -> bool {
    let _capture_guard = capture_gate
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if !enabled.load(Ordering::SeqCst) {
        return false;
    }
    let Some(text) = read() else {
        return false;
    };
    if !enabled.load(Ordering::SeqCst) {
        return false;
    }
    let text = bound_text(&text);
    if text.is_empty() {
        return false;
    }

    let mut history = history
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if !enabled.load(Ordering::SeqCst) {
        return false;
    }
    if history.front() == Some(&text) {
        return false;
    }
    history.push_front(text);
    history.truncate(MAX_HISTORY_ITEMS);
    true
}

fn bound_text(text: &str) -> String {
    let mut end = text.len().min(MAX_ITEM_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

unsafe fn read_clipboard_text() -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() || OpenClipboard(None).is_err() {
            return None;
        }
        let _clipboard = ClipboardGuard;
        let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
        if handle == HANDLE::default() {
            return None;
        }
        let memory = HGLOBAL(handle.0);
        let size = GlobalSize(memory);
        if size < std::mem::size_of::<u16>() {
            return None;
        }
        let pointer = GlobalLock(memory).cast::<u16>();
        if pointer.is_null() {
            return None;
        }
        let _memory = GlobalMemoryGuard(memory);
        let available_units = (size / std::mem::size_of::<u16>()).min(MAX_CLIPBOARD_UNITS);
        let units = std::slice::from_raw_parts(pointer, available_units);
        let length = units
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(units.len());
        let text = String::from_utf16_lossy(&units[..length]);
        (!text.is_empty()).then_some(text)
    }
}

struct ClipboardGuard;

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

struct GlobalMemoryGuard(HGLOBAL);

impl Drop for GlobalMemoryGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = GlobalUnlock(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_HISTORY_ITEMS, MAX_ITEM_BYTES, bound_text, capture_if_enabled};
    use std::collections::VecDeque;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn disabled_capture_never_calls_the_clipboard_reader() {
        let enabled = AtomicBool::new(false);
        let capture_gate = Mutex::new(());
        let history = Mutex::new(VecDeque::new());
        let called = AtomicBool::new(false);

        capture_if_enabled(&enabled, &capture_gate, &history, || {
            called.store(true, Ordering::SeqCst);
            Some("private text".to_owned())
        });

        assert!(!called.load(Ordering::SeqCst));
        assert!(history.lock().unwrap().is_empty());
    }

    #[test]
    fn capture_is_bounded_and_deduplicates_consecutive_text() {
        let enabled = AtomicBool::new(true);
        let capture_gate = Mutex::new(());
        let history = Mutex::new(VecDeque::new());
        let text = "a".repeat(MAX_ITEM_BYTES + 50);

        capture_if_enabled(&enabled, &capture_gate, &history, || Some(text.clone()));
        capture_if_enabled(&enabled, &capture_gate, &history, || Some(text));

        let history = history.lock().unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history.front().unwrap().len(), MAX_ITEM_BYTES);
    }

    #[test]
    fn history_keeps_only_the_most_recent_items() {
        let enabled = AtomicBool::new(true);
        let capture_gate = Mutex::new(());
        let history = Mutex::new(VecDeque::new());
        for value in ["one", "two", "three", "four", "five"] {
            capture_if_enabled(&enabled, &capture_gate, &history, || Some(value.to_owned()));
        }

        let history = history.lock().unwrap();
        assert_eq!(history.len(), MAX_HISTORY_ITEMS);
        assert_eq!(history.front().unwrap(), "five");
        assert_eq!(history.back().unwrap(), "two");
    }

    #[test]
    fn text_limit_does_not_split_a_utf8_character() {
        let text = format!("{}é", "a".repeat(MAX_ITEM_BYTES - 1));
        let bounded = bound_text(&text);

        assert_eq!(bounded.len(), MAX_ITEM_BYTES - 1);
        assert!(bounded.is_char_boundary(bounded.len()));
    }

    #[test]
    fn deletion_clear_and_disabling_remove_memory_history() {
        let (client, worker) = super::ClipboardClient::start(true);
        client
            .history
            .lock()
            .unwrap()
            .extend(["one".to_owned(), "two".to_owned()]);

        client.delete(0);
        assert_eq!(client.snapshot().items, ["two"]);
        client.clear();
        assert!(client.snapshot().items.is_empty());

        client
            .history
            .lock()
            .unwrap()
            .push_back("sensitive".to_owned());
        client.set_enabled(false);
        assert!(client.snapshot().items.is_empty());

        client.shutdown();
        worker.join().unwrap();
    }
}

use crate::settings::Settings;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const MAX_WATCHDOG_RESTARTS: u32 = 3;
pub(crate) const MAX_PANIC_LOG_BYTES: usize = 256 * 1024;
static PANIC_LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static PANIC_HOOK_INSTALLED: OnceLock<()> = OnceLock::new();

pub(crate) fn install_panic_hook() {
    PANIC_HOOK_INSTALLED.get_or_init(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
                *s
            } else if let Some(s) = info.payload().downcast_ref::<String>() {
                s.as_str()
            } else {
                "unknown panic"
            };
            let clean_msg: String = msg
                .chars()
                .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
                .take(300)
                .collect();
            let loc = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "unknown".to_owned());
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let line = format!("[{ts}] {loc}: {clean_msg}\n");
            let log_path = Settings::dir().join("panic.log");
            append_bounded_panic_log(&log_path, &line);
            prev(info);
        }));
    });
}

pub(crate) fn append_bounded_panic_log(path: &Path, line: &str) {
    append_bounded_log(path, line, MAX_PANIC_LOG_BYTES);
}

pub(crate) fn append_bounded_log(path: &Path, line: &str, max_bytes: usize) {
    let _guard = PANIC_LOG_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let entry = if line.len() > max_bytes {
        let mut end = max_bytes.saturating_sub(1);
        while end > 0 && !line.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}\n", &line[..end])
    } else {
        line.to_owned()
    };

    let cur_len = fs::metadata(path).map(|m| m.len() as usize).unwrap_or(0);
    if cur_len + entry.len() <= max_bytes {
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = file.write_all(entry.as_bytes());
        }
        return;
    }

    let existing = fs::read(path).unwrap_or_default();
    let max_keep = max_bytes.saturating_sub(entry.len());
    let tail_start = if existing.len() > max_keep {
        let raw_start = existing.len() - max_keep;
        existing[raw_start..]
            .iter()
            .position(|&b| b == b'\n')
            .map(|rel| raw_start + rel + 1)
            .unwrap_or_else(|| {
                let mut pos = raw_start;
                while pos < existing.len() && (existing[pos] & 0b1100_0000) == 0b1000_0000 {
                    pos += 1;
                }
                pos
            })
    } else {
        0
    };
    if let Ok(mut file) = fs::File::create(path) {
        let _ = file.write_all(&existing[tail_start..]);
        let _ = file.write_all(entry.as_bytes());
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProviderHealthState {
    Healthy,
    Recovered,
    Isolated,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderHealth {
    pub id: &'static str,
    pub state: ProviderHealthState,
    pub restarts: u32,
    pub note: String,
}

#[derive(Default)]
pub struct WatchdogRegistry {
    entries: BTreeMap<&'static str, ProviderHealth>,
}

impl WatchdogRegistry {
    pub fn record_healthy(&mut self, id: &'static str) {
        let entry = self.entries.entry(id).or_insert_with(|| ProviderHealth {
            id,
            state: ProviderHealthState::Healthy,
            restarts: 0,
            note: String::new(),
        });
        entry.state = if entry.restarts > 0 {
            ProviderHealthState::Recovered
        } else {
            ProviderHealthState::Healthy
        };
        entry.note.clear();
    }

    pub fn record_isolated(&mut self, id: &'static str, note: String) {
        let entry = self.entries.entry(id).or_insert_with(|| ProviderHealth {
            id,
            state: ProviderHealthState::Isolated,
            restarts: 0,
            note: String::new(),
        });
        entry.state = ProviderHealthState::Isolated;
        entry.note = note;
    }

    pub fn can_restart(&self, id: &'static str) -> bool {
        self.entries
            .get(id)
            .is_none_or(|entry| entry.restarts < MAX_WATCHDOG_RESTARTS)
    }

    pub fn record_restart(&mut self, id: &'static str) -> u32 {
        let entry = self.entries.entry(id).or_insert_with(|| ProviderHealth {
            id,
            state: ProviderHealthState::Recovered,
            restarts: 0,
            note: String::new(),
        });
        entry.restarts = entry.restarts.saturating_add(1);
        entry.state = ProviderHealthState::Recovered;
        entry.restarts
    }

    pub fn snapshot(&self) -> Vec<ProviderHealth> {
        self.entries.values().cloned().collect()
    }
}

static WATCHDOG: OnceLock<Mutex<WatchdogRegistry>> = OnceLock::new();

pub fn with_watchdog<T>(update: impl FnOnce(&mut WatchdogRegistry) -> T) -> T {
    let watchdog = WATCHDOG.get_or_init(|| Mutex::new(WatchdogRegistry::default()));
    let mut guard = watchdog
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    update(&mut guard)
}

pub fn spawn_isolated_worker<F>(
    id: &'static str,
    thread_name: &str,
    notify_hwnd: isize,
    notify_message: u32,
    mut body: F,
) -> JoinHandle<()>
where
    F: FnMut() + Send + 'static,
{
    with_watchdog(|watchdog| watchdog.record_healthy(id));
    let builder = thread::Builder::new().name(thread_name.to_owned());
    let run = move || {
        loop {
            match catch_unwind(AssertUnwindSafe(&mut body)) {
                Ok(()) => break,
                Err(payload) => {
                    let reason = if let Some(text) = payload.downcast_ref::<&str>() {
                        (*text).to_owned()
                    } else if let Some(text) = payload.downcast_ref::<String>() {
                        text.clone()
                    } else {
                        "worker panicked".to_owned()
                    };
                    eprintln!("Provider '{id}' failed and was isolated: {reason}");
                    let should_retry = with_watchdog(|watchdog| {
                        watchdog.record_isolated(id, reason);
                        if watchdog.can_restart(id) {
                            let _ = watchdog.record_restart(id);
                            true
                        } else {
                            false
                        }
                    });
                    notify_window(notify_hwnd, notify_message);
                    if !should_retry {
                        break;
                    }
                    thread::sleep(std::time::Duration::from_millis(25));
                }
            }
        }
    };
    builder.spawn(run).unwrap_or_else(|_| thread::spawn(|| {}))
}

pub fn notify_window(notify_hwnd: isize, notify_message: u32) {
    if notify_hwnd != 0 && notify_message != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(notify_hwnd as *mut c_void),
                notify_message,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

pub fn publish_if_changed<T: PartialEq>(
    snapshot: &Mutex<T>,
    next: T,
    notify_hwnd: isize,
    notify_message: u32,
) -> bool {
    let mut guard = snapshot
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let changed = *guard != next;
    *guard = next;
    drop(guard);
    if changed {
        notify_window(notify_hwnd, notify_message);
    }
    changed
}

pub trait Module: Send {
    fn id(&self) -> &'static str;
    fn title(&self) -> &'static str;
    fn on_enable(&mut self, _settings: &Settings) {}
}

macro_rules! module {
    ($type_name:ident, $id:literal, $title:literal) => {
        pub struct $type_name;
        impl Module for $type_name {
            fn id(&self) -> &'static str {
                $id
            }
            fn title(&self) -> &'static str {
                $title
            }
        }
    };
}

module!(MediaModule, "media", "Media");
module!(LyricsModule, "lyrics", "Lyrics");
module!(VolumeModule, "volume", "Volume & Spectrum");
module!(BrightnessModule, "brightness", "Brightness");
module!(ClipboardModule, "clipboard", "Clipboard");
module!(SystemModule, "system", "System & GPU");
module!(BluetoothModule, "bluetooth", "Bluetooth");
module!(PrivacyModule, "privacy", "Privacy & Keys");
module!(TimerModule, "timer", "Timer");
module!(CalendarModule, "calendar", "Calendar & Weather");
module!(LookupModule, "lookup", "Quick Lookup");
module!(GameOverlayModule, "game-overlay", "Game Overlay");
module!(ShelfModule, "shelf", "Shelf");
module!(TasksModule, "tasks", "Calendar & Quick Tasks");
module!(TaskReminderModule, "task-reminders", "Task Reminders");
module!(NotificationModule, "notifications", "Notifications & DND");
module!(ControlsModule, "controls", "Controls & Night Tint");
module!(ToolsModule, "tools", "Color, Shot, OCR & QR");
module!(OcrModule, "capture-ocr", "Color Picker, Shot & OCR");
module!(LauncherModule, "launcher", "App & Settings Launcher");
module!(AgentsModule, "agents", "Local Agent Watcher");

pub fn defaults() -> Vec<Box<dyn Module>> {
    vec![
        Box::new(MediaModule),
        Box::new(LyricsModule),
        Box::new(VolumeModule),
        Box::new(BrightnessModule),
        Box::new(ClipboardModule),
        Box::new(SystemModule),
        Box::new(BluetoothModule),
        Box::new(PrivacyModule),
        Box::new(TimerModule),
        Box::new(CalendarModule),
        Box::new(LookupModule),
        Box::new(GameOverlayModule),
        Box::new(ShelfModule),
        Box::new(TasksModule),
        Box::new(TaskReminderModule),
        Box::new(NotificationModule),
        Box::new(ControlsModule),
        Box::new(ToolsModule),
        Box::new(OcrModule),
        Box::new(LauncherModule),
        Box::new(AgentsModule),
    ]
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_WATCHDOG_RESTARTS, ProviderHealthState, WatchdogRegistry, spawn_isolated_worker,
        with_watchdog,
    };

    #[test]
    fn watchdog_caps_restarts_and_tracks_isolation() {
        let mut watchdog = WatchdogRegistry::default();
        watchdog.record_healthy("audio");
        assert!(watchdog.can_restart("audio"));
        for _ in 0..MAX_WATCHDOG_RESTARTS {
            let _ = watchdog.record_restart("audio");
        }
        assert!(!watchdog.can_restart("audio"));
        watchdog.record_isolated("audio", "test fault".to_owned());
        let entry = watchdog
            .snapshot()
            .into_iter()
            .find(|item| item.id == "audio")
            .unwrap();
        assert_eq!(entry.state, ProviderHealthState::Isolated);
        assert_eq!(entry.note, "test fault");
    }

    #[test]
    fn isolated_worker_catches_panic_without_crashing_caller() {
        let handle = spawn_isolated_worker("test-panic-worker", "test-panic", 0, 0, || {
            panic!("simulated provider failure");
        });
        handle.join().unwrap();
        let entry = with_watchdog(|watchdog| {
            watchdog
                .snapshot()
                .into_iter()
                .find(|item| item.id == "test-panic-worker")
                .unwrap()
        });
        assert_eq!(entry.state, ProviderHealthState::Isolated);
        assert_eq!(entry.restarts, MAX_WATCHDOG_RESTARTS);
        assert!(entry.note.contains("simulated provider failure"));
    }

    #[test]
    fn isolated_worker_recovers_within_restart_budget() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicU32, Ordering};

        let attempts = Arc::new(AtomicU32::new(0));
        let worker_attempts = Arc::clone(&attempts);
        let handle =
            spawn_isolated_worker("test-recover-worker", "test-recover", 0, 0, move || {
                if worker_attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                    panic!("transient fault");
                }
            });
        handle.join().unwrap();
        let entry = with_watchdog(|watchdog| {
            watchdog
                .snapshot()
                .into_iter()
                .find(|item| item.id == "test-recover-worker")
                .unwrap()
        });
        assert_eq!(entry.state, ProviderHealthState::Recovered);
        assert_eq!(entry.restarts, 1);
    }

    #[test]
    fn watchdog_records_single_recovery_and_caps_at_isolation() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicU32, Ordering};

        let recover_attempts = Arc::new(AtomicU32::new(0));
        let recover_flag = Arc::clone(&recover_attempts);
        let recover_handle = spawn_isolated_worker(
            "test-phase1-recover",
            "test-phase1-recover",
            0,
            0,
            move || {
                if recover_flag.fetch_add(1, Ordering::SeqCst) == 0 {
                    panic!("transient phase1 panic");
                }
            },
        );
        recover_handle.join().unwrap();
        let recovered = with_watchdog(|watchdog| {
            watchdog
                .snapshot()
                .into_iter()
                .find(|item| item.id == "test-phase1-recover")
                .unwrap()
        });
        assert_eq!(recovered.restarts, 1);
        assert_eq!(recovered.state, ProviderHealthState::Recovered);

        let exhaust_attempts = Arc::new(AtomicU32::new(0));
        let exhaust_flag = Arc::clone(&exhaust_attempts);
        let exhaust_handle = spawn_isolated_worker(
            "test-phase1-exhaust",
            "test-phase1-exhaust",
            0,
            0,
            move || {
                exhaust_flag.fetch_add(1, Ordering::SeqCst);
                panic!("persistent phase1 panic");
            },
        );
        exhaust_handle.join().unwrap();
        let isolated = with_watchdog(|watchdog| {
            watchdog
                .snapshot()
                .into_iter()
                .find(|item| item.id == "test-phase1-exhaust")
                .unwrap()
        });
        assert_eq!(
            exhaust_attempts.load(Ordering::SeqCst),
            MAX_WATCHDOG_RESTARTS + 1
        );
        assert_eq!(isolated.restarts, MAX_WATCHDOG_RESTARTS);
        assert_eq!(isolated.state, ProviderHealthState::Isolated);
    }

    #[test]
    fn bounded_panic_log_appends_and_caps_at_256_kib() {
        let path = std::env::temp_dir().join("superior_island_panic_log_test.log");
        let _ = std::fs::remove_file(&path);
        let chunk = format!("[1] src\\window.rs:10:1: {}\n", "x".repeat(4000));
        for _ in 0..80 {
            super::append_bounded_panic_log(&path, &chunk);
        }
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.len() <= super::MAX_PANIC_LOG_BYTES);
        assert!(!bytes.is_empty());
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.ends_with('\n'));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn bounded_frame_stats_log_caps_at_64_kib() {
        let path = std::env::temp_dir().join("superior_island_frame_stats_test.txt");
        let _ = std::fs::remove_file(&path);
        let cap = 64 * 1024;
        let line = format!(
            "[10] presented=600 (+600) heartbeat_ticks=0 (+0) {}\n",
            "y".repeat(2000)
        );
        for _ in 0..50 {
            super::append_bounded_log(&path, &line, cap);
        }
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.len() <= cap);
        assert!(!bytes.is_empty());
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.ends_with('\n'));
        let _ = std::fs::remove_file(&path);
    }
}

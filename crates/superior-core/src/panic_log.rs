use crate::settings::Settings;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_PANIC_LOG_BYTES: usize = 256 * 1024;
static PANIC_LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static PANIC_HOOK_INSTALLED: OnceLock<()> = OnceLock::new();

pub fn install_panic_hook() {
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

pub fn append_bounded_panic_log(path: &Path, line: &str) {
    append_bounded_log(path, line, MAX_PANIC_LOG_BYTES);
}

pub fn append_bounded_log(path: &Path, line: &str, max_bytes: usize) {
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

#[cfg(test)]
mod tests {
    use super::{MAX_PANIC_LOG_BYTES, append_bounded_log, append_bounded_panic_log};

    #[test]
    fn bounded_panic_log_caps_at_256_kib_in_core() {
        let path = std::env::temp_dir().join("superior_core_panic_log_test.log");
        let _ = std::fs::remove_file(&path);
        let chunk = format!("[1] panic_log.rs:10:1: {}\n", "x".repeat(4000));
        for _ in 0..80 {
            append_bounded_panic_log(&path, &chunk);
        }
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.len() <= MAX_PANIC_LOG_BYTES);
        assert!(!bytes.is_empty());
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.ends_with('\n'));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn bounded_frame_stats_log_caps_at_64_kib_in_core() {
        let path = std::env::temp_dir().join("superior_core_frame_stats_test.txt");
        let _ = std::fs::remove_file(&path);
        let cap = 64 * 1024;
        let line = format!("[10] presented=600 {}\n", "y".repeat(2000));
        for _ in 0..50 {
            append_bounded_log(&path, &line, cap);
        }
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.len() <= cap);
        assert!(!bytes.is_empty());
        let _ = std::fs::remove_file(&path);
    }
}

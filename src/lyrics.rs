use serde_json::Value;
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::SystemTime;

const MAX_MEMORY_ENTRIES: usize = 16;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LyricLine {
    pub time_ms: Option<u64>,
    pub text: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LyricsStatus {
    Disabled,
    Idle,
    Fetching,
    Synced,
    Plain,
    NotFound,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LyricsSnapshot {
    pub status: LyricsStatus,
    pub track_key: String,
    pub lines: Vec<LyricLine>,
}

impl Default for LyricsSnapshot {
    fn default() -> Self {
        Self {
            status: LyricsStatus::Disabled,
            track_key: String::new(),
            lines: Vec::new(),
        }
    }
}

struct RequestArgs {
    enabled: bool,
    artist: String,
    title: String,
    album: String,
    duration_ms: u64,
    cache_max_mb: u32,
}

enum WorkerCommand {
    Request(RequestArgs),
    ClearCache,
    Shutdown,
}

pub struct LyricsClient {
    sender: Sender<WorkerCommand>,
    snapshot: Arc<Mutex<LyricsSnapshot>>,
}

impl LyricsClient {
    pub fn start_with_notify(notify_hwnd: isize, notify_message: u32) -> (Self, JoinHandle<()>) {
        let (sender, receiver) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(LyricsSnapshot::default()));
        let worker_snapshot = Arc::clone(&snapshot);

        let worker = crate::modules::spawn_isolated_worker(
            "lyrics",
            "superior-lyrics",
            notify_hwnd,
            notify_message,
            move || {
                let mut mem_cache: VecDeque<LyricsSnapshot> = VecDeque::new();
                let mut last_key = String::new();
                let mut last_enabled = false;

                while let Ok(cmd) = receiver.recv() {
                    match cmd {
                        WorkerCommand::ClearCache => {
                            mem_cache.clear();
                            clear_disk_cache(&cache_dir());
                            last_key.clear();
                            crate::modules::publish_if_changed(
                                &worker_snapshot,
                                LyricsSnapshot::default(),
                                notify_hwnd,
                                notify_message,
                            );
                        }
                        WorkerCommand::Request(args) => {
                            if !args.enabled {
                                last_enabled = false;
                                last_key.clear();
                                crate::modules::publish_if_changed(
                                    &worker_snapshot,
                                    LyricsSnapshot {
                                        status: LyricsStatus::Disabled,
                                        track_key: String::new(),
                                        lines: Vec::new(),
                                    },
                                    notify_hwnd,
                                    notify_message,
                                );
                                continue;
                            }

                            let key = track_key(&args.artist, &args.title, &args.album);
                            if args.title.trim().is_empty() {
                                last_enabled = true;
                                last_key.clear();
                                crate::modules::publish_if_changed(
                                    &worker_snapshot,
                                    LyricsSnapshot {
                                        status: LyricsStatus::Idle,
                                        track_key: String::new(),
                                        lines: Vec::new(),
                                    },
                                    notify_hwnd,
                                    notify_message,
                                );
                                continue;
                            }

                            if last_enabled && last_key == key {
                                continue;
                            }
                            last_enabled = true;
                            last_key = key.clone();

                            if let Some(cached) =
                                mem_cache.iter().find(|entry| entry.track_key == key)
                            {
                                crate::modules::publish_if_changed(
                                    &worker_snapshot,
                                    cached.clone(),
                                    notify_hwnd,
                                    notify_message,
                                );
                                continue;
                            }

                            crate::modules::publish_if_changed(
                                &worker_snapshot,
                                LyricsSnapshot {
                                    status: LyricsStatus::Fetching,
                                    track_key: key.clone(),
                                    lines: Vec::new(),
                                },
                                notify_hwnd,
                                notify_message,
                            );

                            let fetched = fetch_with_disk_cache(&args, &key);
                            push_memory_cache(&mut mem_cache, fetched.clone());
                            crate::modules::publish_if_changed(
                                &worker_snapshot,
                                fetched,
                                notify_hwnd,
                                notify_message,
                            );
                        }
                        WorkerCommand::Shutdown => break,
                    }
                }
            },
        );

        (Self { sender, snapshot }, worker)
    }

    pub fn request(
        &self,
        enabled: bool,
        artist: &str,
        title: &str,
        album: &str,
        duration_ms: u64,
        cache_max_mb: u32,
    ) {
        let _ = self.sender.send(WorkerCommand::Request(RequestArgs {
            enabled,
            artist: artist.to_string(),
            title: title.to_string(),
            album: album.to_string(),
            duration_ms,
            cache_max_mb,
        }));
    }

    pub fn clear_cache(&self) {
        let _ = self.sender.send(WorkerCommand::ClearCache);
    }

    pub fn snapshot(&self) -> LyricsSnapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn shutdown(&self) {
        let _ = self.sender.send(WorkerCommand::Shutdown);
    }
}

pub fn track_key(artist: &str, title: &str, album: &str) -> String {
    format!(
        "{}|{}|{}",
        artist.trim().to_ascii_lowercase(),
        title.trim().to_ascii_lowercase(),
        album.trim().to_ascii_lowercase()
    )
}

/// Parses synchronized LRC `[mm:ss.xx] text` lines, handling multiple tags per line.
pub fn parse_lrc(raw: &str) -> Vec<LyricLine> {
    let mut out = Vec::new();
    for raw_line in raw.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut cursor = trimmed;
        let mut timestamps = Vec::new();
        while cursor.starts_with('[') {
            let Some(close_idx) = cursor.find(']') else {
                break;
            };
            let inside = &cursor[1..close_idx];
            if let Some(ms) = parse_lrc_timestamp(inside) {
                timestamps.push(ms);
                cursor = cursor[close_idx + 1..].trim_start();
            } else {
                // Non-time tag like [ti:...], [ar:...], [offset:...]
                if timestamps.is_empty() {
                    cursor = "";
                }
                break;
            }
        }
        if timestamps.is_empty() {
            continue;
        }
        let text = cursor.trim();
        let display = if text.is_empty() {
            "♪".to_string()
        } else {
            text.to_string()
        };
        for ms in timestamps {
            out.push(LyricLine {
                time_ms: Some(ms),
                text: display.clone(),
            });
        }
    }
    out.sort_by_key(|line| line.time_ms.unwrap_or(u64::MAX));
    out
}

pub fn parse_plain_lyrics(raw: &str) -> Vec<LyricLine> {
    raw.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| LyricLine {
            time_ms: None,
            text: line.to_string(),
        })
        .collect()
}

fn parse_lrc_timestamp(tag: &str) -> Option<u64> {
    let (mins_str, sec_part) = tag.split_once(':')?;
    let mins: u64 = mins_str.trim().parse().ok()?;
    let (secs_str, frac_str) = match sec_part.split_once('.') {
        Some((s, f)) => (s, f),
        None => (sec_part, "0"),
    };
    let secs: u64 = secs_str.trim().parse().ok()?;
    let frac_digits = frac_str.trim();
    let frac_ms = match frac_digits.len() {
        0 => 0,
        1 => frac_digits.parse::<u64>().ok()? * 100,
        2 => frac_digits.parse::<u64>().ok()? * 10,
        _ => frac_digits[..3].parse::<u64>().ok()?,
    };
    Some(mins * 60_000 + secs * 1_000 + frac_ms)
}

/// Returns the active lyric index using binary search against `position_ms + lookahead_ms`.
pub fn active_line_index(
    lines: &[LyricLine],
    position_ms: u64,
    lookahead_ms: i32,
) -> Option<usize> {
    if lines.is_empty() {
        return None;
    }
    let adjusted = if lookahead_ms >= 0 {
        position_ms.saturating_add(lookahead_ms as u64)
    } else {
        position_ms.saturating_sub(lookahead_ms.unsigned_abs() as u64)
    };

    let idx = lines.partition_point(|line| line.time_ms.is_some_and(|t| t <= adjusted));
    if idx == 0 {
        if lines.first().is_some_and(|l| l.time_ms.is_some()) {
            None
        } else {
            Some(0)
        }
    } else {
        Some(idx - 1)
    }
}

/// Parses an LRCLIB JSON object or search result array into a `LyricsSnapshot`.
pub fn parse_lrclib_json(raw: &str, key: &str) -> Option<LyricsSnapshot> {
    let parsed: Value = serde_json::from_str(raw).ok()?;
    let obj = match &parsed {
        Value::Object(_) => &parsed,
        Value::Array(items) => items.first()?,
        _ => return None,
    };

    if obj.get("instrumental").and_then(Value::as_bool) == Some(true) {
        return Some(LyricsSnapshot {
            status: LyricsStatus::Plain,
            track_key: key.to_string(),
            lines: vec![LyricLine {
                time_ms: None,
                text: "Instrumental track".to_string(),
            }],
        });
    }

    if let Some(synced) = obj.get("syncedLyrics").and_then(Value::as_str) {
        let lines = parse_lrc(synced);
        if !lines.is_empty() {
            return Some(LyricsSnapshot {
                status: LyricsStatus::Synced,
                track_key: key.to_string(),
                lines,
            });
        }
    }

    if let Some(plain) = obj.get("plainLyrics").and_then(Value::as_str) {
        let lines = parse_plain_lyrics(plain);
        if !lines.is_empty() {
            return Some(LyricsSnapshot {
                status: LyricsStatus::Plain,
                track_key: key.to_string(),
                lines,
            });
        }
    }

    None
}

fn push_memory_cache(cache: &mut VecDeque<LyricsSnapshot>, entry: LyricsSnapshot) {
    if entry.track_key.is_empty() {
        return;
    }
    cache.retain(|item| item.track_key != entry.track_key);
    if cache.len() >= MAX_MEMORY_ENTRIES {
        cache.pop_front();
    }
    cache.push_back(entry);
}

fn fetch_with_disk_cache(args: &RequestArgs, key: &str) -> LyricsSnapshot {
    let dir = cache_dir();
    let max_bytes = (args.cache_max_mb as u64) * 1024 * 1024;
    let file_path = cache_file_path(&dir, key);

    if max_bytes > 0
        && let Ok(cached_raw) = fs::read_to_string(&file_path)
        && let Some(parsed) = parse_lrclib_json(&cached_raw, key)
    {
        return parsed;
    }

    let get_query = build_lrclib_get_path(args);
    let mut raw_body = crate::net::https_get_json("lrclib.net", &get_query);
    if raw_body
        .as_deref()
        .and_then(|json| parse_lrclib_json(json, key))
        .is_none()
    {
        let q = if args.artist.trim().is_empty() {
            args.title.trim().to_string()
        } else {
            format!("{} {}", args.artist.trim(), args.title.trim())
        };
        let search_path = format!("/api/search?q={}", crate::net::url_encode(&q));
        raw_body = crate::net::https_get_json("lrclib.net", &search_path);
    }

    if let Some(raw) = raw_body
        && let Some(snap) = parse_lrclib_json(&raw, key)
    {
        if max_bytes > 0 {
            save_disk_cache(&dir, &file_path, &raw, max_bytes);
        }
        return snap;
    }

    LyricsSnapshot {
        status: LyricsStatus::NotFound,
        track_key: key.to_string(),
        lines: Vec::new(),
    }
}

fn build_lrclib_get_path(args: &RequestArgs) -> String {
    let mut path = format!(
        "/api/get?track_name={}&artist_name={}",
        crate::net::url_encode(args.title.trim()),
        crate::net::url_encode(args.artist.trim()),
    );
    if !args.album.trim().is_empty() {
        path.push_str("&album_name=");
        path.push_str(&crate::net::url_encode(args.album.trim()));
    }
    if args.duration_ms >= 1000 {
        path.push_str("&duration=");
        path.push_str(&(args.duration_ms / 1000).to_string());
    }
    path
}

fn cache_dir() -> PathBuf {
    crate::settings::dir().join("lyrics_cache")
}

fn cache_file_path(dir: &Path, key: &str) -> PathBuf {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in key.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    dir.join(format!("{hash:016x}.json"))
}

fn save_disk_cache(dir: &Path, path: &Path, contents: &str, max_bytes: u64) {
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    let _ = fs::write(path, contents);
    enforce_cache_budget(dir, max_bytes);
}

fn enforce_cache_budget(dir: &Path, max_bytes: u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = entries
        .flatten()
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            Some((entry.path(), meta.len(), modified))
        })
        .collect();

    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= max_bytes {
        return;
    }
    files.sort_by_key(|f| f.2);
    for (path, size, _) in files {
        if total <= max_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
}

fn clear_disk_cache(dir: &Path) {
    let _ = fs::remove_dir_all(dir);
}

#[cfg(test)]
mod tests {
    use super::{
        LyricLine, LyricsStatus, active_line_index, cache_file_path, parse_lrc, parse_lrclib_json,
        track_key,
    };
    use std::path::Path;

    #[test]
    fn lrc_parser_handles_metadata_multi_tags_and_sorts() {
        let raw = "[ti:Song]\n[ar:Artist]\n[00:12.50][00:30.00]Chorus\n[00:05.05]Verse 1\n[00:08.123]Line 2\n";
        let parsed = parse_lrc(raw);
        assert_eq!(parsed.len(), 4);
        assert_eq!(
            parsed[0],
            LyricLine {
                time_ms: Some(5_050),
                text: "Verse 1".to_string()
            }
        );
        assert_eq!(parsed[1].time_ms, Some(8_123));
        assert_eq!(parsed[2].time_ms, Some(12_500));
        assert_eq!(parsed[3].time_ms, Some(30_000));
    }

    #[test]
    fn active_line_binary_search_respects_lookahead_offset() {
        let lines = parse_lrc("[00:10.00]Ten\n[00:20.00]Twenty\n[00:30.00]Thirty\n");
        assert_eq!(active_line_index(&lines, 9_000, 0), None);
        assert_eq!(active_line_index(&lines, 9_600, 500), Some(0));
        assert_eq!(active_line_index(&lines, 20_500, 0), Some(1));
        assert_eq!(active_line_index(&lines, 20_500, -1_000), Some(0));
    }

    #[test]
    fn lrclib_json_parses_synced_and_plain_responses() {
        let synced =
            r#"{"syncedLyrics":"[00:01.00]Hello\n[00:03.00]World","plainLyrics":"Hello\nWorld"}"#;
        let key = track_key("Artist", "Song", "");
        let snap = parse_lrclib_json(synced, &key).expect("parsed");
        assert_eq!(snap.status, LyricsStatus::Synced);
        assert_eq!(snap.lines.len(), 2);

        let plain = r#"[{"plainLyrics":"Line A\nLine B"}]"#;
        let snap_plain = parse_lrclib_json(plain, &key).expect("parsed plain");
        assert_eq!(snap_plain.status, LyricsStatus::Plain);
        assert_eq!(snap_plain.lines.len(), 2);
        assert_ne!(
            cache_file_path(Path::new("x"), "a|b|"),
            cache_file_path(Path::new("x"), "a|c|")
        );
    }
}

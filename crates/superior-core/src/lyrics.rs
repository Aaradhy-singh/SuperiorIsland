use crate::settings::Settings;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAX_LYRICS_CACHE_ENTRY_BYTES: usize = 256 * 1024;
const MAX_PLAIN_LINES: usize = 400;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LyricLine {
    pub timestamp_ms: Option<u64>,
    pub text: String,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LyricsStatus {
    #[default]
    Disabled,
    Loading,
    Ready,
    Unavailable,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LyricsSnapshot {
    pub track_key: String,
    pub status: LyricsStatus,
    pub is_synced: bool,
    pub instrumental: bool,
    pub lines: Vec<LyricLine>,
    pub status_note: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
struct CachedLyricsFile {
    track_key: String,
    #[serde(default)]
    synced_lyrics: String,
    #[serde(default)]
    plain_lyrics: String,
    #[serde(default)]
    instrumental: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LrclibResponse {
    #[serde(default)]
    synced_lyrics: Option<String>,
    #[serde(default)]
    plain_lyrics: Option<String>,
    #[serde(default)]
    instrumental: bool,
}

pub fn track_key(title: &str, artist: &str, album: &str, duration_ms: u64) -> String {
    let clean = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase()
    };
    format!(
        "{}|{}|{}|{}",
        clean(artist),
        clean(title),
        clean(album),
        duration_ms / 1000
    )
}

pub fn cache_dir() -> PathBuf {
    Settings::dir().join("lyrics-cache")
}

pub fn cache_file_path(cache_root: &Path, key: &str) -> PathBuf {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in key.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    cache_root.join(format!("{hash:016x}.json"))
}

pub fn parse_lrc(lrc: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw_line in lrc.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut cursor = trimmed;
        let mut stamps = Vec::new();
        while let Some(rest) = cursor.strip_prefix('[') {
            let Some(end) = rest.find(']') else {
                break;
            };
            let tag = &rest[..end];
            if let Some(ms) = parse_lrc_timestamp(tag) {
                stamps.push(ms);
            }
            cursor = rest[end + 1..].trim_start();
        }
        if stamps.is_empty() {
            continue;
        }
        let text = cursor.trim();
        if text.is_empty() {
            continue;
        }
        for ts in stamps {
            lines.push(LyricLine {
                timestamp_ms: Some(ts),
                text: text.to_owned(),
            });
        }
    }
    lines.sort_by_key(|line| line.timestamp_ms.unwrap_or(u64::MAX));
    lines
}

fn parse_lrc_timestamp(tag: &str) -> Option<u64> {
    let (mins_raw, sec_raw) = tag.split_once(':')?;
    let mins: u64 = mins_raw.trim().parse().ok()?;
    let (secs_part, frac_part) = sec_raw
        .trim()
        .split_once('.')
        .or_else(|| sec_raw.trim().split_once(':'))
        .unwrap_or((sec_raw.trim(), "0"));
    let secs: u64 = secs_part.parse().ok()?;
    if secs >= 60 {
        return None;
    }
    let frac_digits = frac_part.trim();
    let millis = match frac_digits.len() {
        0 => 0,
        1 => frac_digits.parse::<u64>().ok()?.saturating_mul(100),
        2 => frac_digits.parse::<u64>().ok()?.saturating_mul(10),
        _ => frac_digits[..3].parse::<u64>().ok()?,
    };
    Some(
        mins.saturating_mul(60_000)
            .saturating_add(secs.saturating_mul(1000))
            .saturating_add(millis),
    )
}

pub fn parse_plain_lyrics(plain: &str) -> Vec<LyricLine> {
    plain
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(MAX_PLAIN_LINES)
        .map(|line| LyricLine {
            timestamp_ms: None,
            text: line.to_owned(),
        })
        .collect()
}

pub fn active_line_index(lines: &[LyricLine], position_ms: u64, offset_ms: i32) -> Option<usize> {
    let effective = (position_ms as i64).saturating_add(i64::from(offset_ms));
    let mut best = None;
    for (idx, line) in lines.iter().enumerate() {
        let Some(ts) = line.timestamp_ms else {
            continue;
        };
        if (ts as i64) <= effective {
            best = Some(idx);
        } else {
            break;
        }
    }
    best
}

pub fn active_and_next_lines(
    snapshot: &LyricsSnapshot,
    position_ms: u64,
    offset_ms: i32,
) -> (Option<usize>, Option<&LyricLine>, Option<&LyricLine>) {
    if snapshot.lines.is_empty() {
        return (None, None, None);
    }
    if snapshot.is_synced {
        let idx = active_line_index(&snapshot.lines, position_ms, offset_ms).unwrap_or(0);
        return (
            Some(idx),
            snapshot.lines.get(idx),
            snapshot.lines.get(idx + 1),
        );
    }
    (Some(0), snapshot.lines.first(), snapshot.lines.get(1))
}

pub fn parse_lrclib_json(key: String, raw_json: &str) -> Option<LyricsSnapshot> {
    let trimmed = raw_json.trim_start();
    if trimmed.starts_with('[') {
        let items: Vec<LrclibResponse> = serde_json::from_str(trimmed).ok()?;
        for item in items {
            if let Some(snap) = snapshot_from_response(&key, item) {
                return Some(snap);
            }
        }
        return None;
    }
    let item: LrclibResponse = serde_json::from_str(trimmed).ok()?;
    snapshot_from_response(&key, item)
}

fn snapshot_from_response(key: &str, resp: LrclibResponse) -> Option<LyricsSnapshot> {
    snapshot_from_raw(
        key,
        resp.synced_lyrics.as_deref().unwrap_or(""),
        resp.plain_lyrics.as_deref().unwrap_or(""),
        resp.instrumental,
    )
}

fn snapshot_from_raw(
    key: &str,
    synced_raw: &str,
    plain_raw: &str,
    instrumental: bool,
) -> Option<LyricsSnapshot> {
    if let Some(synced_lines) = Some(parse_lrc(synced_raw)).filter(|l| !l.is_empty()) {
        return Some(LyricsSnapshot {
            track_key: key.to_owned(),
            status: LyricsStatus::Ready,
            is_synced: true,
            instrumental: false,
            lines: synced_lines,
            status_note: "Synced (lrclib.net)".to_owned(),
        });
    }
    if let Some(plain_lines) = Some(parse_plain_lyrics(plain_raw)).filter(|l| !l.is_empty()) {
        return Some(LyricsSnapshot {
            track_key: key.to_owned(),
            status: LyricsStatus::Ready,
            is_synced: false,
            instrumental: false,
            lines: plain_lines,
            status_note: "Plain lyrics (lrclib.net)".to_owned(),
        });
    }
    if instrumental {
        return Some(LyricsSnapshot {
            track_key: key.to_owned(),
            status: LyricsStatus::Ready,
            is_synced: false,
            instrumental: true,
            lines: Vec::new(),
            status_note: "Instrumental track".to_owned(),
        });
    }
    None
}

pub fn url_encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            b' ' => out.push_str("%20"),
            other => {
                out.push('%');
                let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{other:02X}"));
            }
        }
    }
    out
}

pub fn build_lrclib_get_path(
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
) -> Option<String> {
    let clean_title = title.trim();
    if clean_title.is_empty() {
        return None;
    }
    let mut path = format!(
        "/api/get?track_name={}&artist_name={}",
        url_encode_component(clean_title),
        url_encode_component(artist.trim())
    );
    if !album.trim().is_empty() {
        path.push_str("&album_name=");
        path.push_str(&url_encode_component(album.trim()));
    }
    if duration_ms >= 1000 {
        path.push_str(&format!("&duration={}", duration_ms / 1000));
    }
    Some(path)
}

pub fn build_lrclib_search_path(title: &str, artist: &str) -> Option<String> {
    let clean_title = title.trim();
    if clean_title.is_empty() {
        return None;
    }
    let q = if artist.trim().is_empty() {
        clean_title.to_owned()
    } else {
        format!("{} {}", artist.trim(), clean_title)
    };
    Some(format!("/api/search?q={}", url_encode_component(&q)))
}

pub fn read_cached_lyrics(cache_root: &Path, key: &str) -> Option<LyricsSnapshot> {
    let path = cache_file_path(cache_root, key);
    let meta = fs::metadata(&path).ok()?;
    if meta.len() as usize > MAX_LYRICS_CACHE_ENTRY_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let entry: CachedLyricsFile = serde_json::from_slice(&bytes).ok()?;
    if entry.track_key != key {
        return None;
    }
    snapshot_from_raw(
        key,
        &entry.synced_lyrics,
        &entry.plain_lyrics,
        entry.instrumental,
    )
    .map(|mut s| {
        if s.instrumental {
            s.status_note = "Instrumental (cached)".to_owned();
        } else if s.is_synced {
            s.status_note = "Synced (cached)".to_owned();
        } else {
            s.status_note = "Plain lyrics (cached)".to_owned();
        }
        s
    })
}

pub fn write_cached_lyrics(
    cache_root: &Path,
    key: &str,
    raw_json: &str,
    cache_max_mb: u32,
) -> Option<LyricsSnapshot> {
    let trimmed = raw_json.trim_start();
    let parsed: LrclibResponse = if trimmed.starts_with('[') {
        serde_json::from_str::<Vec<LrclibResponse>>(trimmed)
            .ok()?
            .into_iter()
            .find(|item| {
                item.instrumental
                    || !item
                        .synced_lyrics
                        .as_deref()
                        .unwrap_or("")
                        .trim()
                        .is_empty()
                    || !item.plain_lyrics.as_deref().unwrap_or("").trim().is_empty()
            })?
    } else {
        serde_json::from_str(trimmed).ok()?
    };

    let snap = snapshot_from_raw(
        key,
        parsed.synced_lyrics.as_deref().unwrap_or(""),
        parsed.plain_lyrics.as_deref().unwrap_or(""),
        parsed.instrumental,
    )?;

    if cache_max_mb > 0 {
        let entry = CachedLyricsFile {
            track_key: key.to_owned(),
            synced_lyrics: parsed.synced_lyrics.unwrap_or_default(),
            plain_lyrics: parsed.plain_lyrics.unwrap_or_default(),
            instrumental: parsed.instrumental,
        };
        if let Ok(bytes) = serde_json::to_vec(&entry)
            && bytes.len() <= MAX_LYRICS_CACHE_ENTRY_BYTES
            && fs::create_dir_all(cache_root).is_ok()
        {
            let target = cache_file_path(cache_root, key);
            let _ = fs::write(&target, bytes);
            enforce_cache_size_limit(cache_root, u64::from(cache_max_mb) * 1024 * 1024);
        }
    }
    Some(snap)
}

pub fn enforce_cache_size_limit(cache_root: &Path, max_bytes: u64) {
    let Ok(entries) = fs::read_dir(cache_root) else {
        return;
    };
    let mut files = Vec::new();
    let mut total: u64 = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            let size = meta.len();
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            total = total.saturating_add(size);
            files.push((modified, size, path));
        }
    }
    if total <= max_bytes {
        return;
    }
    files.sort_by_key(|(mtime, _, _)| *mtime);
    for (_, size, path) in files {
        if total <= max_bytes {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
}

/// Fetches lyrics for a track using the local bounded cache first, then `lrclib.net` via `fetch`.
/// Never fabricates lyrics or timestamps and never performs network IO when `enabled == false`.
#[allow(clippy::too_many_arguments)]
pub fn fetch_lyrics_with<F>(
    enabled: bool,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
    cache_max_mb: u32,
    cache_root: &Path,
    mut fetch: F,
) -> LyricsSnapshot
where
    F: FnMut(&str) -> Option<String>,
{
    if !enabled {
        return LyricsSnapshot {
            status: LyricsStatus::Disabled,
            status_note: "Lyrics off (enable in Style > Options)".to_owned(),
            ..LyricsSnapshot::default()
        };
    }
    let clean_title = title.trim();
    if clean_title.is_empty() {
        return LyricsSnapshot {
            status: LyricsStatus::Unavailable,
            status_note: "Play a track to fetch lyrics".to_owned(),
            ..LyricsSnapshot::default()
        };
    }
    let key = track_key(clean_title, artist, album, duration_ms);
    if cache_max_mb > 0
        && let Some(cached) = read_cached_lyrics(cache_root, &key)
    {
        return cached;
    }

    let mut had_network_response = false;
    if let Some(get_path) = build_lrclib_get_path(clean_title, artist, album, duration_ms)
        && let Some(raw) = fetch(&get_path)
    {
        had_network_response = true;
        if let Some(snap) = write_cached_lyrics(cache_root, &key, &raw, cache_max_mb) {
            return snap;
        }
    }

    if let Some(search_path) = build_lrclib_search_path(clean_title, artist)
        && let Some(raw) = fetch(&search_path)
    {
        had_network_response = true;
        if let Some(snap) = write_cached_lyrics(cache_root, &key, &raw, cache_max_mb) {
            return snap;
        }
    }

    LyricsSnapshot {
        track_key: key,
        status: LyricsStatus::Unavailable,
        is_synced: false,
        instrumental: false,
        lines: Vec::new(),
        status_note: if had_network_response {
            "No lyrics found on lrclib.net".to_owned()
        } else {
            "Lyrics unavailable (network or provider error)".to_owned()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{
        LyricLine, LyricsStatus, active_and_next_lines, active_line_index, cache_file_path,
        enforce_cache_size_limit, fetch_lyrics_with, parse_lrc, parse_lrclib_json,
        parse_plain_lyrics, track_key,
    };
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn synced_lrc_timestamps_and_offset_select_expected_line() {
        let lines = parse_lrc("[00:10.00]Line one\n[00:25.50]Line two\n[ar:Artist]\n");
        assert_eq!(lines.len(), 2);
        assert_eq!(active_line_index(&lines, 9_500, 0), None);
        assert_eq!(active_line_index(&lines, 10_000, 0), Some(0));
        assert_eq!(active_line_index(&lines, 25_200, 400), Some(1));
        assert_eq!(active_line_index(&lines, 25_600, -400), Some(0));
    }

    #[test]
    fn plain_lyrics_fallback_and_lrclib_json_do_not_fabricate_timestamps() {
        let json =
            r#"{"syncedLyrics":"","plainLyrics":"First line\n\nSecond line","instrumental":false}"#;
        let snapshot = parse_lrclib_json("k".to_owned(), json).unwrap();
        assert_eq!(snapshot.status, LyricsStatus::Ready);
        assert!(!snapshot.is_synced);
        assert_eq!(
            snapshot.lines,
            vec![
                LyricLine {
                    timestamp_ms: None,
                    text: "First line".to_owned(),
                },
                LyricLine {
                    timestamp_ms: None,
                    text: "Second line".to_owned(),
                },
            ]
        );
        let (_, cur, next) = active_and_next_lines(&snapshot, 50_000, 0);
        assert_eq!(cur.unwrap().text, "First line");
        assert_eq!(next.unwrap().text, "Second line");
        assert!(parse_plain_lyrics("  \n").is_empty());
    }

    #[test]
    fn instrumental_and_missing_lyrics_degrade_honestly() {
        let inst = parse_lrclib_json(
            "k".to_owned(),
            r#"{"syncedLyrics":null,"plainLyrics":null,"instrumental":true}"#,
        )
        .unwrap();
        assert!(inst.instrumental);
        assert!(inst.lines.is_empty());
        assert!(inst.status_note.contains("Instrumental"));

        assert!(parse_lrclib_json("k".to_owned(), "{malformed").is_none());
    }

    #[test]
    fn track_key_and_cache_path_are_deterministic_and_bounded() {
        let key_a = track_key("  Track  One ", "Artist", "Album", 180_500);
        let key_b = track_key("track one", "artist", "album", 180_000);
        assert_eq!(key_a, key_b);
        let dir = std::env::temp_dir().join("superior-lyrics-test-path");
        assert_eq!(cache_file_path(&dir, &key_a), cache_file_path(&dir, &key_b));
    }

    #[test]
    fn lyrics_fetch_uses_disk_cache_respects_opt_in_and_prunes_oldest() {
        let unique = format!(
            "superior_lyrics_cache_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        let _ = fs::remove_dir_all(&dir);

        let mut net_calls = 0usize;
        let disabled = fetch_lyrics_with(false, "Song", "Band", "", 180_000, 10, &dir, |_| {
            net_calls += 1;
            None
        });
        assert_eq!(disabled.status, LyricsStatus::Disabled);
        assert_eq!(net_calls, 0);

        let live = fetch_lyrics_with(true, "Song", "Band", "LP", 180_000, 10, &dir, |path| {
            net_calls += 1;
            assert!(path.starts_with("/api/get?"));
            Some(r#"{"syncedLyrics":"[00:05.00]Hello world\n[00:12.00]Second line","instrumental":false}"#.to_owned())
        });
        assert_eq!(live.status, LyricsStatus::Ready);
        assert!(live.is_synced);
        assert_eq!(net_calls, 1);

        // Second call must hit cache without calling `fetch`.
        let cached = fetch_lyrics_with(true, "Song", "Band", "LP", 180_000, 10, &dir, |_| {
            net_calls += 1;
            None
        });
        assert_eq!(cached.status, LyricsStatus::Ready);
        assert_eq!(cached.lines.len(), 2);
        assert_eq!(net_calls, 1);

        // Cache cap eviction removes files above byte cap safely.
        let big = dir.join("old_entry.json");
        fs::write(&big, vec![b'x'; 2048]).unwrap();
        enforce_cache_size_limit(&dir, 512);
        let total: u64 = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter_map(|e| e.metadata().ok())
            .map(|m| m.len())
            .sum();
        assert!(total <= 512);
        let _ = fs::remove_dir_all(&dir);
    }
}

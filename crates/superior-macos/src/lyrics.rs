use superior_core::lyrics::fetch_lyrics_with;
pub use superior_core::lyrics::{
    LyricLine, LyricsSnapshot, LyricsStatus, active_and_next_lines, build_lrclib_get_path,
    build_lrclib_search_path, cache_dir,
};

#[cfg(target_os = "macos")]
const MAX_RESPONSE_BYTES: usize = 512 * 1024;

/// Builds a strictly validated HTTPS LRCLIB URL (`https://lrclib.net/...`).
pub fn build_lrclib_url(host: &str, path: &str) -> Option<String> {
    if !host.eq_ignore_ascii_case("lrclib.net") || !path.starts_with('/') {
        return None;
    }
    Some(format!("https://lrclib.net{path}"))
}

#[cfg(target_os = "macos")]
pub fn https_get_lrclib_json(path: &str) -> Option<String> {
    let url = build_lrclib_url("lrclib.net", path)?;
    let out = std::process::Command::new("/usr/bin/curl")
        .args([
            "-fsSL",
            "--max-time",
            "6",
            "--max-filesize",
            "524288",
            "-A",
            concat!(
                "SuperiorIsland/",
                env!("CARGO_PKG_VERSION"),
                " (https://github.com/Aaradhy-singh/SuperiorIsland)"
            ),
            &url,
        ])
        .output()
        .ok()?;
    if !out.status.success() || out.stdout.len() > MAX_RESPONSE_BYTES {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

#[cfg(not(target_os = "macos"))]
pub fn https_get_lrclib_json(_path: &str) -> Option<String> {
    None
}

/// Fetches lyrics for `title` / `artist` via cache or LRCLIB without ever fabricating lines.
pub fn fetch_lyrics(
    enabled: bool,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
    cache_max_mb: u32,
) -> LyricsSnapshot {
    fetch_lyrics_with(
        enabled,
        title,
        artist,
        album,
        duration_ms,
        cache_max_mb,
        &cache_dir(),
        https_get_lrclib_json,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrclib_url_builder_restricts_host_and_requires_slash_path() {
        assert_eq!(
            build_lrclib_url("lrclib.net", "/api/get?track_name=Test"),
            Some("https://lrclib.net/api/get?track_name=Test".to_owned())
        );
        assert!(build_lrclib_url("example.com", "/api/get").is_none());
        assert!(build_lrclib_url("lrclib.net", "api/get").is_none());
    }

    #[test]
    fn disabled_lyrics_returns_disabled_without_network() {
        let snap = fetch_lyrics(false, "Song", "Artist", "", 180_000, 16);
        assert_eq!(snap.status, LyricsStatus::Disabled);
        assert!(snap.lines.is_empty());
    }
}

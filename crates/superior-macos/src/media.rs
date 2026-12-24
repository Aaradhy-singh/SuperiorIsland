use superior_core::layout::current_100ns_ticks;
use superior_core::models::{
    Availability, MediaArt, MediaSnapshot, MediaSourceEntry, PlaybackState, TransportAction,
    build_media_art_from_png,
};

pub fn parse_osascript_player_line(
    app_label: &str,
    source_id: &str,
    line: &str,
) -> Option<MediaSnapshot> {
    let mut parts = line.trim().splitn(7, '\t');
    let state_str = parts.next()?.trim();
    let title = parts.next().unwrap_or("").trim().to_owned();
    let artist = parts.next().unwrap_or("").trim().to_owned();
    let album_title = parts.next().unwrap_or("").trim().to_owned();
    let dur_sec: f64 = parts.next().unwrap_or("0").trim().parse().unwrap_or(0.0);
    let pos_sec: f64 = parts.next().unwrap_or("0").trim().parse().unwrap_or(0.0);

    let playback = match state_str.to_ascii_lowercase().as_str() {
        "playing" => PlaybackState::Playing,
        "paused" => PlaybackState::Paused,
        "stopped" => PlaybackState::Stopped,
        _ => PlaybackState::Unknown,
    };
    if title.is_empty() && playback == PlaybackState::Stopped {
        return None;
    }

    let duration_ms = if app_label == "Spotify" {
        dur_sec.round().max(0.0) as u64
    } else {
        (dur_sec * 1000.0).round().max(0.0) as u64
    };
    let position_ms = (pos_sec * 1000.0).round().max(0.0) as u64;

    Some(MediaSnapshot {
        availability: Availability::Ready,
        playback,
        title,
        artist,
        album_title,
        source_id: source_id.to_owned(),
        source_label: app_label.to_owned(),
        position_ms,
        duration_ms: duration_ms.max(position_ms),
        last_updated_ticks: current_100ns_ticks(),
        shuffle: None,
        repeat_mode: None,
        art: None,
        sources: vec![MediaSourceEntry {
            aumid: source_id.to_owned(),
            label: app_label.to_owned(),
            playing: playback == PlaybackState::Playing,
        }],
    })
}

pub fn decode_art_if_png(bytes: &[u8]) -> Option<std::sync::Arc<MediaArt>> {
    build_media_art_from_png(bytes).map(std::sync::Arc::new)
}

#[cfg(target_os = "macos")]
type MacArtCache = std::sync::Mutex<Option<(String, std::sync::Arc<MediaArt>)>>;
#[cfg(target_os = "macos")]
static MACOS_ART_CACHE: std::sync::OnceLock<MacArtCache> = std::sync::OnceLock::new();

#[cfg(target_os = "macos")]
fn app_is_running(proc_name: &str) -> bool {
    std::process::Command::new("/usr/bin/pgrep")
        .args(["-x", proc_name])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(target_os = "macos")]
fn convert_to_png_with_sips(in_path: &std::path::Path) -> Option<Vec<u8>> {
    let out_path =
        std::env::temp_dir().join(format!("superior_island_art_{}.png", std::process::id()));
    let _ = std::fs::remove_file(&out_path);
    let ok = std::process::Command::new("/usr/bin/sips")
        .args([
            "-s",
            "format",
            "png",
            in_path.to_string_lossy().as_ref(),
            "--out",
            out_path.to_string_lossy().as_ref(),
        ])
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        return None;
    }
    let bytes = std::fs::read(&out_path).ok();
    let _ = std::fs::remove_file(&out_path);
    bytes
}

#[cfg(target_os = "macos")]
pub fn fetch_spotify_artwork(url: &str) -> Option<std::sync::Arc<MediaArt>> {
    if !url.starts_with("https://") {
        return None;
    }
    let cache = MACOS_ART_CACHE.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(guard) = cache.lock()
        && let Some((cached_url, cached_art)) = guard.as_ref()
        && cached_url == url
    {
        return Some(std::sync::Arc::clone(cached_art));
    }
    let tmp = std::env::temp_dir().join(format!(
        "superior_island_spot_art_{}.img",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&tmp);
    let ok = std::process::Command::new("/usr/bin/curl")
        .args([
            "-fsSL",
            "--max-time",
            "4",
            "--max-filesize",
            "2097152",
            "-o",
            tmp.to_string_lossy().as_ref(),
            url,
        ])
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        return None;
    }
    let raw = std::fs::read(&tmp).ok();
    let art = raw
        .as_deref()
        .and_then(decode_art_if_png)
        .or_else(|| convert_to_png_with_sips(&tmp).and_then(|png| decode_art_if_png(&png)));
    let _ = std::fs::remove_file(&tmp);
    if let Some(ref found) = art
        && let Ok(mut guard) = cache.lock()
    {
        *guard = Some((url.to_owned(), std::sync::Arc::clone(found)));
    }
    art
}

#[cfg(target_os = "macos")]
pub fn poll_macos_media(preferred_source: Option<&str>) -> MediaSnapshot {
    let mut found = Vec::new();
    let mut all_sources = Vec::new();

    for (proc_name, bundle_id, script) in [
        (
            "Music",
            "com.apple.Music",
            "try\ntell application \"Music\" to if player state is not stopped then return (player state as string) & \"\t\" & (name of current track) & \"\t\" & (artist of current track) & \"\t\" & (album of current track) & \"\t\" & (duration of current track) & \"\t\" & (player position) & \"\t\"\nend try",
        ),
        (
            "Spotify",
            "com.spotify.client",
            "try\ntell application \"Spotify\" to if player state is not stopped then return (player state as string) & \"\t\" & (name of current track) & \"\t\" & (artist of current track) & \"\t\" & (album of current track) & \"\t\" & (duration of current track) & \"\t\" & (player position) & \"\t\" & (artwork url of current track)\nend try",
        ),
    ] {
        if !app_is_running(proc_name) {
            continue;
        }
        if let Ok(out) = std::process::Command::new("osascript")
            .args(["-e", script])
            .stderr(std::process::Stdio::null())
            .output()
            && out.status.success()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some(mut snap) = parse_osascript_player_line(proc_name, bundle_id, &text) {
                if proc_name == "Spotify"
                    && let Some(art_url) = text.trim().splitn(7, '\t').nth(6)
                {
                    snap.art = fetch_spotify_artwork(art_url.trim());
                }
                all_sources.push(MediaSourceEntry {
                    aumid: bundle_id.to_owned(),
                    label: proc_name.to_owned(),
                    playing: snap.playback == PlaybackState::Playing,
                });
                found.push(snap);
            }
        }
    }

    if found.is_empty() {
        return MediaSnapshot::no_session();
    }
    let idx = preferred_source
        .and_then(|pref| found.iter().position(|s| s.source_id == pref))
        .or_else(|| {
            found
                .iter()
                .position(|s| s.playback == PlaybackState::Playing)
        })
        .unwrap_or(0);
    let mut chosen = found.swap_remove(idx);
    chosen.sources = all_sources;
    chosen
}

#[cfg(target_os = "macos")]
fn resolve_target_app(source_id: &str) -> Option<&'static str> {
    if source_id == "com.spotify.client" {
        Some("Spotify")
    } else if source_id == "com.apple.Music" {
        Some("Music")
    } else {
        let cur = poll_macos_media(None);
        if cur.source_id == "com.spotify.client" {
            Some("Spotify")
        } else if cur.source_id == "com.apple.Music" {
            Some("Music")
        } else {
            None
        }
    }
}

#[cfg(target_os = "macos")]
pub fn send_macos_transport(source_id: &str, action: TransportAction) {
    let Some(app) = resolve_target_app(source_id) else {
        return;
    };
    let verb = match action {
        TransportAction::Previous => "previous track",
        TransportAction::TogglePlayback => "playpause",
        TransportAction::Next => "next track",
    };
    let script = format!("tell application \"{app}\" to {verb}");
    let _ = std::process::Command::new("osascript")
        .args(["-e", &script])
        .status();
}

#[cfg(target_os = "macos")]
pub fn send_macos_seek(source_id: &str, position_ms: u64) {
    let Some(app) = resolve_target_app(source_id) else {
        return;
    };
    let sec = position_ms as f64 / 1000.0;
    let script = format!("tell application \"{app}\" to set player position to {sec:.2}");
    let _ = std::process::Command::new("osascript")
        .args(["-e", &script])
        .status();
}

#[cfg(not(target_os = "macos"))]
pub fn poll_macos_media(_preferred_source: Option<&str>) -> MediaSnapshot {
    MediaSnapshot::no_session()
}

#[cfg(not(target_os = "macos"))]
pub fn send_macos_transport(_source_id: &str, _action: TransportAction) {}

#[cfg(not(target_os = "macos"))]
pub fn send_macos_seek(_source_id: &str, _position_ms: u64) {}

#[cfg(test)]
mod tests {
    use super::{decode_art_if_png, parse_osascript_player_line};
    use superior_core::models::{Availability, PlaybackState, encode_rgba_to_png};

    #[test]
    fn applescript_media_line_parses_music_and_spotify_durations() {
        let music = parse_osascript_player_line(
            "Music",
            "com.apple.Music",
            "playing\t Midnight City \tM83\tHurry Up, We're Dreaming\t243.5\t61.2\t\n",
        )
        .unwrap();
        assert_eq!(music.availability, Availability::Ready);
        assert_eq!(music.playback, PlaybackState::Playing);
        assert_eq!(music.title, "Midnight City");
        assert_eq!(music.duration_ms, 243_500);
        assert_eq!(music.position_ms, 61_200);

        let spotify = parse_osascript_player_line(
            "Spotify",
            "com.spotify.client",
            "paused\tStarlight\tMuse\tBlack Holes\t240000\t30.0\thttps://example.invalid/cover.jpg",
        )
        .unwrap();
        assert_eq!(spotify.playback, PlaybackState::Paused);
        assert_eq!(spotify.duration_ms, 240_000);

        let short_spotify = parse_osascript_player_line(
            "Spotify",
            "com.spotify.client",
            "playing\tIntro\tBand\tAlbum\t8000\t2.0\t",
        )
        .unwrap();
        assert_eq!(short_spotify.duration_ms, 8_000);

        let png = encode_rgba_to_png(4, 4, &[240u8, 120, 40, 255].repeat(16)).unwrap();
        assert!(decode_art_if_png(&png).is_some());
    }
}

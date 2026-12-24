#[cfg(target_os = "linux")]
use std::collections::HashMap;
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::sync::{Arc, Mutex, OnceLock};
#[cfg(target_os = "linux")]
use superior_core::models::{Availability, MediaArt, MediaSourceEntry, build_media_art_from_png};
use superior_core::models::{MediaSnapshot, PlaybackState, RepeatMode, TransportAction};
#[cfg(target_os = "linux")]
use zbus::zvariant::OwnedValue;

pub fn parse_playback_status(raw: &str) -> PlaybackState {
    match raw.trim() {
        "Playing" => PlaybackState::Playing,
        "Paused" => PlaybackState::Paused,
        "Stopped" => PlaybackState::Stopped,
        _ => PlaybackState::Unknown,
    }
}

pub fn parse_loop_status(raw: &str) -> RepeatMode {
    match raw.trim() {
        "Track" => RepeatMode::Track,
        "Playlist" => RepeatMode::List,
        _ => RepeatMode::None,
    }
}

pub fn parse_file_art_uri(uri: &str) -> Option<PathBuf> {
    let raw_path = uri.strip_prefix("file://")?;
    let bytes = raw_path.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex_str, 16)
        {
            decoded.push(val);
            i += 3;
            continue;
        }
        decoded.push(bytes[i]);
        i += 1;
    }
    let path_str = String::from_utf8(decoded).ok()?;
    Some(PathBuf::from(path_str))
}

pub fn format_mpris_source_label(bus_name: &str) -> String {
    let trimmed = bus_name
        .strip_prefix("org.mpris.MediaPlayer2.")
        .unwrap_or(bus_name);
    let head = trimmed.split('.').next().unwrap_or(trimmed);
    let lower = head.to_ascii_lowercase();
    for (pat, label) in [
        ("spotify", "Spotify"),
        ("chromium", "Chromium"),
        ("chrome", "Chrome"),
        ("brave", "Brave"),
        ("firefox", "Firefox"),
        ("vlc", "VLC"),
        ("mpv", "mpv"),
        ("rhythmbox", "Rhythmbox"),
        ("elisa", "Elisa"),
        ("amberol", "Amberol"),
        ("plasma-browser", "Browser"),
    ] {
        if lower.contains(pat) {
            return label.to_owned();
        }
    }
    let mut chars = head.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => "Player".to_owned(),
    }
}

#[cfg(target_os = "linux")]
pub fn poll_mpris_snapshot(preferred_source: Option<&str>) -> MediaSnapshot {
    let Ok(conn) = zbus::blocking::Connection::session() else {
        return MediaSnapshot::unavailable();
    };
    let Ok(dbus_proxy) = zbus::blocking::fdo::DBusProxy::new(&conn) else {
        return MediaSnapshot::unavailable();
    };
    let Ok(names) = dbus_proxy.list_names() else {
        return MediaSnapshot::unavailable();
    };

    let mpris_names: Vec<String> = names
        .into_iter()
        .map(|n| n.to_string())
        .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
        .collect();
    if mpris_names.is_empty() {
        return MediaSnapshot::no_session();
    }

    let mut parsed_list = Vec::new();
    let mut sources = Vec::new();
    for bus in mpris_names {
        let Some(snap) = read_single_mpris(&conn, &bus) else {
            continue;
        };
        let label = format_mpris_source_label(&bus);
        sources.push(MediaSourceEntry {
            aumid: bus.clone(),
            label,
            playing: snap.playback == PlaybackState::Playing,
        });
        parsed_list.push((bus, snap));
    }
    if parsed_list.is_empty() {
        return MediaSnapshot::no_session();
    }

    let chosen_idx = preferred_source
        .and_then(|pref| parsed_list.iter().position(|(id, _)| id == pref))
        .or_else(|| {
            parsed_list
                .iter()
                .position(|(_, s)| s.playback == PlaybackState::Playing)
        })
        .unwrap_or(0);
    let mut chosen = parsed_list.swap_remove(chosen_idx).1;
    chosen.sources = sources;
    chosen
}

#[cfg(target_os = "linux")]
type LinuxArtCache = Mutex<Option<(String, Arc<MediaArt>)>>;
#[cfg(target_os = "linux")]
static LINUX_ART_CACHE: OnceLock<LinuxArtCache> = OnceLock::new();

#[cfg(target_os = "linux")]
fn decode_linux_art_bytes(raw: &[u8]) -> Option<Arc<MediaArt>> {
    if let Some(art) = build_media_art_from_png(raw) {
        return Some(Arc::new(art));
    }
    let pid = std::process::id();
    let in_tmp = std::env::temp_dir().join(format!("superior_island_art_{pid}.img"));
    let out_tmp = std::env::temp_dir().join(format!("superior_island_art_{pid}.png"));
    let _ = std::fs::remove_file(&in_tmp);
    let _ = std::fs::remove_file(&out_tmp);
    if std::fs::write(&in_tmp, raw).is_err() {
        return None;
    }
    let converted = [
        (
            "magick",
            vec![
                in_tmp.to_string_lossy().into_owned(),
                "-resize".to_owned(),
                "66x66".to_owned(),
                out_tmp.to_string_lossy().into_owned(),
            ],
        ),
        (
            "convert",
            vec![
                in_tmp.to_string_lossy().into_owned(),
                "-resize".to_owned(),
                "66x66".to_owned(),
                out_tmp.to_string_lossy().into_owned(),
            ],
        ),
        (
            "ffmpeg",
            vec![
                "-y".to_owned(),
                "-v".to_owned(),
                "error".to_owned(),
                "-i".to_owned(),
                in_tmp.to_string_lossy().into_owned(),
                "-vf".to_owned(),
                "scale=66:66".to_owned(),
                "-frames:v".to_owned(),
                "1".to_owned(),
                out_tmp.to_string_lossy().into_owned(),
            ],
        ),
    ]
    .into_iter()
    .any(|(cmd, args)| {
        std::process::Command::new(cmd)
            .args(&args)
            .status()
            .is_ok_and(|s| s.success())
            && out_tmp.exists()
    });
    let png = if converted {
        std::fs::read(&out_tmp).ok()
    } else {
        None
    };
    let _ = std::fs::remove_file(&in_tmp);
    let _ = std::fs::remove_file(&out_tmp);
    png.and_then(|b| build_media_art_from_png(&b)).map(Arc::new)
}

#[cfg(target_os = "linux")]
fn resolve_mpris_artwork(url: &str) -> Option<Arc<MediaArt>> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    let cache = LINUX_ART_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock()
        && let Some((cached_url, cached_art)) = guard.as_ref()
        && cached_url == trimmed
    {
        return Some(Arc::clone(cached_art));
    }
    let art = if let Some(path) = parse_file_art_uri(trimmed) {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| decode_linux_art_bytes(&bytes))
    } else if trimmed.starts_with("https://") {
        let out = std::process::Command::new("curl")
            .args([
                "-fsSL",
                "--max-time",
                "4",
                "--max-filesize",
                "2097152",
                trimmed,
            ])
            .output()
            .ok()?;
        if out.status.success() && out.stdout.len() <= 2_097_152 {
            decode_linux_art_bytes(&out.stdout)
        } else {
            None
        }
    } else {
        None
    };
    if let Some(ref found) = art
        && let Ok(mut guard) = cache.lock()
    {
        *guard = Some((trimmed.to_owned(), Arc::clone(found)));
    }
    art
}
#[cfg(target_os = "linux")]
fn read_single_mpris(conn: &zbus::blocking::Connection, bus: &str) -> Option<MediaSnapshot> {
    let proxy = zbus::blocking::Proxy::new(
        conn,
        bus,
        "/org/mpris/MediaPlayer2",
        "org.mpris.MediaPlayer2.Player",
    )
    .ok()?;
    let playback = proxy
        .get_property::<String>("PlaybackStatus")
        .map(|s| parse_playback_status(&s))
        .unwrap_or(PlaybackState::Unknown);
    let meta: HashMap<String, OwnedValue> = proxy.get_property("Metadata").unwrap_or_default();

    let title = meta
        .get("xesam:title")
        .and_then(|v| String::try_from(v.clone()).ok())
        .unwrap_or_default();
    let artist = meta
        .get("xesam:artist")
        .and_then(|v| Vec::<String>::try_from(v.clone()).ok())
        .map(|arr| arr.join(", "))
        .or_else(|| {
            meta.get("xesam:artist")
                .and_then(|v| String::try_from(v.clone()).ok())
        })
        .unwrap_or_default();
    let album_title = meta
        .get("xesam:album")
        .and_then(|v| String::try_from(v.clone()).ok())
        .unwrap_or_default();
    let duration_ms = meta
        .get("mpris:length")
        .and_then(|v| {
            i64::try_from(v.clone())
                .ok()
                .or_else(|| u64::try_from(v.clone()).ok().map(|u| u as i64))
        })
        .map(|us| (us.max(0) / 1000) as u64)
        .unwrap_or(0);
    let position_ms = proxy
        .get_property::<i64>("Position")
        .map(|us| (us.max(0) / 1000) as u64)
        .unwrap_or(0);
    let shuffle = proxy.get_property::<bool>("Shuffle").ok();
    let repeat_mode = proxy
        .get_property::<String>("LoopStatus")
        .map(|s| parse_loop_status(&s))
        .ok();
    let art = meta
        .get("mpris:artUrl")
        .and_then(|v| String::try_from(v.clone()).ok())
        .and_then(|url| resolve_mpris_artwork(&url));

    Some(MediaSnapshot {
        availability: Availability::Ready,
        playback,
        title,
        artist,
        album_title,
        source_id: bus.to_owned(),
        source_label: format_mpris_source_label(bus),
        position_ms,
        duration_ms,
        last_updated_ticks: superior_core::layout::current_100ns_ticks(),
        shuffle,
        repeat_mode,
        art,
        sources: Vec::new(),
    })
}

#[cfg(target_os = "linux")]
pub fn send_mpris_transport(source_id: &str, action: TransportAction) {
    let Ok(conn) = zbus::blocking::Connection::session() else {
        return;
    };
    let target = if source_id.is_empty() {
        poll_mpris_snapshot(None).source_id
    } else {
        source_id.to_owned()
    };
    if target.is_empty() {
        return;
    }
    let Ok(proxy) = zbus::blocking::Proxy::new(
        &conn,
        target.as_str(),
        "/org/mpris/MediaPlayer2",
        "org.mpris.MediaPlayer2.Player",
    ) else {
        return;
    };
    let method = match action {
        TransportAction::Previous => "Previous",
        TransportAction::TogglePlayback => "PlayPause",
        TransportAction::Next => "Next",
    };
    let _: Result<(), _> = proxy.call(method, &());
}

#[cfg(target_os = "linux")]
pub fn send_mpris_seek(source_id: &str, target_ms: u64, current_ms: u64) {
    let Ok(conn) = zbus::blocking::Connection::session() else {
        return;
    };
    let target = if source_id.is_empty() {
        poll_mpris_snapshot(None).source_id
    } else {
        source_id.to_owned()
    };
    if target.is_empty() {
        return;
    }
    let Ok(proxy) = zbus::blocking::Proxy::new(
        &conn,
        target.as_str(),
        "/org/mpris/MediaPlayer2",
        "org.mpris.MediaPlayer2.Player",
    ) else {
        return;
    };
    let target_us = (target_ms as i64).saturating_mul(1000);
    if let Ok(meta) = proxy.get_property::<HashMap<String, OwnedValue>>("Metadata")
        && let Some(val) = meta.get("mpris:trackid")
        && let Ok(track_id) = zbus::zvariant::ObjectPath::try_from(val.clone())
        && proxy
            .call::<_, _, ()>("SetPosition", &(track_id, target_us))
            .is_ok()
    {
        return;
    }
    let delta_us = (target_ms as i64 - current_ms as i64).saturating_mul(1000);
    let _: Result<(), _> = proxy.call("Seek", &(delta_us,));
}

#[cfg(not(target_os = "linux"))]
pub fn poll_mpris_snapshot(_preferred_source: Option<&str>) -> MediaSnapshot {
    MediaSnapshot::no_session()
}

#[cfg(not(target_os = "linux"))]
pub fn send_mpris_transport(_source_id: &str, _action: TransportAction) {}

#[cfg(not(target_os = "linux"))]
pub fn send_mpris_seek(_source_id: &str, _target_ms: u64, _current_ms: u64) {}

#[cfg(test)]
mod tests {
    use super::{
        format_mpris_source_label, parse_file_art_uri, parse_loop_status, parse_playback_status,
    };
    use std::path::PathBuf;
    use superior_core::models::{PlaybackState, RepeatMode};

    #[test]
    fn mpris_status_loop_art_and_labels_parse_cleanly() {
        assert_eq!(parse_playback_status("Playing"), PlaybackState::Playing);
        assert_eq!(parse_playback_status("Paused"), PlaybackState::Paused);
        assert_eq!(parse_playback_status("Stopped"), PlaybackState::Stopped);
        assert_eq!(parse_loop_status("Track"), RepeatMode::Track);
        assert_eq!(parse_loop_status("Playlist"), RepeatMode::List);
        assert_eq!(
            parse_file_art_uri("file:///tmp/cover%20art.png"),
            Some(PathBuf::from("/tmp/cover art.png"))
        );
        assert_eq!(
            format_mpris_source_label("org.mpris.MediaPlayer2.spotify.instance1"),
            "Spotify"
        );
        assert_eq!(
            format_mpris_source_label("org.mpris.MediaPlayer2.firefox.instance_42"),
            "Firefox"
        );
    }
}

use superior_core::models::{AppAudioSession, AudioAction, AudioAvailability, AudioSnapshot};

pub fn parse_osascript_volume_settings(raw: &str) -> AudioSnapshot {
    let mut vol = None;
    let mut in_vol = None;
    let mut muted = None;
    for part in raw.split(',') {
        let Some((k, v)) = part.split_once(':') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim();
        match key.as_str() {
            "output volume" => vol = val.parse::<u8>().ok().map(|p| p.min(100)),
            "input volume" => in_vol = val.parse::<u8>().ok().map(|p| p.min(100)),
            "output muted" => {
                muted = match val.to_ascii_lowercase().as_str() {
                    "true" => Some(true),
                    "false" => Some(false),
                    _ => None,
                };
            }
            _ => {}
        }
    }
    if vol.is_none() && muted.is_none() {
        return AudioSnapshot::unavailable();
    }
    AudioSnapshot {
        availability: AudioAvailability::Ready,
        volume_percent: vol,
        muted,
        mic_volume_percent: in_vol,
        mic_muted: in_vol.map(|v| v == 0),
        sessions: Vec::new(),
        event_label: None,
        event_seq: 0,
    }
}

pub fn parse_app_audio_line(pid: u32, label: &str, raw: &str) -> Option<AppAudioSession> {
    let vol = raw.trim().parse::<u16>().ok()?.min(100) as u8;
    Some(AppAudioSession {
        pid,
        label: label.to_owned(),
        volume_percent: vol,
        muted: vol == 0,
    })
}

#[cfg(target_os = "macos")]
fn app_is_running(name: &str) -> bool {
    std::process::Command::new("/usr/bin/pgrep")
        .args(["-x", name])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(target_os = "macos")]
fn poll_app_audio_sessions() -> Vec<AppAudioSession> {
    let mut sessions = Vec::new();
    for (pid, app) in [(1001u32, "Music"), (1002u32, "Spotify")] {
        if !app_is_running(app) {
            continue;
        }
        let script = format!("try\ntell application \"{app}\" to return sound volume\nend try");
        if let Ok(out) = std::process::Command::new("osascript")
            .args(["-e", &script])
            .stderr(std::process::Stdio::null())
            .output()
            && out.status.success()
            && let Some(sess) =
                parse_app_audio_line(pid, app, &String::from_utf8_lossy(&out.stdout))
        {
            sessions.push(sess);
        }
    }
    sessions
}

#[cfg(target_os = "macos")]
pub fn poll_macos_audio() -> AudioSnapshot {
    let Ok(out) = std::process::Command::new("osascript")
        .args(["-e", "get volume settings"])
        .output()
    else {
        return AudioSnapshot::unavailable();
    };
    if !out.status.success() {
        return AudioSnapshot::unavailable();
    }
    let mut snap = parse_osascript_volume_settings(&String::from_utf8_lossy(&out.stdout));
    if snap.availability == AudioAvailability::Ready {
        snap.sessions = poll_app_audio_sessions();
    }
    snap
}

#[cfg(target_os = "macos")]
pub fn apply_macos_audio_action(action: AudioAction) {
    let cur = poll_macos_audio();
    let cur_vol = cur.volume_percent.unwrap_or(50);
    let script = match action {
        AudioAction::Down => format!("set volume output volume {}", cur_vol.saturating_sub(5)),
        AudioAction::Up => format!(
            "set volume output volume {}",
            cur_vol.saturating_add(5).min(100)
        ),
        AudioAction::SetPercent(p) => format!("set volume output volume {}", p.min(100)),
        AudioAction::ToggleMute => {
            let next = !cur.muted.unwrap_or(false);
            format!("set volume output muted {next}")
        }
        AudioAction::ToggleMicMute => {
            let next_vol = if cur.mic_volume_percent.unwrap_or(75) == 0 {
                75
            } else {
                0
            };
            format!("set volume input volume {next_vol}")
        }
        AudioAction::AppDelta { pid, increase } => {
            let app = match pid {
                1001 => "Music",
                1002 => "Spotify",
                _ => return,
            };
            let existing = cur
                .sessions
                .iter()
                .find(|s| s.pid == pid)
                .map(|s| s.volume_percent)
                .unwrap_or(60);
            let next = if increase {
                existing.saturating_add(10).min(100)
            } else {
                existing.saturating_sub(10)
            };
            format!("tell application \"{app}\" to set sound volume to {next}")
        }
        AudioAction::AppToggleMute { pid } => {
            let app = match pid {
                1001 => "Music",
                1002 => "Spotify",
                _ => return,
            };
            let muted = cur
                .sessions
                .iter()
                .find(|s| s.pid == pid)
                .is_some_and(|s| s.muted);
            let next = if muted { 70 } else { 0 };
            format!("tell application \"{app}\" to set sound volume to {next}")
        }
    };
    let _ = std::process::Command::new("osascript")
        .args(["-e", &script])
        .status();
}

#[cfg(not(target_os = "macos"))]
pub fn poll_macos_audio() -> AudioSnapshot {
    AudioSnapshot::unavailable()
}

#[cfg(not(target_os = "macos"))]
pub fn apply_macos_audio_action(_action: AudioAction) {}

#[cfg(test)]
mod tests {
    use super::{parse_app_audio_line, parse_osascript_volume_settings};
    use superior_core::models::AudioAvailability;

    #[test]
    fn osascript_volume_settings_parse_output_input_mute_and_apps() {
        let snap = parse_osascript_volume_settings(
            "output volume:48, input volume:0, alert volume:100, output muted:false\n",
        );
        assert_eq!(snap.availability, AudioAvailability::Ready);
        assert_eq!(snap.volume_percent, Some(48));
        assert_eq!(snap.muted, Some(false));
        assert_eq!(snap.mic_volume_percent, Some(0));
        assert_eq!(snap.mic_muted, Some(true));

        let app = parse_app_audio_line(1002, "Spotify", "75\n").unwrap();
        assert_eq!(app.volume_percent, 75);
        assert!(!app.muted);
    }
}

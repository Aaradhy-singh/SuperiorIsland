#[cfg(target_os = "linux")]
use superior_core::models::AudioAvailability;
use superior_core::models::{AppAudioSession, AudioAction, AudioSnapshot};

pub fn parse_pactl_volume(raw: &str) -> Option<u8> {
    for token in raw.split_whitespace() {
        if let Some(pct_str) = token.strip_suffix('%')
            && let Ok(pct) = pct_str.parse::<u16>()
        {
            return Some(pct.min(100) as u8);
        }
    }
    None
}

pub fn parse_pactl_mute(raw: &str) -> Option<bool> {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("yes") {
        Some(true)
    } else if lower.contains("no") {
        Some(false)
    } else {
        None
    }
}

pub fn parse_pactl_sink_inputs(raw: &str) -> Vec<AppAudioSession> {
    let mut out = Vec::new();
    let mut cur_id: Option<u32> = None;
    let mut cur_vol: Option<u8> = None;
    let mut cur_muted = false;
    let mut cur_name: Option<String> = None;

    let flush = |out: &mut Vec<AppAudioSession>,
                 id: Option<u32>,
                 vol: Option<u8>,
                 muted: bool,
                 name: Option<String>| {
        if let Some(pid) = id {
            out.push(AppAudioSession {
                pid,
                label: name.unwrap_or_else(|| format!("Stream #{pid}")),
                volume_percent: vol.unwrap_or(100),
                muted,
            });
        }
    };

    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Sink Input #") {
            flush(
                &mut out,
                cur_id.take(),
                cur_vol.take(),
                cur_muted,
                cur_name.take(),
            );
            cur_id = rest.trim().parse::<u32>().ok();
            cur_muted = false;
        } else if trimmed.starts_with("Mute:") {
            cur_muted = parse_pactl_mute(trimmed).unwrap_or(false);
        } else if trimmed.starts_with("Volume:") {
            cur_vol = parse_pactl_volume(trimmed);
        } else if let Some(val) = trimmed.strip_prefix("application.name = ") {
            cur_name = Some(val.trim_matches('"').to_owned());
        } else if cur_name.is_none()
            && let Some(val) = trimmed.strip_prefix("media.name = ")
        {
            cur_name = Some(val.trim_matches('"').to_owned());
        }
    }
    flush(&mut out, cur_id, cur_vol, cur_muted, cur_name);
    out
}

#[cfg(target_os = "linux")]
fn run_pactl(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("pactl")
        .args(args)
        .output()
        .ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        None
    }
}

#[cfg(target_os = "linux")]
pub fn poll_audio_snapshot() -> AudioSnapshot {
    let vol =
        run_pactl(&["get-sink-volume", "@DEFAULT_SINK@"]).and_then(|s| parse_pactl_volume(&s));
    let muted = run_pactl(&["get-sink-mute", "@DEFAULT_SINK@"]).and_then(|s| parse_pactl_mute(&s));
    let mic_vol =
        run_pactl(&["get-source-volume", "@DEFAULT_SOURCE@"]).and_then(|s| parse_pactl_volume(&s));
    let mic_muted =
        run_pactl(&["get-source-mute", "@DEFAULT_SOURCE@"]).and_then(|s| parse_pactl_mute(&s));
    if vol.is_none() && muted.is_none() {
        return AudioSnapshot::unavailable();
    }
    let sessions = run_pactl(&["list", "sink-inputs"])
        .map(|s| parse_pactl_sink_inputs(&s))
        .unwrap_or_default();
    AudioSnapshot {
        availability: AudioAvailability::Ready,
        volume_percent: vol,
        muted,
        mic_volume_percent: mic_vol,
        mic_muted,
        sessions,
        event_label: None,
        event_seq: 0,
    }
}

#[cfg(target_os = "linux")]
pub fn apply_audio_action(action: AudioAction) {
    match action {
        AudioAction::Down => {
            let _ = run_pactl(&["set-sink-volume", "@DEFAULT_SINK@", "-5%"]);
        }
        AudioAction::Up => {
            let cur = run_pactl(&["get-sink-volume", "@DEFAULT_SINK@"])
                .and_then(|s| parse_pactl_volume(&s))
                .unwrap_or(50);
            let next = cur.saturating_add(5).min(100);
            let pct = format!("{next}%");
            let _ = run_pactl(&["set-sink-volume", "@DEFAULT_SINK@", &pct]);
        }
        AudioAction::ToggleMute => {
            let _ = run_pactl(&["set-sink-mute", "@DEFAULT_SINK@", "toggle"]);
        }
        AudioAction::SetPercent(pct) => {
            let arg = format!("{}%", pct.min(100));
            let _ = run_pactl(&["set-sink-volume", "@DEFAULT_SINK@", &arg]);
        }
        AudioAction::ToggleMicMute => {
            let _ = run_pactl(&["set-source-mute", "@DEFAULT_SOURCE@", "toggle"]);
        }
        AudioAction::AppDelta { pid, increase } => {
            let id_str = pid.to_string();
            let delta = if increase { "+5%" } else { "-5%" };
            let _ = run_pactl(&["set-sink-input-volume", &id_str, delta]);
        }
        AudioAction::AppToggleMute { pid } => {
            let id_str = pid.to_string();
            let _ = run_pactl(&["set-sink-input-mute", &id_str, "toggle"]);
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub fn poll_audio_snapshot() -> AudioSnapshot {
    AudioSnapshot::unavailable()
}

#[cfg(not(target_os = "linux"))]
pub fn apply_audio_action(_action: AudioAction) {}

#[cfg(test)]
mod tests {
    use super::{parse_pactl_mute, parse_pactl_sink_inputs, parse_pactl_volume};

    #[test]
    fn pactl_outputs_parse_master_and_per_app_streams() {
        let vol =
            "Volume: front-left: 42598 /  65% / -11.23 dB, front-right: 42598 /  65% / -11.23 dB";
        assert_eq!(parse_pactl_volume(vol), Some(65));
        assert_eq!(parse_pactl_mute("Mute: yes\n"), Some(true));
        assert_eq!(parse_pactl_mute("Mute: no\n"), Some(false));

        let inputs = "\
Sink Input #41
\tMute: no
\tVolume: front-left: 52428 /  80% / -5.81 dB
\tProperties:
\t\tapplication.name = \"Firefox\"
Sink Input #57
\tMute: yes
\tVolume: front-left: 32768 /  50% / -18.06 dB
\tProperties:
\t\tapplication.name = \"Spotify\"
";
        let sessions = parse_pactl_sink_inputs(inputs);
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[0].pid, 41);
        assert_eq!(sessions[0].label, "Firefox");
        assert_eq!(sessions[0].volume_percent, 80);
        assert!(!sessions[0].muted);
        assert_eq!(sessions[1].pid, 57);
        assert_eq!(sessions[1].label, "Spotify");
        assert!(sessions[1].muted);
    }
}

use superior_core::models::{
    ControlsAction, ControlsSnapshot, DndReason, DndStatus, PrivacySnapshot,
};

pub fn parse_nmcli_wifi(raw: &str) -> Option<bool> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed == "enabled" || trimmed == "on" {
        Some(true)
    } else if trimmed == "disabled" || trimmed == "off" {
        Some(false)
    } else {
        None
    }
}

pub fn parse_bluetoothctl_powered(raw: &str) -> Option<bool> {
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(val) = trimmed.strip_prefix("Powered:") {
            let low = val.trim().to_ascii_lowercase();
            return match low.as_str() {
                "yes" | "true" | "1" => Some(true),
                "no" | "false" | "0" => Some(false),
                _ => None,
            };
        }
    }
    None
}

pub fn parse_gsettings_accent(raw: &str) -> Option<u32> {
    let clean = raw.trim().trim_matches('\'').to_ascii_lowercase();
    match clean.as_str() {
        "blue" => Some(0x35_84_E4),
        "teal" => Some(0x21_90_A4),
        "green" => Some(0x3A_94_4A),
        "yellow" => Some(0xC8_88_00),
        "orange" => Some(0xED_5B_00),
        "red" => Some(0xE6_2D_42),
        "pink" => Some(0xD5_61_99),
        "purple" => Some(0x91_41_AC),
        "slate" => Some(0x6F_83_96),
        _ => None,
    }
}

pub fn parse_color_dialog_output(raw: &str) -> Option<u32> {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 6 {
            return u32::from_str_radix(hex, 16).ok();
        }
        if hex.len() == 12 {
            let r = u16::from_str_radix(&hex[0..4], 16).ok()? >> 8;
            let g = u16::from_str_radix(&hex[4..8], 16).ok()? >> 8;
            let b = u16::from_str_radix(&hex[8..12], 16).ok()? >> 8;
            return Some(((r as u32) << 16) | ((g as u32) << 8) | (b as u32));
        }
    }
    if let Some(inner) = s
        .strip_prefix("rgb(")
        .or_else(|| s.strip_prefix("rgba("))
        .and_then(|r| r.strip_suffix(')'))
    {
        let mut parts = inner.split(',').filter_map(|p| p.trim().parse::<u8>().ok());
        let r = parts.next()? as u32;
        let g = parts.next()? as u32;
        let b = parts.next()? as u32;
        return Some((r << 16) | (g << 8) | b);
    }
    None
}

pub fn parse_gsettings_dnd(raw: &str) -> DndStatus {
    if raw.trim().eq_ignore_ascii_case("false") {
        DndStatus {
            active: true,
            reason: DndReason::Busy,
        }
    } else {
        DndStatus::default()
    }
}

#[cfg(target_os = "linux")]
pub fn poll_controls_snapshot(night_tint_on: bool) -> ControlsSnapshot {
    let wifi_on = std::process::Command::new("nmcli")
        .args(["radio", "wifi"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| parse_nmcli_wifi(&String::from_utf8_lossy(&o.stdout)));
    let bluetooth_on = std::process::Command::new("bluetoothctl")
        .args(["show"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| parse_bluetoothctl_powered(&String::from_utf8_lossy(&o.stdout)));
    ControlsSnapshot {
        radios_available: wifi_on.is_some() || bluetooth_on.is_some(),
        wifi_on,
        bluetooth_on,
        night_tint_on,
        night_tint_supported: true,
        focus_mode: false,
        focus_deferred_count: 0,
        last_status: String::new(),
    }
}

#[cfg(target_os = "linux")]
pub fn apply_controls_action(action: ControlsAction, night_tint_on: &mut bool) {
    match action {
        ControlsAction::Refresh => {}
        ControlsAction::ToggleWifi => {
            let cur = poll_controls_snapshot(*night_tint_on)
                .wifi_on
                .unwrap_or(true);
            let target = if cur { "off" } else { "on" };
            if !std::process::Command::new("nmcli")
                .args(["radio", "wifi", target])
                .status()
                .is_ok_and(|s| s.success())
            {
                let cmd = if cur { "block" } else { "unblock" };
                let _ = std::process::Command::new("rfkill")
                    .args([cmd, "wifi"])
                    .status();
            }
        }
        ControlsAction::ToggleBluetooth => {
            let cur = poll_controls_snapshot(*night_tint_on)
                .bluetooth_on
                .unwrap_or(true);
            let target = if cur { "off" } else { "on" };
            if !std::process::Command::new("bluetoothctl")
                .args(["power", target])
                .status()
                .is_ok_and(|s| s.success())
            {
                let cmd = if cur { "block" } else { "unblock" };
                let _ = std::process::Command::new("rfkill")
                    .args([cmd, "bluetooth"])
                    .status();
            }
        }
        ControlsAction::ToggleNightTint => {
            *night_tint_on = !*night_tint_on;
            if *night_tint_on {
                if std::process::Command::new("redshift")
                    .args(["-P", "-O", "4200"])
                    .status()
                    .is_ok_and(|s| s.success())
                {
                    return;
                }
                if let Ok(out) = std::process::Command::new("xrandr")
                    .args(["--listmonitors"])
                    .output()
                {
                    for line in String::from_utf8_lossy(&out.stdout).lines().skip(1) {
                        if let Some(name) = line.split_whitespace().last() {
                            let _ = std::process::Command::new("xrandr")
                                .args(["--output", name, "--gamma", "1.0:0.86:0.70"])
                                .status();
                        }
                    }
                }
            } else {
                let _ = std::process::Command::new("redshift").args(["-x"]).status();
                if let Ok(out) = std::process::Command::new("xrandr")
                    .args(["--listmonitors"])
                    .output()
                {
                    for line in String::from_utf8_lossy(&out.stdout).lines().skip(1) {
                        if let Some(name) = line.split_whitespace().last() {
                            let _ = std::process::Command::new("xrandr")
                                .args(["--output", name, "--gamma", "1.0:1.0:1.0"])
                                .status();
                        }
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub fn poll_dnd_status() -> DndStatus {
    if let Ok(out) = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.notifications", "show-banners"])
        .output()
        && out.status.success()
    {
        return parse_gsettings_dnd(&String::from_utf8_lossy(&out.stdout));
    }
    DndStatus::default()
}

#[cfg(target_os = "linux")]
pub fn poll_system_accent() -> Option<u32> {
    let out = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "accent-color"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_gsettings_accent(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(target_os = "linux")]
pub fn poll_privacy_snapshot() -> PrivacySnapshot {
    let mut mic = false;
    if let Ok(cards) = std::fs::read_dir("/proc/asound") {
        for card in cards.flatten() {
            let p = card.path();
            if let Ok(subs) = std::fs::read_dir(&p) {
                for entry in subs.flatten() {
                    let name = entry.file_name();
                    let s = name.to_string_lossy();
                    if s.starts_with("pcm") && s.ends_with('c') {
                        let status = entry.path().join("sub0").join("status");
                        if let Ok(txt) = std::fs::read_to_string(status)
                            && txt.contains("RUNNING")
                        {
                            mic = true;
                        }
                    }
                }
            }
        }
    }
    PrivacySnapshot {
        camera_active: false,
        microphone_active: mic,
    }
}

#[cfg(target_os = "linux")]
pub fn lock_workstation() {
    for (cmd, args) in [
        ("loginctl", &["lock-session"][..]),
        ("xdg-screensaver", &["lock"][..]),
        ("dm-tool", &["lock"][..]),
    ] {
        if std::process::Command::new(cmd)
            .args(args)
            .status()
            .is_ok_and(|s| s.success())
        {
            return;
        }
    }
}

#[cfg(target_os = "linux")]
pub fn send_timer_notification(title: &str, body: &str) {
    let _ = std::process::Command::new("notify-send")
        .args(["-a", "SuperiorIsland", title, body])
        .spawn();
    for (cmd, arg) in [
        (
            "pw-play",
            "/usr/share/sounds/freedesktop/stereo/complete.oga",
        ),
        (
            "paplay",
            "/usr/share/sounds/freedesktop/stereo/complete.oga",
        ),
        ("canberra-gtk-play", "--id=complete"),
    ] {
        if std::process::Command::new(cmd).arg(arg).spawn().is_ok() {
            break;
        }
    }
}

#[cfg(target_os = "linux")]
pub fn pick_custom_color_dialog() -> Option<u32> {
    if let Ok(out) = std::process::Command::new("zenity")
        .args(["--color-selection", "--show-palette"])
        .output()
        && out.status.success()
        && let Some(rgb) = parse_color_dialog_output(&String::from_utf8_lossy(&out.stdout))
    {
        return Some(rgb);
    }
    if let Ok(out) = std::process::Command::new("kdialog")
        .args(["--getcolor"])
        .output()
        && out.status.success()
    {
        return parse_color_dialog_output(&String::from_utf8_lossy(&out.stdout));
    }
    None
}

#[cfg(not(target_os = "linux"))]
pub fn poll_controls_snapshot(night_tint_on: bool) -> ControlsSnapshot {
    ControlsSnapshot {
        night_tint_on,
        ..ControlsSnapshot::default()
    }
}

#[cfg(not(target_os = "linux"))]
pub fn apply_controls_action(_action: ControlsAction, _night_tint_on: &mut bool) {}

#[cfg(not(target_os = "linux"))]
pub fn poll_dnd_status() -> DndStatus {
    DndStatus::default()
}

#[cfg(not(target_os = "linux"))]
pub fn poll_system_accent() -> Option<u32> {
    None
}

#[cfg(not(target_os = "linux"))]
pub fn poll_privacy_snapshot() -> PrivacySnapshot {
    PrivacySnapshot::default()
}

#[cfg(not(target_os = "linux"))]
pub fn lock_workstation() {}

#[cfg(not(target_os = "linux"))]
pub fn send_timer_notification(_title: &str, _body: &str) {}

#[cfg(not(target_os = "linux"))]
pub fn pick_custom_color_dialog() -> Option<u32> {
    None
}

#[cfg(test)]
mod tests {
    use super::{
        parse_bluetoothctl_powered, parse_color_dialog_output, parse_gsettings_accent,
        parse_gsettings_dnd, parse_nmcli_wifi,
    };

    #[test]
    fn linux_control_parsers_handle_nmcli_bluetooth_accent_and_colors() {
        assert_eq!(parse_nmcli_wifi("enabled\n"), Some(true));
        assert_eq!(parse_nmcli_wifi("disabled"), Some(false));
        assert_eq!(
            parse_bluetoothctl_powered("Controller AA:BB\n\tPowered: yes\n"),
            Some(true)
        );
        assert_eq!(parse_gsettings_accent("'teal'\n"), Some(0x21_90_A4));
        assert_eq!(parse_color_dialog_output("#4CC9F0\n"), Some(0x4C_C9_F0));
        assert_eq!(
            parse_color_dialog_output("rgb(16, 32, 48)"),
            Some(0x10_20_30)
        );
        assert!(parse_gsettings_dnd("false\n").active);
        assert!(!parse_gsettings_dnd("true\n").active);
    }
}

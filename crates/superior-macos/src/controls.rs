#[cfg(target_os = "macos")]
use superior_core::models::DndReason;
use superior_core::models::{ControlsAction, ControlsSnapshot, DndStatus};

pub fn parse_wifi_device_from_hardwareports(raw: &str) -> Option<String> {
    let mut expect_device = false;
    for line in raw.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Hardware Port:") {
            let low = rest.to_ascii_lowercase();
            expect_device = low.contains("wi-fi") || low.contains("airport");
        } else if expect_device && let Some(dev) = t.strip_prefix("Device:") {
            let d = dev.trim();
            if !d.is_empty() {
                return Some(d.to_owned());
            }
        }
    }
    None
}

pub fn parse_networksetup_wifi_power(raw: &str) -> Option<bool> {
    let low = raw.trim().to_ascii_lowercase();
    if low.ends_with(": on") {
        Some(true)
    } else if low.ends_with(": off") {
        Some(false)
    } else {
        None
    }
}

pub fn parse_apple_accent_color(raw: &str) -> Option<u32> {
    match raw.trim().parse::<i32>().ok()? {
        -1 => Some(0x8E_8E_93), // Graphite
        0 => Some(0xFF_3B_30),  // Red
        1 => Some(0xFF_95_00),  // Orange
        2 => Some(0xFF_CC_00),  // Yellow
        3 => Some(0x34_C7_59),  // Green
        4 => Some(0x00_7A_FF),  // Blue
        5 => Some(0xAF_52_DE),  // Purple
        6 => Some(0xFF_2D_55),  // Pink
        _ => Some(0x00_7A_FF),
    }
}

pub fn parse_osascript_choose_color(raw: &str) -> Option<u32> {
    let cleaned = raw.trim().trim_matches(['{', '}']);
    let mut nums = cleaned
        .split(',')
        .filter_map(|p| p.trim().parse::<u16>().ok());
    let r = (nums.next()? >> 8) as u32;
    let g = (nums.next()? >> 8) as u32;
    let b = (nums.next()? >> 8) as u32;
    Some((r << 16) | (g << 8) | b)
}

#[cfg(target_os = "macos")]
fn wifi_interface() -> Option<String> {
    let out = std::process::Command::new("/usr/sbin/networksetup")
        .arg("-listallhardwareports")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_wifi_device_from_hardwareports(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(target_os = "macos")]
pub fn poll_controls_snapshot(night_tint_on: bool) -> ControlsSnapshot {
    let wifi_on = wifi_interface().and_then(|dev| {
        std::process::Command::new("/usr/sbin/networksetup")
            .args(["-getairportpower", &dev])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| parse_networksetup_wifi_power(&String::from_utf8_lossy(&o.stdout)))
    });
    let bluetooth_on = std::process::Command::new("blueutil")
        .arg("--power")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| match String::from_utf8_lossy(&o.stdout).trim() {
            "1" => Some(true),
            "0" => Some(false),
            _ => None,
        });
    ControlsSnapshot {
        radios_available: wifi_on.is_some() || bluetooth_on.is_some(),
        wifi_on,
        bluetooth_on,
        night_tint_on,
        night_tint_supported: false,
        focus_mode: false,
        focus_deferred_count: 0,
        last_status: String::new(),
    }
}

#[cfg(target_os = "macos")]
pub fn apply_controls_action(action: ControlsAction, night_tint_on: &mut bool) {
    match action {
        ControlsAction::Refresh => {}
        ControlsAction::ToggleWifi => {
            if let Some(dev) = wifi_interface() {
                let cur = poll_controls_snapshot(*night_tint_on)
                    .wifi_on
                    .unwrap_or(true);
                let next = if cur { "off" } else { "on" };
                let _ = std::process::Command::new("/usr/sbin/networksetup")
                    .args(["-setairportpower", &dev, next])
                    .status();
            }
        }
        ControlsAction::ToggleBluetooth => {
            let cur = poll_controls_snapshot(*night_tint_on)
                .bluetooth_on
                .unwrap_or(true);
            let target = if cur { "0" } else { "1" };
            let _ = std::process::Command::new("blueutil")
                .args(["--power", target])
                .status();
        }
        ControlsAction::ToggleNightTint => {
            *night_tint_on = !*night_tint_on;
        }
    }
}

#[cfg(target_os = "macos")]
pub fn poll_system_accent() -> Option<u32> {
    let out = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleAccentColor"])
        .output()
        .ok()?;
    if out.status.success() {
        parse_apple_accent_color(&String::from_utf8_lossy(&out.stdout))
    } else {
        Some(0x00_7A_FF)
    }
}

#[cfg(target_os = "macos")]
pub fn poll_dnd_status() -> DndStatus {
    let Some(home) = std::env::var_os("HOME") else {
        return DndStatus::default();
    };
    let assertions = std::path::PathBuf::from(home)
        .join("Library")
        .join("DoNotDisturb")
        .join("DB")
        .join("Assertions.json");
    if let Ok(raw) = std::fs::read_to_string(assertions)
        && raw.contains("\"assertionRecords\"")
        && !raw.contains("\"assertionRecords\":[]")
        && raw.contains("\"storeAssertionRecords\"")
        && raw.len() > 220
    {
        return DndStatus {
            active: true,
            reason: DndReason::Busy,
        };
    }
    DndStatus::default()
}

#[cfg(target_os = "macos")]
pub fn lock_workstation() {
    let cgs = "/System/Library/CoreServices/Menu Extras/User.menu/Contents/Resources/CGSession";
    if std::process::Command::new(cgs)
        .arg("-suspend")
        .status()
        .is_ok_and(|s| s.success())
    {
        return;
    }
    let _ = std::process::Command::new("/usr/bin/pmset")
        .arg("displaysleepnow")
        .status();
}

pub fn escape_applescript_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\r' | '\n' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(target_os = "macos")]
pub fn send_timer_notification(title: &str, body: &str) {
    let t = escape_applescript_string(title);
    let b = escape_applescript_string(body);
    let script = format!("display notification \"{b}\" with title \"{t}\" sound name \"Glass\"");
    let _ = std::process::Command::new("osascript")
        .args(["-e", &script])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    let _ = std::process::Command::new("/usr/bin/afplay")
        .arg("/System/Library/Sounds/Glass.aiff")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

#[cfg(target_os = "macos")]
pub fn pick_custom_color_dialog() -> Option<u32> {
    let out = std::process::Command::new("osascript")
        .args(["-e", "choose color"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_osascript_choose_color(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(not(target_os = "macos"))]
pub fn poll_controls_snapshot(night_tint_on: bool) -> ControlsSnapshot {
    ControlsSnapshot {
        night_tint_on,
        ..ControlsSnapshot::default()
    }
}

#[cfg(not(target_os = "macos"))]
pub fn apply_controls_action(_action: ControlsAction, _night_tint_on: &mut bool) {}

#[cfg(not(target_os = "macos"))]
pub fn poll_system_accent() -> Option<u32> {
    None
}

#[cfg(not(target_os = "macos"))]
pub fn poll_dnd_status() -> DndStatus {
    DndStatus::default()
}

#[cfg(not(target_os = "macos"))]
pub fn lock_workstation() {}

#[cfg(not(target_os = "macos"))]
pub fn send_timer_notification(_title: &str, _body: &str) {}

#[cfg(not(target_os = "macos"))]
pub fn pick_custom_color_dialog() -> Option<u32> {
    None
}

#[cfg(test)]
mod tests {
    use super::{
        escape_applescript_string, parse_apple_accent_color, parse_networksetup_wifi_power,
        parse_osascript_choose_color, parse_wifi_device_from_hardwareports,
    };

    #[test]
    fn macos_control_parsers_handle_wifi_accent_and_color_dialog() {
        let ports = "\
Hardware Port: Ethernet Adapter
Device: en3

Hardware Port: Wi-Fi
Device: en0
";
        assert_eq!(
            parse_wifi_device_from_hardwareports(ports).as_deref(),
            Some("en0")
        );
        assert_eq!(
            parse_networksetup_wifi_power("Wi-Fi Power (en0): On\n"),
            Some(true)
        );
        assert_eq!(
            parse_networksetup_wifi_power("Wi-Fi Power (en0): Off\n"),
            Some(false)
        );
        assert_eq!(parse_apple_accent_color("5\n"), Some(0xAF_52_DE));
        assert_eq!(
            parse_osascript_choose_color("65535, 32896, 0\n"),
            Some(0xFF_80_00)
        );
        assert_eq!(
            escape_applescript_string("Path \"C:\\foo\\\"\nNext"),
            "Path \\\"C:\\\\foo\\\\\\\" Next"
        );
    }
}

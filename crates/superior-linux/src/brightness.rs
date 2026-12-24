use superior_core::models::{BrightnessAction, BrightnessSnapshot};

pub fn calc_backlight_percent(cur: u64, max: u64) -> Option<u8> {
    if max == 0 {
        return None;
    }
    let clamped = cur.min(max);
    Some(((clamped.saturating_mul(100) + max / 2) / max).min(100) as u8)
}

pub fn percent_to_raw(pct: u8, max: u64) -> u64 {
    let clamped = pct.min(100) as u64;
    ((clamped.saturating_mul(max) + 50) / 100).clamp(1.min(max), max)
}

pub fn parse_ddcutil_vcp10(raw: &str) -> Option<u8> {
    let cur_marker = raw.find("current value =")?;
    let rest = &raw[cur_marker + "current value =".len()..];
    let cur: u64 = rest.split(',').next()?.trim().parse().ok()?;
    let max_marker = rest.find("max value =")?;
    let max_rest = &rest[max_marker + "max value =".len()..];
    let max: u64 = max_rest
        .split_whitespace()
        .next()?
        .trim_matches(',')
        .parse()
        .ok()?;
    calc_backlight_percent(cur, max)
}

#[cfg(target_os = "linux")]
pub fn poll_brightness_snapshot() -> BrightnessSnapshot {
    if let Ok(entries) = std::fs::read_dir("/sys/class/backlight") {
        for entry in entries.flatten() {
            let p = entry.path();
            let cur = std::fs::read_to_string(p.join("brightness"))
                .ok()
                .and_then(|s| s.trim().parse::<u64>().ok());
            let max = std::fs::read_to_string(p.join("max_brightness"))
                .ok()
                .and_then(|s| s.trim().parse::<u64>().ok());
            if let (Some(c), Some(m)) = (cur, max)
                && let Some(pct) = calc_backlight_percent(c, m)
            {
                return BrightnessSnapshot { percent: Some(pct) };
            }
        }
    }
    if let Ok(out) = std::process::Command::new("brightnessctl")
        .args(["-m"])
        .output()
        && out.status.success()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        for tok in text.split(',') {
            if let Some(pct_str) = tok.trim().strip_suffix('%')
                && let Ok(pct) = pct_str.parse::<u8>()
            {
                return BrightnessSnapshot {
                    percent: Some(pct.min(100)),
                };
            }
        }
    }
    if let Ok(out) = std::process::Command::new("ddcutil")
        .args(["getvcp", "10"])
        .output()
        && out.status.success()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        if let Some(pct) = parse_ddcutil_vcp10(&text) {
            return BrightnessSnapshot { percent: Some(pct) };
        }
    }
    BrightnessSnapshot::default()
}

#[cfg(target_os = "linux")]
pub fn apply_brightness_action(action: BrightnessAction) {
    let cur = poll_brightness_snapshot().percent.unwrap_or(50);
    let target = match action {
        BrightnessAction::Down => cur.saturating_sub(10),
        BrightnessAction::Up => cur.saturating_add(10).min(100),
        BrightnessAction::SetPercent(p) => p.min(100),
    };
    if let Ok(entries) = std::fs::read_dir("/sys/class/backlight") {
        for entry in entries.flatten() {
            let p = entry.path();
            if let Ok(max_raw) = std::fs::read_to_string(p.join("max_brightness"))
                && let Ok(max) = max_raw.trim().parse::<u64>()
                && max > 0
            {
                let raw = percent_to_raw(target, max);
                if std::fs::write(p.join("brightness"), raw.to_string()).is_ok() {
                    return;
                }
            }
        }
    }
    let arg = format!("{target}%");
    if std::process::Command::new("brightnessctl")
        .args(["set", &arg])
        .status()
        .is_ok_and(|s| s.success())
    {
        return;
    }
    let _ = std::process::Command::new("ddcutil")
        .args(["setvcp", "10", &target.to_string()])
        .status();
}

#[cfg(not(target_os = "linux"))]
pub fn poll_brightness_snapshot() -> BrightnessSnapshot {
    BrightnessSnapshot::default()
}

#[cfg(not(target_os = "linux"))]
pub fn apply_brightness_action(_action: BrightnessAction) {}

#[cfg(test)]
mod tests {
    use super::{calc_backlight_percent, parse_ddcutil_vcp10, percent_to_raw};

    #[test]
    fn sysfs_and_ddcutil_brightness_math_is_bounded() {
        assert_eq!(calc_backlight_percent(128, 255), Some(50));
        assert_eq!(calc_backlight_percent(10, 0), None);
        assert_eq!(percent_to_raw(50, 1000), 500);
        assert_eq!(
            parse_ddcutil_vcp10("VCP code 0x10 (Brightness): current value = 65, max value = 100"),
            Some(65)
        );
    }
}

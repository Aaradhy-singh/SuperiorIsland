use superior_core::models::{BrightnessAction, BrightnessSnapshot};

pub fn parse_ioreg_display_brightness(raw: &str) -> Option<u8> {
    // Matches IODisplayParameters "brightness"={"min"=0,"max"=1024,"value"=512} or float brightness CLI
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(pos) = trimmed.find("\"brightness\"={") {
            let sub = &trimmed[pos..];
            if let (Some(min_val), Some(max_val), Some(cur_val)) = (
                extract_int_kv(sub, "\"min\""),
                extract_int_kv(sub, "\"max\""),
                extract_int_kv(sub, "\"value\""),
            ) && max_val > min_val
            {
                let clamped = cur_val.clamp(min_val, max_val) - min_val;
                let span = max_val - min_val;
                return Some(((clamped * 100 + span / 2) / span).min(100) as u8);
            }
        }
        if let Some(idx) = trimmed.find("brightness ")
            && let Some(val_str) = trimmed[idx + "brightness ".len()..]
                .split_whitespace()
                .next()
            && let Ok(frac) = val_str.parse::<f32>()
            && (0.0..=1.0).contains(&frac)
        {
            return Some((frac * 100.0).round() as u8);
        }
    }
    None
}

fn extract_int_kv(text: &str, key: &str) -> Option<u64> {
    let idx = text.find(key)?;
    let rest = text[idx + key.len()..].trim_start();
    let rest = rest.strip_prefix('=')?.trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

#[cfg(target_os = "macos")]
pub fn poll_macos_brightness() -> BrightnessSnapshot {
    if let Ok(out) = std::process::Command::new("ioreg")
        .args(["-rc", "AppleBacklightDisplay"])
        .output()
        && out.status.success()
        && let Some(pct) = parse_ioreg_display_brightness(&String::from_utf8_lossy(&out.stdout))
    {
        return BrightnessSnapshot { percent: Some(pct) };
    }
    if let Ok(out) = std::process::Command::new("brightness")
        .args(["-l"])
        .output()
        && out.status.success()
        && let Some(pct) = parse_ioreg_display_brightness(&String::from_utf8_lossy(&out.stdout))
    {
        return BrightnessSnapshot { percent: Some(pct) };
    }
    BrightnessSnapshot::default()
}

#[cfg(target_os = "macos")]
pub fn apply_macos_brightness_action(action: BrightnessAction) {
    let cur = poll_macos_brightness().percent.unwrap_or(50);
    let target = match action {
        BrightnessAction::Down => cur.saturating_sub(10),
        BrightnessAction::Up => cur.saturating_add(10).min(100),
        BrightnessAction::SetPercent(p) => p.min(100),
    };
    let frac = format!("{:.2}", target as f32 / 100.0);
    if std::process::Command::new("brightness")
        .arg(&frac)
        .status()
        .is_ok_and(|s| s.success())
    {
        return;
    }
    // Fallback macOS hardware brightness key codes via System Events (144=Up, 145=Down)
    let key_code = match action {
        BrightnessAction::Down => 145,
        BrightnessAction::Up => 144,
        BrightnessAction::SetPercent(p) => {
            if p >= cur {
                144
            } else {
                145
            }
        }
    };
    let script = format!("tell application \"System Events\" to key code {key_code}");
    let _ = std::process::Command::new("osascript")
        .args(["-e", &script])
        .status();
}

#[cfg(not(target_os = "macos"))]
pub fn poll_macos_brightness() -> BrightnessSnapshot {
    BrightnessSnapshot::default()
}

#[cfg(not(target_os = "macos"))]
pub fn apply_macos_brightness_action(_action: BrightnessAction) {}

#[cfg(test)]
mod tests {
    use super::parse_ioreg_display_brightness;

    #[test]
    fn ioreg_and_brightness_cli_outputs_parse_cleanly() {
        let ioreg = "    \"IODisplayParameters\" = {\"brightness\"={\"min\"=0,\"max\"=1024,\"value\"=768}}\n";
        assert_eq!(parse_ioreg_display_brightness(ioreg), Some(75));
        assert_eq!(
            parse_ioreg_display_brightness("display 0: brightness 0.625"),
            Some(63)
        );
        let fallback = "\"brightness\"={\"value\"=10}\n\"brightness\"={\"min\" = 0, \"max\" = 100, \"value\" = 40}\n";
        assert_eq!(parse_ioreg_display_brightness(fallback), Some(40));
    }
}

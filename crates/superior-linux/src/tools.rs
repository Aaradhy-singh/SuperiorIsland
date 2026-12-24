use std::path::PathBuf;
use superior_core::tools::ColorPickResult;

pub fn parse_hex_color(raw: &str) -> Option<ColorPickResult> {
    let trimmed = raw.trim().trim_start_matches('#');
    if trimmed.len() < 6 {
        return None;
    }
    let val = u32::from_str_radix(&trimmed[..6], 16).ok()?;
    let r = ((val >> 16) & 0xFF) as u8;
    let g = ((val >> 8) & 0xFF) as u8;
    let b = (val & 0xFF) as u8;
    Some(superior_core::tools::analyze_color(r, g, b))
}

#[cfg(target_os = "linux")]
pub fn screenshots_dir() -> PathBuf {
    if let Ok(out) = std::process::Command::new("xdg-user-dir")
        .arg("PICTURES")
        .output()
        && out.status.success()
    {
        let dir = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
        if !dir.as_os_str().is_empty() && dir.is_absolute() {
            return dir.join("SuperiorIsland");
        }
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    home.join("Pictures").join("SuperiorIsland")
}

#[cfg(target_os = "linux")]
fn capture_region_png_to(out_path: &std::path::Path) -> Result<(), String> {
    capture_region_png_internal(out_path, false)
}

#[cfg(target_os = "linux")]
fn capture_region_png_internal(
    out_path: &std::path::Path,
    single_point: bool,
) -> Result<(), String> {
    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let slurp_res = if single_point {
        std::process::Command::new("slurp")
            .arg("-p")
            .output()
            .or_else(|_| std::process::Command::new("slurp").output())
    } else {
        std::process::Command::new("slurp").output()
    };
    if let Ok(sel) = slurp_res
        && sel.status.success()
    {
        let geom = String::from_utf8_lossy(&sel.stdout).trim().to_owned();
        if !geom.is_empty()
            && std::process::Command::new("grim")
                .args(["-g", &geom, out_path.to_string_lossy().as_ref()])
                .status()
                .is_ok_and(|s| s.success())
            && out_path.exists()
        {
            return Ok(());
        }
    }
    for (cmd, args) in [
        (
            "maim",
            vec!["-s".to_owned(), out_path.to_string_lossy().into_owned()],
        ),
        (
            "gnome-screenshot",
            vec![
                "-a".to_owned(),
                "-f".to_owned(),
                out_path.to_string_lossy().into_owned(),
            ],
        ),
        (
            "spectacle",
            vec![
                "-r".to_owned(),
                "-b".to_owned(),
                "-n".to_owned(),
                "-o".to_owned(),
                out_path.to_string_lossy().into_owned(),
            ],
        ),
        ("import", vec![out_path.to_string_lossy().into_owned()]),
    ] {
        if std::process::Command::new(cmd)
            .args(&args)
            .status()
            .is_ok_and(|s| s.success())
            && out_path.exists()
        {
            return Ok(());
        }
    }
    Err("Install grim+slurp (Wayland) or maim/gnome-screenshot/spectacle (X11).".to_owned())
}

#[cfg(target_os = "linux")]
pub fn pick_screen_color() -> Result<ColorPickResult, String> {
    if let Ok(out) = std::process::Command::new("hyprpicker")
        .args(["-n", "-f", "hex"])
        .output()
        && out.status.success()
        && let Some(c) = parse_hex_color(&String::from_utf8_lossy(&out.stdout))
    {
        let _ = crate::clipboard::write_os_clipboard_text(&c.hex);
        return Ok(c);
    }
    if let Ok(out) = std::process::Command::new("xcolor").output()
        && out.status.success()
        && let Some(c) = parse_hex_color(&String::from_utf8_lossy(&out.stdout))
    {
        let _ = crate::clipboard::write_os_clipboard_text(&c.hex);
        return Ok(c);
    }
    let tmp =
        std::env::temp_dir().join(format!("superior_island_color_{}.png", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    capture_region_png_internal(&tmp, true)?;
    let bytes = std::fs::read(&tmp).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&tmp);
    let (w, h, rgba) = superior_core::models::decode_png_rgba(&bytes)
        .filter(|(w, h, _)| *w > 0 && *h > 0)
        .ok_or("Could not decode PNG color sample")?;
    let cx = (w / 2) as usize;
    let cy = (h / 2) as usize;
    let idx = (cy * w as usize + cx) * 4;
    let px = rgba.get(idx..idx + 3).ok_or("Color sample out of bounds")?;
    let c = superior_core::tools::analyze_color(px[0], px[1], px[2]);
    let _ = crate::clipboard::write_os_clipboard_text(&c.hex);
    Ok(c)
}

#[cfg(target_os = "linux")]
pub fn capture_region_screenshot() -> Result<(PathBuf, u32, u32), String> {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let path = screenshots_dir().join(format!("SuperiorIsland-shot-{ts}.png"));
    capture_region_png_to(&path)?;
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let (w, h, _) = superior_core::models::decode_png_rgba(&bytes).unwrap_or((0, 0, Vec::new()));
    let _ = crate::clipboard::write_os_clipboard_png(&bytes);
    Ok((path, w, h))
}

#[cfg(target_os = "linux")]
pub fn capture_region_ocr() -> Result<String, String> {
    let tmp = std::env::temp_dir().join("superior_island_ocr.png");
    let _ = std::fs::remove_file(&tmp);
    capture_region_png_to(&tmp)?;
    let out = std::process::Command::new("tesseract")
        .args([tmp.to_string_lossy().as_ref(), "stdout", "--psm", "6"])
        .output();
    let _ = std::fs::remove_file(&tmp);
    let output = out.map_err(|_| "Install tesseract-ocr for offline Linux OCR.".to_owned())?;
    if !output.status.success() {
        return Err("tesseract OCR failed on captured region.".to_owned());
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if text.is_empty() {
        return Err("No readable text found in selected region.".to_owned());
    }
    let _ = crate::clipboard::write_os_clipboard_text(&text);
    Ok(text)
}

#[cfg(not(target_os = "linux"))]
pub fn pick_screen_color() -> Result<ColorPickResult, String> {
    Err("Linux only".to_owned())
}

#[cfg(not(target_os = "linux"))]
pub fn capture_region_screenshot() -> Result<(PathBuf, u32, u32), String> {
    Err("Linux only".to_owned())
}

#[cfg(not(target_os = "linux"))]
pub fn capture_region_ocr() -> Result<String, String> {
    Err("Linux only".to_owned())
}

#[cfg(test)]
mod tests {
    use super::parse_hex_color;

    #[test]
    fn hex_color_parser_produces_wcag_and_rgb_metadata() {
        let c = parse_hex_color("#7aa2f7\n").unwrap();
        assert_eq!(c.hex, "#7AA2F7");
        assert_eq!(c.rgb_css, "rgb(122, 162, 247)");
    }
}

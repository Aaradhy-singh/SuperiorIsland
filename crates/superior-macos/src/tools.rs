use std::path::PathBuf;
use superior_core::tools::ColorPickResult;

#[cfg(target_os = "macos")]
pub fn screenshots_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    home.join("Pictures").join("SuperiorIsland")
}

#[cfg(target_os = "macos")]
fn screencapture_region_png(out_path: &std::path::Path) -> Result<(), String> {
    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let st = std::process::Command::new("/usr/sbin/screencapture")
        .args(["-i", "-t", "png", out_path.to_string_lossy().as_ref()])
        .status()
        .map_err(|e| format!("screencapture failed: {e}"))?;
    if !st.success() || !out_path.exists() {
        return Err("Capture cancelled".to_owned());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn pick_screen_color() -> Result<ColorPickResult, String> {
    let tmp = std::env::temp_dir().join(format!(
        "superior_island_mac_color_{}.png",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&tmp);
    screencapture_region_png(&tmp)?;
    let bytes = std::fs::read(&tmp).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&tmp);
    let (w, h, rgba) = superior_core::models::decode_png_rgba(&bytes)
        .filter(|(w, h, _)| *w > 0 && *h > 0)
        .ok_or("Could not decode PNG sample")?;
    let cx = (w / 2) as usize;
    let cy = (h / 2) as usize;
    let idx = (cy * w as usize + cx) * 4;
    let px = rgba.get(idx..idx + 3).ok_or("Color sample out of bounds")?;
    let c = superior_core::tools::analyze_color(px[0], px[1], px[2]);
    let _ = crate::clipboard::write_os_clipboard_text(&c.hex);
    Ok(c)
}

#[cfg(target_os = "macos")]
pub fn capture_region_screenshot() -> Result<(PathBuf, u32, u32), String> {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let path = screenshots_dir().join(format!("SuperiorIsland-shot-{ts}.png"));
    screencapture_region_png(&path)?;
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let (w, h, _) = superior_core::models::decode_png_rgba(&bytes).unwrap_or((0, 0, Vec::new()));
    let _ = crate::clipboard::write_os_clipboard_png(&bytes);
    Ok((path, w, h))
}

#[cfg(target_os = "macos")]
pub fn capture_region_ocr() -> Result<String, String> {
    let tmp = std::env::temp_dir().join(format!(
        "superior_island_mac_ocr_{}.png",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&tmp);
    screencapture_region_png(&tmp)?;

    // Check xcode-select -p first so stock Macs without Xcode CLT never trigger an OS install prompt.
    let has_xcode_clt = std::process::Command::new("/usr/bin/xcode-select")
        .arg("-p")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());

    let swift_script = r#"
import Foundation
import Vision
import AppKit
let url = URL(fileURLWithPath: CommandLine.arguments[1])
guard let img = NSImage(contentsOf: url),
      let cg = img.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
    exit(1)
}
let req = VNRecognizeTextRequest()
req.recognitionLevel = .accurate
let handler = VNImageRequestHandler(cgImage: cg, options: [:])
try handler.perform([req])
let text = (req.results ?? []).compactMap { $0.topCandidates(1).first?.string }.joined(separator: " ")
print(text)
"#;
    let swift_out = if has_xcode_clt {
        std::process::Command::new("/usr/bin/swift")
            .args(["-e", swift_script, tmp.to_string_lossy().as_ref()])
            .output()
            .ok()
    } else {
        None
    };

    let extracted = if let Some(out) = swift_out
        && out.status.success()
    {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    } else if let Ok(out) = std::process::Command::new("tesseract")
        .args([tmp.to_string_lossy().as_ref(), "stdout", "--psm", "6"])
        .output()
        && out.status.success()
    {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    } else {
        None
    };

    let _ = std::fs::remove_file(&tmp);
    let text = extracted.ok_or("Install Xcode Command Line Tools or tesseract for macOS OCR.")?;
    if text.is_empty() {
        return Err("No readable text found in selected region.".to_owned());
    }
    let _ = crate::clipboard::write_os_clipboard_text(&text);
    Ok(text)
}

#[cfg(not(target_os = "macos"))]
pub fn pick_screen_color() -> Result<ColorPickResult, String> {
    Err("macOS only".to_owned())
}

#[cfg(not(target_os = "macos"))]
pub fn capture_region_screenshot() -> Result<(PathBuf, u32, u32), String> {
    Err("macOS only".to_owned())
}

#[cfg(not(target_os = "macos"))]
pub fn capture_region_ocr() -> Result<String, String> {
    Err("macOS only".to_owned())
}

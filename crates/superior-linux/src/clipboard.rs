pub use superior_core::models::{ClipboardBuffer, MAX_CLIPBOARD_BYTES, MAX_CLIPBOARD_ITEMS};

/// Returns `true` when Wayland/X11 clipboard MIME targets carry a password-manager hint.
pub fn targets_contain_sensitive_hint(targets: &str) -> bool {
    targets.lines().any(|line| {
        let lower = line.trim().to_ascii_lowercase();
        lower == "x-kde-passwordmanagerhint"
            || lower == "application/x-password"
            || lower.contains("passwordmanagerhint")
    })
}

#[cfg(target_os = "linux")]
fn clipboard_has_sensitive_hint() -> bool {
    use std::process::{Command, Stdio};
    if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        && let Ok(out) = Command::new("wl-paste")
            .args(["--list-types"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        && out.status.success()
    {
        return targets_contain_sensitive_hint(&String::from_utf8_lossy(&out.stdout));
    }
    if std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
        && let Ok(out) = Command::new("xclip")
            .args(["-o", "-selection", "clipboard", "-t", "TARGETS"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        && out.status.success()
    {
        return targets_contain_sensitive_hint(&String::from_utf8_lossy(&out.stdout));
    }
    false
}

#[cfg(target_os = "linux")]
pub fn poll_clipboard(buffer: &mut ClipboardBuffer) -> bool {
    if !buffer.enabled || clipboard_has_sensitive_hint() {
        return false;
    }
    let mut changed = false;
    if let Some(t) = read_os_clipboard_text()
        && buffer.push_captured_text(&t)
    {
        changed = true;
    }
    if buffer.images_enabled
        && let Some(png) = read_os_clipboard_png()
        && buffer.push_captured_png(&png)
    {
        changed = true;
    }
    changed
}

#[cfg(target_os = "linux")]
pub fn read_os_clipboard_text() -> Option<String> {
    use std::process::{Command, Stdio};
    if let Ok(out) = Command::new("wl-paste")
        .args(["--no-newline", "--type", "text/plain"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        && out.status.success()
    {
        return String::from_utf8(out.stdout).ok();
    }
    for (cmd, args) in [
        ("xclip", &["-o", "-selection", "clipboard"][..]),
        ("xsel", &["-ob"][..]),
    ] {
        if let Ok(out) = Command::new(cmd)
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            && out.status.success()
        {
            return String::from_utf8(out.stdout).ok();
        }
    }
    None
}

#[cfg(target_os = "linux")]
pub fn read_os_clipboard_png() -> Option<Vec<u8>> {
    use std::process::{Command, Stdio};
    if let Ok(out) = Command::new("wl-paste")
        .args(["--type", "image/png"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        && out.status.success()
        && out.stdout.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10])
    {
        return Some(out.stdout);
    }
    if let Ok(out) = Command::new("xclip")
        .args(["-o", "-selection", "clipboard", "-t", "image/png"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        && out.status.success()
        && out.stdout.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10])
    {
        return Some(out.stdout);
    }
    None
}

#[cfg(target_os = "linux")]
pub fn write_os_clipboard_text(text: &str) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};
    for (cmd, args) in [
        ("wl-copy", &[][..]),
        ("xclip", &["-i", "-selection", "clipboard"][..]),
        ("xsel", &["-ib"][..]),
    ] {
        if let Ok(mut child) = Command::new(cmd)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            if child.wait().is_ok_and(|s| s.success()) {
                return true;
            }
        }
    }
    false
}

#[cfg(target_os = "linux")]
pub fn write_os_clipboard_png(png_bytes: &[u8]) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};
    for (cmd, args) in [
        ("wl-copy", &["--type", "image/png"][..]),
        (
            "xclip",
            &["-i", "-selection", "clipboard", "-t", "image/png"][..],
        ),
    ] {
        if let Ok(mut child) = Command::new(cmd)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(png_bytes);
            }
            if child.wait().is_ok_and(|s| s.success()) {
                return true;
            }
        }
    }
    false
}

#[cfg(not(target_os = "linux"))]
pub fn poll_clipboard(_buffer: &mut ClipboardBuffer) -> bool {
    false
}

#[cfg(not(target_os = "linux"))]
pub fn read_os_clipboard_text() -> Option<String> {
    None
}

#[cfg(not(target_os = "linux"))]
pub fn read_os_clipboard_png() -> Option<Vec<u8>> {
    None
}

#[cfg(not(target_os = "linux"))]
pub fn write_os_clipboard_text(_text: &str) -> bool {
    false
}

#[cfg(not(target_os = "linux"))]
pub fn write_os_clipboard_png(_png_bytes: &[u8]) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::targets_contain_sensitive_hint;

    #[test]
    fn detects_password_manager_clipboard_mime_hints() {
        assert!(targets_contain_sensitive_hint(
            "text/plain;charset=utf-8\nx-kde-passwordManagerHint\n"
        ));
        assert!(targets_contain_sensitive_hint("application/x-password\n"));
        assert!(!targets_contain_sensitive_hint(
            "text/plain;charset=utf-8\nUTF8_STRING\nimage/png\n"
        ));
    }
}

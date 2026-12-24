pub use superior_core::models::{ClipboardBuffer, MAX_CLIPBOARD_BYTES, MAX_CLIPBOARD_ITEMS};

#[cfg(target_os = "linux")]
pub fn poll_clipboard_text(buffer: &mut ClipboardBuffer) -> bool {
    if !buffer.enabled {
        return false;
    }
    match read_os_clipboard_text() {
        Some(t) => buffer.push_captured_text(&t),
        None => false,
    }
}

#[cfg(target_os = "linux")]
pub fn read_os_clipboard_text() -> Option<String> {
    if let Ok(out) = std::process::Command::new("wl-paste")
        .args(["--no-newline", "--type", "text/plain"])
        .output()
        && out.status.success()
    {
        return String::from_utf8(out.stdout).ok();
    }
    for (cmd, args) in [
        ("xclip", &["-o", "-selection", "clipboard"][..]),
        ("xsel", &["-ob"][..]),
    ] {
        if let Ok(out) = std::process::Command::new(cmd).args(args).output()
            && out.status.success()
        {
            return String::from_utf8(out.stdout).ok();
        }
    }
    None
}

#[cfg(target_os = "linux")]
pub fn write_os_clipboard_text(text: &str) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};
    for (cmd, args) in [
        ("wl-copy", &[][..]),
        ("xclip", &["-selection", "clipboard"][..]),
        ("xsel", &["-ib"][..]),
    ] {
        if let Ok(mut child) = Command::new(cmd).args(args).stdin(Stdio::piped()).spawn() {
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

#[cfg(not(target_os = "linux"))]
pub fn poll_clipboard_text(_buffer: &mut ClipboardBuffer) -> bool {
    false
}

#[cfg(not(target_os = "linux"))]
pub fn read_os_clipboard_text() -> Option<String> {
    None
}

#[cfg(not(target_os = "linux"))]
pub fn write_os_clipboard_text(_text: &str) -> bool {
    false
}

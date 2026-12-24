pub use superior_core::models::{ClipboardBuffer, MAX_CLIPBOARD_BYTES, MAX_CLIPBOARD_ITEMS};

#[cfg(target_os = "macos")]
pub fn poll_clipboard_text(buffer: &mut ClipboardBuffer, last_change_count: &mut isize) -> bool {
    if !buffer.enabled {
        return false;
    }
    unsafe {
        let pb = objc2_app_kit::NSPasteboard::generalPasteboard();
        let count = pb.changeCount();
        if count == *last_change_count {
            return false;
        }
        *last_change_count = count;
        if let Some(ns_str) = pb.stringForType(objc2_app_kit::NSPasteboardTypeString) {
            return buffer.push_captured_text(&ns_str.to_string());
        }
    }
    false
}

#[cfg(target_os = "macos")]
pub fn read_os_clipboard_text() -> Option<String> {
    unsafe {
        let pb = objc2_app_kit::NSPasteboard::generalPasteboard();
        pb.stringForType(objc2_app_kit::NSPasteboardTypeString)
            .map(|s| s.to_string())
    }
}

#[cfg(target_os = "macos")]
pub fn write_os_clipboard_text(text: &str) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};
    if let Ok(mut child) = Command::new("pbcopy").stdin(Stdio::piped()).spawn() {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        return child.wait().is_ok_and(|s| s.success());
    }
    false
}

#[cfg(not(target_os = "macos"))]
pub fn poll_clipboard_text(_buffer: &mut ClipboardBuffer, _last_change_count: &mut isize) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn read_os_clipboard_text() -> Option<String> {
    None
}

#[cfg(not(target_os = "macos"))]
pub fn write_os_clipboard_text(_text: &str) -> bool {
    false
}

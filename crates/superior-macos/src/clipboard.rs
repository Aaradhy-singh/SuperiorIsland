pub use superior_core::models::{ClipboardBuffer, MAX_CLIPBOARD_BYTES, MAX_CLIPBOARD_ITEMS};

#[cfg(target_os = "macos")]
pub fn poll_clipboard(buffer: &mut ClipboardBuffer, last_change_count: &mut isize) -> bool {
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
        let mut changed = false;
        if let Some(ns_str) = pb.stringForType(objc2_app_kit::NSPasteboardTypeString)
            && buffer.push_captured_text(&ns_str.to_string())
        {
            changed = true;
        }
        if buffer.images_enabled
            && let Some(data) = pb.dataForType(objc2_app_kit::NSPasteboardTypePNG)
        {
            let len = data.length();
            if len > 0 && len <= superior_core::models::MAX_CLIPBOARD_IMAGE_BYTES {
                let mut bytes = vec![0u8; len];
                if let Some(ptr) = std::ptr::NonNull::new(bytes.as_mut_ptr().cast()) {
                    data.getBytes_length(ptr, len);
                    if buffer.push_captured_png(&bytes) {
                        changed = true;
                    }
                }
            }
        }
        changed
    }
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

#[cfg(target_os = "macos")]
pub fn write_os_clipboard_png(png_bytes: &[u8]) -> bool {
    if png_bytes.is_empty() {
        return false;
    }
    unsafe {
        let pb = objc2_app_kit::NSPasteboard::generalPasteboard();
        pb.clearContents();
        let data = objc2_foundation::NSData::dataWithBytes_length(
            png_bytes.as_ptr().cast_mut().cast(),
            png_bytes.len(),
        );
        pb.setData_forType(Some(&data), objc2_app_kit::NSPasteboardTypePNG)
    }
}

#[cfg(not(target_os = "macos"))]
pub fn poll_clipboard(_buffer: &mut ClipboardBuffer, _last_change_count: &mut isize) -> bool {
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

#[cfg(not(target_os = "macos"))]
pub fn write_os_clipboard_png(_png_bytes: &[u8]) -> bool {
    false
}

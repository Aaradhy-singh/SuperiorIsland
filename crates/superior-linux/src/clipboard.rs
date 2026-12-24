use std::collections::VecDeque;
use superior_core::models::ClipboardSnapshot;

pub const MAX_CLIPBOARD_ITEMS: usize = 4;
pub const MAX_CLIPBOARD_BYTES: usize = 2048;

#[derive(Clone, Debug, Default)]
pub struct ClipboardBuffer {
    pub enabled: bool,
    pub images_enabled: bool,
    pub items: VecDeque<String>,
    pub pinned: Vec<String>,
}

impl ClipboardBuffer {
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.items.clear();
            self.pinned.clear();
        }
    }

    pub fn set_images_enabled(&mut self, enabled: bool) {
        self.images_enabled = enabled;
    }

    pub fn push_captured_text(&mut self, raw: &str) -> bool {
        if !self.enabled {
            return false;
        }
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return false;
        }
        let mut bounded = String::new();
        for ch in trimmed.chars() {
            if bounded.len() + ch.len_utf8() > MAX_CLIPBOARD_BYTES {
                break;
            }
            bounded.push(ch);
        }
        if self.items.front().is_some_and(|first| first == &bounded)
            || self.pinned.iter().any(|p| p == &bounded)
        {
            return false;
        }
        self.items.retain(|existing| existing != &bounded);
        self.items.push_front(bounded);
        self.items.truncate(MAX_CLIPBOARD_ITEMS);
        true
    }

    pub fn pin_item(&mut self, idx: usize) {
        if idx < self.items.len()
            && let Some(val) = self.items.remove(idx)
            && !self.pinned.iter().any(|p| p == &val)
        {
            self.pinned.clear();
            self.pinned.push(val);
        }
    }

    pub fn unpin_item(&mut self, idx: usize) {
        if idx < self.pinned.len() {
            self.pinned.remove(idx);
        }
    }

    pub fn delete_item(&mut self, idx: usize) {
        if idx < self.items.len() {
            self.items.remove(idx);
        }
    }

    pub fn clear_unpinned(&mut self) {
        self.items.clear();
    }

    pub fn snapshot(&self) -> ClipboardSnapshot {
        ClipboardSnapshot {
            enabled: self.enabled,
            images_enabled: self.images_enabled,
            items: self.items.iter().cloned().collect(),
            pinned: self.pinned.clone(),
            images: Vec::new(),
        }
    }
}

#[cfg(target_os = "linux")]
pub fn poll_clipboard_text(buffer: &mut ClipboardBuffer) -> bool {
    if !buffer.enabled {
        return false;
    }
    let text = read_os_clipboard_text();
    match text {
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
    for args in [&["-o", "-selection", "clipboard"][..], &["-ob"][..]] {
        let cmd = if args.len() == 1 { "xsel" } else { "xclip" };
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

#[cfg(test)]
mod tests {
    use super::{ClipboardBuffer, MAX_CLIPBOARD_BYTES, MAX_CLIPBOARD_ITEMS};

    #[test]
    fn clipboard_buffer_is_opt_in_bounded_deduped_and_clears_on_disable() {
        let mut buf = ClipboardBuffer::default();
        assert!(!buf.push_captured_text("ignored while off"));
        assert!(buf.items.is_empty());

        buf.set_enabled(true);
        assert!(buf.push_captured_text("first"));
        assert!(!buf.push_captured_text("first"));
        for i in 0..8 {
            let _ = buf.push_captured_text(&format!("item-{i}"));
        }
        assert_eq!(buf.items.len(), MAX_CLIPBOARD_ITEMS);

        let huge = "x".repeat(MAX_CLIPBOARD_BYTES + 200);
        assert!(buf.push_captured_text(&huge));
        assert!(buf.items[0].len() <= MAX_CLIPBOARD_BYTES);

        buf.pin_item(0);
        buf.clear_unpinned();
        assert!(buf.items.is_empty());
        assert_eq!(buf.pinned.len(), 1);

        buf.set_enabled(false);
        assert!(buf.pinned.is_empty());
    }
}

use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{BOOL, POINTL};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DoDragDrop, IDropSource, IDropSource_Impl,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{
    Common::ITEMIDLIST, ILCreateFromPathW, ILFree, SHCreateDataObject,
};
use windows::core::{HRESULT, PCWSTR, implement};

pub const MAX_SHELF_ITEMS: usize = 6;
const MAX_SNIPPET_BYTES: usize = 2_048;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ShelfItem {
    File(PathBuf),
    Snippet(String),
    Shortcut { label: String, target: String },
}

impl ShelfItem {
    pub fn kind_badge(&self) -> &'static str {
        match self {
            Self::Snippet(_) => "TXT",
            Self::Shortcut { .. } => "APP",
            Self::File(path) => {
                if path.is_dir() {
                    return "DIR";
                }
                match path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
                    .as_deref()
                {
                    Some("doc" | "docx" | "rtf" | "odt" | "txt" | "md") => "DOC",
                    Some("pdf") => "PDF",
                    Some("ppt" | "pptx" | "odp") => "PPT",
                    Some("xls" | "xlsx" | "csv") => "XLS",
                    Some("png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "svg" | "ico") => "IMG",
                    Some("mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg") => "AUD",
                    Some("mp4" | "mkv" | "mov" | "avi" | "webm") => "VID",
                    Some("zip" | "7z" | "rar" | "tar" | "gz") => "ZIP",
                    Some("exe" | "lnk" | "appref-ms" | "msi" | "bat" | "cmd" | "url" | "ps1") => {
                        "APP"
                    }
                    _ => "FILE",
                }
            }
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::File(path) => path
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_owned)
                .unwrap_or_else(|| path.to_string_lossy().into_owned()),
            Self::Snippet(text) => {
                let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
                let mut preview: String = one_line.chars().take(28).collect();
                if one_line.chars().count() > 28 {
                    preview.push_str("...");
                }
                format!("\"{preview}\"")
            }
            Self::Shortcut { label, .. } => format!(">{label}"),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FileShelf {
    items: Vec<ShelfItem>,
}

impl FileShelf {
    pub fn items(&self) -> &[ShelfItem] {
        &self.items
    }

    pub fn add<I>(&mut self, paths: I) -> usize
    where
        I: IntoIterator<Item = PathBuf>,
    {
        let mut added = 0;
        for path in paths {
            if self.items.len() == MAX_SHELF_ITEMS {
                break;
            }
            let entry = ShelfItem::File(path);
            if !self.items.contains(&entry) {
                self.items.push(entry);
                added += 1;
            }
        }
        added
    }

    /// Pins a bounded text snippet onto the shelf (up to `MAX_SNIPPET_BYTES`).
    pub fn add_snippet(&mut self, text: &str) -> bool {
        if self.items.len() >= MAX_SHELF_ITEMS {
            return false;
        }
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return false;
        }
        let mut bounded = String::new();
        for ch in trimmed.chars() {
            if bounded.len() + ch.len_utf8() > MAX_SNIPPET_BYTES {
                break;
            }
            bounded.push(ch);
        }
        let entry = ShelfItem::Snippet(bounded);
        if self.items.contains(&entry) {
            return false;
        }
        self.items.push(entry);
        true
    }

    /// Pins a local app or `ms-settings:` URL shortcut onto the shelf.
    pub fn add_shortcut(&mut self, label: &str, target: &str) -> bool {
        if self.items.len() >= MAX_SHELF_ITEMS {
            return false;
        }
        let clean_label: String = label.trim().chars().take(24).collect();
        let clean_target = target.trim().to_owned();
        if clean_label.is_empty() || clean_target.is_empty() {
            return false;
        }
        let entry = ShelfItem::Shortcut {
            label: clean_label,
            target: clean_target,
        };
        if self.items.contains(&entry) {
            return false;
        }
        self.items.push(entry);
        true
    }

    pub fn remove(&mut self, index: usize) -> Option<ShelfItem> {
        if index < self.items.len() {
            Some(self.items.remove(index))
        } else {
            None
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn persistence_path() -> PathBuf {
        crate::settings::dir().join("shelf.json")
    }

    pub fn load_persisted(enabled: bool) -> Self {
        if !enabled {
            return Self::default();
        }
        Self::load_from_path(&Self::persistence_path())
    }

    pub fn save_if_enabled(&self, enabled: bool) {
        let path = Self::persistence_path();
        if !enabled {
            let _ = std::fs::remove_file(path);
            return;
        }
        let _ = self.save_to_path(&path);
    }

    fn load_from_path(path: &std::path::Path) -> Self {
        let Ok(bytes) = std::fs::read(path) else {
            return Self::default();
        };
        let mut shelf: Self = serde_json::from_slice(&bytes).unwrap_or_default();
        shelf.items.truncate(MAX_SHELF_ITEMS);
        shelf
    }

    fn save_to_path(&self, path: &std::path::Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_vec_pretty(self)
            .map_err(|err| std::io::Error::other(err.to_string()))?;
        std::fs::write(path, json)
    }
}

#[implement(IDropSource)]
struct ShelfDropSource;

impl IDropSource_Impl for ShelfDropSource_Impl {
    fn QueryContinueDrag(&self, escape_pressed: BOOL, key_state: MODIFIERKEYS_FLAGS) -> HRESULT {
        // Cannot panic: inspects Copy BOOL/bitflags and returns fixed HRESULT constants.
        const MK_LBUTTON_FLAG: u32 = 0x0001;
        const S_OK_RAW: HRESULT = HRESULT(0);
        const DRAGDROP_S_DROP_RAW: HRESULT = HRESULT(0x0004_0100u32 as i32);
        const DRAGDROP_S_CANCEL_RAW: HRESULT = HRESULT(0x0004_0101u32 as i32);
        if escape_pressed.as_bool() {
            return DRAGDROP_S_CANCEL_RAW;
        }
        if (key_state.0 & MK_LBUTTON_FLAG) == 0 {
            return DRAGDROP_S_DROP_RAW;
        }
        S_OK_RAW
    }

    fn GiveFeedback(&self, _dw_effect: DROPEFFECT) -> HRESULT {
        // Cannot panic: returns a fixed HRESULT constant.
        const DRAGDROP_S_USEDEFAULTCURSORS_RAW: HRESULT = HRESULT(0x0004_0102u32 as i32);
        DRAGDROP_S_USEDEFAULTCURSORS_RAW
    }
}

/// Starts a native Windows OLE file drag-out operation (caller thread must hold `OleInitialize`).
pub fn start_file_drag(path: &Path) -> bool {
    if !path.exists() {
        return false;
    }
    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let pidl: *mut ITEMIDLIST = ILCreateFromPathW(PCWSTR(wide.as_ptr()));
        if pidl.is_null() {
            return false;
        }
        let pidl_ref = [pidl as *const ITEMIDLIST];
        let data_res: windows::core::Result<IDataObject> =
            SHCreateDataObject(None, Some(&pidl_ref), None);
        ILFree(Some(pidl));
        let Ok(data_obj) = data_res else {
            return false;
        };
        let drop_src: IDropSource = ShelfDropSource.into();
        let mut effect = DROPEFFECT::default();
        let _ = POINTL::default();
        DoDragDrop(&data_obj, &drop_src, DROPEFFECT_COPY, &mut effect).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::{FileShelf, MAX_SHELF_ITEMS, ShelfItem};
    use std::path::PathBuf;

    #[test]
    fn shelf_is_bounded_deduplicated_removable_and_clearable() {
        let mut shelf = FileShelf::default();
        let a = PathBuf::from(r"C:\files\a.txt");
        let b = PathBuf::from(r"C:\files\b.txt");
        let added = shelf.add([
            a.clone(),
            a.clone(),
            b.clone(),
            PathBuf::from(r"C:\files\c.pdf"),
            PathBuf::from(r"C:\files\d.pptx"),
            PathBuf::from(r"C:\files\e.mp4"),
            PathBuf::from(r"C:\files\f.exe"),
            PathBuf::from(r"C:\files\g.docx"),
        ]);

        assert_eq!(added, MAX_SHELF_ITEMS);
        assert_eq!(shelf.items().len(), MAX_SHELF_ITEMS);
        assert_eq!(shelf.items()[0], ShelfItem::File(a));
        assert_eq!(shelf.items()[1], ShelfItem::File(b));

        assert!(shelf.remove(1).is_some());
        assert_eq!(shelf.items().len(), MAX_SHELF_ITEMS - 1);
        assert!(shelf.add_snippet("hello world snippet"));
        assert!(!shelf.add_snippet("hello world snippet"));
        assert_eq!(shelf.items().len(), MAX_SHELF_ITEMS);

        shelf.clear();
        assert!(shelf.items().is_empty());

        assert!(shelf.add_shortcut("Settings", "ms-settings:display"));
        assert_eq!(shelf.items()[0].label(), ">Settings");
    }

    #[test]
    fn shelf_persistence_round_trips_and_truncates_safely() {
        let temp = std::env::temp_dir().join("superior_island_shelf_test.json");
        let _ = std::fs::remove_file(&temp);

        let mut shelf = FileShelf::default();
        shelf.add([PathBuf::from(r"C:\tmp\notes.md")]);
        shelf.add_snippet("quick note");
        shelf.save_to_path(&temp).unwrap();

        let reloaded = FileShelf::load_from_path(&temp);
        assert_eq!(reloaded.items(), shelf.items());
        let _ = std::fs::remove_file(&temp);
    }
}

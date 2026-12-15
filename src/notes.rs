use crate::settings::Settings;
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const NOTES_WINDOW_CLASS: PCWSTR = w!("SuperiorIslandNotesWindow");
const NOTE_EDIT_ID: usize = 1;
const NOTE_SAVE_ID: usize = 2;
const NOTE_CLOSE_ID: usize = 3;
const MAX_NOTE_BYTES: usize = 8192;
const MAX_NOTE_CHARS: usize = 4096;
const EM_SETLIMITTEXT: u32 = 0x00C5;

static NOTES_WINDOW: AtomicIsize = AtomicIsize::new(0);
static NOTES_EDIT: AtomicIsize = AtomicIsize::new(0);
static NOTES_STATUS: AtomicIsize = AtomicIsize::new(0);
static NOTES_LOAD_ERROR: AtomicBool = AtomicBool::new(false);
static INITIAL_NOTE: OnceLock<Mutex<String>> = OnceLock::new();

pub fn open() {
    let existing = HWND(NOTES_WINDOW.load(Ordering::SeqCst) as *mut c_void);
    if !existing.0.is_null() && unsafe { IsWindow(existing).as_bool() } {
        unsafe {
            let _ = ShowWindow(existing, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(existing);
        }
        return;
    }

    if !register_class() {
        eprintln!("Could not register the quick notes window.");
        return;
    }

    let (note, load_error) = load_note();
    NOTES_LOAD_ERROR.store(load_error, Ordering::SeqCst);
    *INITIAL_NOTE
        .get_or_init(|| Mutex::new(String::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = note;

    let instance = match unsafe { GetModuleHandleW(None) } {
        Ok(instance) => instance,
        Err(error) => {
            eprintln!("Could not load the application module for quick notes: {error}");
            return;
        }
    };
    let title = w!("SuperiorIsland Quick Notes");
    let window = match unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            NOTES_WINDOW_CLASS,
            title,
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            520,
            420,
            None,
            None,
            HINSTANCE(instance.0),
            None,
        )
    } {
        Ok(window) => window,
        Err(error) => {
            eprintln!("Could not open the quick notes window: {error}");
            return;
        }
    };
    NOTES_WINDOW.store(window.0 as isize, Ordering::SeqCst);
    unsafe {
        let _ = SetForegroundWindow(window);
    }
}

fn register_class() -> bool {
    static REGISTERED: OnceLock<bool> = OnceLock::new();
    *REGISTERED.get_or_init(|| unsafe {
        let Ok(instance) = GetModuleHandleW(None) else {
            return false;
        };
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(notes_window_proc),
            hInstance: HINSTANCE(instance.0),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: NOTES_WINDOW_CLASS,
            ..Default::default()
        };
        RegisterClassExW(&class) != 0
    })
}

fn load_note() -> (String, bool) {
    let path = Settings::dir().join("notes.txt");
    match std::fs::metadata(&path) {
        Ok(metadata) if metadata.len() as usize > MAX_NOTE_BYTES => (String::new(), true),
        Ok(_) => match std::fs::read_to_string(path) {
            Ok(note) if note_within_limits(&note) => (note, false),
            Ok(_) => (String::new(), true),
            Err(error) => {
                eprintln!("Could not read local quick notes: {error}");
                (String::new(), true)
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (String::new(), false),
        Err(error) => {
            eprintln!("Could not inspect local quick notes: {error}");
            (String::new(), true)
        }
    }
}

fn save_note() -> bool {
    let edit = HWND(NOTES_EDIT.load(Ordering::SeqCst) as *mut c_void);
    let status = HWND(NOTES_STATUS.load(Ordering::SeqCst) as *mut c_void);
    if edit.0.is_null() || NOTES_LOAD_ERROR.load(Ordering::SeqCst) {
        set_status(
            status,
            "Could not load the existing note; refusing to overwrite it.",
        );
        return false;
    }

    let length = unsafe { GetWindowTextLengthW(edit) }.max(0) as usize;
    if length > MAX_NOTE_CHARS {
        set_status(status, "Note is too large; the limit is 4096 characters.");
        return false;
    }
    let mut buffer = vec![0u16; length + 1];
    let copied = unsafe { GetWindowTextW(edit, &mut buffer) }.max(0) as usize;
    buffer.truncate(copied);
    let note = String::from_utf16_lossy(&buffer);
    if !note_within_limits(&note) {
        set_status(status, "Note is too large; the limit is 8 KB.");
        return false;
    }
    let path = Settings::dir().join("notes.txt");
    let result = std::fs::create_dir_all(Settings::dir())
        .and_then(|()| std::fs::write(path, note.as_bytes()));
    match result {
        Ok(()) => {
            set_status(status, "Saved locally.");
            true
        }
        Err(error) => {
            eprintln!("Could not save local quick notes: {error}");
            set_status(status, "Could not save note; check local file permissions.");
            false
        }
    }
}

fn note_within_limits(note: &str) -> bool {
    note.len() <= MAX_NOTE_BYTES && note.encode_utf16().count() <= MAX_NOTE_CHARS
}

fn set_status(status: HWND, message: &str) {
    if status.0.is_null() {
        return;
    }

    let text = message
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    unsafe {
        let _ = SetWindowTextW(status, PCWSTR(text.as_ptr()));
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_NOTE_BYTES, MAX_NOTE_CHARS, note_within_limits};

    #[test]
    fn note_limits_cover_utf8_bytes_and_utf16_editor_units() {
        assert!(note_within_limits("local note"));
        assert!(!note_within_limits(&"x".repeat(MAX_NOTE_CHARS + 1)));
        assert!(!note_within_limits(&"é".repeat(MAX_NOTE_BYTES / 2 + 1)));
    }
}

unsafe extern "system" fn notes_window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match message {
            WM_CREATE => {
                let instance = match GetModuleHandleW(None) {
                    Ok(instance) => HINSTANCE(instance.0),
                    Err(error) => {
                        eprintln!("Could not initialize quick notes controls: {error}");
                        return LRESULT(-1);
                    }
                };
                let edit_style = WINDOW_STYLE(
                    WS_CHILD.0
                        | WS_VISIBLE.0
                        | WS_TABSTOP.0
                        | ES_LEFT as u32
                        | ES_MULTILINE as u32
                        | ES_AUTOVSCROLL as u32
                        | WS_VSCROLL.0,
                );
                let edit = CreateWindowExW(
                    WS_EX_CLIENTEDGE,
                    w!("EDIT"),
                    PCWSTR::null(),
                    edit_style,
                    12,
                    12,
                    480,
                    320,
                    hwnd,
                    HMENU(NOTE_EDIT_ID as *mut c_void),
                    instance,
                    None,
                );
                let Ok(edit) = edit else {
                    eprintln!("Could not create the quick notes editor.");
                    return LRESULT(-1);
                };
                NOTES_EDIT.store(edit.0 as isize, Ordering::SeqCst);
                let limit = WPARAM(MAX_NOTE_CHARS);
                let _ = SendMessageW(edit, EM_SETLIMITTEXT, limit, LPARAM(0));
                if let Some(note) = INITIAL_NOTE.get() {
                    let note = note.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    let note = note
                        .encode_utf16()
                        .chain(std::iter::once(0))
                        .collect::<Vec<_>>();
                    let _ = SetWindowTextW(edit, PCWSTR(note.as_ptr()));
                }

                let status = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("STATIC"),
                    w!("Saved locally."),
                    WS_CHILD | WS_VISIBLE,
                    12,
                    342,
                    310,
                    24,
                    hwnd,
                    None,
                    instance,
                    None,
                );
                let Ok(status) = status else {
                    eprintln!("Could not create the quick notes status label.");
                    return LRESULT(-1);
                };
                NOTES_STATUS.store(status.0 as isize, Ordering::SeqCst);
                if NOTES_LOAD_ERROR.load(Ordering::SeqCst) {
                    set_status(
                        status,
                        "Existing note could not be loaded; edits are disabled.",
                    );
                    let _ = EnableWindow(edit, false);
                }
                let save_style = WINDOW_STYLE(
                    WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32,
                );
                if let Err(error) = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("BUTTON"),
                    w!("SAVE"),
                    save_style,
                    338,
                    340,
                    76,
                    28,
                    hwnd,
                    HMENU(NOTE_SAVE_ID as *mut c_void),
                    instance,
                    None,
                ) {
                    eprintln!("Could not create the quick notes Save button: {error}");
                    return LRESULT(-1);
                }
                if let Err(error) = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("BUTTON"),
                    w!("CLOSE"),
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                    420,
                    340,
                    76,
                    28,
                    hwnd,
                    HMENU(NOTE_CLOSE_ID as *mut c_void),
                    instance,
                    None,
                ) {
                    eprintln!("Could not create the quick notes Close button: {error}");
                    return LRESULT(-1);
                }
                LRESULT(0)
            }
            WM_SIZE => {
                let width = (lparam.0 as u16) as i32;
                let height = ((lparam.0 >> 16) as u16) as i32;
                let edit = HWND(NOTES_EDIT.load(Ordering::SeqCst) as *mut c_void);
                let status = HWND(NOTES_STATUS.load(Ordering::SeqCst) as *mut c_void);
                if !edit.0.is_null() {
                    let _ = MoveWindow(
                        edit,
                        12,
                        12,
                        (width - 24).max(200),
                        (height - 72).max(100),
                        true,
                    );
                }
                if !status.0.is_null() {
                    let _ = MoveWindow(status, 12, height - 38, (width - 220).max(100), 24, true);
                }
                for (id, x) in [(NOTE_SAVE_ID, width - 178), (NOTE_CLOSE_ID, width - 96)] {
                    if let Ok(button) = GetDlgItem(hwnd, id as i32) {
                        let _ = MoveWindow(button, x, height - 40, 76, 28, true);
                    }
                }
                LRESULT(0)
            }
            WM_COMMAND if (wparam.0 & 0xFFFF) == NOTE_SAVE_ID => {
                let _ = save_note();
                LRESULT(0)
            }
            WM_COMMAND if (wparam.0 & 0xFFFF) == NOTE_CLOSE_ID => {
                if NOTES_LOAD_ERROR.load(Ordering::SeqCst) || save_note() {
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                if NOTES_LOAD_ERROR.load(Ordering::SeqCst) || save_note() {
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                NOTES_WINDOW.store(0, Ordering::SeqCst);
                NOTES_EDIT.store(0, Ordering::SeqCst);
                NOTES_STATUS.store(0, Ordering::SeqCst);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }
}

use crate::settings::Settings;
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{DEFAULT_GUI_FONT, GetStockObject};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const NOTES_WINDOW_CLASS: PCWSTR = w!("SuperiorIslandNotesWindow");
const NOTE_EDIT_ID: usize = 1;
const NOTE_SAVE_ID: usize = 2;
const NOTE_CLOSE_ID: usize = 3;
const NOTES_TAB_ID: usize = 4;
const TASKS_TAB_ID: usize = 5;
const MAX_NOTE_BYTES: usize = 8192;
const MAX_NOTE_CHARS: usize = 4096;
const EM_SETLIMITTEXT: u32 = 0x00C5;
pub const WM_TASKS_CHANGED: u32 = WM_APP + 4;

static NOTES_WINDOW: AtomicIsize = AtomicIsize::new(0);
static NOTES_EDIT: AtomicIsize = AtomicIsize::new(0);
static NOTES_STATUS: AtomicIsize = AtomicIsize::new(0);
static TASKS_OWNER: AtomicIsize = AtomicIsize::new(0);
static ACTIVE_LOAD_ERROR: AtomicBool = AtomicBool::new(false);
static ACTIVE_TAB: AtomicBool = AtomicBool::new(false);
static INITIAL_TEXT: OnceLock<Mutex<String>> = OnceLock::new();

pub fn open(owner: HWND) {
    TASKS_OWNER.store(owner.0 as isize, Ordering::SeqCst);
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

    let (note, load_error) = load_text("notes.txt");
    ACTIVE_LOAD_ERROR.store(load_error, Ordering::SeqCst);
    ACTIVE_TAB.store(false, Ordering::SeqCst);
    *INITIAL_TEXT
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
    let title = w!("SuperiorIsland Notes & Tasks");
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

fn load_text(filename: &str) -> (String, bool) {
    let path = Settings::dir().join(filename);
    match std::fs::metadata(&path) {
        Ok(metadata) if metadata.len() as usize > MAX_NOTE_BYTES => (String::new(), true),
        Ok(_) => match std::fs::read_to_string(path) {
            Ok(text) if text_within_limits(&text) => (text, false),
            Ok(_) => (String::new(), true),
            Err(error) => {
                eprintln!("Could not read local notes/tasks: {error}");
                (String::new(), true)
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (String::new(), false),
        Err(error) => {
            eprintln!("Could not inspect local notes/tasks: {error}");
            (String::new(), true)
        }
    }
}

fn save_active_text() -> bool {
    let edit = HWND(NOTES_EDIT.load(Ordering::SeqCst) as *mut c_void);
    let status = HWND(NOTES_STATUS.load(Ordering::SeqCst) as *mut c_void);
    if edit.0.is_null() || ACTIVE_LOAD_ERROR.load(Ordering::SeqCst) {
        set_status(
            status,
            "Could not load existing content; refusing to overwrite it.",
        );
        return false;
    }

    let length = unsafe { GetWindowTextLengthW(edit) }.max(0) as usize;
    if length > MAX_NOTE_CHARS {
        set_status(status, "Content exceeds 4096 UTF-16 units.");
        return false;
    }
    let mut buffer = vec![0u16; length + 1];
    let copied = unsafe { GetWindowTextW(edit, &mut buffer) }.max(0) as usize;
    buffer.truncate(copied);
    let text = String::from_utf16_lossy(&buffer);
    if !text_within_limits(&text) {
        set_status(status, "Content is too large; the limit is 8 KB.");
        return false;
    }
    let filename = if ACTIVE_TAB.load(Ordering::SeqCst) {
        "tasks.txt"
    } else {
        "notes.txt"
    };
    let path = Settings::dir().join(filename);
    let result = std::fs::create_dir_all(Settings::dir())
        .and_then(|()| std::fs::write(path, text.as_bytes()));
    match result {
        Ok(()) => {
            let mut reminder_refresh_failed = false;
            if ACTIVE_TAB.load(Ordering::SeqCst) {
                let owner = HWND(TASKS_OWNER.load(Ordering::SeqCst) as *mut c_void);
                if !owner.0.is_null()
                    && let Err(error) =
                        unsafe { PostMessageW(owner, WM_TASKS_CHANGED, WPARAM(0), LPARAM(0)) }
                {
                    eprintln!(
                        "Could not refresh task reminders after saving the checklist: {error}"
                    );
                    reminder_refresh_failed = true;
                }
            }
            let message = if reminder_refresh_failed {
                "Tasks saved; restart the app to refresh reminders."
            } else if ACTIVE_TAB.load(Ordering::SeqCst) {
                "Tasks saved locally."
            } else {
                "Notes saved locally."
            };
            set_status(status, message);
            true
        }
        Err(error) => {
            eprintln!("Could not save local notes/tasks: {error}");
            set_status(status, "Could not save; check local file permissions.");
            false
        }
    }
}

fn text_within_limits(text: &str) -> bool {
    text.len() <= MAX_NOTE_BYTES && text.encode_utf16().count() <= MAX_NOTE_CHARS
}

fn switch_tab(tasks: bool) {
    if ACTIVE_TAB.load(Ordering::SeqCst) == tasks {
        return;
    }
    if !ACTIVE_LOAD_ERROR.load(Ordering::SeqCst) && !save_active_text() {
        return;
    }
    let filename = if tasks { "tasks.txt" } else { "notes.txt" };
    let (text, load_error) = load_text(filename);
    ACTIVE_TAB.store(tasks, Ordering::SeqCst);
    ACTIVE_LOAD_ERROR.store(load_error, Ordering::SeqCst);

    let edit = HWND(NOTES_EDIT.load(Ordering::SeqCst) as *mut c_void);
    let status = HWND(NOTES_STATUS.load(Ordering::SeqCst) as *mut c_void);
    let text = text
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    unsafe {
        let _ = SetWindowTextW(edit, PCWSTR(text.as_ptr()));
        let _ = EnableWindow(edit, !load_error);
        if load_error {
            set_status(
                status,
                "Could not load existing content; edits are disabled.",
            );
        } else if tasks {
            set_status(status, "UTC due: - [ ] @YYYY-MM-DDTHH:MMZ | task");
        } else {
            set_status(status, "Notes are stored locally.");
        }
    }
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
                let gui_font = GetStockObject(DEFAULT_GUI_FONT);
                let tab_style = WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0);
                for (id, label, x) in [
                    (NOTES_TAB_ID, w!("NOTES"), 12),
                    (TASKS_TAB_ID, w!("TASKS"), 98),
                ] {
                    match CreateWindowExW(
                        WINDOW_EX_STYLE(0),
                        w!("BUTTON"),
                        label,
                        tab_style,
                        x,
                        12,
                        78,
                        28,
                        hwnd,
                        HMENU(id as *mut c_void),
                        instance,
                        None,
                    ) {
                        Ok(button) => {
                            let _ = SendMessageW(
                                button,
                                WM_SETFONT,
                                WPARAM(gui_font.0 as usize),
                                LPARAM(1),
                            );
                        }
                        Err(error) => {
                            eprintln!("Could not create the notes/tasks tab button: {error}");
                            return LRESULT(-1);
                        }
                    }
                }
                let edit = CreateWindowExW(
                    WS_EX_CLIENTEDGE,
                    w!("EDIT"),
                    PCWSTR::null(),
                    edit_style,
                    12,
                    50,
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
                let _ = SendMessageW(edit, WM_SETFONT, WPARAM(gui_font.0 as usize), LPARAM(1));
                let limit = WPARAM(MAX_NOTE_CHARS);
                let _ = SendMessageW(edit, EM_SETLIMITTEXT, limit, LPARAM(0));
                if let Some(text) = INITIAL_TEXT.get() {
                    let text = text.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    let text = text
                        .encode_utf16()
                        .chain(std::iter::once(0))
                        .collect::<Vec<_>>();
                    let _ = SetWindowTextW(edit, PCWSTR(text.as_ptr()));
                }

                let status = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("STATIC"),
                    w!("Notes are stored locally."),
                    WS_CHILD | WS_VISIBLE,
                    12,
                    342,
                    300,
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
                let _ = SendMessageW(status, WM_SETFONT, WPARAM(gui_font.0 as usize), LPARAM(1));
                if ACTIVE_LOAD_ERROR.load(Ordering::SeqCst) {
                    set_status(
                        status,
                        "Could not load existing content; edits are disabled.",
                    );
                    let _ = EnableWindow(edit, false);
                }
                let save_style = WINDOW_STYLE(
                    WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32,
                );
                match CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("BUTTON"),
                    w!("SAVE"),
                    save_style,
                    338,
                    380,
                    76,
                    28,
                    hwnd,
                    HMENU(NOTE_SAVE_ID as *mut c_void),
                    instance,
                    None,
                ) {
                    Ok(button) => {
                        let _ = SendMessageW(
                            button,
                            WM_SETFONT,
                            WPARAM(gui_font.0 as usize),
                            LPARAM(1),
                        );
                    }
                    Err(error) => {
                        eprintln!("Could not create the quick notes Save button: {error}");
                        return LRESULT(-1);
                    }
                }
                match CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("BUTTON"),
                    w!("CLOSE"),
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                    420,
                    380,
                    76,
                    28,
                    hwnd,
                    HMENU(NOTE_CLOSE_ID as *mut c_void),
                    instance,
                    None,
                ) {
                    Ok(button) => {
                        let _ = SendMessageW(
                            button,
                            WM_SETFONT,
                            WPARAM(gui_font.0 as usize),
                            LPARAM(1),
                        );
                    }
                    Err(error) => {
                        eprintln!("Could not create the quick notes Close button: {error}");
                        return LRESULT(-1);
                    }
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
                        50,
                        (width - 24).max(200),
                        (height - 110).max(100),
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
            WM_COMMAND if (wparam.0 & 0xFFFF) == NOTES_TAB_ID => {
                switch_tab(false);
                LRESULT(0)
            }
            WM_COMMAND if (wparam.0 & 0xFFFF) == TASKS_TAB_ID => {
                switch_tab(true);
                LRESULT(0)
            }
            WM_COMMAND if (wparam.0 & 0xFFFF) == NOTE_SAVE_ID => {
                let _ = save_active_text();
                LRESULT(0)
            }
            WM_COMMAND if (wparam.0 & 0xFFFF) == NOTE_CLOSE_ID => {
                if ACTIVE_LOAD_ERROR.load(Ordering::SeqCst) || save_active_text() {
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                if ACTIVE_LOAD_ERROR.load(Ordering::SeqCst) || save_active_text() {
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                NOTES_WINDOW.store(0, Ordering::SeqCst);
                NOTES_EDIT.store(0, Ordering::SeqCst);
                NOTES_STATUS.store(0, Ordering::SeqCst);
                TASKS_OWNER.store(0, Ordering::SeqCst);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_NOTE_BYTES, MAX_NOTE_CHARS, text_within_limits};

    #[test]
    fn notes_and_checklists_share_utf8_and_utf16_limits() {
        assert!(text_within_limits("local note"));
        assert!(text_within_limits("- [ ] open task\n- [x] completed task"));
        assert!(!text_within_limits(&"x".repeat(MAX_NOTE_CHARS + 1)));
        assert!(!text_within_limits(&"é".repeat(MAX_NOTE_BYTES / 2 + 1)));
    }
}

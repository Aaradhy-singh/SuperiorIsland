use crate::settings::Settings;
use std::ffi::c_void;
use std::sync::Mutex;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub fn notify_window(notify_hwnd: isize, notify_message: u32) {
    if notify_hwnd != 0 && notify_message != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(notify_hwnd as *mut c_void),
                notify_message,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

pub fn publish_if_changed<T: PartialEq>(
    snapshot: &Mutex<T>,
    next: T,
    notify_hwnd: isize,
    notify_message: u32,
) -> bool {
    let mut guard = snapshot
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let changed = *guard != next;
    *guard = next;
    drop(guard);
    if changed {
        notify_window(notify_hwnd, notify_message);
    }
    changed
}

pub trait Module: Send {
    fn id(&self) -> &'static str;
    fn title(&self) -> &'static str;
    fn on_enable(&mut self, _settings: &Settings) {}
}

macro_rules! module {
    ($type_name:ident, $id:literal, $title:literal) => {
        pub struct $type_name;
        impl Module for $type_name {
            fn id(&self) -> &'static str {
                $id
            }
            fn title(&self) -> &'static str {
                $title
            }
        }
    };
}

module!(MediaModule, "media", "Media");
module!(VolumeModule, "volume", "Volume");
module!(BrightnessModule, "brightness", "Brightness");
module!(ClipboardModule, "clipboard", "Clipboard");
module!(SystemModule, "system", "System");
module!(PrivacyModule, "privacy", "Privacy & Keys");
module!(TimerModule, "timer", "Timer");
module!(ShelfModule, "shelf", "Shelf");
module!(NotesModule, "notes", "Notes & Tasks");
module!(TaskReminderModule, "task-reminders", "Task Reminders");
module!(
    NotificationModule,
    "notifications",
    "Notifications (planned)"
);

pub fn defaults() -> Vec<Box<dyn Module>> {
    vec![
        Box::new(MediaModule),
        Box::new(VolumeModule),
        Box::new(BrightnessModule),
        Box::new(ClipboardModule),
        Box::new(SystemModule),
        Box::new(PrivacyModule),
        Box::new(TimerModule),
        Box::new(ShelfModule),
        Box::new(NotesModule),
        Box::new(TaskReminderModule),
        Box::new(NotificationModule),
    ]
}

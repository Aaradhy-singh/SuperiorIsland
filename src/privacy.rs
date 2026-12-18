use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, WAIT_FAILED, WAIT_OBJECT_0};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, KEY_READ, REG_NOTIFY_CHANGE_LAST_SET,
    REG_NOTIFY_CHANGE_NAME, REG_QWORD, REG_VALUE_TYPE, RegCloseKey, RegEnumKeyExW,
    RegNotifyChangeKeyValue, RegOpenKeyExW, RegQueryValueExW,
};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CAPITAL, VK_NUMLOCK};
use windows::core::PCWSTR;

const WEBCAM_KEY: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam";
const MICROPHONE_KEY: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PrivacySnapshot {
    pub camera_active: bool,
    pub microphone_active: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LockKeysSnapshot {
    pub caps_lock: bool,
    pub num_lock: bool,
}

pub fn read_lock_keys() -> LockKeysSnapshot {
    unsafe {
        LockKeysSnapshot {
            caps_lock: (GetKeyState(i32::from(VK_CAPITAL.0)) & 1) != 0,
            num_lock: (GetKeyState(i32::from(VK_NUMLOCK.0)) & 1) != 0,
        }
    }
}

pub struct PrivacyClient {
    snapshot: Arc<Mutex<PrivacySnapshot>>,
    shutdown: Arc<AtomicBool>,
    shutdown_event: isize,
}

impl PrivacyClient {
    pub fn start_with_notify(notify_hwnd: isize, notify_message: u32) -> (Self, JoinHandle<()>) {
        let snapshot = Arc::new(Mutex::new(PrivacySnapshot::default()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_handle = unsafe { CreateEventW(None, true, false, None) }.unwrap_or_default();
        let shutdown_event = shutdown_handle.0 as isize;

        let worker_snapshot = Arc::clone(&snapshot);
        let worker_shutdown = Arc::clone(&shutdown);
        let worker = crate::modules::spawn_isolated_worker(
            "privacy",
            "superior-privacy",
            notify_hwnd,
            notify_message,
            move || {
                let initial = read_privacy_snapshot();
                publish(&worker_snapshot, initial);
                if initial.camera_active || initial.microphone_active {
                    notify(notify_hwnd, notify_message);
                }

                let webcam_key = open_notify_key(WEBCAM_KEY);
                let mic_key = open_notify_key(MICROPHONE_KEY);
                if webcam_key.is_none() && mic_key.is_none() {
                    close_handle(shutdown_event);
                    return;
                }

                let webcam_event =
                    webcam_key.and_then(|_| unsafe { CreateEventW(None, false, false, None) }.ok());
                let mic_event =
                    mic_key.and_then(|_| unsafe { CreateEventW(None, false, false, None) }.ok());

                let mut last = initial;
                while !worker_shutdown.load(Ordering::SeqCst) {
                    let mut handles = Vec::with_capacity(3);
                    if shutdown_event != 0 {
                        handles.push(HANDLE(shutdown_event as *mut c_void));
                    }
                    if let (Some(key), Some(event)) = (webcam_key, webcam_event)
                        && arm_registry_watch(key, event)
                    {
                        handles.push(event);
                    }
                    if let (Some(key), Some(event)) = (mic_key, mic_event)
                        && arm_registry_watch(key, event)
                    {
                        handles.push(event);
                    }
                    if handles.len() <= usize::from(shutdown_event != 0) {
                        break;
                    }

                    let wait = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
                    if wait == WAIT_FAILED || (shutdown_event != 0 && wait == WAIT_OBJECT_0) {
                        break;
                    }
                    if worker_shutdown.load(Ordering::SeqCst) {
                        break;
                    }

                    let next = read_privacy_snapshot();
                    if next != last {
                        last = next;
                        publish(&worker_snapshot, next);
                        notify(notify_hwnd, notify_message);
                    }
                }

                if let Some(event) = webcam_event {
                    close_handle(event.0 as isize);
                }
                if let Some(event) = mic_event {
                    close_handle(event.0 as isize);
                }
                if let Some(key) = webcam_key {
                    unsafe {
                        let _ = RegCloseKey(key);
                    }
                }
                if let Some(key) = mic_key {
                    unsafe {
                        let _ = RegCloseKey(key);
                    }
                }
                close_handle(shutdown_event);
            },
        );

        (
            Self {
                snapshot,
                shutdown,
                shutdown_event,
            },
            worker,
        )
    }

    pub fn snapshot(&self) -> PrivacySnapshot {
        *self
            .snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn shutdown(&self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if self.shutdown_event != 0 {
            unsafe {
                let _ = SetEvent(HANDLE(self.shutdown_event as *mut c_void));
            }
        }
    }
}

fn publish(snapshot: &Mutex<PrivacySnapshot>, next: PrivacySnapshot) {
    *snapshot
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = next;
}

fn notify(notify_hwnd: isize, notify_message: u32) {
    crate::modules::notify_window(notify_hwnd, notify_message);
}

fn close_handle(handle: isize) {
    if handle != 0 {
        unsafe {
            let _ = CloseHandle(HANDLE(handle as *mut c_void));
        }
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn open_notify_key(path: &str) -> Option<HKEY> {
    let subkey = wide(path);
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ | KEY_NOTIFY,
            &mut key,
        )
    };
    (status == ERROR_SUCCESS).then_some(key)
}

fn arm_registry_watch(key: HKEY, event: HANDLE) -> bool {
    let status = unsafe {
        RegNotifyChangeKeyValue(
            key,
            true,
            REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET,
            event,
            true,
        )
    };
    status == ERROR_SUCCESS
}

pub fn read_privacy_snapshot() -> PrivacySnapshot {
    PrivacySnapshot {
        camera_active: is_capability_active(WEBCAM_KEY),
        microphone_active: is_capability_active(MICROPHONE_KEY),
    }
}

fn is_capability_active(path: &str) -> bool {
    let Some(root) = open_read_key(HKEY_CURRENT_USER, path) else {
        return false;
    };
    let active = scan_capability_key(root, true);
    unsafe {
        let _ = RegCloseKey(root);
    }
    active
}

fn open_read_key(parent: HKEY, path: &str) -> Option<HKEY> {
    let subkey = wide(path);
    let mut key = HKEY::default();
    let status = unsafe { RegOpenKeyExW(parent, PCWSTR(subkey.as_ptr()), 0, KEY_READ, &mut key) };
    (status == ERROR_SUCCESS).then_some(key)
}

fn scan_capability_key(parent: HKEY, recurse_non_packaged: bool) -> bool {
    let mut index = 0u32;
    let mut name_buf = [0u16; 260];
    loop {
        let mut name_len = name_buf.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                parent,
                index,
                windows::core::PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                windows::core::PWSTR::null(),
                None,
                None,
            )
        };
        if status != ERROR_SUCCESS {
            break;
        }
        index += 1;

        let subkey_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let Some(child) = open_read_key(parent, &subkey_name) else {
            continue;
        };
        let active = if recurse_non_packaged && subkey_name.eq_ignore_ascii_case("NonPackaged") {
            scan_capability_key(child, false)
        } else {
            let start = read_qword_value(child, "LastUsedTimeStart");
            let stop = read_qword_value(child, "LastUsedTimeStop");
            is_usage_active(start, stop)
        };
        unsafe {
            let _ = RegCloseKey(child);
        }
        if active {
            return true;
        }
    }
    false
}

fn read_qword_value(key: HKEY, name: &str) -> Option<u64> {
    let value_name = wide(name);
    let mut value_type = REG_VALUE_TYPE(0);
    let mut data = [0u8; 8];
    let mut data_len = data.len() as u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(value_name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(data.as_mut_ptr()),
            Some(&mut data_len),
        )
    };
    (status == ERROR_SUCCESS && value_type == REG_QWORD && data_len as usize == 8)
        .then(|| u64::from_le_bytes(data))
}

pub fn is_usage_active(start_time: Option<u64>, stop_time: Option<u64>) -> bool {
    matches!((start_time, stop_time), (Some(start), Some(0)) if start > 0)
}

#[cfg(test)]
mod tests {
    use super::{PrivacySnapshot, is_usage_active};

    #[test]
    fn privacy_usage_requires_nonzero_start_and_zero_stop() {
        assert!(is_usage_active(Some(134_345_587_203_607_459), Some(0)));
        assert!(!is_usage_active(
            Some(134_345_587_203_607_459),
            Some(134_345_587_401_353_170)
        ));
        assert!(!is_usage_active(Some(0), Some(0)));
        assert!(!is_usage_active(None, Some(0)));
        assert!(!is_usage_active(Some(12345), None));
    }

    #[test]
    fn default_privacy_snapshot_reports_inactive() {
        let snapshot = PrivacySnapshot::default();
        assert!(!snapshot.camera_active);
        assert!(!snapshot.microphone_active);
    }
}

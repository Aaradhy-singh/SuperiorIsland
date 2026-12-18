use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Win32::Graphics::Gdi::{CreateDCW, DeleteDC};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::ColorSystem::{GetDeviceGammaRamp, SetDeviceGammaRamp};
use windows::core::w;

const MAX_DEFERRED_ALERTS: usize = 8;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ControlsSnapshot {
    pub radios_available: bool,
    pub wifi_on: Option<bool>,
    pub bluetooth_on: Option<bool>,
    pub night_tint_on: bool,
    pub night_tint_supported: bool,
    pub focus_mode: bool,
    pub focus_deferred_count: usize,
    pub last_status: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ControlsAction {
    Refresh,
    ToggleWifi,
    ToggleBluetooth,
    ToggleNightTint,
}

enum WorkerCommand {
    Action(ControlsAction),
    Shutdown,
}

pub struct ControlsClient {
    sender: Sender<WorkerCommand>,
    snapshot: Arc<Mutex<ControlsSnapshot>>,
    refresh_queued: Arc<AtomicBool>,
}

impl ControlsClient {
    pub fn start_with_notify(notify_hwnd: isize, notify_message: u32) -> (Self, JoinHandle<()>) {
        let (sender, receiver) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(ControlsSnapshot::default()));
        let refresh_queued = Arc::new(AtomicBool::new(false));
        let worker_snapshot = Arc::clone(&snapshot);
        let worker_queued = Arc::clone(&refresh_queued);

        let worker = crate::modules::spawn_isolated_worker(
            "controls",
            "superior-controls",
            notify_hwnd,
            notify_message,
            move || {
                let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
                let mut tint = NightTintManager::new();
                let initial = read_controls_snapshot(&tint, "Controls ready");
                crate::modules::publish_if_changed(
                    &worker_snapshot,
                    initial,
                    notify_hwnd,
                    notify_message,
                );

                while let Ok(command) = receiver.recv() {
                    match command {
                        WorkerCommand::Action(action) => {
                            if matches!(action, ControlsAction::Refresh) {
                                worker_queued.store(false, Ordering::SeqCst);
                            }
                            let msg = apply_action(com_ok, &mut tint, action);
                            let mut next = read_controls_snapshot(&tint, &msg);
                            if let Ok(prev) = worker_snapshot.lock() {
                                next.focus_mode = prev.focus_mode;
                                next.focus_deferred_count = prev.focus_deferred_count;
                            }
                            crate::modules::publish_if_changed(
                                &worker_snapshot,
                                next,
                                notify_hwnd,
                                notify_message,
                            );
                        }
                        WorkerCommand::Shutdown => break,
                    }
                }

                drop(tint);
                if com_ok {
                    unsafe { CoUninitialize() };
                }
            },
        );

        (
            Self {
                sender,
                snapshot,
                refresh_queued,
            },
            worker,
        )
    }

    pub fn snapshot(&self) -> ControlsSnapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn refresh(&self) {
        if self
            .refresh_queued
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
            && self
                .sender
                .send(WorkerCommand::Action(ControlsAction::Refresh))
                .is_err()
        {
            self.refresh_queued.store(false, Ordering::SeqCst);
        }
    }

    pub fn action(&self, action: ControlsAction) {
        let _ = self.sender.send(WorkerCommand::Action(action));
    }

    pub fn sync_focus_state(&self, focus_mode: bool, deferred_count: usize) {
        if let Ok(mut guard) = self.snapshot.lock() {
            guard.focus_mode = focus_mode;
            guard.focus_deferred_count = deferred_count;
        }
    }

    pub fn shutdown(&self) {
        let _ = self.sender.send(WorkerCommand::Shutdown);
    }
}

fn read_controls_snapshot(tint: &NightTintManager, status: &str) -> ControlsSnapshot {
    let (radios_available, wifi_on, bluetooth_on) = query_radios();
    ControlsSnapshot {
        radios_available,
        wifi_on,
        bluetooth_on,
        night_tint_on: tint.enabled,
        night_tint_supported: tint.supported,
        focus_mode: false,
        focus_deferred_count: 0,
        last_status: status.to_owned(),
    }
}

fn apply_action(com_ok: bool, tint: &mut NightTintManager, action: ControlsAction) -> String {
    match action {
        ControlsAction::Refresh => "Controls refreshed".to_owned(),
        ControlsAction::ToggleWifi => {
            if !com_ok {
                return "Radios unavailable".to_owned();
            }
            toggle_radio_kind(RadioKind::WiFi, "Wi-Fi")
        }
        ControlsAction::ToggleBluetooth => {
            if !com_ok {
                return "Radios unavailable".to_owned();
            }
            toggle_radio_kind(RadioKind::Bluetooth, "Bluetooth")
        }
        ControlsAction::ToggleNightTint => {
            let target = !tint.enabled;
            if tint.set_enabled(target) {
                if target {
                    "Night Tint on".to_owned()
                } else {
                    "Night Tint off".to_owned()
                }
            } else {
                "Night Tint unsupported on display".to_owned()
            }
        }
    }
}

fn query_radios() -> (bool, Option<bool>, Option<bool>) {
    let Ok(op) = Radio::GetRadiosAsync() else {
        return (false, None, None);
    };
    let Ok(list) = op.get() else {
        return (false, None, None);
    };
    let count = list.Size().unwrap_or(0);
    let mut wifi: Option<bool> = None;
    let mut bt: Option<bool> = None;
    for idx in 0..count {
        let Ok(radio) = list.GetAt(idx) else {
            continue;
        };
        let Ok(kind) = radio.Kind() else {
            continue;
        };
        let is_on = radio.State().ok().map(|s| s == RadioState::On);
        if kind == RadioKind::WiFi && wifi.is_none() {
            wifi = is_on;
        } else if kind == RadioKind::Bluetooth && bt.is_none() {
            bt = is_on;
        }
    }
    (wifi.is_some() || bt.is_some(), wifi, bt)
}

fn toggle_radio_kind(kind: RadioKind, label: &str) -> String {
    if let Ok(req) = Radio::RequestAccessAsync() {
        let _ = req.get();
    }
    let Ok(list) = Radio::GetRadiosAsync().and_then(|op| op.get()) else {
        return format!("{label} unavailable");
    };
    let count = list.Size().unwrap_or(0);
    for idx in 0..count {
        let Ok(radio) = list.GetAt(idx) else {
            continue;
        };
        if radio.Kind().ok() != Some(kind) {
            continue;
        }
        let currently_on = radio.State().ok() == Some(RadioState::On);
        let target = radio_target_state(currently_on);
        return match radio.SetStateAsync(target).and_then(|op| op.get()) {
            Ok(_) => format!("{label} {}", if currently_on { "off" } else { "on" }),
            Err(_) => format!("{label} permission needed"),
        };
    }
    format!("No {label} adapter")
}

pub fn radio_target_state(currently_on: bool) -> RadioState {
    if currently_on {
        RadioState::Off
    } else {
        RadioState::On
    }
}

/// Reversible warm display gamma tint using the documented `SetDeviceGammaRamp` API.
pub struct NightTintManager {
    pub supported: bool,
    pub enabled: bool,
    baseline: Option<[u16; 768]>,
}

impl NightTintManager {
    pub fn new() -> Self {
        let baseline = read_display_gamma_ramp();
        Self {
            supported: baseline.is_some(),
            enabled: false,
            baseline,
        }
    }

    pub fn set_enabled(&mut self, enable: bool) -> bool {
        if enable == self.enabled {
            return true;
        }
        if !enable {
            if let Some(ref base) = self.baseline {
                let ok = write_display_gamma_ramp(base);
                if ok {
                    self.enabled = false;
                }
                return ok;
            }
            self.enabled = false;
            return true;
        }

        let Some(base) = read_display_gamma_ramp().or(self.baseline) else {
            self.supported = false;
            return false;
        };
        self.baseline = Some(base);
        self.supported = true;
        let warm = build_night_tint_ramp(&base, 0.72);
        let ok = write_display_gamma_ramp(&warm);
        if ok {
            self.enabled = true;
        }
        ok
    }
}

impl Default for NightTintManager {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for NightTintManager {
    fn drop(&mut self) {
        if self.enabled
            && let Some(ref base) = self.baseline
        {
            let _ = write_display_gamma_ramp(base);
        }
    }
}

/// Scales the green and blue channels of a 256x3 WORD gamma ramp to warm up color temperature.
pub fn build_night_tint_ramp(baseline: &[u16; 768], strength: f32) -> [u16; 768] {
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.0 {
        return *baseline;
    }
    let g_scale = 1.0 - 0.14 * s;
    let b_scale = 1.0 - 0.34 * s;
    let mut out = *baseline;
    for i in 0..256 {
        out[256 + i] = ((baseline[256 + i] as f32 * g_scale).round()).clamp(0.0, 65535.0) as u16;
        out[512 + i] = ((baseline[512 + i] as f32 * b_scale).round()).clamp(0.0, 65535.0) as u16;
    }
    out
}

fn read_display_gamma_ramp() -> Option<[u16; 768]> {
    let mut ramp = [0u16; 768];
    unsafe {
        let hdc = CreateDCW(w!("DISPLAY"), None, None, None);
        if hdc.is_invalid() {
            return None;
        }
        let ok = GetDeviceGammaRamp(hdc, ramp.as_mut_ptr().cast::<c_void>()).as_bool();
        let _ = DeleteDC(hdc);
        ok.then_some(ramp)
    }
}

fn write_display_gamma_ramp(ramp: &[u16; 768]) -> bool {
    unsafe {
        let hdc = CreateDCW(w!("DISPLAY"), None, None, None);
        if hdc.is_invalid() {
            return false;
        }
        let ok = SetDeviceGammaRamp(hdc, ramp.as_ptr().cast::<c_void>()).as_bool();
        let _ = DeleteDC(hdc);
        ok
    }
}

/// Deterministic in-app Focus Mode alert queue that suppresses non-urgent banners until Focus exits.
#[derive(Clone, Debug, Default)]
pub struct FocusQueue {
    active: bool,
    deferred: Vec<String>,
}

impl FocusQueue {
    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn deferred_count(&self) -> usize {
        self.deferred.len()
    }

    /// Toggles focus mode on or off, returning a recap summary banner if alerts waited while focused.
    pub fn set_active(&mut self, active: bool) -> Option<String> {
        self.active = active;
        if active { None } else { self.drain_summary() }
    }

    /// Returns `true` if the alert may be shown right now, or `false` if deferred into Focus Mode.
    pub fn should_display_or_defer(&mut self, label: &str, urgent: bool) -> bool {
        if !self.active || urgent {
            return true;
        }
        let clean = label.trim();
        if !clean.is_empty() && !self.deferred.iter().any(|existing| existing == clean) {
            if self.deferred.len() >= MAX_DEFERRED_ALERTS {
                self.deferred.remove(0);
            }
            self.deferred.push(clean.to_owned());
        }
        false
    }

    fn drain_summary(&mut self) -> Option<String> {
        let count = self.deferred.len();
        let last = self.deferred.pop();
        self.deferred.clear();
        match count {
            0 => None,
            1 => last.map(|item| format!("FOCUS EXIT: {item}")),
            n => Some(format!("{n} ALERTS IN FOCUS")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FocusQueue, build_night_tint_ramp, radio_target_state};
    use windows::Devices::Radios::RadioState;

    #[test]
    fn night_tint_ramp_warms_blue_and_green_and_preserves_identity_at_zero() {
        let mut identity = [0u16; 768];
        for i in 0..256 {
            let v = (i * 257) as u16;
            identity[i] = v;
            identity[256 + i] = v;
            identity[512 + i] = v;
        }

        assert_eq!(build_night_tint_ramp(&identity, 0.0), identity);
        let warm = build_night_tint_ramp(&identity, 1.0);
        assert_eq!(warm[255], identity[255]); // Red unchanged
        assert!(warm[256 + 255] < identity[256 + 255]); // Green slightly reduced
        assert!(warm[512 + 255] < warm[256 + 255]); // Blue reduced more strongly
    }

    #[test]
    fn focus_queue_defers_chatty_alerts_and_summarizes_on_exit() {
        let mut queue = FocusQueue::default();
        assert!(queue.should_display_or_defer("CLIPBOARD UPDATED", false));
        assert!(queue.set_active(true).is_none());

        assert!(!queue.should_display_or_defer("CLIPBOARD UPDATED", false));
        assert!(!queue.should_display_or_defer("WATER BREAK", false));
        assert!(queue.should_display_or_defer("TIMER DONE", true));
        assert_eq!(queue.deferred_count(), 2);

        let recap = queue.set_active(false);
        assert_eq!(recap.as_deref(), Some("2 ALERTS IN FOCUS"));
        assert_eq!(queue.deferred_count(), 0);
    }

    #[test]
    fn radio_toggle_flips_state() {
        assert_eq!(radio_target_state(true), RadioState::Off);
        assert_eq!(radio_target_state(false), RadioState::On);
    }
}

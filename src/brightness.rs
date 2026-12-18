use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    CoSetProxyBlanket, CoUninitialize, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Variant::{VAR_CHANGE_FLAGS, VT_I4, VariantChangeType};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE, WbemLocator,
};
use windows::core::{BSTR, PCWSTR, VARIANT, w};

#[derive(Clone, Copy)]
pub enum BrightnessAction {
    Down,
    Up,
    SetPercent(u8),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrightnessSnapshot {
    pub percent: Option<u8>,
}

enum WorkerCommand {
    Refresh(isize),
    Action(isize, BrightnessAction),
    Shutdown,
}

pub struct BrightnessClient {
    sender: Sender<WorkerCommand>,
    snapshot: Arc<Mutex<BrightnessSnapshot>>,
    refresh_queued: Arc<AtomicBool>,
}

impl BrightnessClient {
    /// Non-destructive hardware write probe: reads current brightness and re-applies the
    /// same percent to verify WMI / DDC write permissions & VARIANT marshaling work live.
    pub fn probe_hardware_write() -> String {
        let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let mut wmi = if com_ok { wmi_connect() } else { None };
        let res = match wmi_read_percent(&mut wmi, com_ok) {
            Some(cur) => {
                let ok = wmi_set_percent(&mut wmi, com_ok, cur);
                format!("wmi_read={cur}% wmi_write_same={ok}")
            }
            None => "wmi_read=none (external DDC/CI monitor or unsupported)".to_owned(),
        };
        drop(wmi);
        if com_ok {
            unsafe { CoUninitialize() };
        }
        res
    }

    pub fn start_with_notify(notify_hwnd: isize, notify_message: u32) -> (Self, JoinHandle<()>) {
        let (sender, receiver) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(BrightnessSnapshot::default()));
        let refresh_queued = Arc::new(AtomicBool::new(false));
        let worker_snapshot = Arc::clone(&snapshot);
        let worker_refresh_queued = Arc::clone(&refresh_queued);

        let worker = crate::modules::spawn_isolated_worker(
            "brightness",
            "superior-brightness",
            notify_hwnd,
            notify_message,
            move || {
                let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
                let mut wmi = if com_ok { wmi_connect() } else { None };
                publish_and_notify(
                    &worker_snapshot,
                    read_snapshot(0, &mut wmi, com_ok),
                    notify_hwnd,
                    notify_message,
                );
                while let Ok(command) = receiver.recv() {
                    match command {
                        WorkerCommand::Refresh(monitor) => {
                            worker_refresh_queued.store(false, Ordering::SeqCst);
                            publish_and_notify(
                                &worker_snapshot,
                                read_snapshot(monitor, &mut wmi, com_ok),
                                notify_hwnd,
                                notify_message,
                            );
                        }
                        WorkerCommand::Action(monitor, action) => {
                            let applied_pct = adjust_brightness(monitor, action, &mut wmi, com_ok);
                            if applied_pct.is_none() {
                                eprintln!(
                                    "The current monitor rejected the brightness adjustment."
                                );
                            } else {
                                // ACPI/WMI drivers often commit asynchronously over ~30ms.
                                std::thread::sleep(std::time::Duration::from_millis(35));
                            }
                            let mut next = read_snapshot(monitor, &mut wmi, com_ok);
                            if let Some(target) = applied_pct
                                && next.percent.is_none()
                            {
                                next.percent = Some(target);
                            }
                            publish_and_notify(&worker_snapshot, next, notify_hwnd, notify_message);
                        }
                        WorkerCommand::Shutdown => break,
                    }
                }
                drop(wmi);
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

    pub fn snapshot(&self) -> BrightnessSnapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn refresh(&self, monitor: isize) {
        if self
            .refresh_queued
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
            && self.sender.send(WorkerCommand::Refresh(monitor)).is_err()
        {
            self.refresh_queued.store(false, Ordering::SeqCst);
            let _ = crate::modules::publish_if_changed(
                &self.snapshot,
                BrightnessSnapshot::default(),
                0,
                0,
            );
        }
    }

    pub fn action(&self, monitor: isize, action: BrightnessAction) {
        if self
            .sender
            .send(WorkerCommand::Action(monitor, action))
            .is_err()
        {
            let _ = crate::modules::publish_if_changed(
                &self.snapshot,
                BrightnessSnapshot::default(),
                0,
                0,
            );
        }
    }

    pub fn shutdown(&self) {
        let _ = self.sender.send(WorkerCommand::Shutdown);
    }
}

fn publish_and_notify(
    snapshot: &Mutex<BrightnessSnapshot>,
    next: BrightnessSnapshot,
    notify_hwnd: isize,
    notify_message: u32,
) {
    crate::modules::publish_if_changed(snapshot, next, notify_hwnd, notify_message);
}

fn read_snapshot(
    monitor: isize,
    wmi: &mut Option<IWbemServices>,
    com_ok: bool,
) -> BrightnessSnapshot {
    if let Some(physical_monitors) = physical_monitors(monitor) {
        let snapshot = physical_monitors.iter().find_map(|physical| {
            monitor_levels(physical.hPhysicalMonitor).map(|levels| BrightnessSnapshot {
                percent: brightness_percent(levels.current, levels.minimum, levels.maximum),
            })
        });
        unsafe {
            let _ = DestroyPhysicalMonitors(&physical_monitors);
        }
        if let Some(snap) = snapshot
            && snap.percent.is_some()
        {
            return snap;
        }
    }

    if let Some(pct) = wmi_read_percent(wmi, com_ok) {
        return BrightnessSnapshot { percent: Some(pct) };
    }
    BrightnessSnapshot::default()
}

fn adjust_brightness(
    monitor: isize,
    action: BrightnessAction,
    wmi: &mut Option<IWbemServices>,
    com_ok: bool,
) -> Option<u8> {
    if let Some(physical_monitors) = physical_monitors(monitor) {
        let mut applied = None;
        for physical in &physical_monitors {
            if let Some(levels) = monitor_levels(physical.hPhysicalMonitor) {
                let Some(target) =
                    adjusted_level(levels.current, levels.minimum, levels.maximum, action)
                else {
                    continue;
                };
                if unsafe { SetMonitorBrightness(physical.hPhysicalMonitor, target) != 0 } {
                    applied = brightness_percent(target, levels.minimum, levels.maximum);
                }
                break;
            }
        }
        unsafe {
            let _ = DestroyPhysicalMonitors(&physical_monitors);
        }
        if applied.is_some() {
            return applied;
        }
    }

    if let Some(current) = wmi_read_percent(wmi, com_ok)
        && let Some(target) = adjusted_level(current as u32, 0, 100, action)
    {
        let pct = target.min(100) as u8;
        if wmi_set_percent(wmi, com_ok, pct) {
            return Some(pct);
        }
    }
    None
}

fn wmi_connect() -> Option<IWbemServices> {
    unsafe {
        let locator: IWbemLocator =
            CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let svc = locator
            .ConnectServer(
                &BSTR::from("ROOT\\WMI"),
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                0,
                &BSTR::new(),
                None,
            )
            .ok()?;
        const RPC_C_AUTHN_WINNT: u32 = 10;
        const RPC_C_AUTHZ_NONE: u32 = 0;
        let _ = CoSetProxyBlanket(
            &svc,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            None,
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        );
        Some(svc)
    }
}

fn ensure_wmi(wmi: &mut Option<IWbemServices>, com_ok: bool) -> Option<&IWbemServices> {
    if !com_ok {
        return None;
    }
    if wmi.is_none() {
        *wmi = wmi_connect();
    }
    wmi.as_ref()
}

fn wmi_get_i32(obj: &IWbemClassObject, name: PCWSTR) -> Option<i32> {
    unsafe {
        let mut raw = VARIANT::default();
        obj.Get(name, 0, &mut raw, None, None).ok()?;
        let mut coerced = VARIANT::default();
        VariantChangeType(&mut coerced, &raw, VAR_CHANGE_FLAGS(0), VT_I4).ok()?;
        i32::try_from(&coerced).ok()
    }
}

fn wmi_get_bstr(obj: &IWbemClassObject, name: PCWSTR) -> Option<BSTR> {
    unsafe {
        let mut raw = VARIANT::default();
        obj.Get(name, 0, &mut raw, None, None).ok()?;
        BSTR::try_from(&raw).ok()
    }
}

fn wmi_read_percent(wmi: &mut Option<IWbemServices>, com_ok: bool) -> Option<u8> {
    let svc = ensure_wmi(wmi, com_ok)?;
    let read_once = |service: &IWbemServices| -> windows::core::Result<Option<u8>> {
        let flags =
            WBEM_GENERIC_FLAG_TYPE(WBEM_FLAG_FORWARD_ONLY.0 | WBEM_FLAG_RETURN_IMMEDIATELY.0);
        let enumerator = unsafe {
            service.ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from("SELECT CurrentBrightness FROM WmiMonitorBrightness"),
                flags,
                None,
            )?
        };
        let mut objs = [None];
        let mut returned = 0;
        let hr = unsafe { enumerator.Next(3_000, &mut objs, &mut returned) };
        if hr.is_err() || returned == 0 {
            return Ok(None);
        }
        Ok(objs[0]
            .as_ref()
            .and_then(|obj| wmi_get_i32(obj, w!("CurrentBrightness")))
            .map(|v| v.clamp(0, 100) as u8))
    };

    match read_once(svc) {
        Ok(pct) => pct,
        Err(_) => {
            *wmi = wmi_connect();
            wmi.as_ref().and_then(|s| read_once(s).ok().flatten())
        }
    }
}

fn wmi_set_percent(wmi: &mut Option<IWbemServices>, com_ok: bool, percent: u8) -> bool {
    let svc = match ensure_wmi(wmi, com_ok) {
        Some(s) => s,
        None => return false,
    };
    let set_once = |service: &IWbemServices| -> windows::core::Result<bool> {
        let flags =
            WBEM_GENERIC_FLAG_TYPE(WBEM_FLAG_FORWARD_ONLY.0 | WBEM_FLAG_RETURN_IMMEDIATELY.0);
        let enumerator = unsafe {
            service.ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from("SELECT __RELPATH FROM WmiMonitorBrightnessMethods"),
                flags,
                None,
            )?
        };
        let mut objs = [None];
        let mut returned = 0;
        let hr = unsafe { enumerator.Next(3_000, &mut objs, &mut returned) };
        if hr.is_err() || returned == 0 {
            return Ok(false);
        }
        let Some(instance) = objs[0].as_ref() else {
            return Ok(false);
        };
        let Some(relpath) = wmi_get_bstr(instance, w!("__RELPATH")) else {
            return Ok(false);
        };
        let mut class_obj = None;
        unsafe {
            service.GetObject(
                &BSTR::from("WmiMonitorBrightnessMethods"),
                WBEM_GENERIC_FLAG_TYPE(0),
                None,
                Some(&mut class_obj),
                None,
            )?
        };
        let Some(cls) = class_obj else {
            return Ok(false);
        };
        let mut in_sig = None;
        unsafe {
            cls.GetMethod(w!("WmiSetBrightness"), 0, &mut in_sig, std::ptr::null_mut())?;
        }
        let Some(sig) = in_sig else {
            return Ok(false);
        };
        let in_params = unsafe { sig.SpawnInstance(0)? };
        // WMI Automation COM Put() requires VT_I4 (i32) for CIM uint32 Timeout; VT_UI4 causes
        // WBEM_E_TYPE_MISMATCH (0x80041005). Try VT_UI1 for uint8 Brightness and fall back to VT_I4.
        let v_timeout = VARIANT::from(0i32);
        let v_bri_u8 = VARIANT::from(percent);
        unsafe {
            in_params.Put(w!("Timeout"), 0, &v_timeout, 0)?;
            if in_params.Put(w!("Brightness"), 0, &v_bri_u8, 0).is_err() {
                let v_bri_i32 = VARIANT::from(percent as i32);
                in_params.Put(w!("Brightness"), 0, &v_bri_i32, 0)?;
            }
            service.ExecMethod(
                &relpath,
                &BSTR::from("WmiSetBrightness"),
                WBEM_GENERIC_FLAG_TYPE(0),
                None,
                &in_params,
                None,
                None,
            )?;
        }
        Ok(true)
    };

    match set_once(svc) {
        Ok(true) => true,
        _ => {
            *wmi = wmi_connect();
            wmi.as_ref().and_then(|s| set_once(s).ok()).unwrap_or(false)
        }
    }
}

fn physical_monitors(monitor: isize) -> Option<Vec<PHYSICAL_MONITOR>> {
    if monitor == 0 {
        return None;
    }
    let monitor = HMONITOR(monitor as *mut c_void);
    let mut count = 0;
    unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count).ok()? };
    if count == 0 || count > 16 {
        return None;
    }
    let mut physical_monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
    if unsafe { GetPhysicalMonitorsFromHMONITOR(monitor, &mut physical_monitors) }.is_err() {
        return None;
    }
    Some(physical_monitors)
}

#[derive(Clone, Copy)]
struct BrightnessLevels {
    minimum: u32,
    current: u32,
    maximum: u32,
}

fn monitor_levels(monitor: HANDLE) -> Option<BrightnessLevels> {
    let (mut minimum, mut current, mut maximum) = (0, 0, 0);
    let succeeded =
        unsafe { GetMonitorBrightness(monitor, &mut minimum, &mut current, &mut maximum) != 0 };
    (succeeded && maximum > minimum).then_some(BrightnessLevels {
        minimum,
        current,
        maximum,
    })
}

fn brightness_percent(current: u32, minimum: u32, maximum: u32) -> Option<u8> {
    (maximum > minimum).then(|| {
        let level = current.clamp(minimum, maximum) - minimum;
        ((level as u64 * 100) / (maximum - minimum) as u64) as u8
    })
}

fn adjusted_level(
    current: u32,
    minimum: u32,
    maximum: u32,
    action: BrightnessAction,
) -> Option<u32> {
    if maximum <= minimum {
        return None;
    }
    let step = ((maximum - minimum) / 10).max(1);
    Some(match action {
        BrightnessAction::Down => current
            .clamp(minimum, maximum)
            .saturating_sub(step)
            .max(minimum),
        BrightnessAction::Up => current
            .clamp(minimum, maximum)
            .saturating_add(step)
            .min(maximum),
        BrightnessAction::SetPercent(pct) => {
            let pct = pct.min(100) as u32;
            minimum + ((maximum - minimum) * pct + 50) / 100
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{BrightnessAction, BrightnessSnapshot, adjusted_level, brightness_percent};

    #[test]
    fn brightness_percentage_uses_supported_range_and_rejects_empty_range() {
        assert_eq!(brightness_percent(40, 20, 120), Some(20));
        assert_eq!(brightness_percent(150, 20, 120), Some(100));
        assert_eq!(brightness_percent(20, 20, 20), None);
        assert_eq!(BrightnessSnapshot::default().percent, None);
    }

    #[test]
    fn brightness_steps_are_bounded_by_monitor_capabilities() {
        assert_eq!(adjusted_level(50, 0, 100, BrightnessAction::Down), Some(40));
        assert_eq!(adjusted_level(95, 0, 100, BrightnessAction::Up), Some(100));
        assert_eq!(
            adjusted_level(20, 20, 120, BrightnessAction::Down),
            Some(20)
        );
        assert_eq!(adjusted_level(20, 50, 50, BrightnessAction::Up), None);
    }
}

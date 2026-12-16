use std::collections::HashMap;
use std::mem::size_of;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_ALLCLASSES, DIGCF_PRESENT, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDevicePropertyW,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_NAME, DEVPROP_TYPE_BYTE, DEVPROP_TYPE_STRING, DEVPROP_TYPE_UINT32, DEVPROPKEY,
    DEVPROPTYPE,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::core::{GUID, PCWSTR};

const DEVPKEY_BLUETOOTH_BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5),
    pid: 2,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BluetoothCategory {
    Headphones,
    Speaker,
    Mouse,
    Keyboard,
    Controller,
    Phone,
    Generic,
}

impl BluetoothCategory {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Headphones => "HP",
            Self::Speaker => "SPK",
            Self::Mouse => "MSE",
            Self::Keyboard => "KBD",
            Self::Controller => "PAD",
            Self::Phone => "PHN",
            Self::Generic => "BT",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BluetoothDeviceInfo {
    pub id: String,
    pub name: String,
    pub battery_percent: Option<u8>,
    pub category: BluetoothCategory,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BluetoothAlert {
    pub connected: bool,
    pub name: String,
    pub battery_percent: Option<u8>,
    pub category: BluetoothCategory,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BluetoothSnapshot {
    pub enabled: bool,
    pub connected: Vec<BluetoothDeviceInfo>,
    pub latest_alert: Option<BluetoothAlert>,
}

enum WorkerCommand {
    SetEnabled(bool),
    Refresh,
    Shutdown,
}

pub struct BluetoothClient {
    sender: Sender<WorkerCommand>,
    snapshot: Arc<Mutex<BluetoothSnapshot>>,
}

impl BluetoothClient {
    pub fn start_with_notify(notify_hwnd: isize, notify_message: u32) -> (Self, JoinHandle<()>) {
        let (sender, receiver) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(BluetoothSnapshot::default()));
        let worker_snapshot = Arc::clone(&snapshot);

        let worker = crate::modules::spawn_isolated_worker(
            "bluetooth",
            "superior-bluetooth",
            notify_hwnd,
            notify_message,
            move || {
                let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
                let mut enabled = false;
                let mut known: HashMap<String, BluetoothDeviceInfo> = HashMap::new();
                let mut seeded = false;

                loop {
                    let cmd = if enabled {
                        match receiver.recv_timeout(Duration::from_secs(15)) {
                            Ok(cmd) => Some(cmd),
                            Err(RecvTimeoutError::Timeout) => None,
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    } else {
                        match receiver.recv() {
                            Ok(cmd) => Some(cmd),
                            Err(_) => break,
                        }
                    };

                    if let Some(cmd) = cmd {
                        match cmd {
                            WorkerCommand::SetEnabled(next) => {
                                enabled = next;
                                if !enabled {
                                    known.clear();
                                    seeded = false;
                                    crate::modules::publish_if_changed(
                                        &worker_snapshot,
                                        BluetoothSnapshot::default(),
                                        notify_hwnd,
                                        notify_message,
                                    );
                                    continue;
                                }
                            }
                            WorkerCommand::Refresh => {}
                            WorkerCommand::Shutdown => break,
                        }
                    }

                    if !enabled || !com_ok {
                        continue;
                    }

                    let devices = query_connected_bluetooth_devices();
                    let alert = if seeded {
                        detect_transition_alert(&known, &devices)
                    } else {
                        seeded = true;
                        None
                    };

                    known = devices
                        .iter()
                        .map(|dev| (dev.id.clone(), dev.clone()))
                        .collect();

                    let next = BluetoothSnapshot {
                        enabled: true,
                        connected: devices,
                        latest_alert: alert,
                    };
                    crate::modules::publish_if_changed(
                        &worker_snapshot,
                        next,
                        notify_hwnd,
                        notify_message,
                    );
                }

                if com_ok {
                    unsafe { CoUninitialize() };
                }
            },
        );

        (Self { sender, snapshot }, worker)
    }

    pub fn set_enabled(&self, enabled: bool) {
        let _ = self.sender.send(WorkerCommand::SetEnabled(enabled));
    }

    pub fn refresh(&self) {
        let _ = self.sender.send(WorkerCommand::Refresh);
    }

    pub fn snapshot(&self) -> BluetoothSnapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn shutdown(&self) {
        let _ = self.sender.send(WorkerCommand::Shutdown);
    }
}

pub fn infer_category(name: &str) -> BluetoothCategory {
    let lower = name.to_ascii_lowercase();
    if [
        "airpods",
        "buds",
        "headphone",
        "headset",
        "earbud",
        "wh-1000",
        "wf-1000",
        "bose qc",
        "beats",
        "jabra",
        "audio",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        return BluetoothCategory::Headphones;
    }
    if ["speaker", "soundbar", "boom", "jbl", "sonos", "homepod"]
        .iter()
        .any(|kw| lower.contains(kw))
    {
        return BluetoothCategory::Speaker;
    }
    if ["mouse", "mx master", "mx anywhere", "trackpad"]
        .iter()
        .any(|kw| lower.contains(kw))
    {
        return BluetoothCategory::Mouse;
    }
    if ["keyboard", "keychron", "kbd", "hhkb"]
        .iter()
        .any(|kw| lower.contains(kw))
    {
        return BluetoothCategory::Keyboard;
    }
    if [
        "controller",
        "xbox",
        "dualsense",
        "dualshock",
        "gamepad",
        "joy-con",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        return BluetoothCategory::Controller;
    }
    if ["iphone", "pixel", "galaxy", "phone", "oneplus"]
        .iter()
        .any(|kw| lower.contains(kw))
    {
        return BluetoothCategory::Phone;
    }
    BluetoothCategory::Generic
}

pub fn detect_transition_alert(
    previous: &HashMap<String, BluetoothDeviceInfo>,
    current: &[BluetoothDeviceInfo],
) -> Option<BluetoothAlert> {
    for dev in current {
        if !previous.contains_key(&dev.id) {
            return Some(BluetoothAlert {
                connected: true,
                name: dev.name.clone(),
                battery_percent: dev.battery_percent,
                category: dev.category,
            });
        }
    }
    let current_ids: HashMap<&str, ()> = current.iter().map(|d| (d.id.as_str(), ())).collect();
    for old in previous.values() {
        if !current_ids.contains_key(old.id.as_str()) {
            return Some(BluetoothAlert {
                connected: false,
                name: old.name.clone(),
                battery_percent: old.battery_percent,
                category: old.category,
            });
        }
    }
    None
}

fn query_connected_bluetooth_devices() -> Vec<BluetoothDeviceInfo> {
    let battery_map = read_pnp_bluetooth_batteries();
    let mut devices = Vec::new();
    let mut seen_names = HashMap::new();

    if let Ok(selector) =
        BluetoothDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected)
    {
        collect_selector_devices(&selector, &battery_map, &mut seen_names, &mut devices);
    }
    if let Ok(selector) = BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(
        BluetoothConnectionStatus::Connected,
    ) {
        collect_selector_devices(&selector, &battery_map, &mut seen_names, &mut devices);
    }

    devices.sort_by_key(|a| a.name.to_ascii_lowercase());
    devices
}

fn collect_selector_devices(
    selector: &windows::core::HSTRING,
    battery_map: &HashMap<String, u8>,
    seen_names: &mut HashMap<String, usize>,
    out: &mut Vec<BluetoothDeviceInfo>,
) {
    let Ok(op) = DeviceInformation::FindAllAsyncAqsFilter(selector) else {
        return;
    };
    let Ok(collection) = op.get() else {
        return;
    };
    let Ok(count) = collection.Size() else {
        return;
    };
    for idx in 0..count {
        let Ok(info) = collection.GetAt(idx) else {
            continue;
        };
        let name = info
            .Name()
            .map(|n| n.to_string_lossy().trim().to_string())
            .unwrap_or_default();
        let id = info.Id().map(|s| s.to_string_lossy()).unwrap_or_default();
        if name.is_empty() || id.is_empty() {
            continue;
        }
        let norm = normalize_bt_name(&name);
        let battery = lookup_battery(&norm, battery_map);
        if let Some(&existing_idx) = seen_names.get(&norm) {
            if out[existing_idx].battery_percent.is_none() && battery.is_some() {
                out[existing_idx].battery_percent = battery;
            }
            continue;
        }
        seen_names.insert(norm, out.len());
        out.push(BluetoothDeviceInfo {
            id,
            category: infer_category(&name),
            name,
            battery_percent: battery,
        });
    }
}

fn normalize_bt_name(name: &str) -> String {
    name.trim()
        .to_ascii_lowercase()
        .replace("hands-free ag audio", "")
        .replace("hands-free", "")
        .replace("stereo", "")
        .trim()
        .to_string()
}

fn lookup_battery(norm_name: &str, map: &HashMap<String, u8>) -> Option<u8> {
    if let Some(&pct) = map.get(norm_name) {
        return Some(pct);
    }
    map.iter()
        .find(|(k, _)| k.contains(norm_name) || norm_name.contains(k.as_str()))
        .map(|(_, &pct)| pct)
}

fn read_pnp_bluetooth_batteries() -> HashMap<String, u8> {
    let mut map = HashMap::new();
    let Ok(dev_info) = (unsafe {
        SetupDiGetClassDevsW(
            None,
            PCWSTR::null(),
            HWND::default(),
            DIGCF_PRESENT | DIGCF_ALLCLASSES,
        )
    }) else {
        return map;
    };

    let mut idx = 0u32;
    let mut data = SP_DEVINFO_DATA {
        cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
        ..Default::default()
    };

    while unsafe { SetupDiEnumDeviceInfo(dev_info, idx, &mut data) }.is_ok() {
        idx += 1;
        if let Some(pct) = read_battery_byte(dev_info, &data)
            && let Some(name) = read_dev_name(dev_info, &data)
        {
            let norm = normalize_bt_name(&name);
            if !norm.is_empty() {
                map.entry(norm).or_insert(pct);
            }
        }
    }

    unsafe {
        let _ = SetupDiDestroyDeviceInfoList(dev_info);
    }
    map
}

fn read_battery_byte(
    dev_info: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    data: &SP_DEVINFO_DATA,
) -> Option<u8> {
    let mut prop_type = DEVPROPTYPE::default();
    let mut buf = [0u8; 4];
    let mut required = 0u32;
    unsafe {
        SetupDiGetDevicePropertyW(
            dev_info,
            data,
            &DEVPKEY_BLUETOOTH_BATTERY,
            &mut prop_type,
            Some(&mut buf),
            Some(&mut required),
            0,
        )
        .ok()?;
    }
    if prop_type == DEVPROP_TYPE_BYTE && required >= 1 && buf[0] <= 100 {
        Some(buf[0])
    } else if prop_type == DEVPROP_TYPE_UINT32 && required >= 4 {
        let v = u32::from_le_bytes(buf);
        (v <= 100).then_some(v as u8)
    } else {
        None
    }
}

fn read_dev_name(
    dev_info: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    data: &SP_DEVINFO_DATA,
) -> Option<String> {
    let mut prop_type = DEVPROPTYPE::default();
    let mut buf = [0u8; 512];
    let mut required = 0u32;
    unsafe {
        SetupDiGetDevicePropertyW(
            dev_info,
            data,
            &DEVPKEY_NAME,
            &mut prop_type,
            Some(&mut buf),
            Some(&mut required),
            0,
        )
        .ok()?;
    }
    if prop_type != DEVPROP_TYPE_STRING || required < 2 {
        return None;
    }
    let byte_len = (required as usize).min(buf.len()) & !1;
    let units: Vec<u16> = buf[..byte_len]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|&u| u != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

#[cfg(test)]
mod tests {
    use super::{
        BluetoothCategory, BluetoothDeviceInfo, detect_transition_alert, infer_category,
        normalize_bt_name,
    };
    use std::collections::HashMap;

    #[test]
    fn infers_device_categories_from_common_names() {
        assert_eq!(
            infer_category("Sony WH-1000XM5"),
            BluetoothCategory::Headphones
        );
        assert_eq!(
            infer_category("Logitech MX Master 3S"),
            BluetoothCategory::Mouse
        );
        assert_eq!(
            infer_category("Keychron K8 Pro"),
            BluetoothCategory::Keyboard
        );
        assert_eq!(
            infer_category("Xbox Wireless Controller"),
            BluetoothCategory::Controller
        );
        assert_eq!(infer_category("Unknown Gadget"), BluetoothCategory::Generic);
        assert_eq!(
            normalize_bt_name("AirPods Pro Hands-Free AG Audio"),
            "airpods pro"
        );
    }

    #[test]
    fn transition_alert_detects_connect_and_disconnect() {
        let mut prev = HashMap::new();
        let dev = BluetoothDeviceInfo {
            id: "bt-1".to_string(),
            name: "AirPods Pro".to_string(),
            battery_percent: Some(85),
            category: BluetoothCategory::Headphones,
        };
        let connected =
            detect_transition_alert(&prev, std::slice::from_ref(&dev)).expect("connect");
        assert!(connected.connected);
        assert_eq!(connected.battery_percent, Some(85));

        prev.insert(dev.id.clone(), dev);
        let disconnected = detect_transition_alert(&prev, &[]).expect("disconnect");
        assert!(!disconnected.connected);
        assert_eq!(disconnected.name, "AirPods Pro");
    }
}

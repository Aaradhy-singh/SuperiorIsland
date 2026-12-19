use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{BOOL, CloseHandle};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, AudioSessionStateActive, DEVICE_STATE, EDataFlow, ERole,
    IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator,
    IMMNotificationClient, IMMNotificationClient_Impl, ISimpleAudioVolume, MMDeviceEnumerator,
    eCapture, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::core::{GUID, Interface, PCWSTR, PWSTR, Result, implement};

const VOLUME_STEP: f32 = 0.05;
const APP_VOLUME_STEP: f32 = 0.10;
const MAX_APP_SESSIONS: usize = 4;
const APP_VOLUME_CONTEXT: GUID = GUID::from_u128(0x7c8d_2e19_48a4_4a27_8b02_51f6_a0c1_9031);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AudioAvailability {
    Ready,
    Unavailable,
}

/// Per-application active WASAPI audio playback session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppAudioSession {
    pub pid: u32,
    pub label: String,
    pub volume_percent: u8,
    pub muted: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AudioSnapshot {
    pub availability: AudioAvailability,
    pub volume_percent: Option<u8>,
    pub muted: Option<bool>,
    pub mic_volume_percent: Option<u8>,
    pub mic_muted: Option<bool>,
    pub sessions: Vec<AppAudioSession>,
    pub event_label: Option<String>,
    pub event_seq: u64,
}

impl AudioSnapshot {
    pub fn unavailable() -> Self {
        Self {
            availability: AudioAvailability::Unavailable,
            volume_percent: None,
            muted: None,
            mic_volume_percent: None,
            mic_muted: None,
            sessions: Vec::new(),
            event_label: None,
            event_seq: 0,
        }
    }

    fn from_endpoint_state(
        volume: f32,
        muted: bool,
        event_label: Option<String>,
        event_seq: u64,
    ) -> Self {
        Self {
            availability: AudioAvailability::Ready,
            volume_percent: volume_percent(volume),
            muted: Some(muted),
            mic_volume_percent: None,
            mic_muted: None,
            sessions: Vec::new(),
            event_label,
            event_seq,
        }
    }
}

#[derive(Clone, Copy)]
pub enum AudioAction {
    Down,
    ToggleMute,
    Up,
    SetPercent(u8),
    ToggleMicMute,
    AppDelta { pid: u32, increase: bool },
    AppToggleMute { pid: u32 },
}

enum WorkerCommand {
    Refresh,
    Action(AudioAction),
    ExternalVolumeEvent,
    DeviceEvent(String),
    Shutdown,
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeCallback {
    sender: Sender<WorkerCommand>,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let external = unsafe {
                pnotify
                    .as_ref()
                    .is_none_or(|data| data.guidEventContext != APP_VOLUME_CONTEXT)
            };
            if external {
                let _ = self.sender.send(WorkerCommand::ExternalVolumeEvent);
            }
        }))
        .unwrap_or(());
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceNotificationClient {
    sender: Sender<WorkerCommand>,
}

impl IMMNotificationClient_Impl for DeviceNotificationClient_Impl {
    fn OnDeviceStateChanged(
        &self,
        _pwstrdeviceid: &PCWSTR,
        _dwnewstate: DEVICE_STATE,
    ) -> Result<()> {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = self.sender.send(WorkerCommand::DeviceEvent(
                "AUDIO DEVICE UPDATED".to_owned(),
            ));
        }));
        Ok(())
    }

    fn OnDeviceAdded(&self, _pwstrdeviceid: &PCWSTR) -> Result<()> {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = self.sender.send(WorkerCommand::DeviceEvent(
                "AUDIO DEVICE CONNECTED".to_owned(),
            ));
        }));
        Ok(())
    }

    fn OnDeviceRemoved(&self, _pwstrdeviceid: &PCWSTR) -> Result<()> {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = self.sender.send(WorkerCommand::DeviceEvent(
                "AUDIO DEVICE REMOVED".to_owned(),
            ));
        }));
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _pwstrdefaultdeviceid: &PCWSTR,
    ) -> Result<()> {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if flow == eRender && role == eConsole {
                let _ = self.sender.send(WorkerCommand::DeviceEvent(
                    "DEFAULT OUTPUT CHANGED".to_owned(),
                ));
            }
        }));
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _pwstrdeviceid: &PCWSTR, _key: &PROPERTYKEY) -> Result<()> {
        // Cannot panic: trivial no-op returning Ok(()).
        Ok(())
    }
}

pub struct AudioClient {
    sender: Sender<WorkerCommand>,
    snapshot: Arc<Mutex<AudioSnapshot>>,
    refresh_queued: Arc<AtomicBool>,
    event_seq: Arc<AtomicU64>,
}

impl AudioClient {
    pub fn start_with_notify(notify_hwnd: isize, notify_message: u32) -> (Self, JoinHandle<()>) {
        let (sender, receiver) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(AudioSnapshot::unavailable()));
        let refresh_queued = Arc::new(AtomicBool::new(false));
        let event_seq = Arc::new(AtomicU64::new(0));
        let worker_snapshot = Arc::clone(&snapshot);
        let worker_refresh_queued = Arc::clone(&refresh_queued);
        let worker_seq = Arc::clone(&event_seq);
        let callback_sender = sender.clone();

        let worker = crate::modules::spawn_isolated_worker(
            "audio",
            "superior-audio",
            notify_hwnd,
            notify_message,
            move || {
                let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                if let Err(error) = initialized.ok() {
                    eprintln!("Could not initialize the audio worker COM apartment: {error}");
                    publish_and_notify(
                        &worker_snapshot,
                        AudioSnapshot::unavailable(),
                        notify_hwnd,
                        notify_message,
                    );
                    return;
                }

                let enumerator: Result<IMMDeviceEnumerator> =
                    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) };
                let enumerator = match enumerator {
                    Ok(enumerator) => enumerator,
                    Err(error) => {
                        eprintln!("Could not connect to Core Audio: {error}");
                        publish_and_notify(
                            &worker_snapshot,
                            AudioSnapshot::unavailable(),
                            notify_hwnd,
                            notify_message,
                        );
                        unsafe { CoUninitialize() };
                        return;
                    }
                };

                let device_cb: IMMNotificationClient = DeviceNotificationClient {
                    sender: callback_sender.clone(),
                }
                .into();
                let device_registered =
                    unsafe { enumerator.RegisterEndpointNotificationCallback(&device_cb) }.is_ok();

                let volume_cb: IAudioEndpointVolumeCallback = VolumeCallback {
                    sender: callback_sender.clone(),
                }
                .into();
                let mut active_endpoint = attach_endpoint_callback(&enumerator, &volume_cb);

                publish_and_notify(
                    &worker_snapshot,
                    read_full_snapshot(&enumerator, active_endpoint.as_ref(), None, 0),
                    notify_hwnd,
                    notify_message,
                );

                while let Ok(command) = receiver.recv() {
                    match command {
                        WorkerCommand::Refresh => {
                            worker_refresh_queued.store(false, Ordering::SeqCst);
                            if active_endpoint.is_none() {
                                active_endpoint = attach_endpoint_callback(&enumerator, &volume_cb);
                            }
                            let seq = worker_seq.load(Ordering::SeqCst);
                            publish_and_notify(
                                &worker_snapshot,
                                read_full_snapshot(
                                    &enumerator,
                                    active_endpoint.as_ref(),
                                    None,
                                    seq,
                                ),
                                notify_hwnd,
                                notify_message,
                            );
                        }
                        WorkerCommand::Action(action) => {
                            if let Err(error) = apply_action(&enumerator, action) {
                                eprintln!("Core Audio volume action failed: {error}");
                                detach_endpoint_callback(&mut active_endpoint, &volume_cb);
                                active_endpoint = attach_endpoint_callback(&enumerator, &volume_cb);
                            }
                            let mut next = read_full_snapshot(
                                &enumerator,
                                active_endpoint.as_ref(),
                                None,
                                worker_seq.load(Ordering::SeqCst),
                            );
                            if matches!(action, AudioAction::ToggleMicMute) {
                                let seq = worker_seq.fetch_add(1, Ordering::SeqCst) + 1;
                                next.event_seq = seq;
                                next.event_label = Some(if next.mic_muted == Some(true) {
                                    "MIC MUTED".to_owned()
                                } else {
                                    "MIC LIVE".to_owned()
                                });
                            }
                            publish_and_notify(&worker_snapshot, next, notify_hwnd, notify_message);
                        }
                        WorkerCommand::ExternalVolumeEvent => {
                            let seq = worker_seq.fetch_add(1, Ordering::SeqCst) + 1;
                            let mut labeled = read_full_snapshot(
                                &enumerator,
                                active_endpoint.as_ref(),
                                None,
                                seq,
                            );
                            labeled.event_label = Some(format_volume_alert(&labeled));
                            publish_and_notify(
                                &worker_snapshot,
                                labeled,
                                notify_hwnd,
                                notify_message,
                            );
                        }
                        WorkerCommand::DeviceEvent(label) => {
                            detach_endpoint_callback(&mut active_endpoint, &volume_cb);
                            active_endpoint = attach_endpoint_callback(&enumerator, &volume_cb);
                            let seq = worker_seq.fetch_add(1, Ordering::SeqCst) + 1;
                            publish_and_notify(
                                &worker_snapshot,
                                read_full_snapshot(
                                    &enumerator,
                                    active_endpoint.as_ref(),
                                    Some(label),
                                    seq,
                                ),
                                notify_hwnd,
                                notify_message,
                            );
                        }
                        WorkerCommand::Shutdown => break,
                    }
                }

                detach_endpoint_callback(&mut active_endpoint, &volume_cb);
                if device_registered {
                    unsafe {
                        let _ = enumerator.UnregisterEndpointNotificationCallback(&device_cb);
                    }
                }
                unsafe { CoUninitialize() };
            },
        );

        (
            Self {
                sender,
                snapshot,
                refresh_queued,
                event_seq,
            },
            worker,
        )
    }

    pub fn snapshot(&self) -> AudioSnapshot {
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
            && self.sender.send(WorkerCommand::Refresh).is_err()
        {
            self.refresh_queued.store(false, Ordering::SeqCst);
            self.mark_unavailable();
        }
    }

    pub fn action(&self, action: AudioAction) {
        if self.sender.send(WorkerCommand::Action(action)).is_err() {
            self.mark_unavailable();
        }
    }

    pub fn shutdown(&self) {
        let _ = self.sender.send(WorkerCommand::Shutdown);
    }

    fn mark_unavailable(&self) {
        let seq = self.event_seq.load(Ordering::SeqCst);
        let mut unavailable = AudioSnapshot::unavailable();
        unavailable.event_seq = seq;
        let _ = crate::modules::publish_if_changed(&self.snapshot, unavailable, 0, 0);
    }
}

fn format_volume_alert(snapshot: &AudioSnapshot) -> String {
    match (snapshot.volume_percent, snapshot.muted) {
        (_, Some(true)) => "AUDIO MUTED".to_owned(),
        (Some(percent), _) => format!("VOLUME {percent}%"),
        _ => "AUDIO UPDATED".to_owned(),
    }
}

fn attach_endpoint_callback(
    enumerator: &IMMDeviceEnumerator,
    callback: &IAudioEndpointVolumeCallback,
) -> Option<IAudioEndpointVolume> {
    let endpoint = endpoint_volume(enumerator).ok()?;
    let _ = unsafe { endpoint.RegisterControlChangeNotify(callback) };
    Some(endpoint)
}

fn detach_endpoint_callback(
    endpoint: &mut Option<IAudioEndpointVolume>,
    callback: &IAudioEndpointVolumeCallback,
) {
    if let Some(current) = endpoint.take() {
        unsafe {
            let _ = current.UnregisterControlChangeNotify(callback);
        }
    }
}

fn publish_and_notify(
    snapshot: &Mutex<AudioSnapshot>,
    next: AudioSnapshot,
    notify_hwnd: isize,
    notify_message: u32,
) {
    crate::modules::publish_if_changed(snapshot, next, notify_hwnd, notify_message);
}

fn volume_percent(value: f32) -> Option<u8> {
    value
        .is_finite()
        .then(|| (value.clamp(0.0, 1.0) * 100.0).round() as u8)
}

fn adjusted_volume(value: f32, increase: bool) -> Option<f32> {
    value.is_finite().then(|| {
        if increase {
            (value + VOLUME_STEP).clamp(0.0, 1.0)
        } else {
            (value - VOLUME_STEP).clamp(0.0, 1.0)
        }
    })
}

pub fn step_app_volume(value: f32, increase: bool) -> Option<f32> {
    value.is_finite().then(|| {
        if increase {
            (value + APP_VOLUME_STEP).clamp(0.0, 1.0)
        } else {
            (value - APP_VOLUME_STEP).clamp(0.0, 1.0)
        }
    })
}

fn read_full_snapshot(
    enumerator: &IMMDeviceEnumerator,
    endpoint: Option<&IAudioEndpointVolume>,
    event_label: Option<String>,
    event_seq: u64,
) -> AudioSnapshot {
    let mut snapshot = read_snapshot_from_endpoint(endpoint, event_label, event_seq);
    if let Ok(mic) = mic_endpoint_volume(enumerator) {
        snapshot.mic_volume_percent =
            unsafe { mic.GetMasterVolumeLevelScalar().ok() }.and_then(volume_percent);
        snapshot.mic_muted = unsafe { mic.GetMute().ok() }.map(|b| b.as_bool());
    }
    snapshot.sessions = read_active_app_sessions(enumerator);
    snapshot
}

fn read_snapshot_from_endpoint(
    endpoint: Option<&IAudioEndpointVolume>,
    event_label: Option<String>,
    event_seq: u64,
) -> AudioSnapshot {
    let Some(endpoint) = endpoint else {
        let mut s = AudioSnapshot::unavailable();
        s.event_label = event_label;
        s.event_seq = event_seq;
        return s;
    };
    match (|| unsafe {
        let volume = endpoint.GetMasterVolumeLevelScalar()?;
        let muted = endpoint.GetMute()?.as_bool();
        Ok::<_, windows::core::Error>(AudioSnapshot::from_endpoint_state(
            volume,
            muted,
            event_label.clone(),
            event_seq,
        ))
    })() {
        Ok(snapshot) => snapshot,
        Err(_) => {
            let mut s = AudioSnapshot::unavailable();
            s.event_label = event_label;
            s.event_seq = event_seq;
            s
        }
    }
}

fn default_render_device(enumerator: &IMMDeviceEnumerator) -> Result<IMMDevice> {
    unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
}

fn endpoint_volume(enumerator: &IMMDeviceEnumerator) -> Result<IAudioEndpointVolume> {
    unsafe {
        let device = default_render_device(enumerator)?;
        device.Activate(CLSCTX_ALL, None)
    }
}

fn mic_endpoint_volume(enumerator: &IMMDeviceEnumerator) -> Result<IAudioEndpointVolume> {
    unsafe {
        let device = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole)?;
        device.Activate(CLSCTX_ALL, None)
    }
}

fn read_active_app_sessions(enumerator: &IMMDeviceEnumerator) -> Vec<AppAudioSession> {
    let mut out: Vec<AppAudioSession> = Vec::new();
    unsafe {
        let Ok(device) = default_render_device(enumerator) else {
            return out;
        };
        let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
            return out;
        };
        let Ok(session_enum) = manager.GetSessionEnumerator() else {
            return out;
        };
        let Ok(count) = session_enum.GetCount() else {
            return out;
        };
        for idx in 0..count {
            let Ok(ctrl) = session_enum.GetSession(idx) else {
                continue;
            };
            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let Ok(state) = ctrl2.GetState() else {
                continue;
            };
            if state != AudioSessionStateActive {
                continue;
            }
            let Ok(pid) = ctrl2.GetProcessId() else {
                continue;
            };
            if pid == 0 || out.iter().any(|s| s.pid == pid) {
                continue;
            }
            let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() else {
                continue;
            };
            let Ok(scalar) = vol.GetMasterVolume() else {
                continue;
            };
            let muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            let display_name = ctrl2
                .GetDisplayName()
                .ok()
                .and_then(|pwstr| {
                    let s = pwstr.to_string().unwrap_or_default();
                    if s.is_empty() || s.starts_with('@') {
                        None
                    } else {
                        Some(s)
                    }
                })
                .unwrap_or_default();
            let label = process_display_name(pid).unwrap_or_else(|| {
                if display_name.is_empty() {
                    format!("App {pid}")
                } else {
                    format_process_label(&display_name)
                }
            });
            out.push(AppAudioSession {
                pid,
                label,
                volume_percent: volume_percent(scalar).unwrap_or(100),
                muted,
            });
            if out.len() >= MAX_APP_SESSIONS {
                break;
            }
        }
    }
    out
}

fn process_display_name(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || len == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        Some(format_process_label(&path))
    }
}

pub fn format_process_label(path_or_name: &str) -> String {
    let file = path_or_name
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(path_or_name)
        .trim();
    let stem = file
        .strip_suffix(".exe")
        .or_else(|| file.strip_suffix(".EXE"))
        .unwrap_or(file);
    let lower = stem.to_ascii_lowercase();
    match lower.as_str() {
        "chrome" => return "Chrome".to_owned(),
        "msedge" => return "Edge".to_owned(),
        "firefox" => return "Firefox".to_owned(),
        "brave" => return "Brave".to_owned(),
        "spotify" => return "Spotify".to_owned(),
        "discord" => return "Discord".to_owned(),
        "vlc" => return "VLC".to_owned(),
        "code" => return "VS Code".to_owned(),
        _ => {}
    }
    let mut chars = stem.chars();
    let Some(first) = chars.next() else {
        return "App".to_owned();
    };
    let mut out: String = first.to_uppercase().collect();
    out.push_str(chars.as_str());
    out.chars().take(12).collect()
}

fn apply_action(enumerator: &IMMDeviceEnumerator, action: AudioAction) -> Result<()> {
    unsafe {
        match action {
            AudioAction::Down | AudioAction::Up => {
                let endpoint = endpoint_volume(enumerator)?;
                let current = endpoint.GetMasterVolumeLevelScalar()?;
                if let Some(next) = adjusted_volume(current, matches!(action, AudioAction::Up)) {
                    endpoint.SetMasterVolumeLevelScalar(next, &APP_VOLUME_CONTEXT)?;
                }
            }
            AudioAction::SetPercent(pct) => {
                let endpoint = endpoint_volume(enumerator)?;
                let level = (pct.min(100) as f32) / 100.0;
                endpoint.SetMasterVolumeLevelScalar(level, &APP_VOLUME_CONTEXT)?;
                if pct > 0 && endpoint.GetMute()?.as_bool() {
                    endpoint.SetMute(BOOL(0), &APP_VOLUME_CONTEXT)?;
                }
            }
            AudioAction::ToggleMute => {
                let endpoint = endpoint_volume(enumerator)?;
                let muted = endpoint.GetMute()?.as_bool();
                endpoint.SetMute(BOOL((!muted) as i32), &APP_VOLUME_CONTEXT)?;
            }
            AudioAction::ToggleMicMute => {
                let endpoint = mic_endpoint_volume(enumerator)?;
                let muted = endpoint.GetMute()?.as_bool();
                endpoint.SetMute(BOOL((!muted) as i32), &APP_VOLUME_CONTEXT)?;
            }
            AudioAction::AppDelta { pid, increase } => {
                apply_app_session_action(enumerator, pid, |vol| {
                    let cur = vol.GetMasterVolume()?;
                    if let Some(next) = step_app_volume(cur, increase) {
                        vol.SetMasterVolume(next, &APP_VOLUME_CONTEXT)?;
                    }
                    Ok(())
                })?;
            }
            AudioAction::AppToggleMute { pid } => {
                apply_app_session_action(enumerator, pid, |vol| {
                    let muted = vol.GetMute()?.as_bool();
                    vol.SetMute(BOOL((!muted) as i32), &APP_VOLUME_CONTEXT)?;
                    Ok(())
                })?;
            }
        }
    }
    Ok(())
}

fn apply_app_session_action<F>(
    enumerator: &IMMDeviceEnumerator,
    target_pid: u32,
    mut op: F,
) -> Result<()>
where
    F: FnMut(&ISimpleAudioVolume) -> Result<()>,
{
    unsafe {
        let device = default_render_device(enumerator)?;
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let session_enum = manager.GetSessionEnumerator()?;
        let count = session_enum.GetCount()?;
        for idx in 0..count {
            let Ok(ctrl) = session_enum.GetSession(idx) else {
                continue;
            };
            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                continue;
            };
            if ctrl2.GetProcessId().ok() != Some(target_pid) {
                continue;
            }
            if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                op(&vol)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        AudioAvailability, AudioSnapshot, adjusted_volume, format_process_label,
        format_volume_alert, step_app_volume, volume_percent,
    };

    #[test]
    fn volume_values_are_clamped_and_non_finite_values_are_rejected() {
        assert_eq!(volume_percent(0.0), Some(0));
        assert_eq!(volume_percent(0.755), Some(76));
        assert_eq!(volume_percent(1.5), Some(100));
        assert_eq!(volume_percent(f32::NAN), None);
    }

    #[test]
    fn user_volume_steps_are_bounded_and_reject_invalid_values() {
        assert_eq!(adjusted_volume(0.5, true), Some(0.55));
        assert_eq!(adjusted_volume(0.02, false), Some(0.0));
        assert_eq!(adjusted_volume(0.98, true), Some(1.0));
        assert_eq!(adjusted_volume(f32::INFINITY, true), None);
        assert_eq!(step_app_volume(0.5, true), Some(0.6));
        assert_eq!(step_app_volume(0.04, false), Some(0.0));
        assert_eq!(step_app_volume(0.95, true), Some(1.0));
    }

    #[test]
    fn unavailable_audio_endpoint_has_no_fabricated_volume_or_mute_state() {
        let snapshot = AudioSnapshot::unavailable();
        assert_eq!(snapshot.availability, AudioAvailability::Unavailable);
        assert_eq!(snapshot.volume_percent, None);
        assert_eq!(snapshot.muted, None);
        assert_eq!(snapshot.mic_muted, None);
        assert!(snapshot.sessions.is_empty());
    }

    #[test]
    fn endpoint_snapshot_converts_scalar_volume_and_mute_state() {
        let snapshot = AudioSnapshot::from_endpoint_state(0.5, true, None, 2);
        assert_eq!(snapshot.availability, AudioAvailability::Ready);
        assert_eq!(snapshot.volume_percent, Some(50));
        assert_eq!(snapshot.muted, Some(true));
        assert_eq!(format_volume_alert(&snapshot), "AUDIO MUTED");
        assert_eq!(
            format_process_label(r"C:\Program Files\Spotify\spotify.exe"),
            "Spotify"
        );
        assert_eq!(format_process_label("customapp.exe"), "Customapp");
    }
}

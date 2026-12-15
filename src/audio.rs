use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use windows::Win32::Foundation::BOOL;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::core::{GUID, Result};

const VOLUME_STEP: f32 = 0.05;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AudioAvailability {
    Ready,
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AudioSnapshot {
    pub availability: AudioAvailability,
    pub volume_percent: Option<u8>,
    pub muted: Option<bool>,
}

impl AudioSnapshot {
    pub fn unavailable() -> Self {
        Self {
            availability: AudioAvailability::Unavailable,
            volume_percent: None,
            muted: None,
        }
    }

    fn from_endpoint_state(volume: f32, muted: bool) -> Self {
        Self {
            availability: AudioAvailability::Ready,
            volume_percent: volume_percent(volume),
            muted: Some(muted),
        }
    }
}

#[derive(Clone, Copy)]
pub enum AudioAction {
    Down,
    ToggleMute,
    Up,
}

enum WorkerCommand {
    Refresh,
    Action(AudioAction),
    Shutdown,
}

pub struct AudioClient {
    sender: Sender<WorkerCommand>,
    snapshot: Arc<Mutex<AudioSnapshot>>,
    refresh_queued: Arc<AtomicBool>,
}

impl AudioClient {
    pub fn start_with_notify(notify_hwnd: isize, notify_message: u32) -> (Self, JoinHandle<()>) {
        let (sender, receiver) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(AudioSnapshot::unavailable()));
        let refresh_queued = Arc::new(AtomicBool::new(false));
        let worker_snapshot = Arc::clone(&snapshot);
        let worker_refresh_queued = Arc::clone(&refresh_queued);

        let worker = thread::spawn(move || {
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

            while let Ok(command) = receiver.recv() {
                match command {
                    WorkerCommand::Refresh => {
                        worker_refresh_queued.store(false, Ordering::SeqCst);
                        publish_and_notify(
                            &worker_snapshot,
                            read_snapshot(&enumerator),
                            notify_hwnd,
                            notify_message,
                        );
                    }
                    WorkerCommand::Action(action) => {
                        if let Err(error) = apply_action(&enumerator, action) {
                            eprintln!("Core Audio volume action failed: {error}");
                        }
                        publish_and_notify(
                            &worker_snapshot,
                            read_snapshot(&enumerator),
                            notify_hwnd,
                            notify_message,
                        );
                    }
                    WorkerCommand::Shutdown => break,
                }
            }

            unsafe { CoUninitialize() };
        });

        (
            Self {
                sender,
                snapshot,
                refresh_queued,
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
        let _ =
            crate::modules::publish_if_changed(&self.snapshot, AudioSnapshot::unavailable(), 0, 0);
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

fn read_snapshot(enumerator: &IMMDeviceEnumerator) -> AudioSnapshot {
    match endpoint_volume(enumerator).and_then(|endpoint| unsafe {
        let volume = endpoint.GetMasterVolumeLevelScalar()?;
        let muted = endpoint.GetMute()?.as_bool();
        Ok(AudioSnapshot::from_endpoint_state(volume, muted))
    }) {
        Ok(snapshot) => snapshot,
        Err(_) => AudioSnapshot::unavailable(),
    }
}

fn endpoint_volume(enumerator: &IMMDeviceEnumerator) -> Result<IAudioEndpointVolume> {
    unsafe {
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
        device.Activate(CLSCTX_ALL, None)
    }
}

fn apply_action(enumerator: &IMMDeviceEnumerator, action: AudioAction) -> Result<()> {
    unsafe {
        let endpoint = endpoint_volume(enumerator)?;
        let event_context = GUID::zeroed();
        match action {
            AudioAction::Down | AudioAction::Up => {
                let current = endpoint.GetMasterVolumeLevelScalar()?;
                if let Some(next) = adjusted_volume(current, matches!(action, AudioAction::Up)) {
                    endpoint.SetMasterVolumeLevelScalar(next, &event_context)?;
                }
            }
            AudioAction::ToggleMute => {
                let muted = endpoint.GetMute()?.as_bool();
                endpoint.SetMute(BOOL((!muted) as i32), &event_context)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{AudioAvailability, AudioSnapshot, adjusted_volume, volume_percent};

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
    }

    #[test]
    fn unavailable_audio_endpoint_has_no_fabricated_volume_or_mute_state() {
        let snapshot = AudioSnapshot::unavailable();
        assert_eq!(snapshot.availability, AudioAvailability::Unavailable);
        assert_eq!(snapshot.volume_percent, None);
        assert_eq!(snapshot.muted, None);
    }

    #[test]
    fn endpoint_snapshot_converts_scalar_volume_and_mute_state() {
        let snapshot = AudioSnapshot::from_endpoint_state(0.5, true);
        assert_eq!(snapshot.availability, AudioAvailability::Ready);
        assert_eq!(snapshot.volume_percent, Some(50));
        assert_eq!(snapshot.muted, Some(true));
    }
}

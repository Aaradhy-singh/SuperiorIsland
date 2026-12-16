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

#[derive(Clone, Copy)]
pub enum BrightnessAction {
    Down,
    Up,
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
                while let Ok(command) = receiver.recv() {
                    match command {
                        WorkerCommand::Refresh(monitor) => {
                            worker_refresh_queued.store(false, Ordering::SeqCst);
                            publish_and_notify(
                                &worker_snapshot,
                                read_snapshot(monitor),
                                notify_hwnd,
                                notify_message,
                            );
                        }
                        WorkerCommand::Action(monitor, action) => {
                            if !adjust_brightness(monitor, action) {
                                eprintln!(
                                    "The current monitor rejected the brightness adjustment."
                                );
                            }
                            publish_and_notify(
                                &worker_snapshot,
                                read_snapshot(monitor),
                                notify_hwnd,
                                notify_message,
                            );
                        }
                        WorkerCommand::Shutdown => break,
                    }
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

fn read_snapshot(monitor: isize) -> BrightnessSnapshot {
    let Some(physical_monitors) = physical_monitors(monitor) else {
        return BrightnessSnapshot::default();
    };

    let snapshot = physical_monitors.iter().find_map(|physical| {
        monitor_levels(physical.hPhysicalMonitor).map(|levels| BrightnessSnapshot {
            percent: brightness_percent(levels.current, levels.minimum, levels.maximum),
        })
    });
    unsafe {
        let _ = DestroyPhysicalMonitors(&physical_monitors);
    }
    snapshot.unwrap_or_default()
}

fn adjust_brightness(monitor: isize, action: BrightnessAction) -> bool {
    let Some(physical_monitors) = physical_monitors(monitor) else {
        return false;
    };

    let mut changed = false;
    for physical in &physical_monitors {
        if let Some(levels) = monitor_levels(physical.hPhysicalMonitor) {
            let Some(target) =
                adjusted_level(levels.current, levels.minimum, levels.maximum, action)
            else {
                continue;
            };
            changed = unsafe { SetMonitorBrightness(physical.hPhysicalMonitor, target) != 0 };
            break;
        }
    }
    unsafe {
        let _ = DestroyPhysicalMonitors(&physical_monitors);
    }
    changed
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

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{ERROR_SUCCESS, FILETIME};
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, IF_TYPE_SOFTWARE_LOOPBACK, MIB_IF_TABLE2,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BatteryStatus {
    Percent(u8),
    NoBattery,
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SystemSnapshot {
    pub cpu_percent: Option<u8>,
    pub memory_percent: Option<u8>,
    pub battery: BatteryStatus,
    pub download_bytes_per_second: Option<u64>,
    pub upload_bytes_per_second: Option<u64>,
}

impl Default for SystemSnapshot {
    fn default() -> Self {
        Self {
            cpu_percent: None,
            memory_percent: None,
            battery: BatteryStatus::Unavailable,
            download_bytes_per_second: None,
            upload_bytes_per_second: None,
        }
    }
}

#[derive(Clone, Copy)]
struct CpuTimes {
    idle: u64,
    total: u64,
}

#[derive(Clone, Copy)]
struct NetworkCounters {
    received: u64,
    sent: u64,
}

enum WorkerCommand {
    Refresh,
    Shutdown,
}

pub struct SystemClient {
    sender: Sender<WorkerCommand>,
    snapshot: Arc<Mutex<SystemSnapshot>>,
    refresh_queued: Arc<AtomicBool>,
}

impl SystemClient {
    pub fn start_with_notify(notify_hwnd: isize, notify_message: u32) -> (Self, JoinHandle<()>) {
        let (sender, receiver) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(SystemSnapshot::default()));
        let refresh_queued = Arc::new(AtomicBool::new(false));
        let worker_snapshot = Arc::clone(&snapshot);
        let worker_refresh_queued = Arc::clone(&refresh_queued);

        let worker = crate::modules::spawn_isolated_worker(
            "system",
            "superior-system",
            notify_hwnd,
            notify_message,
            move || {
                let mut previous_cpu = None;
                let mut previous_network = None;
                while let Ok(command) = receiver.recv() {
                    match command {
                        WorkerCommand::Refresh => {
                            worker_refresh_queued.store(false, Ordering::SeqCst);
                            let next = read_snapshot(
                                &mut previous_cpu,
                                &mut previous_network,
                                Instant::now(),
                            );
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

    pub fn snapshot(&self) -> SystemSnapshot {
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
        }
    }

    pub fn shutdown(&self) {
        let _ = self.sender.send(WorkerCommand::Shutdown);
    }
}

fn filetime_value(value: FILETIME) -> u64 {
    (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime)
}

fn cpu_usage(previous: Option<CpuTimes>, current: CpuTimes) -> Option<u8> {
    let previous = previous?;
    let total = current.total.checked_sub(previous.total)?;
    let idle = current.idle.checked_sub(previous.idle)?;
    if total == 0 || idle > total {
        return None;
    }
    Some((((total - idle) as f64 / total as f64) * 100.0).round() as u8)
}

fn bytes_per_second(previous: u64, current: u64, elapsed: Duration) -> Option<u64> {
    let delta = current.checked_sub(previous)?;
    let elapsed = elapsed.as_secs_f64();
    if elapsed <= 0.0 {
        return None;
    }
    Some((delta as f64 / elapsed).round().min(u64::MAX as f64) as u64)
}

fn network_counters() -> Option<NetworkCounters> {
    let mut table = std::ptr::null_mut::<MIB_IF_TABLE2>();
    if unsafe { GetIfTable2(&mut table) } != ERROR_SUCCESS || table.is_null() {
        return None;
    }
    let rows = unsafe {
        let table_ref = &*table;
        std::slice::from_raw_parts(table_ref.Table.as_ptr(), table_ref.NumEntries as usize)
    };
    let counters = rows
        .iter()
        .filter(|row| row.Type != IF_TYPE_SOFTWARE_LOOPBACK)
        .fold(
            NetworkCounters {
                received: 0,
                sent: 0,
            },
            |totals, row| NetworkCounters {
                received: totals.received.saturating_add(row.InOctets),
                sent: totals.sent.saturating_add(row.OutOctets),
            },
        );
    unsafe { FreeMibTable(table.cast::<c_void>()) };
    Some(counters)
}

fn read_snapshot(
    previous_cpu: &mut Option<CpuTimes>,
    previous_network: &mut Option<(NetworkCounters, Instant)>,
    now: Instant,
) -> SystemSnapshot {
    let mut snapshot = SystemSnapshot::default();

    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_ok() {
        let current = CpuTimes {
            idle: filetime_value(idle),
            total: filetime_value(kernel).saturating_add(filetime_value(user)),
        };
        snapshot.cpu_percent = cpu_usage(*previous_cpu, current);
        *previous_cpu = Some(current);
    }

    let mut memory = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut memory) }.is_ok() {
        snapshot.memory_percent = Some(memory.dwMemoryLoad.min(100) as u8);
    }

    let mut power = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut power) }.is_ok() {
        snapshot.battery = if power.BatteryFlag == 128 {
            BatteryStatus::NoBattery
        } else if power.BatteryLifePercent <= 100 {
            BatteryStatus::Percent(power.BatteryLifePercent)
        } else {
            BatteryStatus::Unavailable
        };
    }

    if let Some(current) = network_counters() {
        if let Some((previous, sampled_at)) = *previous_network {
            snapshot.download_bytes_per_second = bytes_per_second(
                previous.received,
                current.received,
                now.saturating_duration_since(sampled_at),
            );
            snapshot.upload_bytes_per_second = bytes_per_second(
                previous.sent,
                current.sent,
                now.saturating_duration_since(sampled_at),
            );
        }
        *previous_network = Some((current, now));
    }

    snapshot
}

#[cfg(test)]
mod tests {
    use super::{BatteryStatus, CpuTimes, SystemSnapshot, bytes_per_second, cpu_usage};
    use std::time::Duration;

    #[test]
    fn cpu_usage_uses_busy_time_and_handles_missing_or_invalid_samples() {
        let previous = CpuTimes {
            idle: 20,
            total: 100,
        };
        assert_eq!(
            cpu_usage(
                Some(previous),
                CpuTimes {
                    idle: 40,
                    total: 200,
                }
            ),
            Some(80)
        );
        assert_eq!(cpu_usage(None, previous), None);
        assert_eq!(cpu_usage(Some(previous), previous), None);
        assert_eq!(
            cpu_usage(
                Some(CpuTimes {
                    idle: 50,
                    total: 100
                }),
                CpuTimes {
                    idle: 60,
                    total: 105
                }
            ),
            None
        );
    }

    #[test]
    fn unavailable_system_values_are_not_fabricated() {
        let snapshot = SystemSnapshot::default();
        assert_eq!(snapshot.cpu_percent, None);
        assert_eq!(snapshot.memory_percent, None);
        assert_eq!(snapshot.battery, BatteryStatus::Unavailable);
        assert_eq!(snapshot.download_bytes_per_second, None);
        assert_eq!(snapshot.upload_bytes_per_second, None);
    }

    #[test]
    fn network_rates_use_counter_deltas_and_reject_resets() {
        assert_eq!(
            bytes_per_second(100, 2100, Duration::from_secs(2)),
            Some(1000)
        );
        assert_eq!(bytes_per_second(100, 100, Duration::from_secs(1)), Some(0));
        assert_eq!(bytes_per_second(2100, 100, Duration::from_secs(1)), None);
        assert_eq!(bytes_per_second(100, 200, Duration::ZERO), None);
    }
}

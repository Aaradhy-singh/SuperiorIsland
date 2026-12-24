use superior_core::models::{BatteryStatus, SystemSnapshot};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CpuTimes {
    pub idle: u64,
    pub total: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NetTotals {
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

pub fn parse_proc_stat_line(content: &str) -> Option<CpuTimes> {
    let line = content.lines().find(|l| l.starts_with("cpu "))?;
    let mut nums = line
        .split_whitespace()
        .skip(1)
        .filter_map(|t| t.parse::<u64>().ok());
    let user = nums.next()?;
    let nice = nums.next()?;
    let system = nums.next()?;
    let idle = nums.next()?;
    let iowait = nums.next().unwrap_or(0);
    let irq = nums.next().unwrap_or(0);
    let softirq = nums.next().unwrap_or(0);
    let steal = nums.next().unwrap_or(0);
    let idle_all = idle.saturating_add(iowait);
    let total = user
        .saturating_add(nice)
        .saturating_add(system)
        .saturating_add(idle_all)
        .saturating_add(irq)
        .saturating_add(softirq)
        .saturating_add(steal);
    if total == 0 {
        None
    } else {
        Some(CpuTimes {
            idle: idle_all,
            total,
        })
    }
}

pub fn cpu_usage_from_deltas(prev: CpuTimes, cur: CpuTimes) -> Option<u8> {
    if cur.total <= prev.total || cur.idle < prev.idle {
        return None;
    }
    let dt = cur.total - prev.total;
    let di = cur.idle - prev.idle;
    let busy = dt.saturating_sub(di);
    Some(((busy.saturating_mul(100) + dt / 2) / dt).min(100) as u8)
}

pub fn parse_proc_meminfo(content: &str) -> Option<u8> {
    let mut total_kib = None;
    let mut avail_kib = None;
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kib = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok());
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kib = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok());
        }
    }
    let total = total_kib.filter(|v| *v > 0)?;
    let avail = avail_kib?;
    let used = total.saturating_sub(avail.min(total));
    Some(((used.saturating_mul(100) + total / 2) / total).min(100) as u8)
}

pub fn parse_proc_net_dev(content: &str) -> Option<NetTotals> {
    let mut rx_sum = 0u64;
    let mut tx_sum = 0u64;
    let mut any_iface = false;
    for line in content.lines().skip(2) {
        let Some((iface, rest)) = line.split_once(':') else {
            continue;
        };
        if iface.trim() == "lo" {
            continue;
        }
        let cols: Vec<u64> = rest
            .split_whitespace()
            .filter_map(|t| t.parse::<u64>().ok())
            .collect();
        if cols.len() >= 9 {
            rx_sum = rx_sum.saturating_add(cols[0]);
            tx_sum = tx_sum.saturating_add(cols[8]);
            any_iface = true;
        }
    }
    any_iface.then_some(NetTotals {
        rx_bytes: rx_sum,
        tx_bytes: tx_sum,
    })
}

pub fn compute_net_rates(
    prev: NetTotals,
    cur: NetTotals,
    elapsed_ms: u64,
) -> (Option<u64>, Option<u64>) {
    if elapsed_ms == 0 || cur.rx_bytes < prev.rx_bytes || cur.tx_bytes < prev.tx_bytes {
        return (None, None);
    }
    let drx = cur.rx_bytes - prev.rx_bytes;
    let dtx = cur.tx_bytes - prev.tx_bytes;
    (
        Some((drx.saturating_mul(1000)) / elapsed_ms),
        Some((dtx.saturating_mul(1000)) / elapsed_ms),
    )
}

pub fn parse_drm_gpu_busy(raw: &str) -> Option<u8> {
    raw.trim().parse::<u16>().ok().map(|v| v.min(100) as u8)
}

pub fn resolve_battery_status(bat_caps: &[u8], has_ac_online: bool) -> BatteryStatus {
    if let Some(&first) = bat_caps.first() {
        BatteryStatus::Percent(first.min(100))
    } else if has_ac_online {
        BatteryStatus::NoBattery
    } else {
        BatteryStatus::Unavailable
    }
}

#[cfg(target_os = "linux")]
pub struct LinuxSystemSampler {
    prev_cpu: Option<CpuTimes>,
    prev_net: Option<(NetTotals, std::time::Instant)>,
}

#[cfg(target_os = "linux")]
impl Default for LinuxSystemSampler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(target_os = "linux")]
impl LinuxSystemSampler {
    pub fn new() -> Self {
        Self {
            prev_cpu: None,
            prev_net: None,
        }
    }

    pub fn sample(&mut self) -> SystemSnapshot {
        let cpu_percent = std::fs::read_to_string("/proc/stat")
            .ok()
            .and_then(|raw| parse_proc_stat_line(&raw))
            .and_then(|cur| {
                let res = self
                    .prev_cpu
                    .and_then(|prev| cpu_usage_from_deltas(prev, cur));
                self.prev_cpu = Some(cur);
                res
            });

        let memory_percent = std::fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|raw| parse_proc_meminfo(&raw));

        let disk_used_percent = sample_root_disk_percent();
        let gpu_percent = sample_gpu_percent();
        let battery = sample_sys_battery();

        let (download_bytes_per_second, upload_bytes_per_second) =
            std::fs::read_to_string("/proc/net/dev")
                .ok()
                .and_then(|raw| parse_proc_net_dev(&raw))
                .map(|cur| {
                    let now = std::time::Instant::now();
                    let rates = self
                        .prev_net
                        .map(|(prev, ts)| {
                            let ms = now.saturating_duration_since(ts).as_millis() as u64;
                            compute_net_rates(prev, cur, ms)
                        })
                        .unwrap_or((None, None));
                    self.prev_net = Some((cur, now));
                    rates
                })
                .unwrap_or((None, None));

        SystemSnapshot {
            cpu_percent,
            memory_percent,
            disk_used_percent,
            gpu_percent,
            battery,
            download_bytes_per_second,
            upload_bytes_per_second,
        }
    }
}

#[cfg(target_os = "linux")]
fn sample_root_disk_percent() -> Option<u8> {
    use std::ffi::CString;
    let c_path = CString::new("/").ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 || stat.f_blocks == 0 {
        return None;
    }
    let total = stat.f_blocks as u64;
    let avail = (stat.f_bavail as u64).min(total);
    let used = total.saturating_sub(avail);
    Some(((used.saturating_mul(100) + total / 2) / total).min(100) as u8)
}

#[cfg(target_os = "linux")]
fn sample_gpu_percent() -> Option<u8> {
    let entries = std::fs::read_dir("/sys/class/drm").ok()?;
    for entry in entries.flatten() {
        let path = entry.path().join("device").join("gpu_busy_percent");
        if let Ok(raw) = std::fs::read_to_string(&path)
            && let Some(pct) = parse_drm_gpu_busy(&raw)
        {
            return Some(pct);
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn sample_sys_battery() -> BatteryStatus {
    let mut caps = Vec::new();
    let mut has_ac = false;
    if let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") {
        for entry in entries.flatten() {
            let p = entry.path();
            let kind = std::fs::read_to_string(p.join("type"))
                .unwrap_or_default()
                .trim()
                .to_owned();
            if kind == "Battery"
                && let Ok(cap_raw) = std::fs::read_to_string(p.join("capacity"))
                && let Ok(pct) = cap_raw.trim().parse::<u8>()
            {
                caps.push(pct);
            } else if kind == "Mains"
                && std::fs::read_to_string(p.join("online"))
                    .unwrap_or_default()
                    .trim()
                    == "1"
            {
                has_ac = true;
            }
        }
    }
    resolve_battery_status(&caps, has_ac)
}

#[cfg(not(target_os = "linux"))]
#[derive(Default)]
pub struct LinuxSystemSampler;

#[cfg(not(target_os = "linux"))]
impl LinuxSystemSampler {
    pub fn new() -> Self {
        Self
    }

    pub fn sample(&mut self) -> SystemSnapshot {
        SystemSnapshot::default()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        compute_net_rates, cpu_usage_from_deltas, parse_drm_gpu_busy, parse_proc_meminfo,
        parse_proc_net_dev, parse_proc_stat_line, resolve_battery_status,
    };
    use superior_core::models::BatteryStatus;

    #[test]
    fn proc_stat_meminfo_and_net_dev_parse_accurately() {
        let stat1 = "cpu  1000 100 300 8600 0 0 0 0 0 0\n";
        let stat2 = "cpu  1200 100 350 8850 0 0 0 0 0 0\n";
        let t1 = parse_proc_stat_line(stat1).unwrap();
        let t2 = parse_proc_stat_line(stat2).unwrap();
        assert_eq!(cpu_usage_from_deltas(t1, t2), Some(50));

        let mem = "MemTotal:       16000000 kB\nMemFree:         2000000 kB\nMemAvailable:    4000000 kB\n";
        assert_eq!(parse_proc_meminfo(mem), Some(75));

        let net1 = "Inter-|   Receive\n face |bytes packets\n    lo: 999 10 0 0 0 0 0 0 999 10\n  wlan0: 100000 500 0 0 0 0 0 0 50000 300\n";
        let net2 = "Inter-|   Receive\n face |bytes packets\n    lo: 1999 20 0 0 0 0 0 0 1999 20\n  wlan0: 150000 700 0 0 0 0 0 0 75000 400\n";
        let n1 = parse_proc_net_dev(net1).unwrap();
        let n2 = parse_proc_net_dev(net2).unwrap();
        assert_eq!(
            compute_net_rates(n1, n2, 1000),
            (Some(50_000), Some(25_000))
        );
        assert_eq!(parse_drm_gpu_busy(" 42 \n"), Some(42));
        assert_eq!(
            resolve_battery_status(&[84], true),
            BatteryStatus::Percent(84)
        );
        assert_eq!(resolve_battery_status(&[], true), BatteryStatus::NoBattery);
    }
}

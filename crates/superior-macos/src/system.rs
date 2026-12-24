use superior_core::models::{BatteryStatus, SystemSnapshot};

pub fn parse_pmset_battery(raw: &str) -> BatteryStatus {
    let mut saw_ac = false;
    for line in raw.lines() {
        if line.contains("AC Power") {
            saw_ac = true;
        }
        if line.contains("InternalBattery") {
            for tok in line.split(['\t', ';', ' ']) {
                if let Some(num) = tok.trim().strip_suffix('%')
                    && let Ok(pct) = num.parse::<u8>()
                {
                    return BatteryStatus::Percent(pct.min(100));
                }
            }
        }
    }
    if saw_ac {
        BatteryStatus::NoBattery
    } else {
        BatteryStatus::Unavailable
    }
}

pub fn parse_vm_stat_memory_percent(raw: &str, total_bytes: u64) -> Option<u8> {
    if total_bytes == 0 {
        return None;
    }
    let page_size: u64 = raw
        .lines()
        .next()
        .and_then(|l| l.split("page size of ").nth(1))
        .and_then(|s| s.split_whitespace().next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(16384);

    let mut active = 0u64;
    let mut wired = 0u64;
    let mut compressed = 0u64;
    for line in raw.lines() {
        if let Some((k, v)) = line.split_once(':') {
            let pages: u64 = v.trim().trim_end_matches('.').parse().unwrap_or(0);
            match k.trim() {
                "Pages active" => active = pages,
                "Pages wired down" => wired = pages,
                "Pages occupied by compressor" => compressed = pages,
                _ => {}
            }
        }
    }
    let used_bytes = (active + wired + compressed).saturating_mul(page_size);
    if used_bytes == 0 {
        return None;
    }
    Some(((used_bytes.saturating_mul(100) / total_bytes).min(100)) as u8)
}

pub fn parse_top_cpu_percent(raw: &str) -> Option<u8> {
    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("CPU usage:") {
            let mut user = 0.0f32;
            let mut sys = 0.0f32;
            for part in rest.split(',') {
                let t = part.trim();
                if let Some(num) = t.strip_suffix("% user") {
                    user = num.trim().parse().unwrap_or(0.0);
                } else if let Some(num) = t.strip_suffix("% sys") {
                    sys = num.trim().parse().unwrap_or(0.0);
                }
            }
            return Some((user + sys).round().clamp(0.0, 100.0) as u8);
        }
    }
    None
}

pub fn parse_netstat_ib_totals(raw: &str) -> Option<(u64, u64)> {
    let mut rx = 0u64;
    let mut tx = 0u64;
    let mut any = false;
    for line in raw.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        let n = cols.len();
        if n >= 10
            && !cols[0].starts_with("lo")
            && cols[2].contains("Link#")
            && let (Ok(ib), Ok(ob)) = (cols[n - 5].parse::<u64>(), cols[n - 2].parse::<u64>())
        {
            rx = rx.saturating_add(ib);
            tx = tx.saturating_add(ob);
            any = true;
        }
    }
    any.then_some((rx, tx))
}

#[cfg(target_os = "macos")]
#[derive(Default)]
pub struct MacSystemSampler {
    prev_net: Option<((u64, u64), std::time::Instant)>,
}

#[cfg(target_os = "macos")]
impl MacSystemSampler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sample(&mut self) -> SystemSnapshot {
        let battery = std::process::Command::new("pmset")
            .args(["-g", "batt"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| parse_pmset_battery(&String::from_utf8_lossy(&o.stdout)))
            .unwrap_or(BatteryStatus::Unavailable);

        let cpu_percent = std::process::Command::new("top")
            .args(["-l", "1", "-n", "0"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| parse_top_cpu_percent(&String::from_utf8_lossy(&o.stdout)));

        let total_mem = std::process::Command::new("sysctl")
            .args(["-n", "hw.memsize"])
            .output()
            .ok()
            .and_then(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .trim()
                    .parse::<u64>()
                    .ok()
            })
            .unwrap_or(0);
        let memory_percent = std::process::Command::new("vm_stat")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| {
                parse_vm_stat_memory_percent(&String::from_utf8_lossy(&o.stdout), total_mem)
            });

        let disk_used_percent = sample_macos_disk_percent();
        let (download_bytes_per_second, upload_bytes_per_second) = sample_net(&mut self.prev_net);

        SystemSnapshot {
            cpu_percent,
            memory_percent,
            disk_used_percent,
            gpu_percent: None,
            battery,
            download_bytes_per_second,
            upload_bytes_per_second,
        }
    }
}

#[cfg(target_os = "macos")]
fn sample_macos_disk_percent() -> Option<u8> {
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

#[cfg(target_os = "macos")]
fn sample_net(prev: &mut Option<((u64, u64), std::time::Instant)>) -> (Option<u64>, Option<u64>) {
    let Ok(out) = std::process::Command::new("netstat")
        .args(["-ibn"])
        .output()
    else {
        return (None, None);
    };
    if !out.status.success() {
        return (None, None);
    }
    let Some(cur) = parse_netstat_ib_totals(&String::from_utf8_lossy(&out.stdout)) else {
        return (None, None);
    };
    let now = std::time::Instant::now();
    let res = prev
        .and_then(|(old, ts)| {
            let ms = now.saturating_duration_since(ts).as_millis() as u64;
            if ms == 0 || cur.0 < old.0 || cur.1 < old.1 {
                None
            } else {
                Some((
                    Some((cur.0 - old.0).saturating_mul(1000) / ms),
                    Some((cur.1 - old.1).saturating_mul(1000) / ms),
                ))
            }
        })
        .unwrap_or((None, None));
    *prev = Some((cur, now));
    res
}

#[cfg(not(target_os = "macos"))]
#[derive(Default)]
pub struct MacSystemSampler;

#[cfg(not(target_os = "macos"))]
impl MacSystemSampler {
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
        parse_netstat_ib_totals, parse_pmset_battery, parse_top_cpu_percent,
        parse_vm_stat_memory_percent,
    };
    use superior_core::models::BatteryStatus;

    #[test]
    fn macos_telemetry_parsers_handle_pmset_top_vmstat_and_netstat() {
        let pm = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=123)\t88%; discharging; 5:12 remaining\n";
        assert_eq!(parse_pmset_battery(pm), BatteryStatus::Percent(88));
        assert_eq!(
            parse_pmset_battery("Now drawing from 'AC Power'\n"),
            BatteryStatus::NoBattery
        );

        let top =
            "Processes: 412 total, 3 running\nCPU usage: 12.40% user, 6.20% sys, 81.40% idle\n";
        assert_eq!(parse_top_cpu_percent(top), Some(19));

        let vm = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\nPages active:                             100000.\nPages wired down:                          50000.\nPages occupied by compressor:              50000.\n";
        assert_eq!(
            parse_vm_stat_memory_percent(vm, 8 * 1024 * 1024 * 1024),
            Some(38)
        );

        let net = "\
Name  Mtu   Network       Address            Ipkts Ierrs     Ibytes    Opkts Oerrs     Obytes  Coll
lo0   16384 <Link#1>                        1000     0     500000     1000     0     500000     0
utun0 1380  <Link#15>                       100      0      50000       50     0      10000     0
en0   1500  <Link#11>   ab:cd:ef:01:23:45   5000     0    2500000     2500     0     900000     0
";
        assert_eq!(parse_netstat_ib_totals(net), Some((2_550_000, 910_000)));
    }
}

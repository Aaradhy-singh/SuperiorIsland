use std::collections::HashSet;

#[cfg(windows)]
#[repr(C)]
struct WinSystemTime {
    w_year: u16,
    w_month: u16,
    w_day_of_week: u16,
    w_day: u16,
    w_hour: u16,
    w_minute: u16,
    w_second: u16,
    w_milliseconds: u16,
}

#[cfg(windows)]
unsafe extern "system" {
    fn GetLocalTime(lp_system_time: *mut WinSystemTime);
}

#[cfg(windows)]
fn platform_local_now() -> (LocalDateTime, u16) {
    let mut st = WinSystemTime {
        w_year: 0,
        w_month: 0,
        w_day_of_week: 0,
        w_day: 0,
        w_hour: 0,
        w_minute: 0,
        w_second: 0,
        w_milliseconds: 0,
    };
    unsafe {
        GetLocalTime(&mut st);
    }
    (
        LocalDateTime {
            year: st.w_year as i32,
            month: st.w_month as u8,
            day: st.w_day as u8,
            weekday_sun0: (st.w_day_of_week % 7) as u8,
            hour: st.w_hour as u8,
            minute: st.w_minute as u8,
            second: st.w_second as u8,
        },
        st.w_milliseconds,
    )
}

#[cfg(unix)]
fn platform_local_now() -> (LocalDateTime, u16) {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs() as libc::time_t;
    let millis = now.subsec_millis().min(999) as u16;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe {
        libc::localtime_r(&secs, &mut tm);
    }
    (
        LocalDateTime {
            year: tm.tm_year + 1900,
            month: (tm.tm_mon + 1).clamp(1, 12) as u8,
            day: tm.tm_mday.clamp(1, 31) as u8,
            weekday_sun0: tm.tm_wday.rem_euclid(7) as u8,
            hour: tm.tm_hour.clamp(0, 23) as u8,
            minute: tm.tm_min.clamp(0, 59) as u8,
            second: tm.tm_sec.clamp(0, 59) as u8,
        },
        millis,
    )
}

#[cfg(all(not(windows), not(unix)))]
fn platform_local_now() -> (LocalDateTime, u16) {
    (
        LocalDateTime {
            year: 1970,
            month: 1,
            day: 1,
            weekday_sun0: 4,
            hour: 0,
            minute: 0,
            second: 0,
        },
        0,
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LocalDateTime {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub weekday_sun0: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CalendarCell {
    pub day: u8,
    pub in_month: bool,
    pub is_today: bool,
    pub has_task: bool,
}

/// Reads the current local wall-clock date and time from the host OS.
pub fn current_local_datetime() -> LocalDateTime {
    platform_local_now().0
}

/// Returns milliseconds remaining until the next local minute boundary (`second == 0`).
/// Uses only local wall-clock seconds/milliseconds, so DST hour jumps do not affect minute rollover.
pub fn ms_until_next_minute(second: u8, millis: u16) -> u32 {
    let sec = second.min(59) as u32;
    let ms = millis.min(999) as u32;
    60_000u32.saturating_sub(sec * 1000 + ms)
}

/// Reads host local wall-clock seconds and returns milliseconds until the next minute boundary.
pub fn ms_until_next_minute_now() -> u32 {
    let (dt, millis) = platform_local_now();
    ms_until_next_minute(dt.second, millis)
}

pub fn format_clock(dt: LocalDateTime, use_24h: bool, show_seconds: bool) -> String {
    if use_24h {
        if show_seconds {
            format!("{:02}:{:02}:{:02}", dt.hour, dt.minute, dt.second)
        } else {
            format!("{:02}:{:02}", dt.hour, dt.minute)
        }
    } else {
        let suffix = if dt.hour >= 12 { "PM" } else { "AM" };
        let hour12 = match dt.hour % 12 {
            0 => 12,
            h => h,
        };
        if show_seconds {
            format!("{hour12}:{:02}:{:02} {suffix}", dt.minute, dt.second)
        } else {
            format!("{hour12}:{:02} {suffix}", dt.minute)
        }
    }
}

pub fn format_short_date(dt: LocalDateTime) -> String {
    format!(
        "{} {} {}",
        weekday_short_name(dt.weekday_sun0),
        month_short_name(dt.month),
        dt.day
    )
}

pub fn month_short_name(month: u8) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "---",
    }
}

pub fn month_full_name(month: u8) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "Month",
    }
}

pub fn weekday_short_name(sun0: u8) -> &'static str {
    match sun0 % 7 {
        0 => "Sun",
        1 => "Mon",
        2 => "Tue",
        3 => "Wed",
        4 => "Thu",
        5 => "Fri",
        _ => "Sat",
    }
}

pub fn weekday_headers(monday_first: bool) -> [&'static str; 7] {
    if monday_first {
        ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
    } else {
        ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"]
    }
}

pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

pub fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Returns `0 = Sunday .. 6 = Saturday` using Tomohiko Sakamoto's formula.
pub fn weekday_of(year: i32, month: u8, day: u8) -> u8 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let m = month.clamp(1, 12) as i32;
    let d = day as i32;
    let y = if m < 3 { year - 1 } else { year };
    ((y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + d).rem_euclid(7)) as u8
}

/// Builds a 42-cell (6x7) month grid with today and scheduled task highlights.
pub fn month_grid(
    year: i32,
    month: u8,
    today: (i32, u8, u8),
    monday_first: bool,
    task_days: &HashSet<u8>,
) -> Vec<CalendarCell> {
    let month = month.clamp(1, 12);
    let first_sun0 = weekday_of(year, month, 1);
    let leading = if monday_first {
        (first_sun0 + 6) % 7
    } else {
        first_sun0
    } as usize;

    let (prev_year, prev_month) = if month == 1 {
        (year - 1, 12)
    } else {
        (year, month - 1)
    };
    let prev_days = days_in_month(prev_year, prev_month);
    let cur_days = days_in_month(year, month);

    let mut cells = Vec::with_capacity(42);
    for i in 0..42 {
        if i < leading {
            let day = prev_days - (leading - 1 - i) as u8;
            cells.push(CalendarCell {
                day,
                in_month: false,
                is_today: false,
                has_task: false,
            });
        } else if i < leading + cur_days as usize {
            let day = (i - leading + 1) as u8;
            cells.push(CalendarCell {
                day,
                in_month: true,
                is_today: today == (year, month, day),
                has_task: task_days.contains(&day),
            });
        } else {
            let day = (i - leading - cur_days as usize + 1) as u8;
            cells.push(CalendarCell {
                day,
                in_month: false,
                is_today: false,
                has_task: false,
            });
        }
    }
    cells
}

/// Extracts days (`1..=31`) in `(year, month)` that have open `- [ ] @YYYY-MM-DDTHH:MMZ | ...` tasks.
#[cfg(test)]
pub fn open_task_days_in_month(tasks_text: &str, year: i32, month: u8) -> HashSet<u8> {
    let mut days = HashSet::new();
    let prefix = format!("{year:04}-{month:02}-");
    for line in tasks_text.lines() {
        let Some(rest) = line.strip_prefix("- [ ] @") else {
            continue;
        };
        let Some((ts, _)) = rest.split_once(" | ") else {
            continue;
        };
        if let Some(after_month) = ts.strip_prefix(&prefix)
            && after_month.len() >= 2
            && let Ok(day) = after_month[..2].parse::<u8>()
            && (1..=31).contains(&day)
        {
            days.insert(day);
        }
    }
    days
}

#[cfg(test)]
pub fn open_and_done_task_counts(tasks_text: &str) -> (usize, usize) {
    let mut open = 0usize;
    let mut done = 0usize;
    for line in tasks_text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("- [ ] ") {
            open += 1;
        } else if trimmed.starts_with("- [x] ") || trimmed.starts_with("- [X] ") {
            done += 1;
        }
    }
    (open, done)
}

#[cfg(test)]
mod tests {
    use super::{
        LocalDateTime, days_in_month, format_clock, month_grid, ms_until_next_minute,
        open_and_done_task_counts, open_task_days_in_month, weekday_of,
    };

    #[test]
    fn calendar_dates_and_leap_years_match_real_calendar() {
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2025, 2), 28);
        assert_eq!(weekday_of(2026, 12, 16), 3); // Wednesday
        assert_eq!(weekday_of(2026, 12, 1), 2); // Tuesday
    }

    #[test]
    fn month_grid_aligns_leading_days_and_highlights_tasks() {
        let tasks = "- [ ] @2026-12-17T09:30Z | Ship preview\n- [x] @2026-12-10T08:00Z | Done\n- [ ] Call Sam\n";
        let days = open_task_days_in_month(tasks, 2026, 12);
        assert!(days.contains(&17));
        assert!(!days.contains(&10));
        assert_eq!(open_and_done_task_counts(tasks), (2, 1));

        let grid_sun = month_grid(2026, 12, (2026, 12, 16), false, &days);
        assert_eq!(grid_sun.len(), 42);
        // Dec 1, 2026 is Tuesday -> index 2 when Sunday-first
        assert!(grid_sun[2].in_month && grid_sun[2].day == 1);
        assert!(grid_sun[17].is_today); // 2 + 15 = 17 -> Dec 16
        assert!(grid_sun[18].has_task); // Dec 17
    }

    #[test]
    fn clock_formatting_supports_12h_24h_and_seconds() {
        let dt = LocalDateTime {
            year: 2026,
            month: 12,
            day: 16,
            weekday_sun0: 3,
            hour: 0,
            minute: 5,
            second: 9,
        };
        assert_eq!(format_clock(dt, false, false), "12:05 AM");
        assert_eq!(format_clock(dt, true, false), "00:05");
        assert_eq!(format_clock(dt, true, true), "00:05:09");
    }

    #[test]
    fn ms_until_next_minute_handles_boundaries_and_dst_irrelevant_hours() {
        assert_eq!(ms_until_next_minute(0, 0), 60_000);
        assert_eq!(ms_until_next_minute(0, 500), 59_500);
        assert_eq!(ms_until_next_minute(59, 0), 1_000);
        assert_eq!(ms_until_next_minute(59, 999), 1);
        assert_eq!(ms_until_next_minute(60, 0), 1_000);
        assert_eq!(ms_until_next_minute(30, 250), 29_750);

        // Simulated DST spring-forward (01:59 -> 03:00) and fall-back (01:59 -> 01:00)
        // wall clocks have identical second/millisecond minute rollover delays.
        let pre_spring = LocalDateTime {
            year: 2026,
            month: 3,
            day: 8,
            weekday_sun0: 0,
            hour: 1,
            minute: 59,
            second: 59,
        };
        let pre_fallback = LocalDateTime {
            year: 2026,
            month: 11,
            day: 1,
            weekday_sun0: 0,
            hour: 1,
            minute: 59,
            second: 0,
        };
        assert_eq!(ms_until_next_minute(pre_spring.second, 0), 1_000);
        assert_eq!(ms_until_next_minute(pre_fallback.second, 0), 60_000);
    }
}

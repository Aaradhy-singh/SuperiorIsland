use crate::calendar::LocalDateTime;
use crate::settings::Settings;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const TASKS_FILE_MAX_BYTES: usize = 8_192;
pub const TASKS_FILE_MAX_UTF16: usize = 4_096;
const MAX_TASK_TITLE_CHARS: usize = 120;
const MIN_CHECK_INTERVAL_SECONDS: u64 = 60;
const LATE_REMINDER_GRACE_SECONDS: i64 = 3600;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TaskEntry {
    pub key: String,
    pub title: String,
    pub due_epoch_seconds: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TaskRow {
    pub line_index: usize,
    pub completed: bool,
    pub title: String,
    pub due_epoch_seconds: Option<i64>,
    pub due_label: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DueTaskAlert {
    pub key: String,
    pub title: String,
    pub due_epoch_seconds: i64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TaskCounts {
    pub open: usize,
    pub done: usize,
    pub overdue: usize,
    pub upcoming: usize,
}

pub fn tasks_file_path() -> PathBuf {
    Settings::dir().join("tasks.txt")
}

pub fn within_tasks_limits(text: &str) -> bool {
    text.len() <= TASKS_FILE_MAX_BYTES && text.encode_utf16().count() <= TASKS_FILE_MAX_UTF16
}

pub fn load_tasks_text_from(path: &Path) -> (String, bool) {
    match fs::read(path) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => (text, false),
            Err(_) => (String::new(), true),
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (String::new(), false),
        Err(_) => (String::new(), true),
    }
}

pub fn save_tasks_text_to(path: &Path, text: &str) -> Result<(), String> {
    if !within_tasks_limits(text) {
        return Err("Tasks file exceeds 4096 UTF-16 units / 8 KiB limit.".to_owned());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(path, text.as_bytes()).map_err(|e| e.to_string())
}

pub fn load_tasks_text() -> (String, bool) {
    load_tasks_text_from(&tasks_file_path())
}

pub fn save_tasks_text(text: &str) -> Result<(), String> {
    save_tasks_text_to(&tasks_file_path(), text)
}

pub fn parse_tasks(text: &str) -> Vec<TaskEntry> {
    let mut entries = Vec::new();
    for line in text.lines() {
        let Some(body) = line.trim_start().strip_prefix("- [ ]") else {
            continue;
        };
        if let Some((timestamp, title, epoch)) = parse_due_spec(body) {
            entries.push(TaskEntry {
                key: format!("{timestamp}|{title}"),
                title,
                due_epoch_seconds: epoch,
            });
        }
    }
    entries.sort_by_key(|entry| entry.due_epoch_seconds);
    entries
}

pub fn parse_checklist_rows(text: &str) -> Vec<TaskRow> {
    let mut rows = Vec::new();
    for (line_index, raw) in text.lines().enumerate() {
        let trimmed = raw.trim_start();
        let (completed, rest) = if let Some(r) = trimmed.strip_prefix("- [ ]") {
            (false, r)
        } else if let Some(r) = trimmed
            .strip_prefix("- [x]")
            .or_else(|| trimmed.strip_prefix("- [X]"))
        {
            (true, r)
        } else {
            continue;
        };
        if let Some((ts, title, epoch)) = parse_due_spec(rest) {
            rows.push(TaskRow {
                line_index,
                completed,
                title,
                due_epoch_seconds: Some(epoch),
                due_label: Some(ts),
            });
        } else {
            let clean = rest.trim().trim_start_matches('|').trim().to_owned();
            if !clean.is_empty() {
                rows.push(TaskRow {
                    line_index,
                    completed,
                    title: clean,
                    due_epoch_seconds: None,
                    due_label: None,
                });
            }
        }
    }
    rows
}

pub fn format_utc_minute(epoch_seconds: u64) -> String {
    let days = (epoch_seconds / 86_400) as i64;
    let rem = epoch_seconds % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}Z")
}

pub fn utc_date_for_epoch(epoch_seconds: i64) -> Option<(i32, u8, u8)> {
    if epoch_seconds < 0 {
        return None;
    }
    let days = epoch_seconds.div_euclid(86_400);
    Some(civil_from_days(days))
}

pub fn format_due_compact(due_epoch: i64, now_epoch: i64) -> String {
    let diff = due_epoch - now_epoch;
    if diff < -60 {
        let mins = (-diff) / 60;
        if mins < 60 {
            format!("LATE {mins}m")
        } else if mins < 1440 {
            format!("LATE {}h", mins / 60)
        } else {
            format!("LATE {}d", mins / 1440)
        }
    } else if diff <= 60 {
        "DUE NOW".to_owned()
    } else if diff < 3600 {
        format!("IN {}m", diff / 60)
    } else if diff < 86_400 {
        format!("IN {}h", diff / 3600)
    } else {
        format!("IN {}d", diff / 86_400)
    }
}

pub fn format_checklist_entry(title: &str, due_epoch_seconds: Option<u64>) -> Option<String> {
    let clean = title
        .replace(['\r', '\n'], " ")
        .trim()
        .chars()
        .take(MAX_TASK_TITLE_CHARS)
        .collect::<String>();
    if clean.is_empty() {
        return None;
    }
    match due_epoch_seconds {
        Some(epoch) => Some(format!("- [ ] @{} | {clean}", format_utc_minute(epoch))),
        None => Some(format!("- [ ] {clean}")),
    }
}

pub fn add_task_line(
    existing: &str,
    title: &str,
    due_epoch_seconds: Option<u64>,
) -> Result<String, &'static str> {
    let line = format_checklist_entry(title, due_epoch_seconds)
        .ok_or("Enter a task title (max 120 chars).")?;
    let mut updated = existing.trim_end_matches(['\r', '\n']).to_owned();
    let sep = if existing.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    if !updated.is_empty() {
        updated.push_str(sep);
    }
    updated.push_str(&line);
    if within_tasks_limits(&updated) {
        Ok(updated)
    } else {
        Err("Tasks file would exceed 4096 UTF-16 units / 8 KiB cap.")
    }
}

pub fn toggle_checklist_line(text: &str, target_line_index: usize) -> Option<String> {
    let sep = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut changed = false;
    let lines: Vec<String> = text
        .lines()
        .enumerate()
        .map(|(idx, line)| {
            if idx != target_line_index {
                return line.to_owned();
            }
            if let Some(pos) = line.find("- [ ]") {
                changed = true;
                format!("{}- [x]{}", &line[..pos], &line[pos + 5..])
            } else if let Some(pos) = line.find("- [x]").or_else(|| line.find("- [X]")) {
                changed = true;
                format!("{}- [ ]{}", &line[..pos], &line[pos + 5..])
            } else {
                line.to_owned()
            }
        })
        .collect();
    changed.then(|| lines.join(sep))
}

pub fn update_task_line(
    text: &str,
    target_line_index: usize,
    new_title: &str,
    new_due_epoch: Option<u64>,
) -> Result<String, &'static str> {
    let line =
        format_checklist_entry(new_title, new_due_epoch).ok_or("Task title cannot be empty.")?;
    let sep = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut replaced = false;
    let lines: Vec<String> = text
        .lines()
        .enumerate()
        .map(|(idx, old)| {
            if idx == target_line_index {
                replaced = true;
                let trimmed = old.trim_start();
                let is_done = trimmed.starts_with("- [x]") || trimmed.starts_with("- [X]");
                if is_done {
                    line.replacen("- [ ]", "- [x]", 1)
                } else {
                    line.clone()
                }
            } else {
                old.to_owned()
            }
        })
        .collect();
    if !replaced {
        return Err("Task row not found.");
    }
    let updated = lines.join(sep);
    if within_tasks_limits(&updated) {
        Ok(updated)
    } else {
        Err("Updated task exceeds 8 KiB file limit.")
    }
}

pub fn postpone_task_line(
    text: &str,
    target_line_index: usize,
    now_epoch: u64,
    extra_seconds: u64,
) -> Result<String, &'static str> {
    let rows = parse_checklist_rows(text);
    let row = rows
        .into_iter()
        .find(|r| r.line_index == target_line_index)
        .ok_or("Task row not found.")?;
    let base = row
        .due_epoch_seconds
        .map(|e| e.max(now_epoch as i64) as u64)
        .unwrap_or(now_epoch);
    update_task_line(
        text,
        target_line_index,
        &row.title,
        Some(base.saturating_add(extra_seconds)),
    )
}

pub fn delete_task_line(text: &str, target_line_index: usize) -> Option<String> {
    let sep = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut removed = false;
    let lines: Vec<&str> = text
        .lines()
        .enumerate()
        .filter_map(|(idx, line)| {
            if idx == target_line_index {
                removed = true;
                None
            } else {
                Some(line)
            }
        })
        .collect();
    removed.then(|| lines.join(sep))
}

pub fn task_counts(rows: &[TaskRow], now_epoch: i64) -> TaskCounts {
    let mut out = TaskCounts::default();
    for row in rows {
        if row.completed {
            out.done += 1;
        } else {
            out.open += 1;
            if let Some(due) = row.due_epoch_seconds {
                if due < now_epoch {
                    out.overdue += 1;
                } else {
                    out.upcoming += 1;
                }
            }
        }
    }
    out
}

pub fn sorted_open_then_done_rows(rows: &[TaskRow]) -> Vec<TaskRow> {
    let mut sorted = rows.to_vec();
    sorted.sort_by_key(|row| {
        (
            row.completed,
            row.due_epoch_seconds.unwrap_or(i64::MAX),
            row.line_index,
        )
    });
    sorted
}

pub fn now_unix_epoch_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn local_task_days_in_month(
    rows: &[TaskRow],
    year: i32,
    month: u8,
    local_now: LocalDateTime,
) -> HashSet<u8> {
    let now_epoch = now_unix_epoch_seconds();
    let local_days_now = days_from_civil(local_now.year, local_now.month, local_now.day);
    let local_midnight_approx = local_days_now * 86_400
        + i64::from(local_now.hour) * 3600
        + i64::from(local_now.minute) * 60
        + i64::from(local_now.second);
    let tz_offset_secs = local_midnight_approx - now_epoch;

    let mut days = HashSet::new();
    for row in rows {
        if row.completed {
            continue;
        }
        if let Some(due_utc) = row.due_epoch_seconds {
            let adjusted = due_utc.saturating_add(tz_offset_secs);
            if let Some((y, m, d)) = utc_date_for_epoch(adjusted)
                && y == year
                && m == month
            {
                days.insert(d);
            }
        }
    }
    days
}

#[derive(Default)]
pub struct TaskReminderQueue {
    tasks: Vec<TaskEntry>,
    notified: HashSet<String>,
    last_checked_minute: Option<i64>,
    startup_seeded: bool,
}

impl TaskReminderQueue {
    pub fn replace_from_text(&mut self, text: &str) {
        self.tasks = parse_tasks(text);
        let active_keys: HashSet<String> = self.tasks.iter().map(|task| task.key.clone()).collect();
        self.notified.retain(|key| active_keys.contains(key));
        self.last_checked_minute = None;
    }

    pub fn entry_count(&self) -> usize {
        self.tasks.len()
    }

    /// Handles already-overdue tasks sensibly on app startup: marks existing overdue tasks
    /// as notified so individual old alerts do not replay, and optionally returns one
    /// single missed/overdue summary `(count, sample_title)` when there are overdue items.
    pub fn seed_on_startup(&mut self, now_epoch_seconds: i64) -> Option<(usize, String)> {
        if self.startup_seeded {
            return None;
        }
        self.startup_seeded = true;
        let current_minute = now_epoch_seconds.div_euclid(60);
        self.last_checked_minute = Some(current_minute);
        let mut overdue = Vec::new();
        for task in &self.tasks {
            if task.due_epoch_seconds <= now_epoch_seconds {
                self.notified.insert(task.key.clone());
                overdue.push(task.title.clone());
            }
        }
        overdue
            .first()
            .cloned()
            .map(|sample| (overdue.len(), sample))
    }

    pub fn next_check_seconds(&self, now_epoch_seconds: i64) -> Option<u64> {
        let mut next_due: Option<i64> = None;
        for task in &self.tasks {
            if self.notified.contains(&task.key) {
                continue;
            }
            if task.due_epoch_seconds <= now_epoch_seconds {
                return Some(MIN_CHECK_INTERVAL_SECONDS);
            }
            next_due = Some(match next_due {
                Some(current) => current.min(task.due_epoch_seconds),
                None => task.due_epoch_seconds,
            });
        }
        next_due.map(|due| ((due - now_epoch_seconds) as u64).max(MIN_CHECK_INTERVAL_SECONDS))
    }

    pub fn poll_due(&mut self, now_epoch_seconds: i64) -> Vec<DueTaskAlert> {
        self.startup_seeded = true;
        let current_minute = now_epoch_seconds.div_euclid(60);
        if self.last_checked_minute == Some(current_minute) {
            return Vec::new();
        }
        self.last_checked_minute = Some(current_minute);

        let mut due = Vec::new();
        for task in &self.tasks {
            if self.notified.contains(&task.key) {
                continue;
            }
            if task.due_epoch_seconds <= now_epoch_seconds {
                self.notified.insert(task.key.clone());
                if now_epoch_seconds - task.due_epoch_seconds <= LATE_REMINDER_GRACE_SECONDS {
                    due.push(DueTaskAlert {
                        key: task.key.clone(),
                        title: task.title.clone(),
                        due_epoch_seconds: task.due_epoch_seconds,
                    });
                }
            }
        }
        due
    }

    pub fn due_titles(&mut self, now_epoch_seconds: i64) -> Vec<String> {
        self.poll_due(now_epoch_seconds)
            .into_iter()
            .map(|a| a.title)
            .collect()
    }
}

fn parse_due_spec(body: &str) -> Option<(String, String, i64)> {
    let trimmed = body.trim();
    let rest = trimmed.strip_prefix('@')?;
    let mut parts = rest.splitn(2, char::is_whitespace);
    let timestamp = parts.next()?.trim();
    let epoch = parse_utc_timestamp(timestamp)?;
    let title = parts
        .next()
        .unwrap_or_default()
        .trim_start_matches(['|', '-', ' '])
        .trim();
    if title.is_empty() {
        return None;
    }
    Some((timestamp.to_owned(), title.to_owned(), epoch))
}

fn parse_utc_timestamp(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() != 17
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b'Z'
    {
        return None;
    }
    let year: i32 = value[0..4].parse().ok()?;
    let month: u8 = value[5..7].parse().ok()?;
    let day: u8 = value[8..10].parse().ok()?;
    let hour: u8 = value[11..13].parse().ok()?;
    let minute: u8 = value[14..16].parse().ok()?;
    if !(1..=12).contains(&month) || hour > 23 || minute > 59 {
        return None;
    }
    let max_day = days_in_month(year, month);
    if !(1..=max_day).contains(&day) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + i64::from(hour) * 3_600 + i64::from(minute) * 60)
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

fn days_from_civil(year: i32, month: u8, day: u8) -> i64 {
    let year = i64::from(year) - if month <= 2 { 1 } else { 0 };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let month = i64::from(month);
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days_since_unix_epoch: i64) -> (i32, u8, u8) {
    let z = days_since_unix_epoch + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = (mp + if mp < 10 { 3 } else { -9 }) as u8;
    let year = (y + if month <= 2 { 1 } else { 0 }) as i32;
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::{
        TaskReminderQueue, add_task_line, delete_task_line, format_checklist_entry,
        parse_checklist_rows, parse_tasks, parse_utc_timestamp, postpone_task_line,
        sorted_open_then_done_rows, task_counts, toggle_checklist_line, update_task_line,
    };

    #[test]
    fn parses_open_tasks_with_utc_due_times() {
        let tasks = parse_tasks(
            "- [x] @2026-12-17T09:00Z Completed\n\
             - [ ] Undated note\n\
             - [ ] @2026-12-17T09:30Z | Stretch break\n",
        );
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].title, "Stretch break");
    }

    #[test]
    fn checklist_crud_toggle_postpone_delete_and_counts_work() {
        let added = add_task_line("", "Review PR", Some(1_766_000_000)).unwrap();
        let added2 = add_task_line(&added, "Buy coffee", None).unwrap();
        let rows = parse_checklist_rows(&added2);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].due_epoch_seconds.is_some());

        let toggled = toggle_checklist_line(&added2, 0).unwrap();
        let rows_after = parse_checklist_rows(&toggled);
        assert!(rows_after[0].completed);
        let counts = task_counts(&rows_after, 1_766_001_000);
        assert_eq!((counts.open, counts.done), (1, 1));

        let edited = update_task_line(&toggled, 1, "Buy oat milk", Some(1_766_005_000)).unwrap();
        let postponed = postpone_task_line(&edited, 1, 1_766_000_000, 900).unwrap();
        let rows_post = parse_checklist_rows(&postponed);
        assert_eq!(rows_post[1].title, "Buy oat milk");
        assert!(rows_post[1].due_epoch_seconds.unwrap() >= 1_766_005_840);

        let ordered = sorted_open_then_done_rows(&rows_post);
        assert!(!ordered[0].completed);
        assert!(ordered[1].completed);

        let deleted = delete_task_line(&postponed, 0).unwrap();
        assert_eq!(parse_checklist_rows(&deleted).len(), 1);
    }

    #[test]
    fn startup_seeding_consolidates_missed_reminders_and_prevents_duplicates() {
        let due = parse_utc_timestamp("2026-12-17T09:30Z").unwrap();
        let mut queue = TaskReminderQueue::default();
        queue.replace_from_text("- [ ] @2026-12-17T09:30Z Standup\n");
        let summary = queue.seed_on_startup(due + 1800).unwrap();
        assert_eq!(summary, (1, "Standup".to_owned()));
        // Already seeded: polling same minute/next minute must NOT duplicate alert.
        assert!(queue.due_titles(due + 1860).is_empty());

        let entry = format_checklist_entry("Walk outside", Some(due as u64)).unwrap();
        assert!(entry.contains("@2026-12-17T09:30Z | Walk outside"));
    }
}

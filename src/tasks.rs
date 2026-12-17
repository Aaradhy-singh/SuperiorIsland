use std::collections::{HashSet, VecDeque};

pub const TASKS_FILE_MAX_BYTES: usize = 8_192;
const MAX_REMINDER_TITLE_CHARS: usize = 120;
const MAX_REMINDER_TIMER_SECONDS: u64 = 60;
const MAX_FIRED_REMINDERS: usize = 300;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct ReminderKey {
    due_epoch_seconds: u64,
    title: String,
}

#[derive(Clone, Debug)]
struct ScheduledReminder {
    key: ReminderKey,
}

#[derive(Default)]
pub struct TaskReminderQueue {
    reminders: Vec<ScheduledReminder>,
    fired: HashSet<ReminderKey>,
    fired_order: VecDeque<ReminderKey>,
}

impl TaskReminderQueue {
    pub fn replace_from_text(&mut self, text: &str) {
        let reminders = parse_reminders(text);
        let current_keys = reminders.iter().cloned().collect::<HashSet<_>>();
        self.fired.retain(|key| current_keys.contains(key));
        self.fired_order.retain(|key| current_keys.contains(key));
        self.reminders = reminders
            .into_iter()
            .map(|key| ScheduledReminder { key })
            .collect();
    }

    pub fn next_check_seconds(&self, now_epoch_seconds: u64) -> Option<u64> {
        self.reminders
            .iter()
            .filter(|reminder| !self.fired.contains(&reminder.key))
            .map(|reminder| {
                reminder
                    .key
                    .due_epoch_seconds
                    .saturating_sub(now_epoch_seconds)
                    .clamp(1, MAX_REMINDER_TIMER_SECONDS)
            })
            .min()
    }

    pub fn due_titles(&mut self, now_epoch_seconds: u64) -> Vec<String> {
        let mut due = Vec::new();
        let keys = self
            .reminders
            .iter()
            .map(|reminder| reminder.key.clone())
            .collect::<Vec<_>>();
        for key in keys {
            if key.due_epoch_seconds <= now_epoch_seconds && self.mark_fired(key.clone()) {
                due.push(key.title);
            }
        }
        due
    }

    fn mark_fired(&mut self, key: ReminderKey) -> bool {
        if !self.fired.insert(key.clone()) {
            return false;
        }
        self.fired_order.push_back(key);
        if self.fired_order.len() > MAX_FIRED_REMINDERS
            && let Some(oldest) = self.fired_order.pop_front()
        {
            self.fired.remove(&oldest);
        }
        true
    }
}

fn parse_reminders(text: &str) -> Vec<ReminderKey> {
    if text.len() > TASKS_FILE_MAX_BYTES {
        return Vec::new();
    }

    text.lines()
        .filter_map(|line| {
            let line = line.strip_prefix("- [ ] @")?;
            let (timestamp, title) = line.split_once(" | ")?;
            let title = title.trim();
            if title.is_empty() || title.encode_utf16().count() > MAX_REMINDER_TITLE_CHARS {
                return None;
            }
            Some(ReminderKey {
                due_epoch_seconds: parse_utc_minute(timestamp)?,
                title: title
                    .chars()
                    .map(|character| {
                        if character.is_control() {
                            ' '
                        } else {
                            character
                        }
                    })
                    .collect(),
            })
        })
        .collect()
}

fn parse_utc_minute(value: &str) -> Option<u64> {
    if value.len() != 17 || !value.is_ascii() {
        return None;
    }
    let bytes = value.as_bytes();
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b'Z'
    {
        return None;
    }

    let year = value[0..4].parse::<i64>().ok()?;
    let month = value[5..7].parse::<u32>().ok()?;
    let day = value[8..10].parse::<u32>().ok()?;
    let hour = value[11..13].parse::<u32>().ok()?;
    let minute = value[14..16].parse::<u32>().ok()?;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => return None,
    };
    if year < 1970 || day == 0 || day > days_in_month || hour > 23 || minute > 59 {
        return None;
    }

    let adjusted_year = year - i64::from(month <= 2);
    let era = adjusted_year.div_euclid(400);
    let year_of_era = adjusted_year - era * 400;
    let adjusted_month = month as i64 + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * adjusted_month + 2) / 5 + day as i64 - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days_since_epoch = era * 146_097 + day_of_era - 719_468;
    let seconds = days_since_epoch * 86_400 + hour as i64 * 3_600 + minute as i64 * 60;
    u64::try_from(seconds).ok()
}

pub fn format_utc_minute(epoch_seconds: u64) -> String {
    let days_since_epoch = (epoch_seconds / 86_400) as i64;
    let rem = epoch_seconds % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;

    let z = days_since_epoch + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}Z")
}

pub fn format_checklist_entry(title: &str, due_epoch_seconds: Option<u64>) -> Option<String> {
    let cleaned = title
        .trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>();
    if cleaned.is_empty() || cleaned.encode_utf16().count() > MAX_REMINDER_TITLE_CHARS {
        return None;
    }
    Some(match due_epoch_seconds {
        Some(epoch) => format!("- [ ] @{} | {cleaned}", format_utc_minute(epoch)),
        None => format!("- [ ] {cleaned}"),
    })
}

pub struct TaskRow {
    pub line_index: usize,
    pub done: bool,
    pub label: String,
}

pub fn parse_checklist_rows(text: &str, max_rows: usize) -> Vec<TaskRow> {
    let mut rows = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let trimmed = line.trim_end();
        if let Some(rest) = trimmed.strip_prefix("- [ ] ") {
            let label = rest
                .split_once(" | ")
                .map(|(_, t)| t)
                .unwrap_or(rest)
                .trim()
                .to_owned();
            if !label.is_empty() {
                rows.push(TaskRow {
                    line_index: idx,
                    done: false,
                    label,
                });
            }
        } else if let Some(rest) = trimmed
            .strip_prefix("- [x] ")
            .or_else(|| trimmed.strip_prefix("- [X] "))
        {
            let label = rest
                .split_once(" | ")
                .map(|(_, t)| t)
                .unwrap_or(rest)
                .trim()
                .to_owned();
            if !label.is_empty() {
                rows.push(TaskRow {
                    line_index: idx,
                    done: true,
                    label,
                });
            }
        }
        if rows.len() >= max_rows {
            break;
        }
    }
    rows
}

pub fn toggle_checklist_line(text: &str, line_index: usize) -> Option<String> {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let target = lines.get_mut(line_index)?;
    if let Some(rest) = target.strip_prefix("- [ ] ") {
        *target = format!("- [x] {rest}");
    } else {
        let rest = target
            .strip_prefix("- [x] ")
            .or_else(|| target.strip_prefix("- [X] "))?;
        *target = format!("- [ ] {rest}");
    }
    let mut out = lines.join("\n");
    if text.ends_with('\n') {
        out.push('\n');
    }
    Some(out)
}

fn is_leap_year(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

#[cfg(test)]
mod tests {
    use super::{
        TaskReminderQueue, format_checklist_entry, format_utc_minute, parse_reminders,
        parse_utc_minute,
    };

    #[test]
    fn parses_only_open_tasks_with_valid_utc_due_times() {
        let text = concat!(
            "- [ ] @1970-01-01T00:01Z | first task\n",
            "- [x] @1970-01-01T00:00Z | completed task\n",
            "- [ ] @2025-02-29T12:00Z | invalid date\n",
            "- [ ] @2024-02-29T12:00Z | leap day task\n",
        );
        let reminders = parse_reminders(text);

        assert_eq!(reminders.len(), 2);
        assert_eq!(reminders[0].due_epoch_seconds, 60);
        assert_eq!(reminders[1].title, "leap day task");
    }

    #[test]
    fn due_reminders_fire_once_and_schedule_checks_at_most_minutely() {
        let mut queue = TaskReminderQueue::default();
        queue.replace_from_text("- [ ] @1970-01-01T00:10Z | due task\n");

        assert_eq!(queue.next_check_seconds(0), Some(60));
        assert_eq!(queue.due_titles(599), Vec::<String>::new());
        assert_eq!(queue.due_titles(600), vec!["due task"]);
        assert!(queue.due_titles(601).is_empty());
        assert_eq!(queue.next_check_seconds(601), None);
    }

    #[test]
    fn reload_keeps_fired_state_for_unchanged_tasks_but_rearms_removed_tasks() {
        let task = "- [ ] @1970-01-01T00:10Z | due task\n";
        let mut queue = TaskReminderQueue::default();
        queue.replace_from_text(task);
        assert_eq!(queue.due_titles(600), vec!["due task"]);

        queue.replace_from_text(task);
        assert!(queue.due_titles(601).is_empty());
        queue.replace_from_text("");
        queue.replace_from_text(task);
        assert_eq!(queue.due_titles(601), vec!["due task"]);
    }

    #[test]
    fn rejects_malformed_or_non_utc_timestamps() {
        assert_eq!(parse_utc_minute("1970-01-01T00:00Z"), Some(0));
        assert_eq!(parse_utc_minute("1970-01-01T00:00"), None);
        assert_eq!(parse_utc_minute("1970-13-01T00:00Z"), None);
        assert_eq!(parse_utc_minute("1969-12-31T23:59Z"), None);
    }

    #[test]
    fn formats_utc_minutes_and_checklist_entries_round_trip() {
        assert_eq!(format_utc_minute(0), "1970-01-01T00:00Z");
        let sample = parse_utc_minute("2024-02-29T23:59Z").unwrap();
        assert_eq!(format_utc_minute(sample), "2024-02-29T23:59Z");

        let entry = format_checklist_entry("Review PR", Some(sample)).unwrap();
        assert_eq!(entry, "- [ ] @2024-02-29T23:59Z | Review PR");
        let parsed = parse_reminders(&entry);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].due_epoch_seconds, sample);
        assert_eq!(
            format_checklist_entry("Plain task", None).as_deref(),
            Some("- [ ] Plain task")
        );

        let initial = "- [ ] First\n- [x] Second\n";
        let rows = super::parse_checklist_rows(initial, 4);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].line_index, 0);
        assert_eq!(rows[0].label, "First");
        assert!(!rows[0].done);
        assert!(rows[1].done);
        let toggled = super::toggle_checklist_line(initial, 0).unwrap();
        assert!(toggled.starts_with("- [x] First\n"));
    }
}

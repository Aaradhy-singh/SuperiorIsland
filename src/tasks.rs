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
        if self.fired_order.len() > MAX_FIRED_REMINDERS {
            if let Some(oldest) = self.fired_order.pop_front() {
                self.fired.remove(&oldest);
            }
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

fn is_leap_year(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

#[cfg(test)]
mod tests {
    use super::{TaskReminderQueue, parse_reminders, parse_utc_minute};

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
}

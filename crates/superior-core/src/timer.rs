use std::time::{Duration, Instant};

const MIN_SECONDS: u64 = 60;
const MAX_SECONDS: u64 = 3 * 60 * 60;
pub const WATER_INTERVAL: Duration = Duration::from_secs(60 * 60);

#[derive(Clone, Debug)]
pub struct CountdownTimer {
    configured_seconds: u64,
    remaining: Duration,
    deadline: Option<Instant>,
    finished: bool,
}

impl Default for CountdownTimer {
    fn default() -> Self {
        Self {
            configured_seconds: 5 * 60,
            remaining: Duration::from_secs(5 * 60),
            deadline: None,
            finished: false,
        }
    }
}

impl CountdownTimer {
    pub fn is_running(&self) -> bool {
        self.deadline.is_some()
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    pub fn remaining_seconds(&self, now: Instant) -> u64 {
        self.deadline
            .map(|deadline| deadline.saturating_duration_since(now))
            .unwrap_or(self.remaining)
            .as_secs_f64()
            .ceil() as u64
    }

    pub fn select_minutes(&mut self, minutes: u64) {
        self.configured_seconds = minutes.saturating_mul(60).clamp(MIN_SECONDS, MAX_SECONDS);
        self.remaining = Duration::from_secs(self.configured_seconds);
        self.deadline = None;
        self.finished = false;
    }

    pub fn adjust_minutes(&mut self, delta: i64, now: Instant) {
        let current = self.remaining_seconds(now) as i64;
        let adjusted = (current + delta * 60).clamp(MIN_SECONDS as i64, MAX_SECONDS as i64);
        self.configured_seconds = adjusted as u64;
        self.remaining = Duration::from_secs(self.configured_seconds);
        self.deadline = self
            .deadline
            .map(|_| now + Duration::from_secs(self.configured_seconds));
        self.finished = false;
    }

    pub fn toggle(&mut self, now: Instant) {
        if let Some(deadline) = self.deadline {
            if now >= deadline {
                self.remaining = Duration::ZERO;
                self.deadline = None;
                self.finished = true;
                return;
            }
            self.remaining = deadline.saturating_duration_since(now);
            self.deadline = None;
        } else if self.remaining_seconds(now) > 0 {
            self.deadline = Some(now + self.remaining);
            self.finished = false;
        }
    }

    pub fn reset(&mut self) {
        self.remaining = Duration::from_secs(self.configured_seconds);
        self.deadline = None;
        self.finished = false;
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        if self.deadline.is_some_and(|deadline| now >= deadline) {
            self.deadline = None;
            self.remaining = Duration::ZERO;
            self.finished = true;
            true
        } else {
            false
        }
    }
}

const MAX_STOPWATCH_LAPS: usize = 4;

#[derive(Clone, Debug, Default)]
pub struct Stopwatch {
    elapsed: Duration,
    started_at: Option<Instant>,
    laps: Vec<u64>,
}

impl Stopwatch {
    pub fn is_running(&self) -> bool {
        self.started_at.is_some()
    }

    pub fn elapsed_seconds(&self, now: Instant) -> u64 {
        let elapsed = self.elapsed
            + self
                .started_at
                .map(|started_at| now.saturating_duration_since(started_at))
                .unwrap_or_default();
        elapsed.as_secs()
    }

    pub fn laps(&self) -> &[u64] {
        &self.laps
    }

    pub fn record_lap(&mut self, now: Instant) -> u64 {
        let secs = self.elapsed_seconds(now);
        if self.laps.len() >= MAX_STOPWATCH_LAPS {
            self.laps.remove(0);
        }
        self.laps.push(secs);
        secs
    }

    pub fn toggle(&mut self, now: Instant) {
        if let Some(started_at) = self.started_at.take() {
            self.elapsed += now.saturating_duration_since(started_at);
        } else {
            self.started_at = Some(now);
        }
    }

    pub fn reset(&mut self) {
        self.elapsed = Duration::ZERO;
        self.started_at = None;
        self.laps.clear();
    }
}

#[derive(Clone, Debug)]
pub struct WaterReminder {
    interval: Duration,
    remaining: Duration,
    deadline: Option<Instant>,
    pending_due: bool,
}

impl Default for WaterReminder {
    fn default() -> Self {
        Self {
            interval: WATER_INTERVAL,
            remaining: WATER_INTERVAL,
            deadline: None,
            pending_due: false,
        }
    }
}

impl WaterReminder {
    pub fn from_minutes(minutes: u32) -> Self {
        let dur = Duration::from_secs(u64::from(minutes.clamp(15, 240)) * 60);
        Self {
            interval: dur,
            remaining: dur,
            deadline: None,
            pending_due: false,
        }
    }

    pub fn interval_minutes(&self) -> u32 {
        (self.interval.as_secs() / 60).clamp(15, 240) as u32
    }

    pub fn set_interval_minutes(&mut self, minutes: u32, now: Instant) {
        let dur = Duration::from_secs(u64::from(minutes.clamp(15, 240)) * 60);
        self.interval = dur;
        self.remaining = dur;
        self.pending_due = false;
        if self.deadline.is_some() {
            self.deadline = Some(now + dur);
        }
    }

    pub fn is_running(&self) -> bool {
        self.deadline.is_some()
    }

    pub fn is_due(&self) -> bool {
        self.pending_due
    }

    pub fn remaining_seconds(&self, now: Instant) -> u64 {
        if self.pending_due {
            return 0;
        }
        self.deadline
            .map(|deadline| deadline.saturating_duration_since(now))
            .unwrap_or(self.remaining)
            .as_secs_f64()
            .ceil() as u64
    }

    pub fn toggle(&mut self, now: Instant) {
        self.pending_due = false;
        if let Some(deadline) = self.deadline.take() {
            if now >= deadline {
                self.remaining = self.interval;
            } else {
                self.remaining = deadline.saturating_duration_since(now);
            }
        } else {
            if self.remaining.is_zero() {
                self.remaining = self.interval;
            }
            self.deadline = Some(now + self.remaining);
        }
    }

    pub fn ensure_enabled(&mut self, enabled: bool, now: Instant) {
        if !enabled {
            self.reset();
        } else if !self.is_running() && !self.pending_due {
            self.remaining = self.interval;
            self.deadline = Some(now + self.interval);
        }
    }

    pub fn dismiss(&mut self, now: Instant, keep_running: bool) {
        self.pending_due = false;
        self.remaining = self.interval;
        self.deadline = keep_running.then_some(now + self.interval);
    }

    pub fn snooze(&mut self, snooze_minutes: u32, now: Instant) {
        let dur = Duration::from_secs(u64::from(snooze_minutes.clamp(1, 60)) * 60);
        self.pending_due = false;
        self.remaining = dur;
        self.deadline = Some(now + dur);
    }

    pub fn reset(&mut self) {
        self.pending_due = false;
        self.remaining = self.interval;
        self.deadline = None;
    }

    /// Checks whether the active water deadline has elapsed without duplicating alerts:
    /// sets `is_due() == true` and disarms the timer until the user dismisses or snoozes.
    pub fn poll_due_once(&mut self, now: Instant) -> bool {
        if !self.pending_due && self.deadline.is_some_and(|deadline| now >= deadline) {
            self.deadline = None;
            self.remaining = Duration::ZERO;
            self.pending_due = true;
            true
        } else {
            false
        }
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        if self.deadline.is_some_and(|deadline| now >= deadline) {
            self.remaining = self.interval;
            self.deadline = Some(now + self.interval);
            true
        } else {
            false
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FocusPhase {
    Focus,
    Break,
}

#[derive(Clone, Debug)]
pub struct PomodoroTimer {
    timer: CountdownTimer,
    phase: FocusPhase,
    completed_focus_sessions: u32,
}

impl Default for PomodoroTimer {
    fn default() -> Self {
        let mut timer = CountdownTimer::default();
        timer.select_minutes(25);
        Self {
            timer,
            phase: FocusPhase::Focus,
            completed_focus_sessions: 0,
        }
    }
}

impl PomodoroTimer {
    pub fn phase(&self) -> FocusPhase {
        self.phase
    }

    pub fn completed_focus_sessions(&self) -> u32 {
        self.completed_focus_sessions
    }

    pub fn is_running(&self) -> bool {
        self.timer.is_running()
    }

    pub fn remaining_seconds(&self, now: Instant) -> u64 {
        self.timer.remaining_seconds(now)
    }

    pub fn toggle(&mut self, now: Instant) {
        self.timer.toggle(now);
    }

    pub fn reset(&mut self) {
        self.phase = FocusPhase::Focus;
        self.completed_focus_sessions = 0;
        self.timer.select_minutes(25);
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        if !self.timer.tick(now) {
            return false;
        }

        match self.phase {
            FocusPhase::Focus => {
                self.completed_focus_sessions += 1;
                self.phase = FocusPhase::Break;
                let break_minutes = if self.completed_focus_sessions.is_multiple_of(4) {
                    15
                } else {
                    5
                };
                self.timer.select_minutes(break_minutes);
            }
            FocusPhase::Break => {
                self.phase = FocusPhase::Focus;
                self.timer.select_minutes(25);
            }
        }
        self.timer.toggle(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{CountdownTimer, FocusPhase, PomodoroTimer, Stopwatch, WaterReminder};
    use std::time::{Duration, Instant};

    #[test]
    fn countdown_finishes_once_at_its_deadline() {
        let now = Instant::now();
        let mut timer = CountdownTimer::default();
        timer.select_minutes(1);
        timer.toggle(now);

        assert!(timer.is_running());
        assert_eq!(timer.remaining_seconds(now), 60);
        assert!(!timer.tick(now + Duration::from_secs(59)));
        assert!(timer.tick(now + Duration::from_secs(60)));
        assert!(!timer.tick(now + Duration::from_secs(61)));
        assert!(timer.is_finished());
        assert_eq!(timer.remaining_seconds(now + Duration::from_secs(61)), 0);
    }

    #[test]
    fn pausing_after_the_deadline_does_not_cancel_completion() {
        let now = Instant::now();
        let mut timer = CountdownTimer::default();
        timer.select_minutes(1);
        timer.toggle(now);
        timer.toggle(now + Duration::from_secs(60));

        assert!(timer.is_finished());
        assert!(!timer.is_running());
        assert_eq!(timer.remaining_seconds(now + Duration::from_secs(60)), 0);
    }

    #[test]
    fn pause_resume_and_reset_preserve_the_remaining_time() {
        let now = Instant::now();
        let mut timer = CountdownTimer::default();
        timer.select_minutes(2);
        timer.toggle(now);
        timer.toggle(now + Duration::from_secs(30));

        assert!(!timer.is_running());
        assert_eq!(timer.remaining_seconds(now), 90);
        timer.toggle(now + Duration::from_secs(45));
        assert_eq!(timer.remaining_seconds(now + Duration::from_secs(45)), 90);
        timer.reset();
        assert_eq!(timer.remaining_seconds(now), 120);
        assert!(!timer.is_finished());
    }

    #[test]
    fn adjusting_a_running_timer_keeps_it_running_and_clamps_limits() {
        let now = Instant::now();
        let mut timer = CountdownTimer::default();
        timer.select_minutes(1);
        timer.toggle(now);
        timer.adjust_minutes(-10, now + Duration::from_secs(5));

        assert!(timer.is_running());
        assert_eq!(timer.remaining_seconds(now + Duration::from_secs(5)), 60);
        timer.adjust_minutes(500, now + Duration::from_secs(5));
        assert_eq!(
            timer.remaining_seconds(now + Duration::from_secs(5)),
            3 * 60 * 60
        );
        timer.select_minutes(u64::MAX);
        assert_eq!(timer.remaining_seconds(now), 3 * 60 * 60);
    }

    #[test]
    fn stopwatch_pause_resume_and_reset_preserve_elapsed_time() {
        let now = Instant::now();
        let mut stopwatch = Stopwatch::default();
        stopwatch.toggle(now);
        assert!(stopwatch.is_running());
        assert_eq!(stopwatch.elapsed_seconds(now + Duration::from_secs(12)), 12);

        stopwatch.toggle(now + Duration::from_secs(12));
        assert!(!stopwatch.is_running());
        assert_eq!(stopwatch.elapsed_seconds(now + Duration::from_secs(30)), 12);

        stopwatch.toggle(now + Duration::from_secs(30));
        assert_eq!(stopwatch.elapsed_seconds(now + Duration::from_secs(35)), 17);
        assert_eq!(stopwatch.record_lap(now + Duration::from_secs(35)), 17);
        assert_eq!(stopwatch.laps(), &[17]);
        stopwatch.reset();
        assert!(!stopwatch.is_running());
        assert!(stopwatch.laps().is_empty());
        assert_eq!(stopwatch.elapsed_seconds(now + Duration::from_secs(40)), 0);
    }

    #[test]
    fn water_reminder_is_opt_in_pauseable_and_repeats_until_stopped() {
        let now = Instant::now();
        let mut reminder = WaterReminder::default();
        assert!(!reminder.is_running());
        assert_eq!(reminder.remaining_seconds(now), 60 * 60);

        reminder.toggle(now);
        assert!(reminder.is_running());
        assert_eq!(
            reminder.remaining_seconds(now + Duration::from_secs(30)),
            60 * 60 - 30
        );
        reminder.toggle(now + Duration::from_secs(30));
        assert!(!reminder.is_running());
        assert_eq!(reminder.remaining_seconds(now), 60 * 60 - 30);

        reminder.toggle(now + Duration::from_secs(60));
        let first_due = now + Duration::from_secs(60 + 60 * 60 - 30);
        assert!(!reminder.tick(first_due - Duration::from_secs(1)));
        assert!(reminder.tick(first_due));
        assert_eq!(reminder.remaining_seconds(first_due), 60 * 60);
        assert!(!reminder.tick(first_due + Duration::from_secs(60 * 60 - 1)));
        assert!(reminder.tick(first_due + Duration::from_secs(60 * 60)));
        reminder.toggle(first_due + Duration::from_secs(60 * 60));
        reminder.reset();
        assert!(!reminder.is_running());
        assert_eq!(reminder.remaining_seconds(now), 60 * 60);
    }

    #[test]
    fn pomodoro_advances_focus_and_break_cycles_and_resets() {
        let now = Instant::now();
        let mut pomodoro = PomodoroTimer::default();
        assert_eq!(pomodoro.phase(), FocusPhase::Focus);
        assert_eq!(pomodoro.remaining_seconds(now), 25 * 60);
        pomodoro.toggle(now);
        assert!(pomodoro.tick(now + Duration::from_secs(25 * 60)));
        assert_eq!(pomodoro.phase(), FocusPhase::Break);
        assert_eq!(pomodoro.completed_focus_sessions(), 1);
        assert_eq!(
            pomodoro.remaining_seconds(now + Duration::from_secs(25 * 60)),
            5 * 60
        );

        assert!(pomodoro.tick(now + Duration::from_secs(30 * 60)));
        assert_eq!(pomodoro.phase(), FocusPhase::Focus);
        pomodoro.reset();
        assert_eq!(pomodoro.phase(), FocusPhase::Focus);
        assert_eq!(pomodoro.completed_focus_sessions(), 0);
        assert_eq!(pomodoro.remaining_seconds(now), 25 * 60);
    }

    #[test]
    fn pomodoro_uses_a_long_break_after_four_focus_sessions() {
        let now = Instant::now();
        let mut pomodoro = PomodoroTimer::default();
        let mut current = now;
        pomodoro.toggle(current);
        for _ in 0..4 {
            current += Duration::from_secs(25 * 60);
            assert!(pomodoro.tick(current));
            if pomodoro.phase() == FocusPhase::Break {
                if pomodoro.completed_focus_sessions() == 4 {
                    assert_eq!(pomodoro.remaining_seconds(current), 15 * 60);
                }
                current += Duration::from_secs(pomodoro.remaining_seconds(current));
                assert!(pomodoro.tick(current));
            }
        }
        assert_eq!(pomodoro.completed_focus_sessions(), 4);
    }
}

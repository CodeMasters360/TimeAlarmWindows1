use crate::clock::{self, Date, WEEKDAY_NAMES};
use std::time::Instant;

pub const SKIP_LATE_SECS: i64 = 6 * 3600;
pub const MISSED_SECS: i64 = 90;
pub const ALL_DAYS_MASK: u8 = 0b0111_1111;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Repeat {
    Once,
    Daily,
    Weekly,
    Monthly,
}

impl Repeat {
    pub const ALL: [Repeat; 4] = [Repeat::Once, Repeat::Daily, Repeat::Weekly, Repeat::Monthly];

    pub fn code(self) -> &'static str {
        match self {
            Repeat::Once => "once",
            Repeat::Daily => "daily",
            Repeat::Weekly => "weekly",
            Repeat::Monthly => "monthly",
        }
    }

    pub fn from_code(code: &str) -> Option<Repeat> {
        Repeat::ALL.iter().copied().find(|r| r.code() == code)
    }

    pub fn menu_name(self) -> &'static str {
        match self {
            Repeat::Once => "Once",
            Repeat::Daily => "Every day",
            Repeat::Weekly => "Selected weekdays",
            Repeat::Monthly => "Every month",
        }
    }

    pub fn from_index(index: usize) -> Repeat {
        Repeat::ALL.get(index).copied().unwrap_or(Repeat::Once)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Alarm {
    pub id: u32,
    pub label: String,
    pub date: Date,
    pub hour: u32,
    pub minute: u32,
    pub repeat: Repeat,
    pub mask: u8,
    pub enabled: bool,
    pub next: Option<i64>,
}

impl Alarm {
    fn start_secs(&self) -> i64 {
        clock::secs_of(self.date, self.hour, self.minute)
    }

    fn time_of_day(&self) -> i64 {
        self.hour as i64 * 3600 + self.minute as i64 * 60
    }

    pub fn occurrence_from(&self, from: i64) -> Option<i64> {
        let start = self.start_secs();
        match self.repeat {
            Repeat::Once => {
                if start >= from {
                    Some(start)
                } else {
                    None
                }
            }
            Repeat::Daily => {
                let from = from.max(start);
                let day = from.div_euclid(86400);
                let candidate = day * 86400 + self.time_of_day();
                if candidate >= from {
                    Some(candidate)
                } else {
                    Some(candidate + 86400)
                }
            }
            Repeat::Weekly => {
                if self.mask & ALL_DAYS_MASK == 0 {
                    return None;
                }
                let from = from.max(start);
                let day0 = from.div_euclid(86400);
                for offset in 0..=7 {
                    let day = day0 + offset;
                    let candidate = day * 86400 + self.time_of_day();
                    let wd = clock::weekday_from_days(day);
                    if candidate >= from && (self.mask >> wd) & 1 == 1 {
                        return Some(candidate);
                    }
                }
                None
            }
            Repeat::Monthly => {
                let from = from.max(start);
                let (mut y, mut m, _) = clock::civil_from_days(from.div_euclid(86400));
                for _ in 0..30 {
                    let d = self.date.day.min(clock::days_in_month(y, m));
                    let candidate = Date::new(y, m, d).days() * 86400 + self.time_of_day();
                    if candidate >= from {
                        return Some(candidate);
                    }
                    m += 1;
                    if m > 12 {
                        m = 1;
                        y += 1;
                    }
                }
                None
            }
        }
    }

    pub fn repeat_text(&self) -> String {
        match self.repeat {
            Repeat::Weekly => {
                let mask = self.mask & ALL_DAYS_MASK;
                if mask == ALL_DAYS_MASK {
                    return "Every day".to_string();
                }
                if mask == 0b001_1111 {
                    return "Mon-Fri".to_string();
                }
                if mask == 0b110_0000 {
                    return "Sat, Sun".to_string();
                }
                let names: Vec<&str> = (0..7)
                    .filter(|i| (mask >> i) & 1 == 1)
                    .map(|i| WEEKDAY_NAMES[i])
                    .collect();
                names.join(", ")
            }
            Repeat::Monthly => "Monthly".to_string(),
            other => other.menu_name().to_string(),
        }
    }

    fn ring_text(&self, late: i64) -> String {
        let name = if self.label.is_empty() {
            "Alarm"
        } else {
            self.label.as_str()
        };
        let mut text = format!("{} ({:02}:{:02})", name, self.hour, self.minute);
        if late > MISSED_SECS {
            text.push_str(" - missed");
        }
        text
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snooze {
    pub at: i64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    pub text: String,
}

#[derive(Default)]
pub struct AlarmBook {
    pub alarms: Vec<Alarm>,
    pub snoozes: Vec<Snooze>,
    pub next_id: u32,
}

impl AlarmBook {
    pub fn new() -> AlarmBook {
        AlarmBook {
            alarms: Vec::new(),
            snoozes: Vec::new(),
            next_id: 1,
        }
    }

    pub fn add(
        &mut self,
        label: &str,
        date: Date,
        hour: u32,
        minute: u32,
        repeat: Repeat,
        mask: u8,
        now: i64,
    ) -> Result<u32, String> {
        if !date.is_valid() || hour > 23 || minute > 59 {
            return Err("Invalid date or time".to_string());
        }
        if repeat == Repeat::Weekly && mask & ALL_DAYS_MASK == 0 {
            return Err("Select at least one weekday".to_string());
        }
        let mut alarm = Alarm {
            id: self.next_id,
            label: label.trim().replace(['\t', '\r', '\n'], " "),
            date,
            hour,
            minute,
            repeat,
            mask: mask & ALL_DAYS_MASK,
            enabled: true,
            next: None,
        };
        alarm.next = alarm.occurrence_from(now - now.rem_euclid(60));
        if alarm.next.is_none() {
            return Err("That time is already in the past".to_string());
        }
        self.next_id += 1;
        let id = alarm.id;
        self.alarms.push(alarm);
        Ok(id)
    }

    pub fn remove(&mut self, index: usize) -> bool {
        if index < self.alarms.len() {
            self.alarms.remove(index);
            true
        } else {
            false
        }
    }

    pub fn toggle(&mut self, index: usize, now: i64) -> Result<bool, String> {
        let alarm = self
            .alarms
            .get_mut(index)
            .ok_or_else(|| "Select an alarm first".to_string())?;
        if alarm.enabled {
            alarm.enabled = false;
            alarm.next = None;
            return Ok(false);
        }
        match alarm.occurrence_from(now - now.rem_euclid(60)) {
            Some(n) => {
                alarm.enabled = true;
                alarm.next = Some(n);
                Ok(true)
            }
            None => Err("That time is already in the past".to_string()),
        }
    }

    pub fn snooze(&mut self, text: String, at: i64) {
        self.snoozes.push(Snooze { at, text });
    }

    pub fn tick(&mut self, now: i64) -> Vec<Ring> {
        let mut rings = Vec::new();
        for alarm in self.alarms.iter_mut() {
            if !alarm.enabled {
                continue;
            }
            let due = match alarm.next {
                Some(n) if now >= n => n,
                _ => continue,
            };
            let late = now - due;
            let skip = alarm.repeat != Repeat::Once && late > SKIP_LATE_SECS;
            if !skip {
                rings.push(Ring {
                    text: alarm.ring_text(late),
                });
            }
            if alarm.repeat == Repeat::Once {
                alarm.enabled = false;
                alarm.next = None;
            } else {
                alarm.next = alarm.occurrence_from(now.max(due) + 1);
                if alarm.next.is_none() {
                    alarm.enabled = false;
                }
            }
        }
        let mut remaining = Vec::new();
        for s in self.snoozes.drain(..) {
            if now >= s.at {
                rings.push(Ring { text: s.text });
            } else {
                remaining.push(s);
            }
        }
        self.snoozes = remaining;
        rings
    }

    pub fn has_armed(&self) -> bool {
        self.alarms.iter().any(|a| a.enabled && a.next.is_some()) || !self.snoozes.is_empty()
    }

    pub fn next_event(&self) -> Option<(i64, String)> {
        let mut best: Option<(i64, String)> = None;
        for a in self.alarms.iter().filter(|a| a.enabled) {
            if let Some(n) = a.next {
                let better = match &best {
                    Some((b, _)) => n < *b,
                    None => true,
                };
                if better {
                    best = Some((n, a.label.clone()));
                }
            }
        }
        for s in &self.snoozes {
            let better = match &best {
                Some((b, _)) => s.at < *b,
                None => true,
            };
            if better {
                best = Some((s.at, "Snoozed".to_string()));
            }
        }
        best
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub awake_alarms: bool,
    pub awake_timers: bool,
    pub close_to_tray: bool,
    pub snooze_minutes: u32,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            awake_alarms: true,
            awake_timers: true,
            close_to_tray: true,
            snooze_minutes: 5,
        }
    }
}

pub struct Countdown {
    total_ms: u64,
    elapsed_ms: u64,
    started_at: Option<Instant>,
}

impl Default for Countdown {
    fn default() -> Countdown {
        Countdown {
            total_ms: 0,
            elapsed_ms: 0,
            started_at: None,
        }
    }
}

impl Countdown {
    pub fn total_ms(&self) -> u64 {
        self.total_ms
    }

    pub fn is_running(&self) -> bool {
        self.started_at.is_some()
    }

    pub fn is_idle(&self) -> bool {
        self.started_at.is_none() && self.elapsed_ms == 0
    }

    pub fn set_total_secs(&mut self, secs: u64) {
        if self.is_idle() {
            self.total_ms = secs * 1000;
        }
    }

    pub fn start(&mut self, now: Instant) {
        if self.started_at.is_none() && self.total_ms > self.elapsed_ms {
            self.started_at = Some(now);
        }
    }

    pub fn pause(&mut self, now: Instant) {
        if let Some(s) = self.started_at.take() {
            self.elapsed_ms += now.saturating_duration_since(s).as_millis() as u64;
        }
    }

    pub fn reset(&mut self) {
        self.started_at = None;
        self.elapsed_ms = 0;
    }

    pub fn elapsed_ms(&self, now: Instant) -> u64 {
        let live = self
            .started_at
            .map(|s| now.saturating_duration_since(s).as_millis() as u64)
            .unwrap_or(0);
        self.elapsed_ms + live
    }

    pub fn remaining_ms(&self, now: Instant) -> u64 {
        self.total_ms.saturating_sub(self.elapsed_ms(now))
    }

    pub fn poll_finished(&mut self, now: Instant) -> bool {
        if self.is_running() && self.remaining_ms(now) == 0 {
            self.reset();
            true
        } else {
            false
        }
    }
}

pub struct Lap {
    pub number: usize,
    pub lap_ms: u64,
    pub total_ms: u64,
}

#[derive(Default)]
pub struct Stopwatch {
    elapsed_ms: u64,
    started_at: Option<Instant>,
    laps: Vec<u64>,
}

impl Stopwatch {
    pub fn is_running(&self) -> bool {
        self.started_at.is_some()
    }

    pub fn start(&mut self, now: Instant) {
        if self.started_at.is_none() {
            self.started_at = Some(now);
        }
    }

    pub fn pause(&mut self, now: Instant) {
        if let Some(s) = self.started_at.take() {
            self.elapsed_ms += now.saturating_duration_since(s).as_millis() as u64;
        }
    }

    pub fn reset(&mut self) {
        self.started_at = None;
        self.elapsed_ms = 0;
        self.laps.clear();
    }

    pub fn elapsed_ms(&self, now: Instant) -> u64 {
        let live = self
            .started_at
            .map(|s| now.saturating_duration_since(s).as_millis() as u64)
            .unwrap_or(0);
        self.elapsed_ms + live
    }

    pub fn lap(&mut self, now: Instant) -> Option<Lap> {
        let total = self.elapsed_ms(now);
        if total == 0 {
            return None;
        }
        let prev = self.laps.last().copied().unwrap_or(0);
        self.laps.push(total);
        Some(Lap {
            number: self.laps.len(),
            lap_ms: total.saturating_sub(prev),
            total_ms: total,
        })
    }
}

pub fn fmt_hms(total_secs: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        total_secs / 3600,
        (total_secs % 3600) / 60,
        total_secs % 60
    )
}

pub fn ring_arc(frac: f64) -> String {
    let c = 82.0_f64;
    let r = 77.0_f64;
    if frac <= 0.0005 {
        return String::new();
    }
    if frac >= 0.9995 {
        return format!(
            "M {c} {top} A {r} {r} 0 1 1 {c} {bottom} A {r} {r} 0 1 1 {c} {top}",
            top = c - r,
            bottom = c + r
        );
    }
    let angle = frac * std::f64::consts::TAU;
    let x = c + r * angle.sin();
    let y = c - r * angle.cos();
    let large = if frac > 0.5 { 1 } else { 0 };
    format!(
        "M {c} {top} A {r} {r} 0 {large} 1 {x:.2} {y:.2}",
        top = c - r
    )
}

pub fn fmt_until(diff_secs: i64) -> String {
    let d = diff_secs.max(0);
    let days = d / 86400;
    let hours = (d % 86400) / 3600;
    let minutes = (d % 3600) / 60;
    if days > 0 {
        format!("{} d {} h", days, hours)
    } else if hours > 0 {
        format!("{} h {} min", hours, minutes)
    } else if minutes > 0 {
        format!("{} min", minutes)
    } else {
        "less than a minute".to_string()
    }
}

pub fn fmt_countdown(remaining_ms: u64) -> String {
    fmt_hms(remaining_ms.div_ceil(1000))
}

pub fn fmt_stopwatch(ms: u64) -> String {
    let cs = (ms / 10) % 100;
    let total_secs = ms / 1000;
    format!("{}.{:02}", fmt_hms(total_secs), cs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn t(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
        clock::secs_of(Date::new(y, mo, d), h, mi)
    }

    #[test]
    fn once_in_future_and_past() {
        let mut book = AlarmBook::new();
        let now = t(2026, 12, 18, 10, 0);
        assert!(book
            .add("a", Date::new(2026, 12, 18,), 9, 0, Repeat::Once, 0, now)
            .is_err());
        assert!(book
            .add("a", Date::new(2026, 12, 18), 10, 30, Repeat::Once, 0, now)
            .is_ok());
        assert_eq!(book.alarms[0].next, Some(t(2026, 12, 18, 10, 30)));
        assert!(book.tick(t(2026, 12, 18, 10, 29)).is_empty());
        let rings = book.tick(t(2026, 12, 18, 10, 30));
        assert_eq!(rings.len(), 1);
        assert!(!book.alarms[0].enabled);
        assert!(book.tick(t(2026, 12, 18, 10, 31)).is_empty());
    }

    #[test]
    fn daily_rolls_forward() {
        let mut book = AlarmBook::new();
        let now = t(2026, 12, 18, 10, 0);
        book.add("d", Date::new(2026, 12, 18), 7, 0, Repeat::Daily, 0, now)
            .unwrap();
        assert_eq!(book.alarms[0].next, Some(t(2026, 12, 19, 7, 0)));
        let rings = book.tick(t(2026, 12, 19, 7, 0));
        assert_eq!(rings.len(), 1);
        assert_eq!(book.alarms[0].next, Some(t(2026, 12, 20, 7, 0)));
    }

    #[test]
    fn daily_starts_at_future_date() {
        let mut book = AlarmBook::new();
        let now = t(2026, 12, 18, 10, 0);
        book.add("d", Date::new(2026, 12, 25), 7, 0, Repeat::Daily, 0, now)
            .unwrap();
        assert_eq!(book.alarms[0].next, Some(t(2026, 12, 25, 7, 0)));
    }

    #[test]
    fn weekly_mask() {
        let mut book = AlarmBook::new();
        let now = t(2026, 12, 18, 10, 0);
        let mon_wed = 0b0000_0101;
        book.add(
            "w",
            Date::new(2026, 12, 18),
            8,
            0,
            Repeat::Weekly,
            mon_wed,
            now,
        )
        .unwrap();
        assert_eq!(book.alarms[0].next, Some(t(2026, 12, 21, 8, 0)));
        book.tick(t(2026, 12, 21, 8, 0));
        assert_eq!(book.alarms[0].next, Some(t(2026, 12, 23, 8, 0)));
        book.tick(t(2026, 12, 23, 8, 0));
        assert_eq!(book.alarms[0].next, Some(t(2026, 12, 28, 8, 0)));
        assert!(book
            .add("x", Date::new(2026, 12, 18), 8, 0, Repeat::Weekly, 0, now)
            .is_err());
    }

    #[test]
    fn weekly_same_day_later_today() {
        let mut book = AlarmBook::new();
        let now = t(2026, 12, 18, 10, 0);
        let fri = 1 << 4;
        book.add(
            "w",
            Date::new(2026, 12, 18),
            18,
            0,
            Repeat::Weekly,
            fri,
            now,
        )
        .unwrap();
        assert_eq!(book.alarms[0].next, Some(t(2026, 12, 18, 18, 0)));
    }

    #[test]
    fn monthly_clamps_day() {
        let mut book = AlarmBook::new();
        let now = t(2026, 1, 15, 10, 0);
        book.add("m", Date::new(2026, 1, 31), 9, 0, Repeat::Monthly, 0, now)
            .unwrap();
        assert_eq!(book.alarms[0].next, Some(t(2026, 1, 31, 9, 0)));
        book.tick(t(2026, 1, 31, 9, 0));
        assert_eq!(book.alarms[0].next, Some(t(2026, 2, 28, 9, 0)));
        book.tick(t(2026, 2, 28, 9, 0));
        assert_eq!(book.alarms[0].next, Some(t(2026, 3, 31, 9, 0)));
    }

    #[test]
    fn missed_repeating_is_skipped_after_long_gap() {
        let mut book = AlarmBook::new();
        let now = t(2026, 12, 18, 6, 0);
        book.add("d", Date::new(2026, 12, 18), 7, 0, Repeat::Daily, 0, now)
            .unwrap();
        let rings = book.tick(t(2026, 12, 18, 20, 0));
        assert!(rings.is_empty());
        assert_eq!(book.alarms[0].next, Some(t(2026, 12, 19, 7, 0)));
    }

    #[test]
    fn missed_once_still_rings() {
        let mut book = AlarmBook::new();
        let now = t(2026, 12, 18, 6, 0);
        book.add("o", Date::new(2026, 12, 18), 7, 0, Repeat::Once, 0, now)
            .unwrap();
        let rings = book.tick(t(2026, 12, 18, 20, 0));
        assert_eq!(rings.len(), 1);
        assert!(rings[0].text.contains("missed"));
    }

    #[test]
    fn toggle_and_snooze() {
        let mut book = AlarmBook::new();
        let now = t(2026, 12, 18, 6, 0);
        book.add("d", Date::new(2026, 12, 18), 7, 0, Repeat::Daily, 0, now)
            .unwrap();
        assert_eq!(book.toggle(0, now), Ok(false));
        assert!(!book.has_armed());
        assert_eq!(book.toggle(0, now), Ok(true));
        assert!(book.has_armed());
        book.snooze("S".to_string(), now + 300);
        assert!(book.tick(now + 299).is_empty());
        assert_eq!(book.tick(now + 300).len(), 1);
    }

    #[test]
    fn countdown_flow() {
        let base = Instant::now();
        let mut c = Countdown::default();
        c.set_total_secs(10);
        assert!(c.is_idle());
        c.start(base);
        assert!(c.is_running());
        assert_eq!(c.remaining_ms(base + Duration::from_secs(4)), 6000);
        c.pause(base + Duration::from_secs(4));
        assert!(!c.is_running());
        assert!(!c.is_idle());
        c.start(base + Duration::from_secs(100));
        assert_eq!(c.remaining_ms(base + Duration::from_secs(102)), 4000);
        assert!(!c.poll_finished(base + Duration::from_secs(105)));
        assert!(c.poll_finished(base + Duration::from_secs(106)));
        assert!(c.is_idle());
    }

    #[test]
    fn stopwatch_and_laps() {
        let base = Instant::now();
        let mut s = Stopwatch::default();
        assert!(s.lap(base).is_none());
        s.start(base);
        let l1 = s.lap(base + Duration::from_millis(1500)).unwrap();
        assert_eq!((l1.number, l1.lap_ms, l1.total_ms), (1, 1500, 1500));
        let l2 = s.lap(base + Duration::from_millis(4000)).unwrap();
        assert_eq!((l2.number, l2.lap_ms), (2, 2500));
        s.pause(base + Duration::from_millis(5000));
        assert_eq!(s.elapsed_ms(base + Duration::from_secs(99)), 5000);
        s.reset();
        assert_eq!(s.elapsed_ms(base), 0);
    }

    #[test]
    fn ring_arc_shapes() {
        assert_eq!(ring_arc(0.0), "");
        assert!(ring_arc(1.0).contains("A 77 77 0 1 1 82 159"));
        let half = ring_arc(0.5);
        assert!(half.contains("0 0 1 82.00 159.00") || half.contains("0 0 1 82.00 159"));
        assert!(ring_arc(0.75).contains("0 1 1 5.00 82.00"));
    }

    #[test]
    fn formatting() {
        assert_eq!(fmt_hms(3661), "01:01:01");
        assert_eq!(fmt_until(30), "less than a minute");
        assert_eq!(fmt_until(5400), "1 h 30 min");
        assert_eq!(fmt_until(90000), "1 d 1 h");
        assert_eq!(fmt_countdown(1), "00:00:01");
        assert_eq!(fmt_countdown(1000), "00:00:01");
        assert_eq!(fmt_countdown(1001), "00:00:02");
        assert_eq!(fmt_stopwatch(3_723_450), "01:02:03.45");
    }
}

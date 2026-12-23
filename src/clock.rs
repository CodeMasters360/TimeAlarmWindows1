#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DateTime {
    pub date: Date,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

pub fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y as i64 - 1 } else { y as i64 };
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = (if z >= 0 { z } else { z - 146096 }) / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y as i32, m, d)
}

pub fn weekday_from_days(days: i64) -> u32 {
    (days + 3).rem_euclid(7) as u32
}

pub const WEEKDAY_NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

const WEEKDAY_LONG: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

pub const MONTH_LONG: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

const MONTH_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub fn format_short_date(date: Date) -> String {
    let wd = weekday_from_days(date.days()) as usize;
    let month = MONTH_SHORT[(date.month.clamp(1, 12) - 1) as usize];
    format!("{} {} {}", WEEKDAY_NAMES[wd], date.day, month)
}

pub fn format_day_word(secs: i64, now: i64) -> String {
    let day = secs.div_euclid(86400);
    let today = now.div_euclid(86400);
    if day == today {
        "today".to_string()
    } else if day == today + 1 {
        "tomorrow".to_string()
    } else {
        format_short_date(Date::from_days(day))
    }
}

pub fn format_friendly(secs: i64, now: i64) -> String {
    let dt = DateTime::from_secs(secs);
    let day = match format_day_word(secs, now).as_str() {
        "today" => "Today".to_string(),
        "tomorrow" => "Tomorrow".to_string(),
        other => other.to_string(),
    };
    format!("{}, {:02}:{:02}", day, dt.hour, dt.minute)
}

pub fn format_time(secs: i64) -> String {
    let dt = DateTime::from_secs(secs);
    format!("{:02}:{:02}:{:02}", dt.hour, dt.minute, dt.second)
}

pub fn format_long_date(date: Date) -> String {
    let wd = weekday_from_days(date.days()) as usize;
    let month = MONTH_LONG[(date.month.clamp(1, 12) - 1) as usize];
    format!("{}, {} {} {}", WEEKDAY_LONG[wd], date.day, month, date.year)
}

impl Date {
    pub fn new(year: i32, month: u32, day: u32) -> Date {
        Date { year, month, day }
    }

    pub fn is_valid(&self) -> bool {
        self.month >= 1
            && self.month <= 12
            && self.day >= 1
            && self.day <= days_in_month(self.year, self.month)
    }

    pub fn days(&self) -> i64 {
        days_from_civil(self.year, self.month, self.day)
    }

    pub fn from_days(days: i64) -> Date {
        let (y, m, d) = civil_from_days(days);
        Date::new(y, m, d)
    }

    pub fn to_text(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    pub fn parse(text: &str) -> Option<Date> {
        let mut parts = text.trim().split('-');
        let y = parts.next()?.parse::<i32>().ok()?;
        let m = parts.next()?.parse::<u32>().ok()?;
        let d = parts.next()?.parse::<u32>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        let date = Date::new(y, m, d);
        if date.is_valid() {
            Some(date)
        } else {
            None
        }
    }
}

impl DateTime {
    pub fn to_secs(&self) -> i64 {
        self.date.days() * 86400
            + self.hour as i64 * 3600
            + self.minute as i64 * 60
            + self.second as i64
    }

    pub fn from_secs(secs: i64) -> DateTime {
        let days = secs.div_euclid(86400);
        let rem = secs.rem_euclid(86400);
        DateTime {
            date: Date::from_days(days),
            hour: (rem / 3600) as u32,
            minute: ((rem % 3600) / 60) as u32,
            second: (rem % 60) as u32,
        }
    }
}

pub fn secs_of(date: Date, hour: u32, minute: u32) -> i64 {
    date.days() * 86400 + hour as i64 * 3600 + minute as i64 * 60
}

#[cfg(test)]
pub fn format_secs(secs: i64) -> String {
    let dt = DateTime::from_secs(secs);
    format!("{} {:02}:{:02}", dt.date.to_text(), dt.hour, dt.minute)
}

#[cfg(windows)]
pub fn now_local() -> DateTime {
    use winapi::um::minwinbase::SYSTEMTIME;
    use winapi::um::sysinfoapi::GetLocalTime;
    unsafe {
        let mut st: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut st);
        DateTime {
            date: Date::new(st.wYear as i32, st.wMonth as u32, st.wDay as u32),
            hour: st.wHour as u32,
            minute: st.wMinute as u32,
            second: st.wSecond as u32,
        }
    }
}

#[cfg(not(windows))]
pub fn now_local() -> DateTime {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    DateTime::from_secs(secs)
}

pub fn now_secs() -> i64 {
    now_local().to_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_roundtrip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(days_from_civil(2000, 3, 1), 11017);
        for d in [
            -800000i64, -1, 0, 1, 59, 60, 11016, 11017, 20000, 40000, 2932896,
        ] {
            let (y, m, dd) = civil_from_days(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
    }

    #[test]
    fn weekdays() {
        assert_eq!(weekday_from_days(0), 3);
        assert_eq!(weekday_from_days(Date::new(2026, 12, 18).days()), 4);
        assert_eq!(weekday_from_days(Date::new(2024, 2, 29).days()), 3);
    }

    #[test]
    fn friendly() {
        let now = secs_of(Date::new(2026, 12, 18), 14, 0);
        let tomorrow = secs_of(Date::new(2026, 12, 19), 7, 30);
        let later = secs_of(Date::new(2026, 12, 25), 7, 30);
        assert_eq!(format_friendly(tomorrow, now), "Tomorrow, 07:30");
        assert_eq!(format_friendly(now, now), "Today, 14:00");
        assert_eq!(format_friendly(later, now), "Fri 25 Dec, 07:30");
        assert_eq!(format_day_word(tomorrow, now), "tomorrow");
    }

    #[test]
    fn long_date() {
        assert_eq!(
            format_long_date(Date::new(2026, 12, 18)),
            "Friday, 18 December 2026"
        );
    }

    #[test]
    fn month_lengths() {
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2100, 2), 28);
        assert_eq!(days_in_month(2000, 2), 29);
        assert_eq!(days_in_month(2026, 12), 31);
    }

    #[test]
    fn datetime_roundtrip() {
        let dt = DateTime {
            date: Date::new(2026, 12, 18),
            hour: 13,
            minute: 45,
            second: 9,
        };
        assert_eq!(DateTime::from_secs(dt.to_secs()), dt);
        assert_eq!(format_secs(dt.to_secs()), "2026-12-18 13:45");
    }

    #[test]
    fn parse_dates() {
        assert_eq!(Date::parse("2026-12-18"), Some(Date::new(2026, 12, 18)));
        assert_eq!(Date::parse("2026-02-30"), None);
        assert_eq!(Date::parse("x"), None);
        assert_eq!(Date::parse("2026-1-2-3"), None);
    }
}

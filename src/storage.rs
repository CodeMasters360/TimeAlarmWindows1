use crate::clock::Date;
use crate::model::{Alarm, AlarmBook, Repeat, Settings, ALL_DAYS_MASK};
use std::fs;
use std::path::PathBuf;

const FORMAT_LINE: &str = "alarm-app-data v1";

pub struct Data {
    pub settings: Settings,
    pub book: AlarmBook,
}

fn flag(text: &str) -> bool {
    text == "1"
}

fn bit(value: bool) -> &'static str {
    if value {
        "1"
    } else {
        "0"
    }
}

pub fn serialize(settings: &Settings, book: &AlarmBook) -> String {
    let mut out = String::new();
    out.push_str(FORMAT_LINE);
    out.push('\n');
    out.push_str(&format!(
        "setting\tawake_alarms\t{}\n",
        bit(settings.awake_alarms)
    ));
    out.push_str(&format!(
        "setting\tawake_timers\t{}\n",
        bit(settings.awake_timers)
    ));
    out.push_str(&format!(
        "setting\tclose_to_tray\t{}\n",
        bit(settings.close_to_tray)
    ));
    out.push_str(&format!(
        "setting\tsnooze_minutes\t{}\n",
        settings.snooze_minutes
    ));
    out.push_str(&format!("next_id\t{}\n", book.next_id));
    for a in &book.alarms {
        let next = match a.next {
            Some(n) => n.to_string(),
            None => "-".to_string(),
        };
        out.push_str(&format!(
            "alarm\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            a.id,
            bit(a.enabled),
            a.date.to_text(),
            format!("{:02}:{:02}", a.hour, a.minute),
            a.repeat.code(),
            a.mask,
            next,
            a.label
        ));
    }
    out
}

fn parse_alarm(line: &str) -> Option<Alarm> {
    let f: Vec<&str> = line.splitn(10, '\t').collect();
    if f.len() < 9 || f[0] != "alarm" {
        return None;
    }
    let id = f[1].parse::<u32>().ok()?;
    let enabled = flag(f[2]);
    let date = Date::parse(f[3])?;
    let mut hm = f[4].split(':');
    let hour = hm.next()?.parse::<u32>().ok()?;
    let minute = hm.next()?.parse::<u32>().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    let repeat = Repeat::from_code(f[5])?;
    let mask = f[6].parse::<u8>().ok()? & ALL_DAYS_MASK;
    let next = if f[7] == "-" {
        None
    } else {
        Some(f[7].parse::<i64>().ok()?)
    };
    let label = f.get(8).copied().unwrap_or("").to_string();
    Some(Alarm {
        id,
        label,
        date,
        hour,
        minute,
        repeat,
        mask,
        enabled: enabled && next.is_some(),
        next,
    })
}

pub fn parse(text: &str) -> Data {
    let mut settings = Settings::default();
    let mut book = AlarmBook::new();
    let mut max_id = 0;
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        let mut parts = line.split('\t');
        match parts.next() {
            Some("setting") => {
                let key = parts.next().unwrap_or("");
                let value = parts.next().unwrap_or("");
                match key {
                    "awake_alarms" => settings.awake_alarms = flag(value),
                    "awake_timers" => settings.awake_timers = flag(value),
                    "close_to_tray" => settings.close_to_tray = flag(value),
                    "snooze_minutes" => {
                        if let Ok(v) = value.parse::<u32>() {
                            if (1..=240).contains(&v) {
                                settings.snooze_minutes = v;
                            }
                        }
                    }
                    _ => {}
                }
            }
            Some("next_id") => {
                if let Some(v) = parts.next().and_then(|v| v.parse::<u32>().ok()) {
                    book.next_id = v;
                }
            }
            Some("alarm") => {
                if let Some(alarm) = parse_alarm(line) {
                    max_id = max_id.max(alarm.id);
                    book.alarms.push(alarm);
                }
            }
            _ => {}
        }
    }
    if book.next_id <= max_id {
        book.next_id = max_id + 1;
    }
    Data { settings, book }
}

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("AlarmApp")
}

pub fn data_file() -> PathBuf {
    data_dir().join("data.txt")
}

pub fn load() -> Data {
    match fs::read_to_string(data_file()) {
        Ok(text) => parse(&text),
        Err(_) => Data {
            settings: Settings::default(),
            book: AlarmBook::new(),
        },
    }
}

pub fn save(settings: &Settings, book: &AlarmBook) -> std::io::Result<()> {
    let dir = data_dir();
    fs::create_dir_all(&dir)?;
    let tmp = dir.join("data.txt.tmp");
    fs::write(&tmp, serialize(settings, book))?;
    fs::rename(&tmp, data_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock;

    #[test]
    fn roundtrip() {
        let mut settings = Settings::default();
        settings.close_to_tray = false;
        settings.snooze_minutes = 10;
        let mut book = AlarmBook::new();
        let now = clock::secs_of(Date::new(2026, 12, 18), 6, 0);
        book.add(
            "Wake\tup",
            Date::new(2026, 12, 18),
            7,
            5,
            Repeat::Weekly,
            0b0010101,
            now,
        )
        .unwrap();
        book.add("", Date::new(2026, 12, 20), 9, 0, Repeat::Once, 0, now)
            .unwrap();
        book.toggle(1, now).unwrap();
        let text = serialize(&settings, &book);
        let back = parse(&text);
        assert_eq!(back.settings, settings);
        assert_eq!(back.book.alarms, book.alarms);
        assert_eq!(back.book.next_id, book.next_id);
        assert_eq!(back.book.alarms[0].label, "Wake up");
    }

    #[test]
    fn garbage_is_ignored() {
        let back = parse("junk\nalarm\tx\nalarm\t1\t1\t2026-13-01\t07:00\tdaily\t0\t-\tx\nsetting\tsnooze_minutes\t9999\n");
        assert!(back.book.alarms.is_empty());
        assert_eq!(back.settings, Settings::default());
    }
}

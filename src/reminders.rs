use crate::storage;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Item {
    pub id: u64,
    pub created: i64,
    pub due: i64,
    pub text: String,
    pub missed: bool,
}
impl Item {
    pub fn action(&self, minutes: u8) -> String {
        format!("alarm:{}:{}:{minutes}", self.id, self.due)
    }
}
#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Queue {
    serial: u64,
    pub items: Vec<Item>,
}
thread_local! {pub static QUEUE:RefCell<Queue>=RefCell::new(if cfg!(test){Queue::default()}else{storage::read_local("reminders.json")});}
impl Queue {
    pub fn next(&self, now: i64) -> Option<&Item> {
        self.items
            .iter()
            .filter(|r| !r.missed && r.due <= now)
            .min_by_key(|r| (r.due, r.id))
    }
    pub fn put(&mut self, edit: Option<u64>, text: String, due: i64, now: i64) {
        if let Some(id) = edit {
            if let Some(r) = self.items.iter_mut().find(|r| r.id == id) {
                r.text = text;
                r.due = due;
                r.missed = false;
            }
            return;
        }
        self.serial += 1;
        self.items.push(Item {
            id: self.serial,
            created: now,
            due,
            text,
            missed: false,
        })
    }
    pub fn change(&mut self, id: u64, min: u8, now: i64) {
        if min == 0 {
            self.items.retain(|r| r.id != id)
        } else if let Some(r) = self.items.iter_mut().find(|r| r.id == id) {
            r.missed = min == 255;
            if !r.missed {
                r.due = now + min as i64 * 60
            }
        }
    }
    pub fn apply(&mut self, action: &str, now: i64) -> bool {
        if let Some(r) = self.next(now) {
            for m in [0, 5, 15, 255] {
                if action == r.action(m) {
                    self.change(r.id, m, now);
                    return true;
                }
            }
        }
        false
    }
}
pub fn update(f: impl FnOnce(&mut Queue)) -> bool {
    QUEUE.with_borrow_mut(|q| {
        let mut next = q.clone();
        f(&mut next);
        if !cfg!(test) && storage::write_local("reminders.json", &next).is_err() {
            return false;
        }
        *q = next;
        true
    })
}
pub fn display(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|t| t.format("%d.%m.%Y %H:%M").to_string())
        .unwrap_or_default()
}
fn duration_part(w: &[&str]) -> Option<(i64, usize)> {
    let first = w.first()?;
    match *first {
        "полчаса" => return Some((30, 1)),
        "полтора" | "полторы" if matches!(w.get(1), Some(&"часа")) => return Some((90, 2)),
        "half" if w.get(1) == Some(&"an") && w.get(2) == Some(&"hour") => return Some((30, 3)),
        _ => (),
    }
    let n = first.trim_end_matches(|c: char| !c.is_ascii_digit());
    let v = n.parse::<u32>().ok()? as i64;
    let (unit, take) = if n.len() == first.len() {
        (*w.get(1)?, 2)
    } else {
        (&first[n.len()..], 1)
    };
    match unit {
        "ч" | "час" | "часа" | "часов" | "h" | "hour" | "hours" => Some((v * 60, take)),
        "м" | "мин" | "минута" | "минуту" | "минуты" | "минут" | "m" | "min" | "minute" | "minutes" => {
            Some((v, take))
        }
        _ => None,
    }
}
pub fn parse(input: &str, now: DateTime<Local>) -> Option<(i64, String)> {
    let original: Vec<_> = input.split_whitespace().collect();
    let lower = input.to_lowercase();
    let w: Vec<_> = lower.split_whitespace().collect();
    let mut i = usize::from(matches!(*w.first()?, "через" | "in"));
    let finish = |i: usize, ts: i64| {
        if matches!(w.get(i), Some(&"или" | &"or")) {
            return None;
        }
        let body = original.get(i..)?.join(" ");
        (!body.is_empty() && ts > now.timestamp()).then_some((ts, body))
    };
    if let Some((mut m, take)) = duration_part(&w[i..]) {
        i += take;
        if let Some((extra, n)) = duration_part(&w[i..]) {
            m += extra;
            i += n
        }
        if m > 525600 || m == 0 {
            return None;
        }
        return finish(i, now.timestamp() + m * 60);
    }
    if i != 0 {
        return None;
    }
    let today = now.date_naive();
    let mut d = today;
    let mut step = 1;
    let mut annual = None;
    let days = [
        "понедельник",
        "вторник",
        "среду",
        "четверг",
        "пятницу",
        "субботу",
        "воскресенье",
    ];
    let en = [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ];
    let months = [
        "января",
        "февраля",
        "марта",
        "апреля",
        "мая",
        "июня",
        "июля",
        "августа",
        "сентября",
        "октября",
        "ноября",
        "декабря",
    ];
    let month_en = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    if matches!(w[0], "в" | "во" | "on") {
        i += 1
    }
    let word = *w.get(i)?;
    if let Some(day) = days
        .iter()
        .position(|k| *k == word)
        .or_else(|| en.iter().position(|k| *k == word))
    {
        d += Duration::days((day as i64 - today.weekday().num_days_from_monday() as i64).rem_euclid(7));
        step = 7;
        i += 1;
    } else if matches!(word, "завтра" | "tomorrow" | "послезавтра" | "сегодня" | "today")
    {
        d += Duration::days(match word {
            "послезавтра" => 2,
            "завтра" | "tomorrow" => 1,
            _ => 0,
        });
        step = 0;
        i += 1;
    } else if w.starts_with(&["day", "after", "tomorrow"]) {
        d += Duration::days(2);
        step = 0;
        i += 3
    } else if let Ok(date) = NaiveDate::parse_from_str(word, "%d.%m.%Y") {
        d = date;
        step = 0;
        i += 1
    } else if let Some(m) = month_en.iter().position(|k| *k == word) {
        annual = Some((m + 1, w.get(i + 1)?.parse::<u32>().ok()?));
        i += 2
    } else if let Ok(n) = word.parse::<u32>() {
        if let Some(m) = months
            .iter()
            .position(|k| Some(k) == w.get(i + 1))
            .or_else(|| month_en.iter().position(|k| Some(k) == w.get(i + 1)))
        {
            annual = Some((m + 1, n));
            i += 2
        }
    }
    if matches!(w.get(i), Some(&"в" | &"at")) {
        i += 1
    }
    let s = *w.get(i)?;
    if !s.contains(':') && i == 0 {
        return None;
    }
    let mut time = if s.contains(':') {
        NaiveTime::parse_from_str(s, "%H:%M").ok()?
    } else {
        NaiveTime::from_hms_opt(s.parse().ok()?, 0, 0)?
    };
    i += 1;
    if let Some(&ampm @ ("am" | "pm")) = w.get(i) {
        use chrono::Timelike;
        if !(1..=12).contains(&time.hour()) {
            return None;
        }
        time = time.with_hour(time.hour() % 12 + if ampm == "pm" { 12 } else { 0 })?;
        i += 1;
    }
    if matches!(w.get(i), Some(&"или" | &"or")) {
        return None;
    }
    let at = |date: NaiveDate| {
        date.and_time(time)
            .and_local_timezone(Local)
            .single()
            .map(|v| v.timestamp())
    };
    if let Some((m, n)) = annual {
        for y in today.year()..=today.year() + 8 {
            if let Some(date) = NaiveDate::from_ymd_opt(y, m as u32, n) {
                if date.and_time(time) > now.naive_local() {
                    return finish(i, at(date)?);
                }
            }
        }
        return None;
    }
    if d.and_time(time) <= now.naive_local() {
        d += Duration::days(step)
    }
    finish(i, at(d)?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn phrases() {
        let t = Local.with_ymd_and_hms(2026, 12, 31, 18, 30, 0).unwrap();
        for (s, m) in [
            ("через 20 минут", 20),
            ("через полчаса", 30),
            ("через полтора часа", 90),
            ("через 1 час 15 минут", 75),
            ("15м", 15),
            ("в 18:30", 1440),
            ("завтра в 10", 930),
            ("послезавтра в 14:00", 2610),
            ("в пятницу в 19:00", 1470),
            ("in 1 hour 15 minutes", 75),
            ("tomorrow at 10", 930),
            ("at 7 pm", 30),
        ] {
            assert_eq!(
                parse(&format!("{s} Чай"), t),
                Some((t.timestamp() + m * 60, "Чай".into())),
                "{s}"
            )
        }
        assert_eq!(
            display(parse("25 декабря в 12:00 подарок", t).unwrap().0),
            "25.12.2027 12:00"
        );
        for s in [
            "чай",
            "в 27:00 чай",
            "в 10 или 11 чай",
            "завтра",
            "0м чай",
            "31 февраля в 5 чай",
            "in 5 minutes",
        ] {
            assert!(parse(s, t).is_none(), "{s}")
        }
    }
    #[test]
    fn restart_and_stale() {
        let mut q = Queue::default();
        for n in [30, 10, 10] {
            q.put(None, "a".into(), n, 0)
        }
        let mut q: Queue = serde_json::from_slice(&serde_json::to_vec(&q).unwrap()).unwrap();
        let r = q.next(40).unwrap().clone();
        assert_eq!(r.id, 2);
        assert!(q.apply(&r.action(5), 40));
        assert!(!q.apply(&r.action(0), 40));
        assert_eq!(q.next(40).unwrap().id, 3);
        q.change(3, 255, 41);
        assert_eq!(q.next(42).unwrap().id, 1)
    }
}

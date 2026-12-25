//! Wall-clock smoke-break quota & pacing timer persisted atomically to `smoke_timer.json`.
//! Uses `chrono::Local` Unix timestamps so schedules survive restarts, sleep, and hibernation,
//! with a 04:00 local logical day rollover (matching `memory.rs`).

use chrono::{DateTime, Duration, Local, NaiveDate, NaiveTime, TimeZone, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::storage;

const STORE_FILE: &str = "smoke_timer.json";
const MAX_HISTORY_DAYS: usize = 30;
const MIN_INTERVAL_SEC: i64 = 15 * 60;
const MAX_INTERVAL_SEC: i64 = 6 * 3600;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SmokeTimerData {
    pub day: String,
    pub smoked_today: u32,
    pub skipped_today: u32,
    pub total_skipped: u64,
    pub total_smoked: u64,
    pub next_due_ts: Option<i64>,
    pub last_smoked_ts: Option<i64>,
    /// Bounded to last 30 logical days: `YYYY-MM-DD -> (smoked, skipped)`.
    pub history: BTreeMap<String, (u32, u32)>,
}

/// Read-only snapshot exposed for Settings UI and Viral Wrapped cards.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SmokeSnapshot {
    pub day: String,
    pub smoked_today: u32,
    pub skipped_today: u32,
    pub total_skipped: u64,
    pub total_smoked: u64,
    pub next_due_ts: Option<i64>,
    pub last_smoked_ts: Option<i64>,
    pub history: BTreeMap<String, (u32, u32)>,
}

impl From<&SmokeTimerData> for SmokeSnapshot {
    fn from(d: &SmokeTimerData) -> Self {
        Self {
            day: d.day.clone(),
            smoked_today: d.smoked_today,
            skipped_today: d.skipped_today,
            total_skipped: d.total_skipped,
            total_smoked: d.total_smoked,
            next_due_ts: d.next_due_ts,
            last_smoked_ts: d.last_smoked_ts,
            history: d.history.clone(),
        }
    }
}

static SHARED_SNAPSHOT: Mutex<Option<SmokeSnapshot>> = Mutex::new(None);

fn publish_snapshot(data: &SmokeTimerData) {
    if let Ok(mut guard) = SHARED_SNAPSHOT.lock() {
        *guard = Some(SmokeSnapshot::from(data));
    }
}

/// Returns the latest Smoke Timer snapshot for Settings UI or cards without hitting disk
/// once `SmokeTimer` is loaded.
pub fn current_smoke_snapshot() -> SmokeSnapshot {
    if let Ok(guard) = SHARED_SNAPSHOT.lock() {
        if let Some(ref snap) = *guard {
            return snap.clone();
        }
    }
    let mut timer = SmokeTimer::load();
    timer.roll_day_if_needed(Local::now(), false, 10, 9, 23);
    SmokeSnapshot::from(&timer.data)
}

/// Logical date using 04:00 local rollover so late-night sessions do not reset quota at 00:01.
pub fn active_logical_date(now: DateTime<Local>) -> NaiveDate {
    now.date_naive() - Duration::days((now.hour() < 4) as i64)
}

pub fn active_date_key(now: DateTime<Local>) -> String {
    active_logical_date(now).format("%Y-%m-%d").to_string()
}

/// Formats a Unix timestamp as local `HH:MM`.
pub fn format_time_hhmm(ts: i64) -> String {
    if let Some(dt) = DateTime::from_timestamp(ts, 0) {
        let local = dt.with_timezone(&Local);
        return format!("{:02}:{:02}", local.hour(), local.minute());
    }
    "--:--".to_string()
}

fn sleep_deadline_ts(now: DateTime<Local>, wake_hour: u8, sleep_hour: u8) -> i64 {
    let wh = wake_hour.min(23);
    let sh = sleep_hour.min(23);
    if wh == sh {
        // Degenerate config: assume 16h waking span from now
        return now.timestamp() + 16 * 3600;
    }
    let logical_day = active_logical_date(now);
    // Hours 00..03 belong to the end of the logical day (calendar day + 1).
    let sleep_date = if sh < 4 {
        logical_day + Duration::days(1)
    } else {
        logical_day
    };
    let naive = sleep_date.and_time(NaiveTime::from_hms_opt(sh as u32, 0, 0).unwrap());
    Local
        .from_local_datetime(&naive)
        .earliest()
        .or_else(|| Local.from_local_datetime(&naive).latest())
        .map(|dt| dt.timestamp())
        .unwrap_or_else(|| now.timestamp() + 8 * 3600)
}

/// Computes the next allowed smoke timestamp dynamically paced across remaining waking hours.
/// Returns `None` once the daily quota is exhausted.
pub fn compute_next_due_ts(
    now: DateTime<Local>,
    smoked_today: u32,
    daily_limit: u32,
    wake_hour: u8,
    sleep_hour: u8,
) -> Option<i64> {
    let limit = daily_limit.clamp(1, 60);
    let rem = limit.saturating_sub(smoked_today);
    if rem == 0 {
        return None;
    }
    let now_ts = now.timestamp();
    let sleep_ts = sleep_deadline_ts(now, wake_hour, sleep_hour);
    let remaining_waking_sec = (sleep_ts - now_ts).max(MIN_INTERVAL_SEC);
    let interval_sec = (remaining_waking_sec / rem as i64).clamp(MIN_INTERVAL_SEC, MAX_INTERVAL_SEC);
    Some(now_ts + interval_sec)
}

pub struct SmokeTimer {
    pub data: SmokeTimerData,
}

impl SmokeTimer {
    pub fn load() -> Self {
        let mut data: SmokeTimerData = if cfg!(test) {
            SmokeTimerData::default()
        } else {
            storage::read_local(STORE_FILE)
        };
        if data.day.is_empty() {
            data.day = active_date_key(Local::now());
        }
        publish_snapshot(&data);
        Self { data }
    }

    pub fn from_data(mut data: SmokeTimerData, now: DateTime<Local>) -> Self {
        if data.day.is_empty() {
            data.day = active_date_key(now);
        }
        Self { data }
    }

    pub fn save(&self) {
        publish_snapshot(&self.data);
        if !cfg!(test) {
            let _ = storage::write_local(STORE_FILE, &self.data);
        }
    }

    /// Saves unconditionally to `storage::data_dir()/smoke_timer.json` (used in persistence tests).
    pub fn save_to_disk(&self) -> Result<(), String> {
        publish_snapshot(&self.data);
        storage::write_local(STORE_FILE, &self.data)
    }

    pub fn snapshot(&self) -> SmokeSnapshot {
        SmokeSnapshot::from(&self.data)
    }

    /// Rolls the logical day at 04:00 local time, archiving yesterday into bounded 30-day history.
    pub fn roll_day_if_needed(
        &mut self,
        now: DateTime<Local>,
        enabled: bool,
        daily_limit: u32,
        wake_hour: u8,
        sleep_hour: u8,
    ) -> bool {
        let key = active_date_key(now);
        if self.data.day == key {
            return false;
        }
        if !self.data.day.is_empty() && (self.data.smoked_today > 0 || self.data.skipped_today > 0)
        {
            self.data
                .history
                .insert(self.data.day.clone(), (self.data.smoked_today, self.data.skipped_today));
            while self.data.history.len() > MAX_HISTORY_DAYS {
                if let Some(oldest) = self.data.history.keys().next().cloned() {
                    self.data.history.remove(&oldest);
                } else {
                    break;
                }
            }
        }
        self.data.day = key;
        self.data.smoked_today = 0;
        self.data.skipped_today = 0;
        self.data.next_due_ts = if enabled {
            compute_next_due_ts(now, 0, daily_limit, wake_hour, sleep_hour)
        } else {
            None
        };
        self.save();
        true
    }

    /// Ensures `next_due_ts` is scheduled when enabled and quota remains.
    pub fn ensure_scheduled(
        &mut self,
        now: DateTime<Local>,
        enabled: bool,
        daily_limit: u32,
        wake_hour: u8,
        sleep_hour: u8,
    ) {
        self.roll_day_if_needed(now, enabled, daily_limit, wake_hour, sleep_hour);
        if !enabled {
            return;
        }
        let limit = daily_limit.clamp(1, 60);
        if self.data.smoked_today >= limit {
            if self.data.next_due_ts.is_some() {
                self.data.next_due_ts = None;
                self.save();
            }
            return;
        }
        if self.data.next_due_ts.is_none() {
            self.data.next_due_ts =
                compute_next_due_ts(now, self.data.smoked_today, limit, wake_hour, sleep_hour);
            self.save();
        }
    }

    /// Recalculates `next_due_ts` after the user edits Smoke Timer settings.
    pub fn recalculate_for_settings(
        &mut self,
        now: DateTime<Local>,
        enabled: bool,
        daily_limit: u32,
        wake_hour: u8,
        sleep_hour: u8,
    ) {
        self.roll_day_if_needed(now, enabled, daily_limit, wake_hour, sleep_hour);
        if !enabled {
            self.data.next_due_ts = None;
            self.save();
            return;
        }
        self.data.next_due_ts =
            compute_next_due_ts(now, self.data.smoked_today, daily_limit, wake_hour, sleep_hour);
        self.save();
    }

    /// Returns `true` when the timer is enabled, quota remains, and `now >= next_due_ts`.
    pub fn is_due(
        &mut self,
        now: DateTime<Local>,
        enabled: bool,
        daily_limit: u32,
        wake_hour: u8,
        sleep_hour: u8,
    ) -> bool {
        if !enabled {
            return false;
        }
        self.ensure_scheduled(now, enabled, daily_limit, wake_hour, sleep_hour);
        let limit = daily_limit.clamp(1, 60);
        if self.data.smoked_today >= limit {
            return false;
        }
        self.data
            .next_due_ts
            .is_some_and(|due| now.timestamp() >= due)
    }

    /// Records a smoke break (either scheduled `"smoke:done"` or off-schedule).
    /// Increments counts and stretches the remaining daily quota across remaining waking hours.
    pub fn record_smoked(
        &mut self,
        now: DateTime<Local>,
        daily_limit: u32,
        wake_hour: u8,
        sleep_hour: u8,
    ) -> SmokeSnapshot {
        self.roll_day_if_needed(now, true, daily_limit, wake_hour, sleep_hour);
        self.data.smoked_today = self.data.smoked_today.saturating_add(1);
        self.data.total_smoked = self.data.total_smoked.saturating_add(1);
        self.data.last_smoked_ts = Some(now.timestamp());
        self.data.next_due_ts =
            compute_next_due_ts(now, self.data.smoked_today, daily_limit, wake_hour, sleep_hour);
        self.save();
        self.snapshot()
    }

    /// Postpones the current smoke permission by `mins` minutes (`"smoke:delay:15"`).
    pub fn delay_minutes(&mut self, now: DateTime<Local>, mins: u32) -> SmokeSnapshot {
        self.data.next_due_ts = Some(now.timestamp() + (mins.max(1) as i64) * 60);
        self.save();
        self.snapshot()
    }

    /// Records a skipped smoke break (`"smoke:skip"`), celebrating willpower and pushing
    /// the next permission a full paced interval away.
    pub fn record_skipped(
        &mut self,
        now: DateTime<Local>,
        daily_limit: u32,
        wake_hour: u8,
        sleep_hour: u8,
    ) -> SmokeSnapshot {
        self.roll_day_if_needed(now, true, daily_limit, wake_hour, sleep_hour);
        self.data.skipped_today = self.data.skipped_today.saturating_add(1);
        self.data.total_skipped = self.data.total_skipped.saturating_add(1);
        self.data.next_due_ts =
            compute_next_due_ts(now, self.data.smoked_today, daily_limit, wake_hour, sleep_hour);
        self.save();
        self.snapshot()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Datelike;

    fn local_at(y: i32, m: u32, d: u32, hh: u32, mm: u32) -> DateTime<Local> {
        let naive = NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(hh, mm, 0)
            .unwrap();
        Local
            .from_local_datetime(&naive)
            .earliest()
            .or_else(|| Local.from_local_datetime(&naive).latest())
            .unwrap()
    }

    #[test]
    fn logical_day_rolls_over_at_04_00_local() {
        let late_night = local_at(2026, 5, 10, 3, 59);
        let after_roll = local_at(2026, 5, 10, 4, 0);
        assert_eq!(active_date_key(late_night), "2026-05-09");
        assert_eq!(active_date_key(after_roll), "2026-05-10");

        let mut timer = SmokeTimer::from_data(SmokeTimerData::default(), local_at(2026, 5, 9, 22, 0));
        timer.record_smoked(local_at(2026, 5, 9, 23, 0), 10, 9, 23);
        assert_eq!(timer.data.smoked_today, 1);

        // 02:30 next calendar morning is still the same logical day
        assert!(!timer.roll_day_if_needed(local_at(2026, 5, 10, 2, 30), true, 10, 9, 23));
        assert_eq!(timer.data.smoked_today, 1);

        // 04:05 rolls over, archives previous day, resets today's counters
        assert!(timer.roll_day_if_needed(local_at(2026, 5, 10, 4, 5), true, 10, 9, 23));
        assert_eq!(timer.data.day, "2026-05-10");
        assert_eq!(timer.data.smoked_today, 0);
        assert_eq!(timer.data.skipped_today, 0);
        assert_eq!(timer.data.history.get("2026-05-09"), Some(&(1, 0)));
    }

    #[test]
    fn quota_pacing_stretches_and_exhausts_cleanly() {
        // 09:00 -> 23:00 = 14 hours = 50400s, limit = 10 -> 5040s (84 min)
        let t0 = local_at(2026, 5, 10, 9, 0);
        let due0 = compute_next_due_ts(t0, 0, 10, 9, 23).unwrap();
        assert_eq!(due0 - t0.timestamp(), 5040);

        // Smoke off-schedule immediately at 09:05 -> remaining = 49900+200 = 50100s / 9 = 5566s (> 5040s!)
        let t1 = local_at(2026, 5, 10, 9, 5);
        let due1 = compute_next_due_ts(t1, 1, 10, 9, 23).unwrap();
        assert!(due1 - t1.timestamp() > 5040, "off-schedule smoke must stretch remaining slots");

        // Exhaust quota -> None
        assert_eq!(compute_next_due_ts(t1, 10, 10, 9, 23), None);
        assert_eq!(compute_next_due_ts(t1, 12, 10, 9, 23), None);

        // Past sleep hour -> 15 min floor
        let late = local_at(2026, 5, 10, 23, 30);
        let due_late = compute_next_due_ts(late, 5, 10, 9, 23).unwrap();
        assert_eq!(due_late - late.timestamp(), MIN_INTERVAL_SEC);

        // Very small quota with huge remaining day -> 6 hour ceiling
        let morning = local_at(2026, 5, 10, 9, 0);
        let due_cap = compute_next_due_ts(morning, 0, 1, 9, 23).unwrap();
        assert_eq!(due_cap - morning.timestamp(), MAX_INTERVAL_SEC);
    }

    #[test]
    fn done_delay_skip_off_schedule_and_persistence_round_trip() {
        let t0 = local_at(2026, 5, 10, 12, 0);
        let mut timer = SmokeTimer::from_data(SmokeTimerData::default(), t0);
        timer.ensure_scheduled(t0, true, 5, 9, 23);
        let first_due = timer.data.next_due_ts.unwrap();
        assert!(!timer.is_due(t0, true, 5, 9, 23));

        // Advance past due time
        let at_due = DateTime::from_timestamp(first_due + 1, 0)
            .unwrap()
            .with_timezone(&Local);
        assert!(timer.is_due(at_due, true, 5, 9, 23));

        // Delay +15m
        let snap_delay = timer.delay_minutes(at_due, 15);
        assert_eq!(snap_delay.next_due_ts, Some(at_due.timestamp() + 900));
        assert!(!timer.is_due(at_due, true, 5, 9, 23));

        // Skip!
        let snap_skip = timer.record_skipped(at_due, 5, 9, 23);
        assert_eq!(snap_skip.skipped_today, 1);
        assert_eq!(snap_skip.total_skipped, 1);
        assert_eq!(snap_skip.smoked_today, 0);
        assert!(snap_skip.next_due_ts.unwrap() > at_due.timestamp());

        // Done / Smoked
        let snap_done = timer.record_smoked(at_due, 5, 9, 23);
        assert_eq!(snap_done.smoked_today, 1);
        assert_eq!(snap_done.total_smoked, 1);
        assert_eq!(snap_done.last_smoked_ts, Some(at_due.timestamp()));

        // Persistence round-trip via isolated test data_dir
        timer.save_to_disk().expect("save smoke_timer.json");
        let reloaded: SmokeTimerData = storage::read_local(STORE_FILE);
        assert_eq!(reloaded, timer.data);
    }

    #[test]
    fn history_is_bounded_to_30_days() {
        let start_date = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let mut timer = SmokeTimer::from_data(
            SmokeTimerData::default(),
            local_at(2026, 1, 1, 12, 0),
        );
        for offset in 0..40 {
            let d = start_date + Duration::days(offset);
            let dt = local_at(d.year(), d.month(), d.day(), 12, 0);
            timer.record_smoked(dt, 10, 9, 23);
        }
        // Roll one more day so the 40th day is archived too
        let end = start_date + Duration::days(40);
        timer.roll_day_if_needed(local_at(end.year(), end.month(), end.day(), 12, 0), true, 10, 9, 23);
        assert_eq!(timer.data.history.len(), MAX_HISTORY_DAYS);
        assert!(!timer.data.history.contains_key("2026-01-01"));
    }
}

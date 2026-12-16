use super::{TypingSession, TYPING_SESSION_GAP, TYPING_SESSION_MIN};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const ACTIVE_GAP: Duration = Duration::from_millis(1800);
const WINDOW: Duration = Duration::from_secs(3);
static SHORTCUT: AtomicBool = AtomicBool::new(false);

// Called by the shortcut editor and the native hotkey handlers, including
// Shift-only bindings. Never pass the key or the shortcut to the meter.
pub fn shortcut_input() {
    SHORTCUT.store(true, Ordering::Relaxed);
}

#[cfg(any(windows, test))]
pub(super) fn press_edge(was_down: &mut bool, state: u16) -> u32 {
    // The low bit can also catch a complete tap between two polls. Never
    // count repeat indications while the button was already held.
    let pressed = !*was_down && state & 0x8001 != 0;
    *was_down = state & 0x8000 != 0;
    u32::from(pressed)
}

#[derive(Default)]
pub(super) struct Meter {
    // Delay one poll so a UI shortcut callback can arrive after the poll.
    pending: Option<(Instant, u32)>,
    skip_release: bool,
    start: Option<Instant>,
    last: Option<Instant>,
    total: u32,
    recent: VecDeque<(Instant, u32)>,
    pub(super) finished: Option<TypingSession>,
}

impl Meter {
    pub(super) fn poll(&mut self, now: Instant, count: u32, modified: bool) {
        let shortcut = SHORTCUT.swap(false, Ordering::Relaxed);
        self.sample(now, count, modified, shortcut, cfg!(target_os = "macos"));
    }

    fn sample(
        &mut self,
        now: Instant,
        count: u32,
        modified: bool,
        shortcut: bool,
        release_based: bool,
    ) {
        let (at, mut presses) = self.pending.take().unwrap_or((now, 0));
        // Registered shortcuts fire on keyDown. On macOS their keyUp can
        // arrive much later. Consume only one stroke, even in a batch.
        if shortcut && count == 0 && presses > 0 {
            presses -= 1;
        } else if shortcut && release_based {
            self.skip_release = true;
        }
        let skip = self.skip_release || shortcut;
        if count > 0 {
            self.skip_release = false;
        }
        let accepted = if modified {
            0
        } else {
            count.saturating_sub(u32::from(skip))
        };
        self.pending = Some((now, accepted));
        if let (Some(start), Some(last)) = (self.start, self.last) {
            let gap = at.duration_since(last);
            if gap > ACTIVE_GAP {
                self.recent.clear();
            }
            if gap > TYPING_SESSION_GAP {
                let elapsed = last.duration_since(start);
                if elapsed >= TYPING_SESSION_MIN && self.total >= 20 {
                    self.finished = Some(TypingSession {
                        keys: self.total,
                        duration_ms: elapsed.as_millis() as u64,
                    });
                }
                self.start = None;
                self.last = None;
                self.total = 0;
            }
        }
        if presses == 0 {
            return;
        }
        self.start.get_or_insert(at);
        self.last = Some(at);
        self.total = self.total.saturating_add(presses);
        while self
            .recent
            .front()
            .is_some_and(|(t, _)| at.duration_since(*t) > WINDOW)
        {
            self.recent.pop_front();
        }
        self.recent.push_back((at, presses));
    }

    pub(super) fn live_cpm(&self, now: Instant) -> u32 {
        let (Some(&(first, initial)), Some(last)) = (self.recent.front(), self.last) else {
            return 0;
        };
        // Require actual sustained input. Waiting after two taps cannot activate typing.
        if now.duration_since(last) > ACTIVE_GAP
            || last.duration_since(first) < Duration::from_secs(2)
        {
            return 0;
        }
        let count = self.recent.iter().map(|(_, n)| *n).sum::<u32>();
        if count < 4 {
            return 0;
        }
        crate::daily_stats::cpm_of(
            (count - initial) as u64,
            last.duration_since(first).as_millis() as u64,
        )
        .min(1500)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_key_and_repeats_are_one_press_but_a_new_tap_counts() {
        let mut down = false;
        assert_eq!(press_edge(&mut down, 0x8001), 1);
        for _ in 0..400 {
            assert_eq!(press_edge(&mut down, 0x8001), 0);
        }
        assert_eq!(press_edge(&mut down, 1), 0);
        assert_eq!(press_edge(&mut down, 1), 1);
        assert_eq!(press_edge(&mut down, 0x8000), 1);
    }

    #[test]
    fn shortcut_callbacks_and_modifiers_do_not_start_a_session() {
        let t = Instant::now();
        let mut m = Meter::default();
        for n in 0..120 {
            let at = t + Duration::from_millis(n * 150);
            m.sample(at, 1, n % 3 == 0, n % 3 == 1, false);
            m.sample(at + Duration::from_millis(55), 0, false, n % 3 == 2, false);
        }
        assert_eq!(m.total, 0);
        assert!(m.start.is_none());
        assert!(m.finished.is_none());
    }

    #[test]
    fn delayed_shortcut_release_and_repeated_down_events_do_not_inflate_speed() {
        let t = Instant::now();
        let mut m = Meter::default();
        m.sample(t, 0, false, true, true);
        for n in 1..300 {
            m.sample(t + Duration::from_millis(n * 55), 0, false, false, true);
        }
        m.sample(t + Duration::from_secs(17), 1, false, false, true);
        m.sample(t + Duration::from_secs(18), 1, false, false, true);
        assert_eq!(m.total, 0);
        m.sample(t + Duration::from_secs(19), 0, false, false, true);
        assert_eq!(m.total, 1);
    }

    #[test]
    fn brief_taps_never_start_animation_after_the_fact() {
        let t = Instant::now();
        let mut m = Meter::default();
        m.sample(t, 1, false, false, false);
        m.sample(t + Duration::from_millis(500), 1, false, false, false);
        m.sample(t + Duration::from_secs(1), 0, false, false, false);
        assert_eq!(m.live_cpm(t + Duration::from_secs(2)), 0);
    }

    #[test]
    fn actual_intervals_drive_live_speed_and_pause_splits_bursts() {
        let t = Instant::now();
        let mut m = Meter::default();
        for n in 0..=50 {
            m.sample(t + Duration::from_millis(n * 200), 1, false, false, false);
        }
        m.sample(t + Duration::from_millis(10055), 0, false, false, false);
        assert_eq!(m.live_cpm(t + Duration::from_secs(10)), 300);
        assert_eq!(m.live_cpm(t + Duration::from_secs(12)), 0);
        m.sample(t + Duration::from_secs(13), 1, false, false, false);
        m.sample(t + Duration::from_secs(14), 0, false, false, false);
        let session = m.finished.take().unwrap();
        assert_eq!((session.keys, session.duration_ms), (51, 10_000));
        assert_eq!(m.total, 1);
        assert_eq!(m.live_cpm(t + Duration::from_secs(14)), 0);
    }
}

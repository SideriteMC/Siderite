//! Pacing for resident regions. Only a brand-new worker needs an initial
//! phase. Subsequent deadlines and catch-up stay on the engine's clock.
use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub(super) fn initial(now: Instant, interval: Duration, id: u64) -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    let epoch = *EPOCH.get_or_init(|| now);
    now + offset(now.saturating_duration_since(epoch), interval, id)
}

fn offset(elapsed: Duration, interval: Duration, id: u64) -> Duration {
    // Leave sprints and slow manual tick rates alone. Spread simultaneous
    // starts on a common time base, independent of the order jobs wake up.
    if interval.is_zero() || interval > Duration::from_millis(50) {
        return Duration::ZERO;
    }
    let period = interval.as_nanos() as u64;
    let phase = id.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 48;
    let target = period * phase / 65536;
    let position = (elapsed.as_nanos() % u128::from(period)) as u64;
    Duration::from_nanos((target + period - position) % period)
}

pub(super) enum Wait {
    Notify(Duration),
    Precise(Duration),
}

pub(super) fn wait(remaining: Duration, poll: Duration, windows: bool) -> Wait {
    // A Windows condvar timeout may round up by a scheduler quantum,
    // including while loading. Wake in time for the final short sleeps.
    let limit = if windows {
        if remaining <= Duration::from_millis(17) {
            return Wait::Precise(remaining.min(poll).min(Duration::from_millis(2)));
        }
        remaining - Duration::from_millis(16)
    } else {
        remaining
    };
    Wait::Notify(limit.min(poll))
}

/// Time to leave clear before a scheduled tick. A chunk completion pass
/// that ran long raises the guard immediately. Short passes lower it again.
#[derive(Default)]
pub(super) struct PumpBudget(Duration);

impl PumpBudget {
    pub(super) fn fits(&self, remaining: Duration) -> bool {
        remaining > self.0 + Duration::from_millis(1)
    }

    pub(super) fn observe(&mut self, took: Duration) {
        self.0 = took.max(self.0 - self.0 / 4).min(super::PUMP_PERIOD);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const TICK: Duration = Duration::from_millis(50);

    #[test]
    fn concurrent_starts_get_separate_phases_and_keep_them_across_wake_times() {
        let mut starts = (1..=8)
            .map(|id| {
                let first = offset(Duration::ZERO, TICK, id);
                let later = Duration::from_millis(id * 19);
                let next = offset(later, TICK, id);
                assert!(first < TICK && next < TICK);
                assert_eq!(
                    (later + next).as_nanos() % TICK.as_nanos(),
                    first.as_nanos()
                );
                first
            })
            .collect::<Vec<_>>();
        starts.sort_unstable();
        assert!(
            starts
                .windows(2)
                .all(|p| p[1] - p[0] > Duration::from_millis(2))
        );
        assert_eq!(offset(TICK, Duration::ZERO, 3), Duration::ZERO);
        assert_eq!(offset(TICK, Duration::from_secs(1), 3), Duration::ZERO);
    }

    #[test]
    fn loading_and_idle_waits_respect_both_deadlines() {
        let ms = Duration::from_millis;
        assert!(matches!(wait(ms(21), ms(10), true), Wait::Notify(t) if t == ms(5)));
        assert!(matches!(wait(ms(6), ms(1), true), Wait::Precise(t) if t == ms(1)));
        assert!(matches!(wait(ms(1), ms(9), true), Wait::Precise(t) if t == ms(1)));
        assert!(matches!(wait(ms(6), ms(10), false), Wait::Notify(t) if t == ms(6)));
    }

    #[test]
    fn long_chunk_passes_protect_the_next_tick_then_release_the_margin() {
        let mut budget = PumpBudget::default();
        let room = Duration::from_millis(5);
        assert!(budget.fits(room));
        budget.observe(Duration::from_millis(30));
        assert!(!budget.fits(room));
        assert!(budget.fits(TICK));
        for _ in 0..5 {
            budget.observe(Duration::from_millis(1));
        }
        assert!(budget.fits(room));
    }
}

use super::{FixedStep, SAMPLES};

/// How long tick-end stamps are kept for `/tps` (its longest window, plus a
/// margin so the window's coverage is still visible at the edge).
const TICK_END_RETAIN: std::time::Duration = std::time::Duration::from_secs(15 * 60 + 10);
/// The `/tps` windows, shortest first.
pub const TPS_WINDOWS: [std::time::Duration; 3] = [
    std::time::Duration::from_secs(60),
    std::time::Duration::from_secs(5 * 60),
    std::time::Duration::from_secs(15 * 60),
];

/// The colour of a TPS value: green at 19 or more, yellow at 15 or more,
/// red below (Purpur's tiers).
pub fn tps_color(tps: f64) -> u32 {
    if tps >= 19.0 {
        crate::text::GREEN
    } else if tps >= 15.0 {
        crate::text::YELLOW
    } else {
        crate::text::RED
    }
}

/// The colour of an MSPT value against the tick budget: green while a tick
/// uses at most half of it, yellow up to the whole budget, red beyond it.
pub fn mspt_color(mspt_ms: f64, budget_ms: f64) -> u32 {
    let budget = budget_ms.max(1e-9);
    if mspt_ms <= budget / 2.0 {
        crate::text::GREEN
    } else if mspt_ms <= budget {
        crate::text::YELLOW
    } else {
        crate::text::RED
    }
}

/// The colour of a ping in milliseconds: green up to 100, yellow up to 250,
/// red beyond.
pub fn ping_color(ping_ms: i32) -> u32 {
    if ping_ms <= 100 {
        crate::text::GREEN
    } else if ping_ms <= 250 {
        crate::text::YELLOW
    } else {
        crate::text::RED
    }
}

/// Ticks per second over `window` from tick-end stamps (`ends`, oldest
/// first, possibly pruned) whose first-ever stamp is `started`, at `now`.
/// A history that began inside the window is averaged over its own span
/// (so a just-started server reads its rate, not a fraction of the window);
/// an older one is the stamps inside the window over the whole window.
fn tps_over(
    ends: &[std::time::Duration],
    started: Option<std::time::Duration>,
    now: std::time::Duration,
    window: std::time::Duration,
) -> f64 {
    let Some(started) = started else {
        return 0.0;
    };
    let window_start = now.checked_sub(window).unwrap_or_default();
    let in_window = ends
        .iter()
        .filter(|&&t| t > window_start && t <= now)
        .count();
    if started >= window_start {
        let span = now.checked_sub(started).unwrap_or_default();
        let span_s = span.as_secs_f64();
        if in_window < 2 || span_s <= 0.0 {
            0.0
        } else {
            (in_window - 1) as f64 / span_s
        }
    } else {
        in_window as f64 / window.as_secs_f64()
    }
}

impl FixedStep {
    /// Keep a tick-end stamp, dropping the ones older than the longest
    /// `/tps` window (plus its margin) behind it.
    pub(super) fn push_tick_end(&mut self, end: std::time::Duration) {
        if self.first_tick_end.is_none() {
            self.first_tick_end = Some(end);
        }
        self.tick_ends.push_back(end);
        while self
            .tick_ends
            .front()
            .is_some_and(|&t| end.checked_sub(t).is_some_and(|age| age > TICK_END_RETAIN))
        {
            self.tick_ends.pop_front();
        }
    }
    /// Ticks per second over the last 1, 5 and 15 minutes, from the
    /// tick-end stamps `record` keeps (wall time, so a server's rate is
    /// measured between its ticks finishing, across pauses and freezes).
    pub fn tps_averages(&self) -> [f64; 3] {
        let now = self.epoch.elapsed();
        let ends: &[std::time::Duration] = self.tick_ends.as_slices().0;
        // The deque can be in two slices after wraps; fall back to a copy
        // only then (the common case is one slice).
        let owned;
        let ends = if self.tick_ends.as_slices().1.is_empty() {
            ends
        } else {
            owned = self.tick_ends.iter().copied().collect::<Vec<_>>();
            &owned
        };
        TPS_WINDOWS.map(|w| tps_over(ends, self.first_tick_end, now, w))
    }
    /// The recorded durations of the last 100 ticks (`tick_times` without
    /// the zero slots a young clock has not filled yet).
    pub fn recent_tick_times(&self) -> Vec<u64> {
        let times = self.tick_times();
        let recorded = (self.tick_count.max(0) as usize).min(SAMPLES);
        if self.tick_count >= SAMPLES as i64 {
            times
        } else {
            times[..recorded].to_vec()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `/tps` windows: a full window counts its stamps over the window; a
    /// history younger than the window averages over its own span, so a
    /// server up for thirty seconds at 20 TPS reads 20, not 10.
    #[test]
    fn tps_windows_average_full_and_partial_histories() {
        let ends: Vec<std::time::Duration> = (1..=19_200)
            .map(|i| std::time::Duration::from_millis(i * 50))
            .collect();
        let started = ends.first().copied();
        let now = std::time::Duration::from_millis(19_200 * 50);
        for window in TPS_WINDOWS {
            let tps = tps_over(&ends, started, now, window);
            assert!((tps - 20.0).abs() < 0.05, "{window:?}: {tps}");
        }
        // Thirty seconds in: every window is partial but reads the rate.
        let young = &ends[..600];
        let young_now = std::time::Duration::from_millis(600 * 50);
        for window in TPS_WINDOWS {
            let tps = tps_over(young, young.first().copied(), young_now, window);
            assert!((tps - 20.0).abs() < 0.05, "{window:?}: {tps}");
        }
        // No stamp yet, and a single stamp, have no rate.
        assert_eq!(tps_over(&[], None, now, TPS_WINDOWS[0]), 0.0);
        assert_eq!(
            tps_over(&ends[..1], ends.first().copied(), now, TPS_WINDOWS[0]),
            0.0
        );
        // A minute's pause: the 1-minute window holds only the stamps after
        // it (200 of 60 s), while the still-young 5-minute window averages
        // the whole span (799 intervals over 100 s).
        let mut paused = young.to_vec();
        paused.extend((1..=200).map(|i| std::time::Duration::from_millis(90_000 + i * 50)));
        let paused_now = std::time::Duration::from_millis(100_000);
        let one = tps_over(&paused, paused.first().copied(), paused_now, TPS_WINDOWS[0]);
        assert!((one - 200.0 / 60.0).abs() < 0.05, "{one}");
        let five = tps_over(&paused, paused.first().copied(), paused_now, TPS_WINDOWS[1]);
        assert!((five - 799.0 / 100.0).abs() < 0.05, "{five}");
    }

    #[test]
    fn health_colours_follow_the_tps_tiers() {
        assert_eq!(tps_color(20.0), crate::text::GREEN);
        assert_eq!(tps_color(19.0), crate::text::GREEN);
        assert_eq!(tps_color(18.99), crate::text::YELLOW);
        assert_eq!(tps_color(15.0), crate::text::YELLOW);
        assert_eq!(tps_color(14.99), crate::text::RED);
        assert_eq!(mspt_color(25.0, 50.0), crate::text::GREEN);
        assert_eq!(mspt_color(25.01, 50.0), crate::text::YELLOW);
        assert_eq!(mspt_color(50.0, 50.0), crate::text::YELLOW);
        assert_eq!(mspt_color(50.01, 50.0), crate::text::RED);
        assert_eq!(ping_color(100), crate::text::GREEN);
        assert_eq!(ping_color(101), crate::text::YELLOW);
        assert_eq!(ping_color(250), crate::text::YELLOW);
        assert_eq!(ping_color(251), crate::text::RED);
    }

    #[test]
    fn tick_end_stamps_prune_past_the_retention_but_keep_the_first() {
        let mut clock = FixedStep::new(false);
        for s in [0u64, 60, 120, 16 * 60, 17 * 60] {
            clock.push_tick_end(std::time::Duration::from_secs(s));
        }
        assert_eq!(clock.first_tick_end, Some(std::time::Duration::ZERO));
        let kept: Vec<std::time::Duration> = clock.tick_ends.iter().copied().collect();
        assert_eq!(
            kept,
            [
                std::time::Duration::from_secs(120),
                std::time::Duration::from_secs(16 * 60),
                std::time::Duration::from_secs(17 * 60),
            ],
            "stamps older than the retention behind the last one are pruned"
        );
    }
}

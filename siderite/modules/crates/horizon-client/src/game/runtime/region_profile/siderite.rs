//! Collect per-region outliers without logging on a worker or storing every tick.
use std::time::Duration;

#[derive(Default)]
pub(super) struct Spikes {
    pub(super) slow: usize,
    pub(super) late_only: usize,
    pub(super) peak: Duration,
    pub(super) lag: Duration,
    pub(super) cpu: Option<Duration>,
    pub(super) phase: usize,
    pub(super) phase_wall: Duration,
    pub(super) save_peak: Duration,
}

impl Spikes {
    pub(super) fn record(
        &mut self,
        interval: Duration,
        lag: Duration,
        took: Duration,
        wall: &[Duration],
        cpu: Option<&[Duration]>,
    ) {
        if interval.is_zero() {
            return;
        }
        if took > interval {
            self.slow += 1;
        } else if lag + took > interval {
            self.late_only += 1;
        }
        if took > self.peak {
            self.peak = took;
            self.lag = lag;
            self.cpu = cpu.map(|parts| parts.iter().sum());
            if let Some((index, &duration)) = wall.iter().enumerate().max_by_key(|(_, t)| **t) {
                self.phase = index;
                self.phase_wall = duration;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_start_and_a_long_tick_are_counted_once_each() {
        let ms = Duration::from_millis;
        let mut s = Spikes::default();
        s.record(ms(50), ms(10), ms(40), &[ms(40), ms(0)], None);
        s.record(
            ms(50),
            ms(5),
            ms(70),
            &[ms(10), ms(60)],
            Some(&[ms(6), ms(20)]),
        );
        s.record(ms(50), ms(100), ms(25), &[ms(20), ms(5)], None);
        s.record(ms(0), ms(0), ms(100), &[ms(100), ms(0)], None);
        assert_eq!((s.slow, s.late_only), (1, 1));
        assert_eq!((s.peak, s.lag, s.cpu), (ms(70), ms(5), Some(ms(26))));
        assert_eq!((s.phase, s.phase_wall), (1, ms(60)));
    }
}

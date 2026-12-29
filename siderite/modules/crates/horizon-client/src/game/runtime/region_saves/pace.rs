//! Bound the burst of file creation on a crowded server. Only a background
//! player writer waits. A synchronous save or transfer releases the entire FIFO.
use std::sync::{Condvar, Mutex};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

pub(super) fn spread(players: usize, regions: usize) -> Duration {
    if regions < 2 || players / regions < 8 {
        return Duration::ZERO;
    }
    // Never exceed the normal region save stagger limit of two seconds.
    Duration::from_millis(2 * players.min(1000) as u64)
}

pub(super) struct Schedule {
    owner: ThreadId,
    start: Instant,
    stride: Duration,
    drain: Mutex<bool>,
    wake: Condvar,
}

impl Schedule {
    pub(super) fn new(players: usize) -> Self {
        Self {
            owner: thread::current().id(),
            start: Instant::now(),
            // One player per game tick at most in delay. Even a very large
            // queue has no scheduled wait past six seconds from submission.
            stride: (Duration::from_secs(6) / players.clamp(1, u32::MAX as usize) as u32)
                .min(Duration::from_millis(50)),
            drain: Mutex::new(false),
            wake: Condvar::new(),
        }
    }

    pub(super) fn wait(&self, index: usize) {
        // Upstream can fall back to writing inline when thread creation fails.
        if index == 0 || self.owner == thread::current().id() {
            return;
        }
        let target = self
            .stride
            .saturating_mul(index.min(u32::MAX as usize) as u32);
        let remaining = target.saturating_sub(self.start.elapsed());
        if !remaining.is_zero() {
            let drain = self
                .drain
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            drop(
                self.wake
                    .wait_timeout_while(drain, remaining, |drain| !*drain)
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
            );
        }
    }

    pub(super) fn release(&self) {
        *self
            .drain
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
        self.wake.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, mpsc};

    #[test]
    fn large_rounds_are_spread_within_the_existing_limit() {
        assert_eq!(spread(1000, 1), Duration::ZERO);
        assert_eq!(spread(31, 4), Duration::ZERO);
        assert!(spread(320, 4) > Duration::ZERO);
        assert!(spread(usize::MAX, 8) <= Duration::from_secs(2));
    }

    #[test]
    fn a_flush_cancels_waits_for_the_entire_queue() {
        let schedule = Arc::new(Schedule::new(1000));
        let (tx, rx) = mpsc::channel();
        let writer = schedule.clone();
        let handle = thread::spawn(move || {
            writer.wait(900);
            writer.wait(999);
            tx.send(()).unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_millis(20)).is_err());
        schedule.release();
        rx.recv_timeout(Duration::from_secs(1)).unwrap();
        handle.join().unwrap();
    }
}

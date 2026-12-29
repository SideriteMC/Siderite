use super::*;

impl Game<'_> {
    /// Spread ordinary dedicated chunk snapshots across ticks. The final pass
    /// still runs Horizon's entire save transaction. Leave region ownership,
    /// provenance fences and native save callbacks to their single transaction.
    pub(in crate::game) fn siderite_autosave(&mut self) -> Result<bool> {
        if self.is_dedicated_server()
            && !self.regions.worker
            && !self.regions_hold_levels()
            && !self.has_active_resident_regions()
            && !self
                .lan
                .as_ref()
                .is_some_and(|host| host.hub.provenance_host().is_some())
            && mod_api::__private::mods().is_empty()
            && self.save.storage_failure().is_none()
            && self.ticks_until_autosave > -100
        {
            let dirty = self.world.modified.len();
            let growth = if self.ticks_until_autosave == 0 {
                0
            } else {
                dirty.saturating_sub(self.autosave_remaining)
            };
            let queued = self.save.active_chunk_writes();
            let cap = autosave_batch_limit(queued, growth);
            if cap == 0 && dirty != 0 {
                // Don't block the tick on SaveDir's writer barrier. Leave all
                // keys dirty. The ordinary full transaction still runs by
                // tick 100, or immediately on a flush or shutdown.
                self.autosave_remaining = dirty;
                return Ok(false);
            }
            if dirty > cap {
                self.admit_level_save()?;
                self.sync_dirty_tick_chunks();
                self.restore_failed_chunks();
                let mut keys: Vec<_> = self.world.modified.iter().copied().collect();
                if save_batch(&mut keys, Some(cap)) {
                    self.save_moved_items(|_, _, _| true);
                    horizon_client::spans::time("siderite_autosave_batch", || {
                        self.queue_snapshot_batch(&keys, &FxHashSet::default(), false)
                    })?;
                    self.autosave_remaining = self.world.modified.len();
                    return Ok(false);
                }
            }
        }
        self.save_game_if_storage_healthy(false).map(|_| true)
    }
}

// Keep ordinary snapshot work small enough to leave room for gameplay.
// Aim to drain a backlog of 3,200 chunks within the 100-tick window.
const NORMAL_BATCH: usize = 32;
const AUTOSAVE_PASS_CHUNKS: usize = 2048;

/// Once the queue approaches its blocking threshold, let the workers catch
/// up before another submission. The writer admits a batch at a time.
fn autosave_batch_limit(queued: usize, growth: usize) -> usize {
    let capacity = horizon_client::save::MAX_ASYNC_CHUNK_WRITES;
    let reserve = capacity / 4;
    if queued >= capacity - reserve {
        return 0;
    }
    // Under sustained exploration, cover new edits plus a share of the
    // backlog. Only a growing backlog needs more than the normal batch.
    let extra = growth.min(reserve).max(NORMAL_BATCH);
    growth.saturating_add(extra).min(AUTOSAVE_PASS_CHUNKS)
}

#[test]
fn autosave_drain_keeps_space_for_unloads_and_finishes_under_sustained_edits() {
    let capacity = horizon_client::save::MAX_ASYNC_CHUNK_WRITES;
    assert!(autosave_batch_limit(60, 0) + 60 < capacity);
    let mut dirty = 8000usize;
    for _ in 0..100 {
        let cap = autosave_batch_limit(80, 600);
        dirty = (dirty + 600).saturating_sub(cap);
        if dirty == 0 {
            break;
        }
    }
    assert_eq!(dirty, 0);
    assert_eq!(autosave_batch_limit(0, usize::MAX), AUTOSAVE_PASS_CHUNKS);
}

#[test]
fn a_backlogged_writer_pauses_then_resumes_in_small_batches() {
    let capacity = horizon_client::save::MAX_ASYNC_CHUNK_WRITES;
    assert_eq!(autosave_batch_limit(capacity, 0), 0);
    assert_eq!(autosave_batch_limit(capacity - 1, 200), 0);
    let mut dirty = 640;
    let mut passes = 0;
    while dirty > 0 && passes < 100 {
        let n = autosave_batch_limit(0, 0).min(dirty);
        assert!(n + 64 < capacity / 2);
        dirty -= n;
        passes += 1;
    }
    assert_eq!(dirty, 0);
    assert!(passes > 2);
}

/// Keep the same lexicographically first chunks as a full sort, but only
/// sort the batch we're saving now. A bounded pass can leave thousands of
/// dirty chunks in the set for subsequent ticks.
pub(super) fn save_batch(keys: &mut Vec<(i32, i32)>, cap: Option<usize>) -> bool {
    let more = cap.is_some_and(|cap| keys.len() > cap);
    if let Some(cap) = cap.filter(|&cap| cap <= keys.len() / 2 && more) {
        if cap > 0 {
            keys.select_nth_unstable(cap);
        }
        keys.truncate(cap);
        keys.sort_unstable();
    } else {
        keys.sort_unstable();
        keys.truncate(cap.unwrap_or(usize::MAX));
    }
    more
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_batch_matches_full_sort_and_preserves_the_more_flag() {
        let keys: Vec<_> = (0..100)
            .rev()
            .map(|n| ((n * 17) % 29 - 14, n - 50))
            .collect();
        for input in [&keys[..], &keys[..0]] {
            let mut sorted = input.to_vec();
            sorted.sort_unstable();
            for cap in [None, Some(0), Some(1), Some(27), Some(100), Some(101)] {
                let mut actual = input.to_vec();
                let limit = cap.unwrap_or(usize::MAX);
                assert_eq!(save_batch(&mut actual, cap), input.len() > limit);
                assert_eq!(actual, sorted[..sorted.len().min(limit)]);
            }
        }
    }
}

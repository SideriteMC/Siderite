//! A routine region save can spend seconds waiting for hundreds of player
//! files. Take the same tick's immutable snapshots, then collect completion
//! on a later tick. No thread borrows a guest or world across the boundary.
use super::{Game, RegionAbandoned, RegionSaveStep, Result};
use crate::game::stats;
use horizon_client::lan::playerdata;
use std::sync::Arc;

#[path = "pace.rs"]
mod pace;

#[derive(Default)]
pub(in crate::game) struct PlayerBatch {
    pub(super) routine: Option<u64>,
    pub(in crate::game) pending: Option<u64>,
    schedule: Option<Arc<pace::Schedule>>,
}

impl PlayerBatch {
    pub(in crate::game) fn release(&mut self) {
        if let Some(schedule) = self.schedule.take() {
            schedule.release();
        }
    }
}

impl Game<'_> {
    pub(super) fn player_save_window(&self, count: usize) -> std::time::Duration {
        if self.is_dedicated_server()
            && mod_api::__private::mods().is_empty()
            && let Some(host) = &self.lan
            && host.hub.provenance_host().is_none()
        {
            return pace::spread(host.hub.away.len(), count);
        }
        std::time::Duration::ZERO
    }

    pub(in crate::game) fn save_region_tick(&mut self) {
        if let RegionSaveStep::Failed(e) = self.try_save_region_step(true) {
            log::warn!("region save failed for {}: {e}", self.dim.id());
        }
    }

    /// The sender must finish its snapshots before another game can save
    /// these players. Stop, logout and explicit saves already have barriers.
    pub(in crate::game) fn drain_region_players(&mut self) {
        if self.regions.saves.players.pending.is_some() {
            self.flush_pending_save_for_landing();
        }
    }

    /// False leaves the round due. Neither its public completion counter nor
    /// the portal arrival ledger advances while any player write is outstanding.
    pub(super) fn save_region_step(&mut self, round: u64, flush: bool, tick: bool) -> Result<bool> {
        if let Some(started) = self.regions.saves.players.pending {
            let replaced = started != round || flush;
            if !self.finish_player_autosaves(!tick || replaced)? {
                return Ok(false);
            }
            self.regions.saves.players.pending = None;
            if !self.region_write_allowed() {
                return Err(RegionAbandoned.into());
            }
            if !replaced {
                // Inbound entities from an older round may have arrived after
                // the level pass. Write them before acknowledging this round.
                if self.regions.saves.resave {
                    self.save_entities(false)?;
                }
                return Ok(true);
            }
        }
        self.save_region_level(flush)?;
        if tick
            && !flush
            && self.regions.saves.players.routine == Some(round)
            && self.queue_region_players()
        {
            self.regions.saves.players.pending = Some(round);
            return Ok(false);
        }
        self.save_region_players()?;
        Ok(true)
    }

    fn queue_region_players(&mut self) -> bool {
        if !self.is_dedicated_server()
            || !self.region_write_allowed()
            || !mod_api::__private::mods().is_empty()
        {
            return false;
        }
        let Some(host) = self.lan.as_ref() else {
            return false;
        };
        if host.owner.is_some() || host.hub.provenance_host().is_some() || host.hub.guests.len() < 8
        {
            return false;
        }
        let root = &self.world_root;
        let schedule = Arc::new(pace::Schedule::new(host.hub.guests.len()));
        self.regions.saves.players.schedule = Some(schedule.clone());
        for (index, g) in host
            .hub
            .guests
            .iter()
            .filter(|g| g.placed && g.participates_in_player_simulation())
            .enumerate()
        {
            let schedule = schedule.clone();
            let uuid = playerdata::uuid_ints(g.uuid);
            let play = host.play.get(&g.conn).filter(|_| !g.released);
            let counters = play
                .and_then(|p| p.stats.snapshot_for_save())
                .map(|json| (stats::player_json(root, "stats", uuid), json));
            let advancements =
                (play.is_some() && !g.advancements_read_failed && !self.adv.tree.list.is_empty())
                    .then(|| {
                        (
                            stats::player_json(root, "advancements", uuid),
                            g.advancements
                                .to_json(&self.adv.tree, horizon_world::WORLD_DATA_VERSION),
                        )
                    });
            self.player_autosaves
                .enqueue_with_records(g, root, move |abandoned| {
                    if !abandoned
                        .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
                    {
                        schedule.wait(index);
                    }
                    for (path, json) in [counters, advancements].into_iter().flatten() {
                        if let Err(e) = stats::write_player_json_fenced(&path, &json, abandoned) {
                            log::warn!("{e}");
                        }
                    }
                });
        }
        true
    }
}

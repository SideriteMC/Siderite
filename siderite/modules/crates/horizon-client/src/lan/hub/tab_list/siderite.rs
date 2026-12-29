//! One immutable roster per pass. Compare clients outside the shared
//! locks, then use the ordinary revision guard immediately before sending.
use super::{FxHashMap, Ordering, Shared, SharedNames, Sight, play};
use std::sync::{Arc, atomic::AtomicI32};

struct Entry {
    uuid: u128,
    conn: u32,
    info: play::PlayerInfo,
    latency: Arc<AtomicI32>,
}

pub(super) struct Snapshot {
    pub(super) revision: u64,
    pub(super) names_revision: u64,
    names: SharedNames,
    entries: Vec<Entry>,
    newest: FxHashMap<u128, u32>,
}

impl Snapshot {
    pub(super) fn get<'a>(slot: &'a mut Option<Self>, shared: &Shared) -> &'a Self {
        if slot.as_ref().is_none_or(|s| {
            s.revision != shared.roster_revision() || s.names_revision != shared.names_revision()
        }) {
            // Same lock order as roster_seen. Do not copy the per-client
            // scoreboard, place, or outbound queues into the snapshot.
            let roster = shared.roster.lock().unwrap();
            let names = shared.names.lock().unwrap();
            let mut newest = FxHashMap::default();
            newest.reserve(roster.len());
            for e in roster.iter() {
                let conn = newest.entry(e.uuid).or_insert(e.conn);
                *conn = (*conn).max(e.conn);
            }
            *slot = Some(Self {
                revision: shared.roster_revision(),
                names_revision: shared.names_revision(),
                names: SharedNames {
                    hidden: names.hidden.clone(),
                    node_hidden: names.node_hidden.clone(),
                    ..Default::default()
                },
                entries: roster
                    .iter()
                    .filter(|e| newest[&e.uuid] == e.conn)
                    .map(|e| {
                        #[cfg(test)]
                        super::ENTRIES_READ.set(super::ENTRIES_READ.get() + 1);
                        Entry {
                            uuid: e.uuid,
                            conn: e.conn,
                            info: e.info_now(),
                            latency: Arc::clone(&e.latency),
                        }
                    })
                    .collect(),
                newest,
            });
        }
        slot.as_ref().unwrap()
    }

    pub(super) fn reconcile(
        &self,
        viewer: &Sight<'_>,
        listed: &super::FxHashSet<u128>,
        sent: &mut FxHashMap<u128, u32>,
    ) -> Vec<(u128, bool, Option<(u32, play::PlayerInfo)>)> {
        let mut wrong = Vec::new();
        for e in self.entries.iter().filter(|e| e.uuid != viewer.uuid) {
            let has = listed.contains(&e.uuid);
            let old = has && sent.get(&e.uuid).is_some_and(|&conn| conn != e.conn);
            let seen = self.names.shows(e.uuid, viewer);
            if has != seen || old {
                let add = seen.then(|| {
                    let mut info = e.info.clone();
                    info.latency = Some(e.latency.load(Ordering::Relaxed));
                    (e.conn, info)
                });
                wrong.push((e.uuid, old, add));
            } else if has {
                sent.insert(e.uuid, e.conn);
            }
        }
        wrong.extend(
            sent.keys()
                .filter(|&id| {
                    (*id == viewer.uuid || !self.newest.contains_key(id)) && listed.contains(id)
                })
                .map(|&id| (id, false, None)),
        );
        wrong
    }
}

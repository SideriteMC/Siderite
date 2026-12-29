//! Share the collision bodies across a batch of inbound actions. Unlike
//! tick_guests, packets can change a player without entering a guest turn.
use super::{BUILDING_CACHE, GuestList, HubBodies, built_bodies, refresh_bodies};
use std::cell::Cell;

thread_local! {
    static BATCH: Cell<bool> = const { Cell::new(false) };
}

pub(in crate::game) struct PacketBatch(bool);

impl PacketBatch {
    pub(in crate::game) fn enter() -> Self {
        Self(BATCH.replace(true))
    }
}

impl Drop for PacketBatch {
    fn drop(&mut self) {
        BATCH.set(self.0);
        if !self.0 {
            BUILDING_CACHE.with(|slot| slot.borrow_mut().take());
        }
    }
}

pub(super) fn packet_bodies(guests: &GuestList) -> Option<HubBodies> {
    if !BATCH.get() || guests.len() <= 8 {
        return None;
    }
    BUILDING_CACHE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot
            .as_ref()
            .is_none_or(|(layout, _)| *layout != guests.layout())
        {
            *slot = Some(built_bodies(guests));
        }
        let entry = slot.as_ref().unwrap();
        refresh_bodies(guests, entry);
        Some(entry.1.clone())
    })
}

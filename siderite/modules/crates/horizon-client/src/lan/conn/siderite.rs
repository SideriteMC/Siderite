//! Project a player-info change against each connection's actual outgoing
//! tab list. The common full-list case borrows that list and shares the body.
use super::{Body, PlayerSender, play, tab_changes};
use std::{borrow::Cow, sync::Arc};

pub(in crate::lan) struct TabUpdate<'a> {
    update: &'a play::PlayerInfoUpdate,
    ids: Arc<[u128]>,
    whole: Body,
}

impl<'a> TabUpdate<'a> {
    pub(in crate::lan) fn new(update: &'a play::PlayerInfoUpdate) -> Self {
        Self {
            update,
            ids: update.entries.iter().map(|e| e.uuid).collect(),
            whole: Body::shared(play::Clientbound::PlayerInfoUpdate(update.clone()).encode()),
        }
    }

    // None means every entry is visible. Retain the wire order (including
    // duplicates) when a viewer needs a subset. Don't send under either lock.
    fn subset(&self, sender: &PlayerSender) -> Option<Vec<play::PlayerInfo>> {
        // Same lock order and projection as PlayerSender::tab_list. Only a
        // pending add, remove or reconfiguration needs a private set.
        let held = sender.held();
        let mut tab = sender.tab();
        let mut listed = Cow::Borrowed(&tab.listed);
        for change in &tab.ruling {
            change.apply(listed.to_mut());
        }
        tab_changes(&held, |change| {
            change.apply(listed.to_mut());
        });
        // Never cache a projected set. Rulings can cancel additions and
        // removals, and note_tab invalidates the proof on each actual edit.
        let cacheable = self.update.actions == 16 && matches!(listed, Cow::Borrowed(_));
        if cacheable && tab.complete_latency.as_deref() == Some(self.ids.as_ref()) {
            return None;
        }
        let Some(first) = self.ids.iter().position(|id| !listed.contains(id)) else {
            if cacheable {
                tab.complete_latency = Some(Arc::clone(&self.ids));
            }
            return None;
        };
        let mut entries = self.update.entries[..first].to_vec();
        entries.extend(
            self.update.entries[first + 1..]
                .iter()
                .filter(|e| listed.contains(&e.uuid))
                .cloned(),
        );
        Some(entries)
    }

    pub(in crate::lan) fn send(&self, sender: &PlayerSender) {
        match self.subset(sender) {
            None => sender.send_many([self.whole.clone()]),
            Some(entries) if !entries.is_empty() => {
                let packet = play::PlayerInfoUpdate {
                    actions: self.update.actions,
                    entries,
                };
                sender.send(play::Clientbound::PlayerInfoUpdate(packet).encode());
            }
            Some(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_verified_list_does_not_expose_a_removed_player() {
        let (tx, _rx) = mpsc::channel();
        let sender = PlayerSender::new(tx, Arc::default());
        let mut packet = play::PlayerInfoUpdate {
            actions: 16,
            entries: vec![play::PlayerInfo {
                uuid: 1,
                latency: Some(5),
                ..Default::default()
            }],
        };
        sender.tab().listed.insert(1);
        assert!(TabUpdate::new(&packet).subset(&sender).is_none());
        packet.entries[0].uuid = 2;
        assert!(TabUpdate::new(&packet).subset(&sender).unwrap().is_empty());
        packet.entries[0].uuid = 1;
        sender.send(
            play::Clientbound::PlayerInfoRemove(play::PlayerInfoRemove { uuids: vec![1] }).encode(),
        );
        assert!(TabUpdate::new(&packet).subset(&sender).unwrap().is_empty());
    }

    #[test]
    fn queued_removal_follows_pending_add_and_preserves_wire_order() {
        let (tx, _rx) = mpsc::channel();
        let sender = PlayerSender::new(tx, Arc::default());
        let packet = play::PlayerInfoUpdate {
            actions: 16,
            entries: [3, 1, 2, 1]
                .into_iter()
                .map(|uuid| play::PlayerInfo {
                    uuid,
                    latency: Some(50),
                    ..Default::default()
                })
                .collect(),
        };
        let update = TabUpdate::new(&packet);
        assert!(update.subset(&sender).unwrap().is_empty());
        sender.tab().listed.extend([1, 3]);
        sender.tab().ruling.push(super::super::TabChange::Add(2));
        assert!(update.subset(&sender).is_none());
        let _hold = super::super::Holding::start();
        sender.send(
            play::Clientbound::PlayerInfoRemove(play::PlayerInfoRemove { uuids: vec![2, 3] })
                .encode(),
        );
        let selected = update.subset(&sender).unwrap();
        assert_eq!(
            selected,
            [packet.entries[1].clone(), packet.entries[3].clone()]
        );
        assert!(sender.has_tab_entry(3));
    }
}

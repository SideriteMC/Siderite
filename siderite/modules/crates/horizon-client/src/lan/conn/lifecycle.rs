//! Ordered connection events use the bounded ingress while it has space.
//! The reserved slot is a fallback so a full packet queue cannot strand a guest.
use crate::lan::NetEvent;
use crate::net::ingress::{Producer, Refusal, Refused};

pub(super) fn publish(
    events: &Producer<NetEvent>,
    event: NetEvent,
) -> Result<(), Refused<NetEvent>> {
    match events.send(event) {
        Err(Refused {
            reason: Refusal::Pressure,
            value,
        }) => events.send_over_budget(value),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, thread, time::Duration};

    #[test]
    fn a_departing_crowd_can_publish_while_the_reserved_slot_is_occupied() {
        let (events, inbox) = crate::lan::event_channel();
        events
            .send_over_budget(NetEvent::Left(0, "Disconnected".into()))
            .unwrap();
        let (finished, result) = mpsc::channel();
        let producer = thread::spawn(move || {
            for conn in 1..=1000 {
                publish(&events, NetEvent::Left(conn, "Disconnected".into())).unwrap();
            }
            let _ = finished.send(());
        });
        if let Err(error) = result.recv_timeout(Duration::from_secs(5)) {
            // End the receiver so a regression cannot leave a blocked worker behind.
            drop(inbox);
            let _ = producer.join();
            panic!("disconnects waited for the reserved ingress slot: {error}");
        }
        producer.join().unwrap();
        let received = inbox.take_turn();
        assert_eq!(received.len(), 1001);
        for (conn, receipt) in received.into_iter().enumerate() {
            assert!(matches!(receipt.into_parts().0, NetEvent::Left(id, _) if id as usize == conn));
        }
    }
}

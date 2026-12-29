//! `handlePlayerPositionChange`'s moved-too-quickly check collapses a batch
//! of more than five packets to one, as vanilla does at a nominal tick
//! rate. A lagged server tick (chunk generation on a Raspberry Pi) batches
//! several client ticks into one pass instead: the batch is credited with
//! the nominal ticks the elapsed server tick spanned, so a fast flyer is
//! not teleported back every burst, while a burst inside one tick still
//! counts once.
use super::*;

#[test]
fn a_lagged_tick_batch_does_not_teleport_a_fast_flyer_back() {
    super::pending_move_tests::with_input_context(|ctx| {
        // Six moves of 2.5 blocks in one processing pass: 15 blocks from the
        // tick's first good position, past one tick's 10-block limit but well
        // inside six ticks' worth.
        let run = |credit: i32| {
            let (mut hub, _rx) = hub_with_a_guest();
            hub.move_credit = credit;
            hub.guests.update(0, |g| {
                g.position = [0.5, 64.0, 0.5];
                g.first_good = [0.5, 64.0, 0.5];
                g.received_moves = 0;
                g.known_moves = 0;
                g.sent_chunks.insert((0, 0));
            });
            let mut events = Vec::new();
            for i in 1..=6 {
                hub.position_change(
                    0,
                    [0.5 + 2.5 * i as f64, 64.0, 0.5],
                    (0.0, 0.0),
                    0,
                    (true, true),
                    Hearing::Heard,
                    ctx,
                    &mut events,
                );
            }
            hub.guests[0].position
        };
        assert_eq!(run(1), [13.0, 64.0, 0.5]);
        assert_eq!(run(6), [15.5, 64.0, 0.5]);
    });
}

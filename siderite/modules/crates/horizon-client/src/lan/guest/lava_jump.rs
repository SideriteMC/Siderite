//! Vanilla sends jump input in lava, but suppresses START_FALL_FLYING.
//! Remember a press until the guest's turn, even if release arrives in the
//! same batch. A real glide command takes precedence over this fallback.
use super::Guest;

const JUMP: u8 = 1 << 4;

impl Guest {
    pub(crate) fn record_lava_jump(&mut self, flags: u8) {
        if flags & !self.input & JUMP != 0 && !self.is_horizon() && self.can_request_lava_glide() {
            self.lava_jump = true;
        }
    }

    /// The game checks equipment, durability, flight, riding and levitation
    /// through the ordinary glide handler. Don't toggle an existing glide.
    pub fn can_request_lava_glide(&self) -> bool {
        !self.fall_flying
            && !self.on_ground
            && self.client_loaded()
            && self.awaiting_teleport.is_none()
            && !self.spectator()
            && !self.sleeping
            && self
                .motion
                .as_ref()
                .is_some_and(|p| p.is_in_lava() && !p.fluids.was_touching_water)
    }
}

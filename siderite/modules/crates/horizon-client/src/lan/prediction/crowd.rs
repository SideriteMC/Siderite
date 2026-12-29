use crate::lan::guest_list::GuestList;

impl GuestList {
    /// Most viewers of a change are too far away for prediction to care.
    /// Use the same conservative bounds as note_changes before opening
    /// an edit, so those rows stay clean and need no index maintenance.
    pub fn note_changes_if_near(
        &mut self,
        index: usize,
        tick: u64,
        bounds: ([i32; 3], [i32; 3]),
        positions: &[(i32, i32, i32)],
    ) {
        let g = &self[index];
        if g.record.is_none() {
            return;
        }
        let slack = super::slack(std::array::from_fn(|i| {
            g.position[i] - g.previous_position[i]
        }));
        if super::reaches(g.position, slack, bounds) {
            self.update_nameless(index, |g| super::note_changes(g, tick, bounds, positions));
        }
    }
}

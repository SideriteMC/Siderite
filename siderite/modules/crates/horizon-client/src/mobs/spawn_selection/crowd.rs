use super::{Category, SpawnState};

impl SpawnState {
    /// A local cap query needs only one eligible player. Try a short prefix
    /// of the chunk's own 8x8 cell before collecting and sorting all nine
    /// cells. A miss always goes to the ordinary full query. Actual spawns
    /// still increment counts for *every* nearby player in player order.
    pub(super) fn local_cap_available(
        &self,
        category: Category,
        cx: i32,
        cz: i32,
        max: i64,
    ) -> bool {
        self.cells
            .cells
            .get(&(cx >> 3, cz >> 3))
            .is_some_and(|cell| {
                cell.iter().take(8).any(|&(i, _, _)| {
                    let i = i as usize;
                    i64::from(self.player_counts[i][category.index()]) < max
                        && self.close_for_spawning(i, cx, cz)
                })
            })
    }
}

#[test]
fn crowded_caps_include_late_players_and_exclude_spectators_and_the_boundary() {
    use super::SpawnPlayer;
    let at = |x, spectator| SpawnPlayer {
        position: [x, 65.0, -8.0],
        spectator,
    };
    let mut players = vec![at(-8.0, true); 8];
    players.extend([at(-136.0, false), at(-7.0, false), at(1.0, false)]);
    let mut state = SpawnState::uncounted(289, players);
    let category = Category::Creature;
    let max = category.max(&state.limits) as i32;
    assert!(max > 0);
    // At chunk (-1, -1) the first eight players spectate. The last two
    // eligible players are in different cells and both must be charged.
    assert!(state.can_spawn_local(category, -1, -1));
    for _ in 0..max {
        state.add_local(-1, -1, category);
    }
    assert!(!state.can_spawn_local(category, -1, -1));
    let counts: Vec<_> = state
        .player_counts
        .iter()
        .map(|c| c[category.index()])
        .collect();
    assert_eq!(&counts[..9], &[0; 9]);
    assert_eq!(&counts[9..], &[max, max]);
    assert!(state.can_spawn_local(category, -2, -1));
}

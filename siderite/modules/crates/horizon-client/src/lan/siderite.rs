//! Work shared by connections in a dedicated server tick.
use crate::fast_hash::FxHashMap;

/// Build before taking the shared roster lock. The old lookup picked
/// the first occurrence if a connection appeared twice in the batch.
pub(super) fn by_connection<'a, T>(rows: &'a [(u32, T)]) -> impl Fn(u32) -> Option<&'a T> {
    let index = (rows.len() > 8).then(|| {
        let mut map = FxHashMap::default();
        map.reserve(rows.len());
        for (conn, value) in rows {
            map.entry(*conn).or_insert(value);
        }
        map
    });
    move |conn| match &index {
        Some(map) => map.get(&conn).copied(),
        None => rows.iter().find(|row| row.0 == conn).map(|row| &row.1),
    }
}

#[test]
fn region_publish_preserves_the_first_place_and_ignores_absent_connections() {
    for size in [4, 250] {
        let mut rows: Vec<_> = (0..size).map(|n| (3 * n, n)).collect();
        rows.push((3, 500));
        let lookup = by_connection(&rows);
        assert_eq!(lookup(3), Some(&1));
        assert_eq!(lookup(4), None);
        assert_eq!(lookup(3 * (size - 1)), Some(&(size - 1)));
    }
}

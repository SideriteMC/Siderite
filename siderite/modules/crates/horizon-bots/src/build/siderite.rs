//! Resolve the tools against the same registry used to prepare the server.
use std::sync::LazyLock;

pub(super) fn building_slots() -> [(i16, i32); 3] {
    static ITEMS: LazyLock<[i32; 3]> = LazyLock::new(|| {
        let Some(path) = std::env::var_os("SIDERITE_BOT_REGISTRIES") else {
            return [super::STONE, super::CHEST, super::COBBLESTONE];
        };
        let builtin = horizon_protocol::registry::Builtin::load(std::path::Path::new(&path))
            .expect("load the prepared registries");
        let items = builtin.get("minecraft:item").expect("item registry");
        [
            "minecraft:stone",
            "minecraft:chest",
            "minecraft:cobblestone",
        ]
        .map(|name| items.id(name).expect("build bot item"))
    });
    let [stone, chest, goods] = *ITEMS;
    [(36, stone), (37, chest), (38, goods)]
}

/// Builders fly with fixed rotation and ground flags. In reminder mode
/// only an unchanged position is suppressed, never actions or tick ends.
#[derive(Default)]
pub(crate) struct PositionReminder {
    last: Option<[f64; 3]>,
    elapsed: u8,
}

impl PositionReminder {
    pub(crate) fn due(&mut self, pos: [f64; 3]) -> bool {
        self.elapsed += 1;
        if self.last == Some(pos) && self.elapsed < 20 {
            return false;
        }
        self.elapsed = 0;
        self.last = Some(pos);
        true
    }
}

#[test]
fn stationary_builders_refresh_each_second_and_send_each_move() {
    let mut reminder = PositionReminder::default();
    assert!(reminder.due([0.0; 3]));
    for _ in 1..20 {
        assert!(!reminder.due([0.0; 3]));
    }
    assert!(reminder.due([0.0; 3]));
    assert!(reminder.due([0.0, 0.0, 0.28]));
    assert!(!reminder.due([0.0, 0.0, 0.28]));
}

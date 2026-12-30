//! Recover legacy inventories containing a potion registry ID in the item field.
use crate::items::ItemStack;

impl ItemStack {
    /// The canonical potion id (`minecraft:healing`) a stack's item id names
    /// when it is a potion registry name rather than an item: no vanilla item
    /// carries a potion's id, so such a stack is a potion whose contents were
    /// written where its item belongs. Saving or sending it as-is puts an id
    /// no item registry holds on disk and on the wire, and a vanilla client
    /// refuses the whole inventory packet at login (Siderite #3).
    pub fn potion_item_id(item: &str) -> Option<String> {
        horizon_client_core::potions::potion(item).map(|def| format!("minecraft:{}", def.id))
    }
    /// This stack as the potion its item id names, when it does (#3): the
    /// item becomes `minecraft:potion` and the name its contents, unless the
    /// stack already carries contents of its own.
    pub fn repaired_potion_stack(&self) -> Option<ItemStack> {
        let potion = Self::potion_item_id(&self.item)?;
        let mut repaired = self.clone();
        repaired.item = "minecraft:potion".into();
        if repaired.potion().is_none() {
            repaired = repaired.with_potion(&potion);
        }
        Some(repaired)
    }
}

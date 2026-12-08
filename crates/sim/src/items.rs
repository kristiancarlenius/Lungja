use std::sync::LazyLock;

use serde::Deserialize;

pub type ItemId = u16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Hands {
    One,
    Two,
    Off,
    Worn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum Quality {
    Crude,
    Common,
    Fine,
    Superior,
    Legendary,
}

impl Quality {
    pub fn multiplier(self) -> f32 {
        match self {
            Quality::Crude => 0.8,
            Quality::Common => 1.0,
            Quality::Fine => 1.2,
            Quality::Superior => 1.45,
            Quality::Legendary => 1.75,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Quality::Crude => "Crude",
            Quality::Common => "Common",
            Quality::Fine => "Fine",
            Quality::Superior => "Superior",
            Quality::Legendary => "Legendary",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
pub enum Model {
    Sword,
    Dagger,
    Axe,
    Mace,
    Greatsword,
    Shield,
    Bow,
    Flame,
    Frost,
    Heal,
    Armor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Spell {
    Firebolt,
    Frostbite,
    Heal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum ArmorSlot {
    Head,
    Body,
    Hands,
    Feet,
}

impl ArmorSlot {
    pub const ALL: [ArmorSlot; 4] = [ArmorSlot::Head, ArmorSlot::Body, ArmorSlot::Hands, ArmorSlot::Feet];

    pub fn name(self) -> &'static str {
        match self {
            ArmorSlot::Head => "Head",
            ArmorSlot::Body => "Body",
            ArmorSlot::Hands => "Hands",
            ArmorSlot::Feet => "Feet",
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub enum ItemKind {
    Melee { damage: f32, reach: f32, swing: f32, stamina: f32 },
    Shield { block: f32 },
    Bow { damage: f32, speed: f32, draw: f32 },
    Spell { spell: Spell, mana: f32, cooldown: f32, power: f32 },
    Armor { slot: ArmorSlot, rating: f32 },
}

#[derive(Debug, Clone, Deserialize)]
pub struct ItemDef {
    pub id: String,
    pub name: String,
    pub hands: Hands,
    pub quality: Quality,
    pub model: Model,
    pub kind: ItemKind,
}

impl ItemDef {
    /// Damage after quality, for weapons and attack spells.
    pub fn damage(&self) -> f32 {
        let q = self.quality.multiplier();
        match self.kind {
            ItemKind::Melee { damage, .. } | ItemKind::Bow { damage, .. } => damage * q,
            ItemKind::Spell { power, .. } => power * q,
            _ => 0.0,
        }
    }

    pub fn armor(&self) -> Option<(ArmorSlot, f32)> {
        match self.kind {
            ItemKind::Armor { slot, rating } => Some((slot, rating * self.quality.multiplier())),
            _ => None,
        }
    }
}

pub static ITEMS: LazyLock<Vec<ItemDef>> = LazyLock::new(|| ron::from_str(include_str!("../../../data/items.ron")).expect("data/items.ron is invalid"));

pub fn get(id: ItemId) -> Option<&'static ItemDef> {
    ITEMS.get(id as usize)
}

pub fn find(key: &str) -> Option<ItemId> {
    ITEMS.iter().position(|i| i.id == key).map(|i| i as ItemId)
}

pub const SLOTS: usize = 5;
pub const LEFT: usize = 0;
pub const RIGHT: usize = 1;

pub type Loadouts = [[Option<ItemId>; 2]; SLOTS];
pub type Worn = [Option<ItemId>; 4];

pub fn starting_loadouts() -> Loadouts {
    let f = |k: &str| find(k);
    [
        [f("oak_shield"), f("iron_sword")],
        [f("steel_dagger"), f("war_axe")],
        [None, f("hunting_bow")],
        [f("firebolt"), f("iron_sword")],
        [f("healing"), f("frostbite")],
    ]
}

pub fn starting_inventory() -> Vec<ItemId> {
    [
        "iron_sword",
        "steel_dagger",
        "war_axe",
        "iron_mace",
        "greatsword",
        "oak_shield",
        "hunting_bow",
        "firebolt",
        "frostbite",
        "healing",
        "leather_cap",
        "leather_armor",
        "leather_gloves",
        "leather_boots",
    ]
    .iter()
    .filter_map(|k| find(k))
    .collect()
}

pub fn starting_worn() -> Worn {
    [find("leather_cap"), find("leather_armor"), find("leather_gloves"), find("leather_boots")]
}

pub fn armor_rating(worn: &Worn) -> f32 {
    worn.iter().filter_map(|i| i.and_then(get)).filter_map(|d| d.armor()).map(|(_, r)| r).sum()
}

/// Puts an item in one hand of a loadout, keeping two handed and off hand rules.
pub fn equip(slot: &mut [Option<ItemId>; 2], hand: usize, item: Option<ItemId>) {
    let Some(id) = item else {
        slot[hand] = None;
        return;
    };
    let Some(def) = get(id) else { return };
    match def.hands {
        Hands::Worn => {}
        Hands::Two => *slot = [None, Some(id)],
        Hands::Off => {
            slot[LEFT] = Some(id);
            if slot[RIGHT].and_then(get).is_some_and(|d| d.hands == Hands::Two) {
                slot[RIGHT] = None;
            }
        }
        Hands::One => {
            let other = 1 - hand;
            if slot[other].and_then(get).is_some_and(|d| d.hands == Hands::Two) {
                slot[other] = None;
            }
            if hand == RIGHT && slot[RIGHT].and_then(get).is_some_and(|d| d.hands == Hands::Off) {
                return;
            }
            slot[hand] = Some(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_parse() {
        assert!(ITEMS.len() >= 10);
        assert!(find("iron_sword").is_some());
        for slot in starting_loadouts() {
            assert!(slot.iter().any(|i| i.is_some()));
        }
        assert!(armor_rating(&starting_worn()) > 20.0);
    }

    #[test]
    fn two_handed_clears_other_hand() {
        let mut slot = [find("oak_shield"), find("iron_sword")];
        equip(&mut slot, RIGHT, find("greatsword"));
        assert_eq!(slot, [None, find("greatsword")]);
        equip(&mut slot, LEFT, find("firebolt"));
        assert_eq!(slot, [find("firebolt"), None]);
    }

    #[test]
    fn quality_scales_damage() {
        let common = get(find("iron_sword").unwrap()).unwrap();
        let superior = get(find("barrow_blade").unwrap()).unwrap();
        assert!(superior.damage() > common.damage() * 1.3);
    }
}

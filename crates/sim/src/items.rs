use std::sync::LazyLock;

use serde::Deserialize;
pub use worldgen::Tier;

pub type ItemId = u16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Hands {
    One,
    Two,
    Off,
    Worn,
}

/// Every weapon type and school of magic is its own skill. Skill level (1 to 100) multiplies damage and
/// decides which tier of that weapon you can use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
pub enum Skill {
    ShortSword,
    Dagger,
    LongSword,
    /// Two-handed sword.
    Greatsword,
    Axe,
    TwoHandedAxe,
    TwoHandedHammer,
    Mace,
    Shield,
    Bow,
    Crossbow,
    Spear,
    Destruction,
    Healing,
    Conjuration,
    Illusion,
    BlowDarts,
}

impl Skill {
    pub const COUNT: usize = 17;
    pub const ALL: [Skill; Skill::COUNT] = [
        Skill::ShortSword,
        Skill::Dagger,
        Skill::LongSword,
        Skill::Greatsword,
        Skill::Axe,
        Skill::TwoHandedAxe,
        Skill::TwoHandedHammer,
        Skill::Mace,
        Skill::Shield,
        Skill::Bow,
        Skill::Crossbow,
        Skill::Spear,
        Skill::Destruction,
        Skill::Healing,
        Skill::Conjuration,
        Skill::Illusion,
        Skill::BlowDarts,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            Skill::ShortSword => "Short sword",
            Skill::Dagger => "Dagger",
            Skill::LongSword => "Long sword",
            Skill::Greatsword => "Greatsword",
            Skill::Axe => "Axe",
            Skill::TwoHandedAxe => "Two-handed axe",
            Skill::TwoHandedHammer => "Two-handed hammer",
            Skill::Mace => "Mace",
            Skill::Shield => "Shield",
            Skill::Bow => "Bow",
            Skill::Crossbow => "Crossbow",
            Skill::Spear => "Spear",
            Skill::Destruction => "Destruction magic",
            Skill::Healing => "Healing magic",
            Skill::Conjuration => "Conjuration magic",
            Skill::Illusion => "Illusion magic",
            Skill::BlowDarts => "Blow darts",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
pub enum Model {
    /// Long sword.
    Sword,
    ShortSword,
    Dagger,
    Axe,
    BattleAxe,
    Warhammer,
    Mace,
    Greatsword,
    Spear,
    Shield,
    Bow,
    Crossbow,
    Blowpipe,
    Flame,
    Frost,
    Heal,
    Illusion,
    Armor,
}

impl Model {
    pub const ALL: [Model; 18] = [
        Model::Sword,
        Model::ShortSword,
        Model::Dagger,
        Model::Axe,
        Model::BattleAxe,
        Model::Warhammer,
        Model::Mace,
        Model::Greatsword,
        Model::Spear,
        Model::Shield,
        Model::Bow,
        Model::Crossbow,
        Model::Blowpipe,
        Model::Flame,
        Model::Frost,
        Model::Heal,
        Model::Illusion,
        Model::Armor,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Spell {
    Firebolt,
    Frostbite,
    Heal,
    /// Illusion: the creature it hits flees for `power` seconds.
    Fear,
}

/// What a crossbow or blowpipe shoots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Missile {
    Bolt,
    Dart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum ArmorSlot {
    Head,
    UpperBody,
    Gloves,
    Pants,
    Boots,
}

impl ArmorSlot {
    pub const COUNT: usize = 5;
    pub const ALL: [ArmorSlot; ArmorSlot::COUNT] = [ArmorSlot::Head, ArmorSlot::UpperBody, ArmorSlot::Gloves, ArmorSlot::Pants, ArmorSlot::Boots];

    pub fn name(self) -> &'static str {
        match self {
            ArmorSlot::Head => "Head",
            ArmorSlot::UpperBody => "Upper body",
            ArmorSlot::Gloves => "Gloves",
            ArmorSlot::Pants => "Pants",
            ArmorSlot::Boots => "Boots",
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub enum ItemKind {
    Melee { damage: f32, reach: f32, swing: f32, stamina: f32 },
    Shield { block: f32 },
    Bow { damage: f32, speed: f32, draw: f32 },
    /// Crossbows and blowpipes: always full power, then `reload` seconds before the next shot.
    Shooter { damage: f32, speed: f32, reload: f32, missile: Missile },
    Spell { spell: Spell, mana: f32, cooldown: f32, power: f32 },
    Armor { slot: ArmorSlot, rating: f32 },
}

#[derive(Debug, Clone, Deserialize)]
pub struct ItemDef {
    pub id: String,
    pub name: String,
    pub hands: Hands,
    pub tier: Tier,
    /// The skill that trains when you use it and gates which tier you can use. None for armor.
    #[serde(default)]
    pub skill: Option<Skill>,
    pub model: Model,
    pub kind: ItemKind,
}

/// What it takes to use an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Requirement {
    Skill(Skill, u8),
    Level(u32),
}

impl ItemDef {
    /// Damage after tier, for weapons and attack spells (healing per second for heals, seconds for fear).
    pub fn damage(&self) -> f32 {
        let q = self.tier.power();
        match self.kind {
            ItemKind::Melee { damage, .. } | ItemKind::Bow { damage, .. } | ItemKind::Shooter { damage, .. } => damage * q,
            ItemKind::Spell { power, .. } => power * q,
            _ => 0.0,
        }
    }

    pub fn armor(&self) -> Option<(ArmorSlot, f32)> {
        match self.kind {
            ItemKind::Armor { slot, rating } => Some((slot, rating * self.tier.power())),
            _ => None,
        }
    }

    /// Share of damage a shield stops, after tier.
    pub fn block(&self) -> Option<f32> {
        match self.kind {
            ItemKind::Shield { block } => Some((block * self.tier.power()).min(0.95)),
            _ => None,
        }
    }

    /// Weapons and spells need skill, armor needs character level.
    pub fn requirement(&self) -> Requirement {
        match self.skill {
            Some(s) => Requirement::Skill(s, self.tier.skill_needed()),
            None => Requirement::Level(self.tier.level_needed()),
        }
    }
}

pub static ITEMS: LazyLock<Vec<ItemDef>> = LazyLock::new(|| ron::from_str(include_str!("../../../data/items.ron")).unwrap_or_else(|e| panic!("data/items.ron is invalid: {e}")));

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
pub type Worn = [Option<ItemId>; ArmorSlot::COUNT];

pub fn starting_loadouts() -> Loadouts {
    let f = |k: &str| find(k);
    [
        [f("oak_shield"), f("iron_sword")],
        [f("steel_dagger"), f("war_axe")],
        [None, f("hunting_bow")],
        [f("firebolt"), f("iron_spear")],
        [f("healing"), f("frostbite")],
    ]
}

/// One common piece of every weapon type and spell, and a set of leather armor.
pub fn starting_inventory() -> Vec<ItemId> {
    ITEMS.iter().enumerate().filter(|(_, d)| d.tier == Tier::Common).map(|(k, _)| k as ItemId).collect()
}

pub fn starting_worn() -> Worn {
    [find("leather_cap"), find("leather_armor"), find("leather_gloves"), find("leather_pants"), find("leather_boots")]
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
        assert!(starting_worn().iter().all(|w| w.is_some()), "a starting piece for every armor slot");
    }

    #[test]
    fn every_weapon_type_has_a_skill_and_a_starting_item() {
        for d in ITEMS.iter() {
            assert_eq!(d.skill.is_none(), matches!(d.kind, ItemKind::Armor { .. }), "{}: only armor goes without a skill", d.id);
            if let Some((slot, _)) = d.armor() {
                assert_eq!(d.hands, Hands::Worn, "{} is armor for {:?} but not worn", d.id, slot);
            }
        }
        let start = starting_inventory();
        // Conjuration has no spell yet: it needs summoned allies, which come later.
        for s in Skill::ALL.iter().filter(|s| **s != Skill::Conjuration) {
            assert!(start.iter().filter_map(|i| get(*i)).any(|d| d.skill == Some(*s)), "nothing to train {} with", s.name());
        }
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
    fn tier_scales_damage() {
        let common = get(find("iron_sword").unwrap()).unwrap();
        let skilled = get(find("barrow_blade").unwrap()).unwrap();
        assert!(skilled.damage() > common.damage() * 1.2);
        assert_eq!(skilled.requirement(), Requirement::Skill(Skill::LongSword, 20));
    }
}

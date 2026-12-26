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
    /// Fire, ice, stone and wind thrown at enemies.
    Elementalism,
    /// Healing and warding, for yourself and others.
    Grace,
    Conjuration,
    Illusion,
    BlowDarts,
    /// Moving unseen while crouched: how close creatures must be to notice you.
    Sneak,
    /// Turning into animals, and fighting as one.
    Druidry,
}

impl Skill {
    pub const COUNT: usize = 19;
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
        Skill::Elementalism,
        Skill::Grace,
        Skill::Conjuration,
        Skill::Illusion,
        Skill::BlowDarts,
        Skill::Sneak,
        Skill::Druidry,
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
            Skill::Elementalism => "Elementalism",
            Skill::Grace => "Grace",
            Skill::Conjuration => "Conjuration magic",
            Skill::Illusion => "Illusion magic",
            Skill::BlowDarts => "Blow darts",
            Skill::Sneak => "Sneak",
            Skill::Druidry => "Druidry",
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
    Stone,
    Wind,
    Ward,
    /// Druidry's forms (the icon shows the animal).
    Shape,
    /// An animal's own claws or teeth (never in a pack).
    Claws,
    Armor,
}

impl Model {
    pub const ALL: [Model; 23] = [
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
        Model::Stone,
        Model::Wind,
        Model::Ward,
        Model::Shape,
        Model::Claws,
        Model::Armor,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Spell {
    /// A ball of fire that bursts where it hits, burning everything near.
    Fireball,
    /// A heavy cone of ice; whatever it hits is slowed.
    IceCone,
    Heal,
    /// Illusion: the creature it hits flees for `power` seconds.
    Fear,
    /// A jet of flame from the hand while held: `power` damage a second to everything in a short cone.
    FireCast,
    /// A spray of small stones, like a shotgun: `power` is shared among them.
    Stones,
    /// Aimed at the ground while held, called down on release: a burning rock falls from the sky (or from just
    /// under the ceiling indoors) and bursts wide.
    Meteor,
    /// A ball of wind that bursts where it hits and throws everything near back: far for the light, hardly at all
    /// for the heavy (see `weight`).
    Wind,
    /// Healing poured into whoever you aim at (another player, a friendly soldier) while held: `power` a second.
    HealOther,
    /// Heals you and every friend around you at once.
    HealCircle,
    /// A ward on yourself: `power` more armor for `WARD_SECS`.
    Ward,
    /// The same ward on whoever you aim at.
    WardOther,
    /// The ward on you and every friend around you.
    WardCircle,
    /// Druidry: turn into a bear, a wolf or a bird (see `forms`).
    BearForm,
    WolfForm,
    BirdForm,
}

impl Spell {
    /// How far a burst reaches, for the spells that burst.
    pub fn burst(self) -> f32 {
        match self {
            Spell::Fireball => 4.0,
            Spell::Meteor => 7.0,
            Spell::Wind => 3.0,
            Spell::HealCircle | Spell::WardCircle => GRACE_CIRCLE,
            _ => 0.0,
        }
    }

    /// The animal a Druidry spell turns you into.
    pub fn form(self) -> Option<net::Form> {
        match self {
            Spell::BearForm => Some(net::Form::Bear),
            Spell::WolfForm => Some(net::Form::Wolf),
            Spell::BirdForm => Some(net::Form::Bird),
            _ => None,
        }
    }

    /// Spells that keep working while the button is held (paid by the second).
    pub fn channelled(self) -> bool {
        matches!(self, Spell::Heal | Spell::HealOther | Spell::FireCast)
    }
}

/// How long a ward lasts, in seconds.
pub const WARD_SECS: f32 = 30.0;
/// How far around the caster the circle spells reach.
pub const GRACE_CIRCLE: f32 = 8.0;
/// How far away a spell for someone else finds them.
pub const GRACE_REACH: f64 = 30.0;

/// How many stones the Stones spell throws.
pub const STONES: usize = 8;
/// How far a Fire Cast reaches, and half its angle (radians).
pub const FIRE_CAST_REACH: f64 = 8.0;
pub const FIRE_CAST_CONE: f64 = 0.36;
/// How far away a Meteor can be called down.
pub const METEOR_REACH: f64 = 60.0;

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
    /// sRGB tint for the model (the metal of a blade), if not the default.
    #[serde(default)]
    pub color: Option<u32>,
    /// Material id for forged items.
    #[serde(default)]
    pub material: Option<String>,
    /// Multiplies damage, block and armor rating: the material's power, or the tier's for hand-written items.
    #[serde(skip)]
    pub power: f32,
    /// Kilograms. Left out (0), it follows from the kind of item and, for armor, cloth, chainmail or plate
    /// (`default_weight`).
    #[serde(default)]
    pub weight: f32,
}

/// What an item weighs if its data does not say: by weapon type, and for armor by the piece and what it is made of.
/// Spells (and an animal's claws) weigh nothing.
pub fn default_weight(model: Model, kind: ItemKind, class: Option<MaterialClass>) -> f32 {
    if let ItemKind::Armor { slot, .. } = kind {
        let (head, body, hands, legs, feet) = match class {
            Some(MaterialClass::Cloth) | None => (0.5, 1.5, 0.3, 1.0, 1.0),
            Some(MaterialClass::Mail) => (2.5, 9.0, 1.5, 5.0, 2.5),
            Some(MaterialClass::Metal) => (3.5, 14.0, 2.0, 7.0, 4.0),
        };
        return match slot {
            ArmorSlot::Head => head,
            ArmorSlot::UpperBody => body,
            ArmorSlot::Gloves => hands,
            ArmorSlot::Pants => legs,
            ArmorSlot::Boots => feet,
        };
    }
    match model {
        Model::Dagger => 1.0,
        Model::ShortSword => 2.5,
        Model::Sword => 3.5,
        Model::Axe => 3.0,
        Model::Mace => 4.0,
        Model::Spear => 3.5,
        Model::BattleAxe => 6.5,
        Model::Greatsword => 7.0,
        Model::Warhammer => 8.0,
        Model::Shield => 5.0,
        Model::Bow => 1.5,
        Model::Crossbow => 4.5,
        Model::Blowpipe => 0.5,
        _ => 0.0,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum MaterialClass {
    Cloth,
    Mail,
    Metal,
}

/// What gear is made of: cloth, chainmail, iron, steel and the fantasy metals.
#[derive(Debug, Clone, Deserialize)]
pub struct Material {
    pub id: String,
    pub name: String,
    pub tier: Tier,
    pub class: MaterialClass,
    pub power: f32,
    pub color: u32,
}

/// A weapon type that is made in every metal.
#[derive(Debug, Clone, Deserialize)]
struct Forged {
    id: String,
    name: String,
    hands: Hands,
    skill: Skill,
    model: Model,
    kind: ItemKind,
}

/// An armor piece that is made in every material, with its name per class of material.
#[derive(Debug, Clone, Deserialize)]
struct ArmorPiece {
    slot: ArmorSlot,
    rating: f32,
    cloth: String,
    mail: String,
    metal: String,
}

#[derive(Debug, Clone, Deserialize)]
struct ItemData {
    materials: Vec<Material>,
    forged: Vec<Forged>,
    armor: Vec<ArmorPiece>,
    items: Vec<ItemDef>,
    /// Items added after games were saved: they come last of all, so the ids saves hold stay put.
    #[serde(default)]
    added: Vec<ItemDef>,
}

/// Expands materials x weapon types and materials x armor pieces into items, after the hand-written ones.
fn build(data: ItemData) -> (Vec<Material>, Vec<ItemDef>) {
    let mut out: Vec<ItemDef> = data.items;
    for item in &mut out {
        item.power = item.tier.power();
        if item.weight <= 0.0 {
            item.weight = default_weight(item.model, item.kind, None);
        }
    }
    for m in &data.materials {
        if m.class == MaterialClass::Metal {
            for f in &data.forged {
                out.push(ItemDef {
                    id: format!("{}_{}", m.id, f.id),
                    name: format!("{} {}", m.name, f.name),
                    hands: f.hands,
                    tier: m.tier,
                    skill: Some(f.skill),
                    model: f.model,
                    kind: f.kind,
                    color: Some(m.color),
                    material: Some(m.id.clone()),
                    power: m.power,
                    weight: default_weight(f.model, f.kind, Some(m.class)),
                });
            }
        }
        for a in &data.armor {
            let piece = match m.class {
                MaterialClass::Cloth => &a.cloth,
                MaterialClass::Mail => &a.mail,
                MaterialClass::Metal => &a.metal,
            };
            out.push(ItemDef {
                id: format!("{}_{}", m.id, piece.to_lowercase()),
                name: format!("{} {piece}", m.name),
                hands: Hands::Worn,
                tier: m.tier,
                skill: None,
                model: Model::Armor,
                kind: ItemKind::Armor { slot: a.slot, rating: a.rating },
                color: Some(m.color),
                material: Some(m.id.clone()),
                power: m.power,
                weight: default_weight(Model::Armor, ItemKind::Armor { slot: a.slot, rating: a.rating }, Some(m.class)),
            });
        }
    }
    for mut item in data.added {
        item.power = item.tier.power();
        if item.weight <= 0.0 {
            item.weight = default_weight(item.model, item.kind, None);
        }
        out.push(item);
    }
    (data.materials, out)
}

/// What it takes to use an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Requirement {
    Skill(Skill, u8),
    Level(u32),
}

impl ItemDef {
    /// An animal's own claws or teeth: used by a form, never found, carried or equipped.
    pub fn natural(&self) -> bool {
        self.model == Model::Claws
    }

    /// Damage after tier, for weapons and attack spells (healing per second for heals, seconds for fear).
    pub fn damage(&self) -> f32 {
        let q = self.power;
        match self.kind {
            ItemKind::Melee { damage, .. } | ItemKind::Bow { damage, .. } | ItemKind::Shooter { damage, .. } => damage * q,
            ItemKind::Spell { power, .. } => power * q,
            _ => 0.0,
        }
    }

    pub fn armor(&self) -> Option<(ArmorSlot, f32)> {
        match self.kind {
            ItemKind::Armor { slot, rating } => Some((slot, rating * self.power)),
            _ => None,
        }
    }

    /// Share of damage a shield stops, after tier.
    pub fn block(&self) -> Option<f32> {
        match self.kind {
            ItemKind::Shield { block } => Some((block * self.power).min(0.95)),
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

static DATA: LazyLock<(Vec<Material>, Vec<ItemDef>)> =
    LazyLock::new(|| build(ron::from_str(include_str!("../../../data/items.ron")).unwrap_or_else(|e| panic!("data/items.ron is invalid: {e}"))));
pub static ITEMS: LazyLock<&'static [ItemDef]> = LazyLock::new(|| &DATA.1);

pub fn materials() -> &'static [Material] {
    &DATA.0
}

pub fn material(id: &str) -> Option<&'static Material> {
    materials().iter().find(|m| m.id == id)
}

pub fn get(id: ItemId) -> Option<&'static ItemDef> {
    ITEMS.get(id as usize)
}

pub fn find(key: &str) -> Option<ItemId> {
    ITEMS.iter().position(|i| i.id == key).map(|i| i as ItemId)
}

pub const SLOTS: usize = net::SETS;
pub const LEFT: usize = 0;
pub const RIGHT: usize = 1;

pub type Loadouts = [[Option<ItemId>; 2]; SLOTS];
pub type Worn = [Option<ItemId>; ArmorSlot::COUNT];

pub fn starting_loadouts() -> Loadouts {
    let f = |k: &str| find(k);
    [
        [f("oak_shield"), f("iron_sword")],
        [f("iron_dagger"), f("iron_axe")],
        [None, f("hunting_bow")],
        [f("firebolt"), f("iron_spear")],
        [f("healing"), f("frostbite")],
        // The same shield and axe as above: a set only points at items in the pack.
        [f("oak_shield"), f("iron_axe")],
    ]
}

pub fn starting_worn() -> Worn {
    [find("cloth_hood"), find("cloth_tunic"), find("cloth_gloves"), find("cloth_trousers"), find("cloth_shoes")]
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
        assert!(armor_rating(&starting_worn()) > 10.0);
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
        // Every skill can be trained with some common item (found or bought; a new character starts with only
        // the weapons in their sets). Conjuration has no spell yet: it needs summoned allies, which come later.
        // Sneak is trained by crouching near creatures, not with an item.
        for s in Skill::ALL.iter().filter(|s| !matches!(**s, Skill::Conjuration | Skill::Sneak)) {
            assert!(ITEMS.iter().any(|d| d.skill == Some(*s) && d.tier == Tier::Common), "nothing common to train {} with", s.name());
        }
    }

    #[test]
    fn two_handed_clears_other_hand() {
        let mut slot = [find("oak_shield"), find("iron_sword")];
        equip(&mut slot, RIGHT, find("iron_greatsword"));
        assert_eq!(slot, [None, find("iron_greatsword")]);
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

    #[test]
    fn materials_make_every_weapon_and_armor_piece() {
        for m in materials() {
            for slot in ArmorSlot::ALL {
                let made = ITEMS.iter().any(|d| d.material.as_deref() == Some(m.id.as_str()) && d.armor().is_some_and(|(s, _)| s == slot));
                assert!(made, "no {} armor for {:?}", m.id, slot);
            }
            let weapons = ITEMS.iter().filter(|d| d.material.as_deref() == Some(m.id.as_str()) && d.skill.is_some()).count();
            assert_eq!(weapons > 0, m.class == MaterialClass::Metal, "{} weapons", m.id);
            assert!(ITEMS.iter().filter(|d| d.material.as_deref() == Some(m.id.as_str())).all(|d| d.tier == m.tier));
        }
        let ids: std::collections::HashSet<&str> = ITEMS.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids.len(), ITEMS.len(), "item ids must be unique");
        let steel = get(find("steel_sword").unwrap()).unwrap();
        let iron = get(find("iron_sword").unwrap()).unwrap();
        assert_eq!(steel.tier, Tier::Skilled);
        assert!(steel.damage() > iron.damage());
        // Everything forged above Skilled is a fantasy metal.
        for d in ITEMS.iter().filter(|d| d.tier > Tier::Skilled) {
            if let Some(m) = d.material.as_deref() {
                assert!(!["cloth", "chainmail", "iron", "steel"].contains(&m), "{}", d.id);
            }
        }
    }
}

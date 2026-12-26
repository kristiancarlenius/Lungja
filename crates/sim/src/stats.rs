//! A character's attributes and skills.
//!
//! Attributes are the base pools and how fast they refill; levels add to the pools. Skills (one per weapon
//! type and school of magic) go from 1 to 100, rise by using them, multiply the damage you deal with them, and
//! decide which tier of weapon or spell you can use (see `Tier::skill_needed`).

use crate::items::{ItemDef, Requirement, Skill};

pub const START_SKILL: u8 = 15;
pub const MAX_SKILL: u8 = 100;

/// Health, magic and stamina pools and their regeneration per second, before level bonuses.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Attributes {
    pub health: f32,
    pub health_regen: f32,
    pub magic: f32,
    pub magic_regen: f32,
    pub stamina: f32,
    pub stamina_regen: f32,
    /// How much you can carry, in kilograms, before level bonuses. More and you are over-encumbered.
    #[serde(default = "start_carry")]
    pub carry: f32,
}

/// What a new character can carry (saves from before carrying had a limit get this).
pub const START_CARRY: f32 = 120.0;

fn start_carry() -> f32 {
    START_CARRY
}

impl Default for Attributes {
    /// A new character.
    fn default() -> Self {
        Attributes { health: 100.0, health_regen: 0.5, magic: 100.0, magic_regen: 5.0, stamina: 100.0, stamina_regen: 22.0, carry: START_CARRY }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Skills {
    #[serde(with = "padded")]
    level: [u8; Skill::COUNT],
    #[serde(with = "padded")]
    xp: [f32; Skill::COUNT],
}

/// Skill arrays read from saves made before a skill was added: shorter, padded with the defaults (the start level,
/// no practice).
mod padded {
    use serde::de::{Deserializer, SeqAccess, Visitor};
    use serde::ser::{SerializeTuple, Serializer};

    use super::{START_SKILL, Skill};

    pub trait Pad: Copy + serde::Serialize + for<'de> serde::Deserialize<'de> {
        fn pad() -> Self;
    }
    impl Pad for u8 {
        fn pad() -> Self {
            START_SKILL
        }
    }
    impl Pad for f32 {
        fn pad() -> Self {
            0.0
        }
    }

    pub fn serialize<S: Serializer, T: Pad>(v: &[T; Skill::COUNT], s: S) -> Result<S::Ok, S::Error> {
        let mut t = s.serialize_tuple(Skill::COUNT)?;
        for x in v {
            t.serialize_element(x)?;
        }
        t.end()
    }

    pub fn deserialize<'de, D: Deserializer<'de>, T: Pad>(d: D) -> Result<[T; Skill::COUNT], D::Error> {
        struct V<T>(std::marker::PhantomData<T>);
        impl<'de, T: Pad> Visitor<'de> for V<T> {
            type Value = [T; Skill::COUNT];
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                write!(f, "up to {} skill values", Skill::COUNT)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut out = [T::pad(); Skill::COUNT];
                let mut k = 0;
                while let Some(x) = seq.next_element::<T>()? {
                    if k < Skill::COUNT {
                        out[k] = x;
                    }
                    k += 1;
                }
                Ok(out)
            }
        }
        d.deserialize_tuple(Skill::COUNT, V(std::marker::PhantomData))
    }
}

impl Default for Skills {
    fn default() -> Self {
        Skills { level: [START_SKILL; Skill::COUNT], xp: [0.0; Skill::COUNT] }
    }
}

impl Skills {
    pub fn level(&self, s: Skill) -> u8 {
        self.level[s.index()]
    }

    pub fn levels(&self) -> [u8; Skill::COUNT] {
        self.level
    }

    /// Progress towards the next level, 0 to 1.
    pub fn progress(&self, s: Skill) -> f32 {
        let l = self.level(s);
        if l >= MAX_SKILL { 1.0 } else { self.xp[s.index()] / needed(l) }
    }

    pub fn progresses(&self) -> [f32; Skill::COUNT] {
        Skill::ALL.map(|s| self.progress(s))
    }

    /// Damage multiplier for a skill: 1 at level 20, 2 at level 100.
    pub fn damage(&self, s: Option<Skill>) -> f32 {
        s.map_or(1.0, |s| damage_multiplier(self.level(s)))
    }

    /// Adds practice. Returns the new level when the skill went up.
    pub fn train(&mut self, s: Skill, points: f32) -> Option<u8> {
        let k = s.index();
        if self.level[k] >= MAX_SKILL || points <= 0.0 {
            return None;
        }
        self.xp[k] += points;
        let mut up = None;
        while self.level[k] < MAX_SKILL && self.xp[k] >= needed(self.level[k]) {
            self.xp[k] -= needed(self.level[k]);
            self.level[k] += 1;
            up = Some(self.level[k]);
        }
        up
    }

    pub fn set(&mut self, s: Skill, level: u8) {
        self.level[s.index()] = level.clamp(1, MAX_SKILL);
        self.xp[s.index()] = 0.0;
    }
}

/// Practice points needed to go from `level` to the next.
pub fn needed(level: u8) -> f32 {
    10.0 + level as f32 * 2.5
}

pub fn damage_multiplier(level: u8) -> f32 {
    0.75 + level as f32 * 0.0125
}

/// Whether a character with these skills and this level may use the item.
pub fn can_use(def: &ItemDef, skills: &Skills, level: u32) -> bool {
    match def.requirement() {
        Requirement::Skill(s, need) => skills.level(s) >= need,
        Requirement::Level(need) => level >= need,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::{find, get};

    #[test]
    fn training_raises_skill_and_damage() {
        let mut s = Skills::default();
        let before = s.damage(Some(Skill::Axe));
        let mut ups = 0;
        for _ in 0..200 {
            if s.train(Skill::Axe, 5.0).is_some() {
                ups += 1;
            }
        }
        assert!(ups > 5);
        assert!(s.level(Skill::Axe) > START_SKILL);
        assert!(s.damage(Some(Skill::Axe)) > before);
        assert_eq!(s.level(Skill::Bow), START_SKILL);
    }

    #[test]
    fn tier_needs_skill() {
        let mut s = Skills::default();
        let blade = get(find("barrow_blade").unwrap()).unwrap();
        let sword = get(find("iron_sword").unwrap()).unwrap();
        assert!(can_use(sword, &s, 1));
        assert!(!can_use(blade, &s, 1));
        s.set(Skill::LongSword, 20);
        assert!(can_use(blade, &s, 1));
        let helm = get(find("steel_helm").unwrap()).unwrap();
        assert!(!can_use(helm, &s, 1));
        assert!(can_use(helm, &s, 5));
    }
}

#[cfg(test)]
mod padding_tests {
    use super::*;

    #[test]
    fn saves_from_before_a_skill_was_added_still_load() {
        let old = format!("(level: ({}), xp: ({}))", vec!["30"; 17].join(", "), vec!["1.5"; 17].join(", "));
        let s: Skills = ron::from_str(&old).expect("an old save's skills load");
        assert_eq!(s.level(Skill::Elementalism), 30);
        assert_eq!(s.level(Skill::Sneak), START_SKILL);
        let again: Skills = ron::from_str(&ron::to_string(&s).unwrap()).unwrap();
        assert_eq!(again, s);
    }
}

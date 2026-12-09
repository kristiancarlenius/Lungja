use serde::{Deserialize, Serialize};

/// One scale for everything that can be stronger or weaker: enemies, weapons, armor.
///
/// Enemies: Common, Skilled and Veteran come in groups, and which of those you meet depends on how dangerous
/// the area is. Expert and Legendary are single, very strong opponents for late game one on one fights.
/// Gear: the tier scales an item's power, and you need enough skill (or level, for armor) to use it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Tier {
    Common,
    Skilled,
    Veteran,
    Expert,
    Legendary,
}

impl Tier {
    pub const ALL: [Tier; 5] = [Tier::Common, Tier::Skilled, Tier::Veteran, Tier::Expert, Tier::Legendary];

    pub fn name(self) -> &'static str {
        match self {
            Tier::Common => "Common",
            Tier::Skilled => "Skilled",
            Tier::Veteran => "Veteran",
            Tier::Expert => "Expert",
            Tier::Legendary => "Legendary",
        }
    }

    /// How much stronger gear of this tier is than common gear.
    pub fn power(self) -> f32 {
        match self {
            Tier::Common => 1.0,
            Tier::Skilled => 1.25,
            Tier::Veteran => 1.55,
            Tier::Expert => 1.9,
            Tier::Legendary => 2.3,
        }
    }

    /// Skill level (1 to 100) needed to wield a weapon or cast a spell of this tier.
    pub fn skill_needed(self) -> u8 {
        match self {
            Tier::Common => 0,
            Tier::Skilled => 20,
            Tier::Veteran => 40,
            Tier::Expert => 60,
            Tier::Legendary => 80,
        }
    }

    /// Character level needed to wear armor of this tier.
    pub fn level_needed(self) -> u32 {
        match self {
            Tier::Common => 1,
            Tier::Skilled => 5,
            Tier::Veteran => 10,
            Tier::Expert => 18,
            Tier::Legendary => 25,
        }
    }

    /// sRGB, for item names and map markers.
    pub fn color(self) -> u32 {
        match self {
            Tier::Common => 0xe6e6e6,
            Tier::Skilled => 0x6ed26e,
            Tier::Veteran => 0x64a0ff,
            Tier::Expert => 0xff9a3c,
            Tier::Legendary => 0xb84cff,
        }
    }

    pub fn up(self) -> Tier {
        match self {
            Tier::Common => Tier::Skilled,
            Tier::Skilled => Tier::Veteran,
            Tier::Veteran => Tier::Expert,
            _ => Tier::Legendary,
        }
    }
}

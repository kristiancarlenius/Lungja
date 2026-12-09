use serde::{Deserialize, Serialize};

use super::data::{self, ShaperDef};
use super::names;
use crate::rng::Rng;

/// The part of the lore that differs per world. The shared myth lives in `data/lore.ron`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WorldLore {
    /// The planet's name.
    pub world_name: String,
    /// Index into the shapers in `data/lore.ron`.
    pub shaper: usize,
    /// The current age, like "the Third Age".
    pub age: String,
    /// Years since the Seraphine shaped this world. Chronicle years count back from 0 (now).
    pub years_since_seeding: i32,
}

impl WorldLore {
    pub fn shaper(&self) -> &'static ShaperDef {
        &data::lore().shapers[self.shaper]
    }

    /// One paragraph that every character on this world knows, for dialog prompts and the lore browser.
    pub fn summary(&self) -> String {
        let l = data::lore();
        let s = self.shaper();
        format!(
            "{} This world is {}, shaped {} years ago by {} {}, Seraph of {}. It is now {}.",
            l.myth, self.world_name, self.years_since_seeding, s.name, s.title, s.domain, self.age
        )
    }
}

pub fn generate(rng: &mut Rng) -> WorldLore {
    let l = data::lore();
    let world_name = format!("{}{}", rng.pick(&l.world_start), rng.pick(&l.world_end));
    let shaper = rng.below(l.shapers.len());
    let age = format!("the {} Age", rng.pick(&l.age_adjectives));
    let years_since_seeding = rng.int(2500, 7000);
    WorldLore { world_name, shaper, age, years_since_seeding }
}

/// Name for a ruin the Seraphine left behind.
pub fn ruin_name(lore: &WorldLore, rng: &mut Rng) -> String {
    let l = data::lore();
    let name = if rng.chance(0.6) { lore.shaper().name.clone() } else { rng.pick(&l.shapers).name.clone() };
    names::fill(rng.pick(&l.ruin_names), &[("name", name.as_str())])
}

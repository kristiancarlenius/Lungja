//! Enemy camps and other places of danger outside the settlements: bandit hideouts, roaming gangs,
//! troll camps, lone hunters, beast dens, cult lairs, necromancer towers, crypts, Seraph ruins, and the
//! lairs of single very strong opponents (adult trolls, dragons, the troll king, Zeverar's soldiers).
//!
//! Tiers (see `crate::Tier`): Common, Skilled and Veteran foes come in groups, and which of those a camp has
//! depends on how dangerous its area is (far from where you start, outside any realm, high up). Expert and
//! Legendary foes are always alone: they are late game one on one fights.

use glam::DVec2;
use serde::{Deserialize, Serialize};

use super::atlas::Atlas;
use super::data::{GoalKind, OrgKind};
use super::ids::{Actor, CampId, FactionId, NpcId, RegionId, Target};
use super::{Goal, Society, lore, names};
use crate::biome::Biome;
use crate::map::WorldMap;
use crate::rng::Rng;
use crate::tier::Tier;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Beast {
    Wolves,
    Bears,
    Spiders,
    Boars,
}

/// Dragons only come in the two top tiers: ruby, emerald and sapphire are Expert, golden is Legendary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Dragon {
    Ruby,
    Emerald,
    Sapphire,
    Golden,
}

impl Dragon {
    pub fn tier(self) -> Tier {
        if self == Dragon::Golden { Tier::Legendary } else { Tier::Expert }
    }

    pub fn title(self) -> &'static str {
        match self {
            Dragon::Ruby => "Ruby",
            Dragon::Emerald => "Emerald",
            Dragon::Sapphire => "Sapphire",
            Dragon::Golden => "Golden",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CampKind {
    BanditHideout,
    RoamingGang,
    /// Young trolls: man sized babies (Skilled) and teens (Veteran).
    TrollCamp,
    HunterCabin,
    BeastDen(Beast),
    CultLair,
    NecromancerTower,
    Crypt,
    /// A ruin of the Seraphine, guarded by what they left behind.
    SeraphRuin,
    /// A lone adult troll, three times the height of a man. Expert.
    TrollLair,
    DragonLair(Dragon),
    /// The troll king, larger than any adult troll. Legendary, never more than one per world.
    TrollKing,
    /// One of Zeverar's soldiers, stranded since the War of the Seventh Hell. Legendary.
    Demon,
}

/// A kind of nameless opponent. Named ones (bandit chiefs, cult leaders, hellborn) are characters instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Foe {
    Bandit,
    Cultist,
    Undead,
    Wolf,
    Bear,
    Spider,
    Boar,
    BabyTroll,
    TeenTroll,
    AdultTroll,
    TrollKing,
    Dragon(Dragon),
    SeraphWarden,
}

impl Foe {
    pub fn name(self) -> &'static str {
        match self {
            Foe::Bandit => "bandit",
            Foe::Cultist => "cultist",
            Foe::Undead => "undead",
            Foe::Wolf => "wolf",
            Foe::Bear => "bear",
            Foe::Spider => "giant spider",
            Foe::Boar => "boar",
            Foe::BabyTroll => "baby troll",
            Foe::TeenTroll => "teen troll",
            Foe::AdultTroll => "adult troll",
            Foe::TrollKing => "troll king",
            Foe::Dragon(Dragon::Ruby) => "ruby dragon",
            Foe::Dragon(Dragon::Emerald) => "emerald dragon",
            Foe::Dragon(Dragon::Sapphire) => "sapphire dragon",
            Foe::Dragon(Dragon::Golden) => "golden dragon",
            Foe::SeraphWarden => "Seraph warden",
        }
    }

    /// Foes that are always the same tier, whatever the area.
    pub fn fixed_tier(self) -> Option<Tier> {
        match self {
            Foe::BabyTroll => Some(Tier::Skilled),
            Foe::TeenTroll | Foe::SeraphWarden => Some(Tier::Veteran),
            Foe::AdultTroll => Some(Tier::Expert),
            Foe::TrollKing => Some(Tier::Legendary),
            Foe::Dragon(d) => Some(d.tier()),
            _ => None,
        }
    }

    /// Standing height in meters, for building their bodies later. A man is about 1.8.
    pub fn height(self) -> f32 {
        match self {
            Foe::BabyTroll => 1.8,
            Foe::TeenTroll => 3.2,
            Foe::AdultTroll => 5.4,
            Foe::TrollKing => 7.5,
            Foe::Dragon(Dragon::Golden) => 9.0,
            Foe::Dragon(_) => 7.0,
            Foe::SeraphWarden => 2.6,
            Foe::Bear => 1.6,
            Foe::Wolf | Foe::Boar | Foe::Spider => 1.0,
            _ => 1.8,
        }
    }
}

/// A number of the same foe at the same tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoeGroup {
    pub foe: Foe,
    pub tier: Tier,
    pub count: u8,
}

impl CampKind {
    pub fn name(self) -> &'static str {
        match self {
            CampKind::BanditHideout => "bandit hideout",
            CampKind::RoamingGang => "roaming gang",
            CampKind::TrollCamp => "troll camp",
            CampKind::HunterCabin => "hunter's cabin",
            CampKind::BeastDen(Beast::Wolves) => "wolf den",
            CampKind::BeastDen(Beast::Bears) => "bear cave",
            CampKind::BeastDen(Beast::Spiders) => "spider nest",
            CampKind::BeastDen(Beast::Boars) => "boar thicket",
            CampKind::CultLair => "cult lair",
            CampKind::NecromancerTower => "necromancer's tower",
            CampKind::Crypt => "crypt",
            CampKind::SeraphRuin => "Seraph ruin",
            CampKind::TrollLair => "troll lair",
            CampKind::DragonLair(Dragon::Ruby) => "ruby dragon's lair",
            CampKind::DragonLair(Dragon::Emerald) => "emerald dragon's lair",
            CampKind::DragonLair(Dragon::Sapphire) => "sapphire dragon's lair",
            CampKind::DragonLair(Dragon::Golden) => "golden dragon's lair",
            CampKind::TrollKing => "troll king's hall",
            CampKind::Demon => "hellborn's lair",
        }
    }

    /// Camps of a single Expert or Legendary opponent. The rest take their tier from the area.
    pub fn fixed_tier(self) -> Option<Tier> {
        match self {
            CampKind::TrollLair => Some(Tier::Expert),
            CampKind::DragonLair(d) => Some(d.tier()),
            CampKind::TrollKing | CampKind::Demon => Some(Tier::Legendary),
            _ => None,
        }
    }

    /// How many named characters live there (the rest are nameless foes).
    pub fn named(self) -> (i32, i32) {
        match self {
            CampKind::BanditHideout => (2, 3),
            CampKind::RoamingGang => (1, 2),
            CampKind::HunterCabin | CampKind::NecromancerTower | CampKind::Demon => (1, 1),
            CampKind::CultLair => (2, 3),
            _ => (0, 0),
        }
    }

    /// Who lives there. `area` is the tier of the surroundings.
    fn roster(self, area: Tier, rng: &mut Rng) -> Vec<FoeGroup> {
        let mut g = |foe: Foe, lo: i32, hi: i32, tier: Tier| FoeGroup { foe, tier: foe.fixed_tier().unwrap_or(tier), count: rng.int(lo, hi) as u8 };
        match self {
            CampKind::BanditHideout => vec![g(Foe::Bandit, 4, 9, area)],
            CampKind::RoamingGang => vec![g(Foe::Bandit, 3, 6, area)],
            CampKind::TrollCamp => vec![g(Foe::BabyTroll, 2, 4, area), g(Foe::TeenTroll, 1, 2, area)],
            CampKind::HunterCabin | CampKind::Demon => Vec::new(),
            CampKind::BeastDen(Beast::Wolves) => vec![g(Foe::Wolf, 3, 6, area)],
            CampKind::BeastDen(Beast::Bears) => vec![g(Foe::Bear, 1, 3, area)],
            CampKind::BeastDen(Beast::Spiders) => vec![g(Foe::Spider, 4, 8, area)],
            CampKind::BeastDen(Beast::Boars) => vec![g(Foe::Boar, 3, 5, area)],
            CampKind::CultLair => vec![g(Foe::Cultist, 3, 7, area)],
            CampKind::NecromancerTower => vec![g(Foe::Undead, 4, 8, area.max(Tier::Skilled))],
            CampKind::Crypt => vec![g(Foe::Undead, 6, 12, area)],
            CampKind::SeraphRuin => vec![g(Foe::SeraphWarden, 2, 4, area)],
            CampKind::TrollLair => vec![g(Foe::AdultTroll, 1, 1, area)],
            CampKind::DragonLair(d) => vec![g(Foe::Dragon(d), 1, 1, area)],
            CampKind::TrollKing => vec![g(Foe::TrollKing, 1, 1, area)],
        }
    }

    fn rule(self) -> Rule {
        use Biome::*;
        let r = |biomes: &'static [(Biome, f32)], place: [f32; 3], gap: f64| Rule { biomes, place, gap };
        // place: preference for [wilderness, border of a territory, deep inside a territory]
        match self {
            CampKind::BanditHideout => r(&[(Forest, 0.8), (Taiga, 0.6), (Grassland, 0.5), (Steppe, 0.5), (Badlands, 0.6), (Alpine, 0.3)], [0.4, 1.0, 0.7], 450.0),
            CampKind::RoamingGang => r(&[(Grassland, 1.0), (Steppe, 1.0), (Forest, 0.6), (Taiga, 0.4)], [0.0, 0.6, 1.0], 300.0),
            CampKind::TrollCamp => r(&[(Alpine, 1.0), (Tundra, 0.8), (Swamp, 0.6), (Taiga, 0.6), (Snow, 0.5), (Badlands, 0.4)], [1.0, 0.5, 0.1], 700.0),
            CampKind::HunterCabin => r(&[(Forest, 1.0), (Taiga, 1.0), (Tundra, 0.5), (Grassland, 0.3)], [0.8, 1.0, 0.3], 400.0),
            CampKind::BeastDen(b) => {
                let biomes: &'static [(Biome, f32)] = match b {
                    Beast::Wolves => &[(Forest, 1.0), (Taiga, 1.0), (Grassland, 0.5), (Tundra, 0.6)],
                    Beast::Bears => &[(Taiga, 1.0), (Forest, 0.8), (Alpine, 0.5)],
                    Beast::Spiders => &[(Swamp, 1.0), (Forest, 0.5)],
                    Beast::Boars => &[(Grassland, 1.0), (Forest, 0.8), (Steppe, 0.5)],
                };
                r(biomes, [1.0, 0.7, 0.3], 350.0)
            }
            CampKind::CultLair => r(&[(Swamp, 0.8), (Forest, 0.6), (Badlands, 0.6), (Alpine, 0.4), (Taiga, 0.4)], [0.7, 1.0, 0.2], 600.0),
            CampKind::NecromancerTower => r(&[(Badlands, 1.0), (Swamp, 0.8), (Tundra, 0.8), (Alpine, 0.5)], [1.0, 0.4, 0.0], 900.0),
            CampKind::Crypt => r(&[(Grassland, 0.6), (Forest, 0.6), (Steppe, 0.6), (Taiga, 0.6), (Tundra, 0.6), (Badlands, 0.6), (Alpine, 0.3)], [1.0, 0.8, 0.3], 450.0),
            CampKind::SeraphRuin => r(&[(Alpine, 1.0), (Snow, 1.0), (Badlands, 0.8), (Tundra, 0.6), (Steppe, 0.4), (Grassland, 0.3), (Forest, 0.3)], [1.0, 0.3, 0.0], 1000.0),
            CampKind::TrollLair => r(&[(Alpine, 1.0), (Tundra, 0.8), (Taiga, 0.6), (Swamp, 0.5)], [1.0, 0.4, 0.0], 700.0),
            CampKind::DragonLair(d) => {
                let biomes: &'static [(Biome, f32)] = match d {
                    Dragon::Ruby => &[(Badlands, 1.0), (Alpine, 0.8), (Steppe, 0.4)],
                    Dragon::Emerald => &[(Forest, 1.0), (Swamp, 1.0), (Taiga, 0.6)],
                    Dragon::Sapphire => &[(Snow, 1.0), (Tundra, 0.9), (Alpine, 0.6), (Beach, 0.5)],
                    Dragon::Golden => &[(Alpine, 1.0), (Snow, 1.0), (Badlands, 0.7)],
                };
                r(biomes, [1.0, 0.2, 0.0], 900.0)
            }
            CampKind::TrollKing => r(&[(Alpine, 1.0), (Tundra, 0.7), (Taiga, 0.5)], [1.0, 0.3, 0.0], 800.0),
            CampKind::Demon => r(&[(Badlands, 1.0), (Snow, 0.8), (Alpine, 0.8), (Swamp, 0.8), (Tundra, 0.7), (Taiga, 0.4), (Forest, 0.3)], [1.0, 0.3, 0.0], 800.0),
        }
    }
}

#[derive(Clone, Copy)]
struct Rule {
    biomes: &'static [(Biome, f32)],
    place: [f32; 3],
    /// Minimum distance to any settlement.
    gap: f64,
}

/// Spawn weights for the ordinary camps. Seraph ruins, lone Expert and Legendary opponents and existing
/// crypts are added separately.
const MIX: &[(CampKind, f32)] = &[
    (CampKind::BanditHideout, 3.0),
    (CampKind::RoamingGang, 1.5),
    (CampKind::TrollCamp, 0.8),
    (CampKind::HunterCabin, 1.5),
    (CampKind::BeastDen(Beast::Wolves), 2.0),
    (CampKind::BeastDen(Beast::Bears), 1.0),
    (CampKind::BeastDen(Beast::Spiders), 1.0),
    (CampKind::BeastDen(Beast::Boars), 1.0),
    (CampKind::CultLair, 0.6),
    (CampKind::NecromancerTower, 0.4),
    (CampKind::Crypt, 1.0),
];

/// Lone Expert opponents, one to three per world (more on big worlds).
const EXPERTS: &[(CampKind, f32)] = &[
    (CampKind::TrollLair, 1.2),
    (CampKind::DragonLair(Dragon::Ruby), 0.6),
    (CampKind::DragonLair(Dragon::Emerald), 0.6),
    (CampKind::DragonLair(Dragon::Sapphire), 0.6),
];

/// Legendary opponents: none, one or two per world, never two of a kind.
const LEGENDS: [CampKind; 3] = [CampKind::Demon, CampKind::DragonLair(Dragon::Golden), CampKind::TrollKing];

fn legend_name(rng: &mut Rng, start: &[&str], end: &[&str]) -> String {
    format!("{}{}", rng.pick(start), rng.pick(end))
}

const TROLL_START: &[&str] = &["Gru", "Mog", "Hrak", "Ulg", "Bor", "Thrum", "Grak", "Dun"];
const TROLL_END: &[&str] = &["kk", "dar", "gor", "mash", "dun", "rok"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Camp {
    pub id: CampId,
    pub kind: CampKind,
    pub name: String,
    pub pos: DVec2,
    pub region: Option<RegionId>,
    /// Whose territory it lies in.
    pub territory: Option<FactionId>,
    pub leader: Option<NpcId>,
    /// Named characters living there.
    pub members: Vec<NpcId>,
    /// The toughest thing there.
    pub tier: Tier,
    /// Nameless fighters or beasts.
    pub foes: Vec<FoeGroup>,
    pub hostile: bool,
    /// Someone secretly paying or protecting them.
    pub patron: Option<Actor>,
    pub goal: Option<Goal>,
    /// Roaming gangs walk this loop.
    pub route: Vec<DVec2>,
    /// Index into `WorldMap::dungeons` when it has a built layout.
    pub dungeon: Option<usize>,
}

impl Camp {
    pub fn foe_count(&self) -> u32 {
        self.foes.iter().map(|g| g.count as u32).sum()
    }
}

const ADJ: &[&str] = &["Red", "Black", "Rotten", "Hanged", "Broken", "Crow's", "Howling", "Bloody", "Old", "Deep", "Bone", "Cold", "Grim", "Silent"];

fn camp_name(kind: CampKind, s: &Society, rng: &mut Rng) -> String {
    let adj = *rng.pick(ADJ);
    match kind {
        CampKind::BanditHideout => format!("{adj} {}", rng.pick(&["Hollow", "Den", "Hideout", "Nest", "Camp"])),
        CampKind::RoamingGang => format!("the {adj} {}", rng.pick(&["Riders", "Blades", "Dogs", "Brotherhood", "Crew"])),
        CampKind::TrollCamp => format!("{adj} Troll Camp"),
        CampKind::TrollLair => format!("Lair of {} the Troll", legend_name(rng, TROLL_START, TROLL_END)),
        CampKind::TrollKing => format!("Hall of {} the Troll King", legend_name(rng, TROLL_START, TROLL_END)),
        CampKind::DragonLair(d) => {
            let name = legend_name(rng, &["Aur", "Sol", "Vael", "Kyr", "Ith", "Pyr", "Zar", "Nym"], &["umvex", "athrax", "orinth", "yssar", "andor", "ivex"]);
            format!("Lair of {name} the {}", d.title())
        }
        // Renamed after the hellborn living there once it has a name.
        CampKind::Demon => "the Scar".into(),
        CampKind::HunterCabin => "Hunter's Cabin".into(),
        CampKind::BeastDen(_) => {
            let k = kind.name();
            let mut c = k.chars();
            let k = c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default();
            format!("{adj} {k}")
        }
        CampKind::CultLair => format!("the {adj} Sanctum"),
        CampKind::NecromancerTower => format!("the {adj} Tower"),
        CampKind::Crypt => {
            let human = super::data::race_by_name("human").unwrap_or(super::ids::RaceId(0));
            format!("{} of {}", rng.pick(&["Barrow", "Crypt", "Tomb", "Ossuary"]), names::place(&super::data::race(human).names, rng))
        }
        CampKind::SeraphRuin => lore::ruin_name(&s.lore, rng),
    }
}

/// How dangerous each cell is, 0 to about 1: far from where players start, outside any realm, high up.
fn danger(s: &Society, map: &WorldMap) -> Vec<f32> {
    let spawn = DVec2::new(map.spawn[0] as f64, map.spawn[2] as f64);
    let half = map.cfg.size as f64 * 0.5;
    (0..s.atlas.len())
        .map(|c| {
            let far = (s.atlas.center(c).distance(spawn) / half).min(1.0) as f32;
            let wild = if s.atlas.owner(c).is_none() { 0.15 } else { 0.0 };
            let high = (s.atlas.height[c] / map.cfg.max_height).clamp(0.0, 1.0) * 0.25;
            far * 0.7 + wild + high
        })
        .collect()
}

/// The tier of group foes in an area.
fn area_tier(danger: f32) -> Tier {
    if danger < 0.45 {
        Tier::Common
    } else if danger < 0.75 {
        Tier::Skilled
    } else {
        Tier::Veteran
    }
}

/// Places the camps. Runs after factions so it knows where the settlements and borders are.
pub(super) fn generate(s: &mut Society, map: &WorldMap, rng: &mut Rng) {
    let danger = danger(s, map);

    // The crypts that already have a built layout come first.
    for (di, d) in map.dungeons.iter().enumerate() {
        let o = d.crypt_origin();
        let pos = DVec2::new(o.x, o.z);
        let id = CampId(s.camps.len() as u32);
        s.camps.push(Camp {
            id,
            kind: CampKind::Crypt,
            name: d.name.clone(),
            pos,
            region: s.atlas.region_at(pos),
            territory: s.atlas.owner_at(pos),
            leader: None,
            members: Vec::new(),
            tier: Tier::Skilled,
            foes: vec![FoeGroup { foe: Foe::Undead, tier: Tier::Skilled, count: d.foes.len().min(255) as u8 }],
            hostile: true,
            patron: None,
            goal: None,
            route: Vec::new(),
            dungeon: Some(di),
        });
    }

    // Distance from every cell to the nearest settlement, and cells already taken by a camp.
    let site_dist: Vec<f64> = (0..s.atlas.len())
        .map(|c| {
            let p = s.atlas.center(c);
            s.sites.iter().map(|x| x.pos.distance(p)).fold(f64::MAX, f64::min)
        })
        .collect();
    let mut taken = vec![false; s.atlas.len()];
    for c in &s.camps {
        block(&s.atlas, &mut taken, c.pos);
    }

    // The strongest go first so they get the wildest spots.
    let land = s.atlas.land_km2();
    let mut kinds: Vec<CampKind> = Vec::new();
    let mut pool = LEGENDS.to_vec();
    rng.shuffle(&mut pool);
    kinds.extend(pool.into_iter().take(rng.weighted(&[1.0, 2.0, 1.0]).unwrap_or(0)));
    let experts = rng.int(1, 3) + (land / 40.0) as i32;
    let w: Vec<f32> = EXPERTS.iter().map(|e| e.1).collect();
    for _ in 0..experts {
        kinds.push(EXPERTS[rng.weighted(&w).unwrap_or(0)].0);
    }
    kinds.extend(std::iter::repeat_n(CampKind::SeraphRuin, rng.int(1, 3) as usize));
    let count = (land * 1.2 * rng.range(0.8, 1.2)).round().clamp(6.0, 120.0) as i32;
    let w: Vec<f32> = MIX.iter().map(|m| m.1).collect();
    for _ in 0..count {
        kinds.push(MIX[rng.weighted(&w).unwrap_or(0)].0);
    }

    for kind in kinds {
        let rule = kind.rule();
        let lone = kind.fixed_tier().is_some();
        // Crowded worlds: special places settle for half the distance from people rather than not appearing.
        let relaxed = Rule { gap: rule.gap * 0.5, ..rule };
        let special = lone || matches!(kind, CampKind::SeraphRuin | CampKind::TrollCamp | CampKind::NecromancerTower);
        let cell = choose_cell(&s.atlas, &site_dist, &taken, &danger, lone, &rule, rng)
            .or_else(|| special.then(|| choose_cell(&s.atlas, &site_dist, &taken, &danger, lone, &relaxed, rng)).flatten());
        let Some(cell) = cell else { continue };
        let pos = s.atlas.center(cell);
        let id = CampId(s.camps.len() as u32);
        let territory = s.atlas.owner(cell);
        let mut route = Vec::new();
        if kind == CampKind::RoamingGang {
            route = gang_route(s, territory, pos, rng);
            if route.is_empty() {
                continue;
            }
        }
        block(&s.atlas, &mut taken, pos);
        let name = camp_name(kind, s, rng);
        let hostile = kind != CampKind::HunterCabin || rng.chance(0.25);
        let area = area_tier(danger[cell] + rng.range(-0.08, 0.08));
        let foes = kind.roster(area, rng);
        let tier = kind.fixed_tier().or(foes.iter().map(|g| g.tier).max()).unwrap_or(area);
        s.camps.push(Camp {
            id,
            kind,
            name,
            pos,
            region: s.atlas.region(cell),
            territory,
            leader: None,
            members: Vec::new(),
            tier,
            foes,
            hostile,
            patron: None,
            goal: None,
            route,
            dungeon: None,
        });
    }
}

const CAMP_GAP: f64 = 250.0;

/// Marks the cells within `CAMP_GAP` of a camp so no other camp goes there.
fn block(atlas: &Atlas, taken: &mut [bool], p: DVec2) {
    let r = (CAMP_GAP / atlas.cell as f64).ceil() as i64;
    let Some(c) = atlas.cell_at(p) else { return };
    let (ci, cj) = ((c % atlas.n) as i64, (c / atlas.n) as i64);
    for j in (cj - r).max(0)..=(cj + r).min(atlas.n as i64 - 1) {
        for i in (ci - r).max(0)..=(ci + r).min(atlas.n as i64 - 1) {
            let k = j as usize * atlas.n + i as usize;
            if atlas.center(k).distance(p) < CAMP_GAP {
                taken[k] = true;
            }
        }
    }
}

/// `deep`: prefer the most dangerous places (for lone Expert and Legendary opponents).
fn choose_cell(atlas: &Atlas, site_dist: &[f64], taken: &[bool], danger: &[f32], deep: bool, rule: &Rule, rng: &mut Rng) -> Option<usize> {
    let mut best: Option<(f32, usize)> = None;
    for c in 0..atlas.len() {
        if !atlas.land(c) || taken[c] || site_dist[c] < rule.gap {
            continue;
        }
        let b = rule.biomes.iter().find(|(x, _)| *x == atlas.biome[c]).map_or(0.0, |(_, w)| *w);
        if b <= 0.0 {
            continue;
        }
        let place = match atlas.owner(c) {
            None => rule.place[0],
            Some(f) => {
                let border = super::atlas::neighbors8(atlas.n, c).any(|(nb, _)| atlas.land(nb) && atlas.owner(nb) != Some(f));
                if border { rule.place[1] } else { rule.place[2] }
            }
        };
        if place <= 0.0 {
            continue;
        }
        let depth = if deep { 0.2 + danger[c] } else { 1.0 };
        let score = b * place * depth * rng.range(0.4, 1.0);
        if best.is_none_or(|(v, _)| score > v) {
            best = Some((score, c));
        }
    }
    best.map(|(_, c)| c)
}

/// A loop from the gang's camp past two settlements of the faction whose roads they prey on.
fn gang_route(s: &Society, territory: Option<FactionId>, pos: DVec2, rng: &mut Rng) -> Vec<DVec2> {
    let Some(f) = territory else { return Vec::new() };
    let mut near: Vec<_> = s.factions[f.index()].sites.iter().map(|x| s.sites[x.index()].pos).collect();
    if near.len() < 2 {
        return Vec::new();
    }
    near.sort_by(|a, b| a.distance(pos).total_cmp(&b.distance(pos)));
    let (a, b) = (near[0], near[1 + rng.below((near.len() - 1).min(2))]);
    // Stay off the doorstep: turn around 150 m short of each settlement.
    let short = |t: DVec2| t + (pos - t).normalize_or_zero() * 150.0;
    vec![pos, short(a), short(b)]
}

/// Secret patrons and goals, once organizations and people exist.
pub(super) fn link(s: &mut Society, rng: &mut Rng) {
    for ci in 0..s.camps.len() {
        let c = &s.camps[ci];
        let nearest_site = s
            .sites
            .iter()
            .filter(|x| Some(x.faction) == c.territory || c.territory.is_none())
            .min_by(|a, b| a.pos.distance(c.pos).total_cmp(&b.pos.distance(c.pos)))
            .map(|x| x.id);
        let nearest = |kind: CampKind| s.camps.iter().filter(|x| x.kind == kind).min_by(|a, b| a.pos.distance(c.pos).total_cmp(&b.pos.distance(c.pos))).map(|x| x.id);
        let (ruin, demon) = (nearest(CampKind::SeraphRuin), nearest(CampKind::Demon));

        let mut patron = None;
        if matches!(c.kind, CampKind::BanditHideout | CampKind::RoamingGang)
            && let Some(f) = c.territory
        {
            // A criminal organization of the same faction, or a hostile neighbor stirring up trouble.
            let crooks: Vec<_> = s.orgs.iter().filter(|o| o.faction == f && o.kind == OrgKind::Criminal).map(|o| Actor::Org(o.id)).collect();
            let enemies: Vec<_> = s.relations.outgoing(Actor::Faction(f)).filter(|(t, r)| matches!(t, Actor::Faction(_)) && r.opinion < -40).map(|(t, _)| t).collect();
            if !crooks.is_empty() && rng.chance(0.3) {
                patron = Some(*rng.pick(&crooks));
            } else if !enemies.is_empty() && rng.chance(0.15) {
                patron = Some(*rng.pick(&enemies));
            }
        }
        if c.kind == CampKind::CultLair {
            let cults: Vec<_> = s.orgs.iter().filter(|o| o.kind == OrgKind::Cult).map(|o| Actor::Org(o.id)).collect();
            if !cults.is_empty() {
                patron = Some(*rng.pick(&cults));
            }
        }

        let goal = match c.kind {
            CampKind::BanditHideout | CampKind::RoamingGang => nearest_site.map(|x| Goal::at(GoalKind::Raid, Target::Site(x))),
            CampKind::TrollCamp | CampKind::TrollLair => Some(Goal::new(if rng.chance(0.5) { GoalKind::Hoard } else { GoalKind::Survive })),
            CampKind::TrollKing => nearest_site.map(|x| Goal::at(GoalKind::Conquer, Target::Site(x))),
            CampKind::DragonLair(_) => Some(Goal::new(GoalKind::Hoard)),
            CampKind::Demon => Some(Goal::new(GoalKind::Summon)),
            CampKind::HunterCabin => Some(Goal::new(if rng.chance(0.5) { GoalKind::Freedom } else { GoalKind::Survive })),
            CampKind::CultLair => Some(match demon {
                Some(d) => Goal::at(GoalKind::Summon, Target::Camp(d)),
                None => Goal { kind: GoalKind::Relic, target: ruin.map(Target::Camp) },
            }),
            CampKind::NecromancerTower => Some(Goal::new(if rng.chance(0.5) { GoalKind::Power } else { GoalKind::Knowledge })),
            _ => None,
        };
        let c = &mut s.camps[ci];
        c.patron = patron;
        c.goal = goal;
    }
}

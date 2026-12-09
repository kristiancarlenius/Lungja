//! Enemy camps and other places of danger outside the settlements: bandit hideouts, roaming gangs,
//! giant camps, lone hunters, beast dens, cult lairs, necromancer towers, crypts and Seraph ruins.

use glam::DVec2;
use serde::{Deserialize, Serialize};

use super::atlas::Atlas;
use super::data::{GoalKind, OrgKind};
use super::ids::{Actor, CampId, FactionId, NpcId, RegionId, Target};
use super::{Goal, Society, lore, names};
use crate::biome::Biome;
use crate::map::WorldMap;
use crate::rng::Rng;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Beast {
    Wolves,
    Bears,
    Spiders,
    Boars,
    Trolls,
    Wyvern,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CampKind {
    BanditHideout,
    RoamingGang,
    GiantCamp,
    HunterCabin,
    BeastDen(Beast),
    CultLair,
    NecromancerTower,
    Crypt,
    /// A ruin of the Seraphine, guarded by what they left behind.
    SeraphRuin,
}

impl CampKind {
    pub fn name(self) -> &'static str {
        match self {
            CampKind::BanditHideout => "bandit hideout",
            CampKind::RoamingGang => "roaming gang",
            CampKind::GiantCamp => "giant camp",
            CampKind::HunterCabin => "hunter's cabin",
            CampKind::BeastDen(Beast::Wolves) => "wolf den",
            CampKind::BeastDen(Beast::Bears) => "bear cave",
            CampKind::BeastDen(Beast::Spiders) => "spider nest",
            CampKind::BeastDen(Beast::Boars) => "boar thicket",
            CampKind::BeastDen(Beast::Trolls) => "troll cave",
            CampKind::BeastDen(Beast::Wyvern) => "wyvern roost",
            CampKind::CultLair => "cult lair",
            CampKind::NecromancerTower => "necromancer's tower",
            CampKind::Crypt => "crypt",
            CampKind::SeraphRuin => "Seraph ruin",
        }
    }

    /// How many named characters live there (the rest are nameless foes).
    pub fn named(self) -> (i32, i32) {
        match self {
            CampKind::BanditHideout => (2, 3),
            CampKind::RoamingGang => (1, 2),
            CampKind::HunterCabin | CampKind::NecromancerTower => (1, 1),
            CampKind::CultLair => (2, 3),
            _ => (0, 0),
        }
    }

    fn rule(self) -> Rule {
        use Biome::*;
        let r = |biomes: &'static [(Biome, f32)], place: [f32; 3], gap: f64, foes: (i32, i32), threat: (i32, i32)| Rule { biomes, place, gap, foes, threat };
        // place: preference for [wilderness, border of a territory, deep inside a territory]
        match self {
            CampKind::BanditHideout => r(&[(Forest, 0.8), (Taiga, 0.6), (Grassland, 0.5), (Steppe, 0.5), (Badlands, 0.6), (Alpine, 0.3)], [0.4, 1.0, 0.7], 450.0, (4, 9), (2, 3)),
            CampKind::RoamingGang => r(&[(Grassland, 1.0), (Steppe, 1.0), (Forest, 0.6), (Taiga, 0.4)], [0.0, 0.6, 1.0], 300.0, (3, 6), (2, 3)),
            CampKind::GiantCamp => r(&[(Alpine, 1.0), (Tundra, 0.8), (Snow, 0.6), (Badlands, 0.5), (Steppe, 0.3)], [1.0, 0.4, 0.1], 800.0, (1, 3), (4, 5)),
            CampKind::HunterCabin => r(&[(Forest, 1.0), (Taiga, 1.0), (Tundra, 0.5), (Grassland, 0.3)], [0.8, 1.0, 0.3], 400.0, (0, 0), (1, 1)),
            CampKind::BeastDen(b) => {
                let biomes: &'static [(Biome, f32)] = match b {
                    Beast::Wolves => &[(Forest, 1.0), (Taiga, 1.0), (Grassland, 0.5), (Tundra, 0.6)],
                    Beast::Bears => &[(Taiga, 1.0), (Forest, 0.8), (Alpine, 0.5)],
                    Beast::Spiders => &[(Swamp, 1.0), (Forest, 0.5)],
                    Beast::Boars => &[(Grassland, 1.0), (Forest, 0.8), (Steppe, 0.5)],
                    Beast::Trolls => &[(Alpine, 1.0), (Swamp, 0.6), (Taiga, 0.4)],
                    Beast::Wyvern => &[(Alpine, 1.0), (Snow, 0.8), (Badlands, 0.6)],
                };
                let (foes, threat) = match b {
                    Beast::Wolves => ((3, 6), (1, 2)),
                    Beast::Bears => ((1, 2), (2, 3)),
                    Beast::Spiders => ((4, 8), (2, 3)),
                    Beast::Boars => ((3, 5), (1, 1)),
                    Beast::Trolls => ((1, 3), (3, 4)),
                    Beast::Wyvern => ((1, 2), (4, 5)),
                };
                r(biomes, [1.0, 0.7, 0.3], 350.0, foes, threat)
            }
            CampKind::CultLair => r(&[(Swamp, 0.8), (Forest, 0.6), (Badlands, 0.6), (Alpine, 0.4), (Taiga, 0.4)], [0.7, 1.0, 0.2], 600.0, (3, 7), (3, 3)),
            CampKind::NecromancerTower => r(&[(Badlands, 1.0), (Swamp, 0.8), (Tundra, 0.8), (Alpine, 0.5)], [1.0, 0.4, 0.0], 900.0, (4, 8), (4, 4)),
            CampKind::Crypt => r(&[(Grassland, 0.6), (Forest, 0.6), (Steppe, 0.6), (Taiga, 0.6), (Tundra, 0.6), (Badlands, 0.6), (Alpine, 0.3)], [1.0, 0.8, 0.3], 450.0, (6, 12), (3, 3)),
            CampKind::SeraphRuin => r(&[(Alpine, 1.0), (Snow, 1.0), (Badlands, 0.8), (Tundra, 0.6), (Steppe, 0.4), (Grassland, 0.3), (Forest, 0.3)], [1.0, 0.3, 0.0], 1000.0, (2, 5), (5, 5)),
        }
    }
}

struct Rule {
    biomes: &'static [(Biome, f32)],
    place: [f32; 3],
    /// Minimum distance to any settlement.
    gap: f64,
    foes: (i32, i32),
    threat: (i32, i32),
}

/// Spawn weights for the generated camps. Seraph ruins and existing crypts are added separately.
const MIX: &[(CampKind, f32)] = &[
    (CampKind::BanditHideout, 3.0),
    (CampKind::RoamingGang, 1.5),
    (CampKind::GiantCamp, 0.8),
    (CampKind::HunterCabin, 1.5),
    (CampKind::BeastDen(Beast::Wolves), 2.0),
    (CampKind::BeastDen(Beast::Bears), 1.0),
    (CampKind::BeastDen(Beast::Spiders), 1.0),
    (CampKind::BeastDen(Beast::Boars), 1.0),
    (CampKind::BeastDen(Beast::Trolls), 0.6),
    (CampKind::BeastDen(Beast::Wyvern), 0.3),
    (CampKind::CultLair, 0.6),
    (CampKind::NecromancerTower, 0.4),
    (CampKind::Crypt, 1.0),
];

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
    /// Nameless fighters or beasts.
    pub foes: u8,
    /// 1 (easy) to 5 (deadly).
    pub threat: u8,
    pub hostile: bool,
    /// Someone secretly paying or protecting them.
    pub patron: Option<Actor>,
    pub goal: Option<Goal>,
    /// Roaming gangs walk this loop.
    pub route: Vec<DVec2>,
    /// Index into `WorldMap::dungeons` when it has a built layout.
    pub dungeon: Option<usize>,
}

const ADJ: &[&str] = &["Red", "Black", "Rotten", "Hanged", "Broken", "Crow's", "Howling", "Bloody", "Old", "Deep", "Bone", "Cold", "Grim", "Silent"];

fn camp_name(kind: CampKind, s: &Society, rng: &mut Rng) -> String {
    let adj = *rng.pick(ADJ);
    match kind {
        CampKind::BanditHideout => format!("{adj} {}", rng.pick(&["Hollow", "Den", "Hideout", "Nest", "Camp"])),
        CampKind::RoamingGang => format!("the {adj} {}", rng.pick(&["Riders", "Blades", "Dogs", "Brotherhood", "Crew"])),
        CampKind::GiantCamp => format!("{adj} Giants' Camp"),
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

/// Places the camps. Runs after factions so it knows where the settlements and borders are.
pub(super) fn generate(s: &mut Society, map: &WorldMap, rng: &mut Rng) {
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
            foes: d.foes.len().min(255) as u8,
            threat: 3,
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

    let land = s.atlas.land_km2();
    let ruins = rng.int(1, 3);
    let count = (land * 1.2 * rng.range(0.8, 1.2)).round().clamp(6.0, 120.0) as i32;
    let weights: Vec<f32> = MIX.iter().map(|m| m.1).collect();
    let mut kinds: Vec<CampKind> = std::iter::repeat_n(CampKind::SeraphRuin, ruins as usize).collect();
    for _ in 0..count {
        kinds.push(MIX[rng.weighted(&weights).unwrap_or(0)].0);
    }

    for kind in kinds {
        let rule = kind.rule();
        let Some(cell) = choose_cell(&s.atlas, &site_dist, &taken, &rule, rng) else { continue };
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
        s.camps.push(Camp {
            id,
            kind,
            name,
            pos,
            region: s.atlas.region(cell),
            territory,
            leader: None,
            members: Vec::new(),
            foes: rng.int(rule.foes.0, rule.foes.1) as u8,
            threat: rng.int(rule.threat.0, rule.threat.1) as u8,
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

fn choose_cell(atlas: &Atlas, site_dist: &[f64], taken: &[bool], rule: &Rule, rng: &mut Rng) -> Option<usize> {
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
        let score = b * place * rng.range(0.4, 1.0);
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
        let ruin = s.camps.iter().filter(|x| x.kind == CampKind::SeraphRuin).min_by(|a, b| a.pos.distance(c.pos).total_cmp(&b.pos.distance(c.pos))).map(|x| x.id);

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
            CampKind::GiantCamp => Some(Goal::new(if rng.chance(0.5) { GoalKind::Hoard } else { GoalKind::Survive })),
            CampKind::HunterCabin => Some(Goal::new(if rng.chance(0.5) { GoalKind::Freedom } else { GoalKind::Survive })),
            CampKind::CultLair => Some(Goal { kind: GoalKind::Relic, target: ruin.map(Target::Camp) }),
            CampKind::NecromancerTower => Some(Goal::new(if rng.chance(0.5) { GoalKind::Power } else { GoalKind::Knowledge })),
            _ => None,
        };
        let c = &mut s.camps[ci];
        c.patron = patron;
        c.goal = goal;
    }
}

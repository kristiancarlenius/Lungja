//! Factions (kingdoms, strongholds, forest realms, outposts, coves): how many of each race, where their
//! seats are, how far their territory reaches, which settlements they found, and how they feel about each other.

use std::cmp::Ordering;
use std::collections::{BTreeSet, BinaryHeap};

use glam::DVec2;
use serde::{Deserialize, Serialize};

use super::atlas::{Atlas, neighbors4, neighbors8};
use super::data::{self, GoalKind, RaceDef, ShaperDef, SiteKind};
use super::history::{Event, EventKind, when};
use super::ids::{Actor, FactionId, NpcId, RaceId, RegionId, SiteId, Target};
use super::relations::Bond;
use super::{Goal, Society, names};
use crate::biome::Biome;
use crate::map::WorldMap;
use crate::rng::Rng;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Faction {
    pub id: FactionId,
    pub name: String,
    pub race: RaceId,
    /// "Kingdom", "Stronghold", "Outpost"... from the race data.
    pub kind: String,
    pub seat: SiteId,
    pub sites: Vec<SiteId>,
    pub ruler: Option<NpcId>,
    pub goal: Goal,
    /// Year founded, relative to now.
    pub founded: i32,
    pub territory_km2: f32,
    /// Rough military and economic weight, from its settlements.
    pub strength: f32,
    /// sRGB for maps.
    pub color: u32,
}

/// A settlement a faction owns: the plan for one, its people and (once built) its layout.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Site {
    pub id: SiteId,
    pub name: String,
    pub kind: SiteKind,
    pub faction: FactionId,
    pub race: RaceId,
    /// World position in meters (x, z).
    pub pos: DVec2,
    pub region: Option<RegionId>,
    pub coastal: bool,
    pub leader: Option<NpcId>,
    pub residents: Vec<NpcId>,
    /// Index into `WorldMap::settlements` once this site has a built layout.
    pub layout: Option<usize>,
}

impl Site {
    fn weight(&self) -> f32 {
        match self.kind {
            SiteKind::Capital => 10.0,
            SiteKind::Town => 5.0,
            SiteKind::Fort => 3.0,
            SiteKind::Camp => 3.0,
            SiteKind::Village | SiteKind::Mine => 2.0,
            SiteKind::Hamlet => 1.0,
        }
    }
}

const SUITABLE: f32 = 0.25;

/// Decides how many factions of each race this world gets, places their seats, grows territory and
/// founds their settlements.
pub(super) fn found(atlas: &mut Atlas, shaper: &ShaperDef, years: i32, rng: &mut Rng) -> (Vec<Faction>, Vec<Site>) {
    let races = data::races();
    let habitat: Vec<Vec<f32>> = races.iter().map(|r| (0..atlas.len()).map(|c| atlas.habitat(c, r)).collect()).collect();
    let land = atlas.land_km2();

    let mut plan: Vec<RaceId> = Vec::new();
    for (ri, r) in races.iter().enumerate() {
        if r.factions.count.1 == 0 {
            continue;
        }
        let suitable = habitat[ri].iter().filter(|h| **h > SUITABLE).count();
        if suitable < 6 {
            log::info!("no land suits {}", r.plural);
            continue;
        }
        let f = &r.factions;
        let want = land * f.per_km2 * shaper.favour(r) * rng.range(0.6, 1.4);
        let count = (want.round().max(0.0) as u32).clamp(f.count.0, f.count.1);
        plan.extend(std::iter::repeat_n(RaceId(ri as u32), count as usize));
    }
    // Big realms first, so outposts and coves fill the gaps between them.
    plan.sort_by(|a, b| races[b.index()].factions.reach.total_cmp(&races[a.index()].factions.reach).then(a.cmp(b)));

    let mut seats: Vec<(RaceId, usize)> = Vec::new();
    for race in plan {
        let r = data::race(race);
        let hab = &habitat[race.index()];
        let mut best: Option<(f32, usize)> = None;
        for (c, h) in hab.iter().enumerate() {
            if *h <= SUITABLE || !seats.iter().all(|(or, oc)| atlas.distance(c, *oc) >= spacing(r, data::race(*or))) {
                continue;
            }
            let s = h * rng.range(0.55, 1.0);
            if best.is_none_or(|(b, _)| s > b) {
                best = Some((s, c));
            }
        }
        match best {
            Some((_, c)) => seats.push((race, c)),
            None => log::info!("no room for another {} {}", r.adjective, r.factions.kind),
        }
    }

    grow_territory(atlas, &seats, &habitat);

    let mut owned: Vec<Vec<usize>> = vec![Vec::new(); seats.len()];
    for c in 0..atlas.len() {
        if let Some(f) = atlas.owner(c) {
            owned[f.index()].push(c);
        }
    }

    let mut factions = Vec::new();
    let mut sites: Vec<Site> = Vec::new();
    let mut taken = BTreeSet::new();
    for (fi, (race, seat_cell)) in seats.iter().enumerate() {
        let r = data::race(*race);
        let fid = FactionId(fi as u32);
        let mut mine = Vec::new();
        for (ri, rule) in r.factions.sites.iter().enumerate() {
            let count = if ri == 0 { 1 } else { rng.int(rule.count.0 as i32, rule.count.1 as i32) };
            for _ in 0..count {
                let cell = if ri == 0 { Some(*seat_cell) } else { site_cell(atlas, &habitat[race.index()], &owned[fi], rule.kind, *seat_cell, &sites, rng) };
                let Some(cell) = cell else { break };
                let id = SiteId(sites.len() as u32);
                let name = names::unique(&mut taken, || names::place(&r.names, rng));
                sites.push(Site {
                    id,
                    name,
                    kind: rule.kind,
                    faction: fid,
                    race: *race,
                    pos: atlas.center(cell),
                    region: atlas.region(cell),
                    coastal: atlas.coast[cell],
                    leader: None,
                    residents: Vec::new(),
                    layout: None,
                });
                mine.push(id);
            }
        }
        let seat = mine[0];
        let seat_name = sites[seat.index()].name.clone();
        let family = names::family(&r.names, rng);
        let name = names::unique(&mut taken, || names::fill(rng.pick(&r.factions.names), &[("place", seat_name.as_str()), ("family", family.as_str())]));
        let span = (r.lifespan as f32 * rng.range(0.6, 6.0)) as i32;
        let founded = -span.clamp(20, years - 200);
        let strength: f32 = mine.iter().map(|s| sites[s.index()].weight()).sum();
        let territory_km2 = owned[fi].len() as f32 * atlas.cell * atlas.cell / 1.0e6;
        factions.push(Faction {
            id: fid,
            name,
            race: *race,
            kind: r.factions.kind.clone(),
            seat,
            sites: mine,
            ruler: None,
            goal: Goal::new(GoalKind::Prosper),
            founded,
            territory_km2,
            strength,
            color: color(race.index(), fi, rng),
        });
    }
    (factions, sites)
}

fn spacing(a: &RaceDef, b: &RaceDef) -> f64 {
    let sum = (a.factions.reach + b.factions.reach) as f64;
    (if a.id == b.id { sum * 0.5 } else { sum * 0.35 }).max(250.0)
}

#[derive(PartialEq)]
struct Step {
    cost: f32,
    cell: usize,
    faction: u32,
}

impl Eq for Step {}

impl Ord for Step {
    fn cmp(&self, o: &Self) -> Ordering {
        o.cost.total_cmp(&self.cost).then(o.cell.cmp(&self.cell)).then(o.faction.cmp(&self.faction))
    }
}

impl PartialOrd for Step {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// Every seat claims land outwards over the cheapest paths (slopes and unloved terrain cost more,
/// water stops it) until it hits its reach or a neighbor's claim.
fn grow_territory(atlas: &mut Atlas, seats: &[(RaceId, usize)], habitat: &[Vec<f32>]) {
    let mut heap = BinaryHeap::new();
    for (fi, (_, c)) in seats.iter().enumerate() {
        heap.push(Step { cost: 0.0, cell: *c, faction: fi as u32 });
    }
    while let Some(Step { cost, cell, faction }) = heap.pop() {
        if atlas.owner(cell).is_some() {
            continue;
        }
        atlas.set_owner(cell, Some(FactionId(faction)));
        let race = seats[faction as usize].0;
        let reach = data::race(race).factions.reach;
        for (nb, len) in neighbors8(atlas.n, cell) {
            if !atlas.land(nb) || atlas.owner(nb).is_some() {
                continue;
            }
            let hab = habitat[race.index()][nb].min(1.0);
            let next = cost + atlas.cell * len * (1.0 + atlas.slope[nb] * 3.0 + (1.0 - hab) * 1.2);
            if next <= reach {
                heap.push(Step { cost: next, cell: nb, faction });
            }
        }
    }
}

fn min_gap(a: SiteKind, b: SiteKind) -> f64 {
    180.0 + 90.0 * (a.rank() + b.rank()) as f64
}

fn site_cell(atlas: &Atlas, hab: &[f32], owned: &[usize], kind: SiteKind, seat: usize, sites: &[Site], rng: &mut Rng) -> Option<usize> {
    // Territory never reaches further than the race's reach from the seat, so only nearby sites can collide.
    let seat_pos = atlas.center(seat);
    let reach = owned.iter().map(|c| atlas.center(*c).distance(seat_pos)).fold(0.0, f64::max);
    let local: Vec<&Site> = sites.iter().filter(|s| s.pos.distance(seat_pos) < reach + min_gap(kind, SiteKind::Capital)).collect();
    let mut best: Option<(f32, usize)> = None;
    for &c in owned {
        let p = atlas.center(c);
        if local.iter().any(|s| s.pos.distance(p) < min_gap(kind, s.kind)) {
            continue;
        }
        let score = match kind {
            SiteKind::Mine => {
                let rock = match atlas.biome[c] {
                    Biome::Alpine | Biome::Snow | Biome::Badlands => 1.0,
                    Biome::Taiga | Biome::Tundra => 0.6,
                    _ => 0.25,
                };
                rock * (atlas.slope[c] * 1.5 + atlas.height[c] / 600.0).min(1.5)
            }
            SiteKind::Fort => {
                let border = neighbors8(atlas.n, c).any(|(nb, _)| atlas.land(nb) && atlas.owner(nb) != atlas.owner(c));
                let far = (atlas.distance(c, seat) as f32 / 1000.0).min(1.0);
                (if border { 1.0 } else { 0.3 }) * (1.0 - atlas.slope[c].min(1.0) * 0.5) * (0.5 + far * 0.5)
            }
            _ => hab[c] * (0.6 + 0.4 * atlas.water[c]),
        };
        if score <= 0.05 {
            continue;
        }
        let s = score * rng.range(0.6, 1.0);
        if best.is_none_or(|(b, _)| s > b) {
            best = Some((s, c));
        }
    }
    best.map(|(_, c)| c)
}

fn color(race: usize, faction: usize, rng: &mut Rng) -> u32 {
    const HUES: [f32; 8] = [215.0, 28.0, 125.0, 0.0, 75.0, 280.0, 180.0, 320.0];
    let h = HUES[race % HUES.len()] + rng.range(-18.0, 18.0);
    let s = 0.45 + (faction % 3) as f32 * 0.15;
    let v = 0.55 + rng.range(0.0, 0.35);
    hsv(h, s, v)
}

pub(crate) fn hsv(h: f32, s: f32, v: f32) -> u32 {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    let to = |f: f32| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    (to(r) << 16) | (to(g) << 8) | to(b)
}

/// Ties the towns that already have a built layout (from `settlement.rs`) to a human faction, so the
/// town you walk around in is part of the political world.
pub(super) fn link_layouts(map: &WorldMap, atlas: &Atlas, factions: &mut [Faction], sites: &mut Vec<Site>) {
    let human = data::race_by_name("human");
    for (li, town) in map.settlements.iter().enumerate() {
        let p = town.center;
        let owner = atlas.owner_at(p).filter(|f| Some(factions[f.index()].race) == human).or_else(|| {
            factions
                .iter()
                .filter(|f| Some(f.race) == human)
                .min_by(|a, b| sites[a.seat.index()].pos.distance(p).total_cmp(&sites[b.seat.index()].pos.distance(p)))
                .map(|f| f.id)
        });
        let Some(fid) = owner else { continue };
        let faction = &mut factions[fid.index()];
        let near = faction
            .sites
            .iter()
            .copied()
            .filter(|s| sites[s.index()].layout.is_none())
            .min_by(|a, b| sites[a.index()].pos.distance(p).total_cmp(&sites[b.index()].pos.distance(p)));
        match near {
            Some(s) if sites[s.index()].pos.distance(p) < 700.0 => {
                let site = &mut sites[s.index()];
                site.pos = p;
                site.layout = Some(li);
                site.name = town.name.clone();
                if site.kind.rank() < SiteKind::Town.rank() {
                    site.kind = SiteKind::Town;
                }
            }
            _ => {
                let id = SiteId(sites.len() as u32);
                sites.push(Site {
                    id,
                    name: town.name.clone(),
                    kind: SiteKind::Town,
                    faction: fid,
                    race: faction.race,
                    pos: p,
                    region: atlas.region_at(p),
                    coastal: false,
                    leader: None,
                    residents: Vec::new(),
                    layout: Some(li),
                });
                faction.sites.push(id);
                faction.strength += 5.0;
            }
        }
    }
}

/// Opinions between every pair of factions, plus wars, alliances, fealty and trade pacts, and the past
/// wars that explain old grudges.
pub(super) fn relate(s: &mut Society, rng: &mut Rng) {
    let nf = s.factions.len();
    let mut border = vec![0u32; nf * nf];
    for c in 0..s.atlas.len() {
        let Some(a) = s.atlas.owner(c) else { continue };
        for nb in neighbors4(s.atlas.n, c) {
            if let Some(b) = s.atlas.owner(nb)
                && a != b
            {
                border[a.index() * nf + b.index()] += 1;
            }
        }
    }
    let mut kin = vec![0.0f32; nf * nf];
    for a in 0..nf {
        for b in a + 1..nf {
            let v = rng.range(-30.0, 45.0);
            kin[a * nf + b] = v;
            kin[b * nf + a] = v;
        }
    }
    let contact = |s: &Society, a: usize, b: usize| -> f32 {
        if border[a * nf + b] + border[b * nf + a] > 0 {
            return 1.0;
        }
        let (fa, fb) = (&s.factions[a], &s.factions[b]);
        let d = s.sites[fa.seat.index()].pos.distance(s.sites[fb.seat.index()].pos) as f32;
        let reach = data::race(fa.race).factions.reach + data::race(fb.race).factions.reach;
        (1.0 - d / (reach * 2.0)).clamp(0.0, 1.0) * 0.7
    };

    for a in 0..nf {
        for b in 0..nf {
            if a == b {
                continue;
            }
            let (ra, rb) = (data::race(s.factions[a].race), data::race(s.factions[b].race));
            let base = if ra.id == rb.id { kin[a * nf + b] } else { ra.attitude_to(rb) as f32 };
            let touching = border[a * nf + b] + border[b * nf + a] > 0;
            let rivalry = if touching { ra.temperament.aggression * 25.0 } else { 0.0 };
            let op = base * (0.4 + contact(s, a, b)) - rivalry + rng.range(-12.0, 12.0);
            s.relations.set_opinion(Actor::Faction(FactionId(a as u32)), Actor::Faction(FactionId(b as u32)), op.round() as i16);
        }
    }

    for a in 0..nf {
        for b in a + 1..nf {
            let (fa, fb) = (FactionId(a as u32), FactionId(b as u32));
            let (aa, ab) = (Actor::Faction(fa), Actor::Faction(fb));
            let (oab, oba) = (s.relations.opinion(aa, ab), s.relations.opinion(ab, aa));
            let (ra, rb) = (data::race(s.factions[a].race), data::race(s.factions[b].race));
            let near = contact(s, a, b);
            let touching = border[a * nf + b] + border[b * nf + a] > 0;
            let (na, nb) = (s.factions[a].name.clone(), s.factions[b].name.clone());
            let since = s.factions[a].founded.max(s.factions[b].founded);

            // An old war explains a grudge.
            if (oab as i32 + oba as i32) < -60 && near > 0.0 && rng.chance(0.6) && since < -25 {
                let year = rng.int(since + 5, -15);
                let (sa, sb) = (s.factions[a].strength, s.factions[b].strength);
                let a_wins = rng.f32() < sa / (sa + sb);
                let (w, l, wn, ln) = if a_wins { (aa, ab, &na, &nb) } else { (ab, aa, &nb, &na) };
                s.relations.adjust(l, w, -15);
                let text = format!("{} defeated {} in war, {}.", wn, ln, when(year));
                s.chronicle.push(Event::new(year, EventKind::WarWon, vec![w, l], text));
            }

            let (oab, oba) = (s.relations.opinion(aa, ab), s.relations.opinion(ab, aa));
            if near > 0.3 && (oab as i32 + oba as i32) < -100 && rng.chance(0.25 + (ra.temperament.aggression + rb.temperament.aggression) * 0.3) {
                s.relations.bond_both(aa, ab, Bond::War);
                let year = -rng.int(0, 4);
                let text = format!("{} and {} went to war {}.", na, nb, when(year));
                s.chronicle.push(Event::new(year, EventKind::WarStarted, vec![aa, ab], text));
            } else if oab > 35 && oba > 35 && near > 0.0 {
                s.relations.bond_both(aa, ab, Bond::Ally);
                let year = rng.int(since.max(-300), -3);
                let text = format!("{} and {} swore an alliance {}.", na, nb, when(year));
                s.chronicle.push(Event::new(year, EventKind::Alliance, vec![aa, ab], text));
            } else if ra.id == rb.id && touching && (oab as i32 + oba as i32) > -20 && rng.chance(0.35) {
                let (sa, sb) = (s.factions[a].strength, s.factions[b].strength);
                if sa > sb * 2.5 || sb > sa * 2.5 {
                    let (lord, vassal, ln, vn) = if sa > sb { (aa, ab, &na, &nb) } else { (ab, aa, &nb, &na) };
                    s.relations.bond_both(lord, vassal, Bond::Overlord);
                    s.relations.adjust(vassal, lord, -10);
                    let year = rng.int(since.max(-200), -2);
                    let text = format!("{} swore fealty to {} {}.", vn, ln, when(year));
                    s.chronicle.push(Event::new(year, EventKind::Fealty, vec![lord, vassal], text));
                }
            } else if oab > 10 && oba > 10 && rng.chance(0.4) {
                s.relations.bond_both(aa, ab, Bond::TradePact);
                let year = rng.int(since.max(-120), -1);
                let text = format!("{} and {} agreed to trade freely {}.", na, nb, when(year));
                s.chronicle.push(Event::new(year, EventKind::TradePact, vec![aa, ab], text));
            }
        }
    }
}

/// What each faction is trying to achieve, from its wars, grudges, neighbors and temperament.
pub(super) fn goals(s: &mut Society, rng: &mut Rng) {
    for fi in 0..s.factions.len() {
        let me = Actor::Faction(FactionId(fi as u32));
        let f = &s.factions[fi];
        let race = data::race(f.race);
        let strength = |a: Actor| match a {
            Actor::Faction(x) => s.factions[x.index()].strength,
            _ => 0.0,
        };
        let enemies: Vec<Actor> = s.relations.with_bond(me, Bond::War).collect();
        let overlord = s.relations.with_bond(me, Bond::Vassal).next();
        let grudge = s.chronicle.iter().filter(|e| e.kind == EventKind::WarWon && e.actors.get(1) == Some(&me)).map(|e| e.actors[0]).next();
        let hated = s
            .relations
            .outgoing(me)
            .filter(|(t, r)| matches!(t, Actor::Faction(_)) && r.opinion < -30)
            .min_by_key(|(t, r)| (r.opinion, *t))
            .map(|(t, _)| t);
        let kin: Vec<&Faction> = s.factions.iter().filter(|o| o.race == f.race && o.id != f.id).collect();
        let strongest_of_kind = kin.iter().all(|o| o.strength < f.strength);
        let ruin = s.camps.iter().find(|c| c.kind == super::camp::CampKind::SeraphRuin).map(|c| c.id);

        let goal = if let Some(&e) = enemies.first() {
            if f.strength >= strength(e) * 0.8 { Goal::at(GoalKind::Conquer, Target::Actor(e)) } else { Goal::at(GoalKind::Defend, Target::Actor(e)) }
        } else if let Some(lord) = overlord {
            Goal::at(GoalKind::Freedom, Target::Actor(lord))
        } else if let Some(g) = grudge.filter(|_| rng.chance(0.6)) {
            Goal::at(GoalKind::Avenge, Target::Actor(g))
        } else if !kin.is_empty() && strongest_of_kind && rng.chance(0.5 + race.temperament.aggression * 0.4) {
            Goal::new(GoalKind::Unite)
        } else if let Some(h) = hated.filter(|h| strength(*h) < f.strength && rng.chance(race.temperament.aggression)) {
            Goal::at(GoalKind::Conquer, Target::Actor(h))
        } else {
            let options = [
                (GoalKind::Prosper, 1.0),
                (GoalKind::Expand, race.temperament.aggression),
                (GoalKind::Isolation, (-race.temperament.big5.extraversion).max(0.0) + 0.05),
                (GoalKind::Faith, 0.3),
                (GoalKind::Relic, if ruin.is_some() { race.temperament.big5.openness.max(0.0) + 0.2 } else { 0.0 }),
                (GoalKind::Knowledge, race.temperament.big5.openness.max(0.0) * 0.5),
            ];
            let k = rng.weighted(&options.map(|o| o.1)).unwrap_or(0);
            match options[k].0 {
                GoalKind::Relic => Goal { kind: GoalKind::Relic, target: ruin.map(Target::Camp) },
                g => Goal::new(g),
            }
        };
        s.factions[fi].goal = goal;
    }
}

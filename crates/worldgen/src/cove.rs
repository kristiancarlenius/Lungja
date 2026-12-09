//! Goblin swamp coves: the seat of each goblin gang, a stilt village around a muddy lagoon.
//!
//! The boss's shack stands on a platform in the middle of the water, ramshackle shacks on stilts ring the shore and
//! rickety boardwalks hung with lanterns join them. A causeway runs in from a gate of junk, a pier with canoes juts
//! out on the far side. On the banks: a tinker's workshop with its scrap heap, the shaman's cauldron, fish racks,
//! reeds, glowing mushrooms, a crow's nest, a gibbet over the water, a crooked fence and bear traps.

use std::f64::consts::TAU;

use glam::{DVec2, DVec3, Quat, Vec3};

use crate::blueprint::{self, Blueprint, PartKind, PropShape, Shape};
use crate::map::WorldMap;
use crate::noise::smoothstep;
use crate::rng::Rng;

pub(crate) const PLANK: u32 = 0x76603f;
pub(crate) const PLANK_DARK: u32 = 0x54452f;
pub(crate) const PLANK_GREY: u32 = 0x7a7466;
pub(crate) const REED: u32 = 0x8a7a4a;
pub(crate) const TIN: u32 = 0x8a5a3a;
pub(crate) const MUD: u32 = 0x4a4232;
pub(crate) const RAGS: [u32; 3] = [0x6a7a3a, 0x8a6a2a, 0x6a3a5a];
const GREEN_LIGHT: [f32; 3] = [0.55, 1.0, 0.45];
const WARM: [f32; 3] = [1.0, 0.7, 0.4];

/// Height of the boardwalks and platforms above the water.
pub const DECK: f64 = 1.2;
const SHACK_HALF: f32 = 2.6;
const BOSS_HALF: f32 = 5.2;
const PATH_WIDTH: f64 = 2.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoveKind {
    /// The boss's shack on its platform in the lagoon.
    Boss,
    /// A shack on a platform of stilts.
    Shack,
    /// A boardwalk from `pos` along `yaw`, `len` long, rising `rise` on the way.
    Walk,
    Gate,
    /// The end of the pier: mooring posts and canoes.
    Dock,
    Workshop,
    Shaman,
    Racks,
    Shrooms,
    Totem,
    Trap,
    Gibbet,
    Lookout,
    Reeds,
}

impl CoveKind {
    fn radius(self) -> f64 {
        match self {
            CoveKind::Boss => 7.5,
            CoveKind::Shack => 3.8,
            CoveKind::Walk => 0.0,
            CoveKind::Gate => 3.5,
            CoveKind::Dock => 3.0,
            CoveKind::Workshop => 5.0,
            CoveKind::Shaman => 4.0,
            CoveKind::Racks => 1.8,
            CoveKind::Shrooms => 1.0,
            CoveKind::Totem => 1.0,
            CoveKind::Trap => 0.6,
            CoveKind::Gibbet => 1.5,
            CoveKind::Lookout => 1.5,
            CoveKind::Reeds => 1.5,
        }
    }

    /// Stands on the ground (rather than at deck height or in the water).
    fn grounded(self) -> bool {
        !matches!(self, CoveKind::Boss | CoveKind::Shack | CoveKind::Walk | CoveKind::Dock | CoveKind::Reeds)
    }
}

#[derive(Debug, Clone)]
pub struct CovePiece {
    pub kind: CoveKind,
    pub pos: DVec3,
    /// Local +z faces this way: towards the lagoon's middle for buildings, along the way for boardwalks.
    pub yaw: f32,
    pub len: f32,
    pub rise: f32,
}

#[derive(Debug, Clone)]
pub struct GoblinCove {
    pub name: String,
    /// The society site (the gang's seat) this is the layout of.
    pub site: usize,
    /// Middle of the lagoon, at the water's surface.
    pub center: DVec3,
    pub seed: u64,
    pub radius: f64,
    /// Water level of the lagoon.
    pub level: f64,
    /// Mean radius of the lagoon and the phases of its wobble.
    pond: (f64, f64, f64),
    pub pieces: Vec<CovePiece>,
    /// Muddy paths on the banks.
    pub paths: Vec<(DVec2, DVec2)>,
    /// The crooked fence: arcs as (start angle, end angle), and the stakes along each on the ground.
    pub fence: Vec<(f64, f64)>,
    pub fence_posts: Vec<Vec<DVec3>>,
}

fn dir(a: f64) -> DVec2 {
    DVec2::new(a.cos(), a.sin())
}

/// Yaw that turns local +z towards `v` (x, z).
fn yaw_to(v: DVec2) -> f32 {
    v.x.atan2(v.y) as f32
}

fn seg_dist(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
    (a + ab * t - p).length()
}

fn xz(p: DVec3) -> DVec2 {
    DVec2::new(p.x, p.z)
}

/// Where a line from a square platform's middle along `d` leaves its edge.
fn edge_point(center: DVec2, yaw: f32, half: f32, d: DVec2) -> DVec2 {
    let ax = DVec2::new(yaw.cos() as f64, -yaw.sin() as f64);
    let az = DVec2::new(yaw.sin() as f64, yaw.cos() as f64);
    let t = half as f64 / d.dot(ax).abs().max(d.dot(az).abs()).max(1e-6);
    center + d * t
}

impl GoblinCove {
    /// Distance from the middle to the lagoon's shore in direction `a`.
    pub fn shore(&self, a: f64) -> f64 {
        let (r, p1, p2) = self.pond;
        r * (1.0 + 0.16 * (2.0 * a + p1).sin() + 0.1 * (3.0 * a + p2).sin())
    }

    fn angle_of(&self, p: DVec2) -> f64 {
        let d = p - xz(self.center);
        d.y.atan2(d.x)
    }

    /// The deck height of the boardwalks and platforms.
    pub fn deck(&self) -> f64 {
        self.level + DECK
    }

    fn walk_ends(w: &CovePiece) -> (DVec2, DVec2) {
        let a = xz(w.pos);
        (a, a + DVec2::new(w.yaw.sin() as f64, w.yaw.cos() as f64) * w.len as f64)
    }

    pub fn path_distance(&self, x: f64, z: f64) -> f64 {
        let p = DVec2::new(x, z);
        self.paths.iter().map(|(a, b)| seg_dist(p, *a, *b)).fold(f64::MAX, f64::min)
    }

    /// 1 inside the cove, fading out around it: the ground is left without small scale detail.
    pub fn flat_influence(&self, x: f64, z: f64) -> f32 {
        let d = DVec2::new(x, z).distance(xz(self.center)) as f32;
        1.0 - smoothstep(self.radius as f32, self.radius as f32 + 25.0, d)
    }

    /// Trees and rocks stay out of the lagoon, off the paths and boardwalks and away from what is built; the rest
    /// of the swamp is left growing between them.
    pub fn keeps_clear(&self, x: f64, z: f64) -> bool {
        let p = DVec2::new(x, z);
        let d = p.distance(xz(self.center));
        if d > self.radius + 30.0 {
            return false;
        }
        d < self.shore(self.angle_of(p)) + 3.0
            || self.path_distance(x, z) < PATH_WIDTH / 2.0 + 1.5
            || self.pieces.iter().any(|g| match g.kind {
                CoveKind::Walk => {
                    let (a, b) = Self::walk_ends(g);
                    seg_dist(p, a, b) < 3.0
                }
                _ => xz(g.pos).distance(p) < g.kind.radius() + 1.5,
            })
            || (d - (self.radius - 3.0)).abs() < 1.5
    }

    pub fn contains(&self, p: DVec3) -> bool {
        xz(p).distance(xz(self.center)) < self.radius
    }

    pub fn gates(&self) -> impl Iterator<Item = &CovePiece> {
        self.pieces.iter().filter(|p| p.kind == CoveKind::Gate)
    }

    /// Everything built, as blueprints with where they stand and which way they face.
    pub fn pieces(&self) -> Vec<(Blueprint, DVec3, f32)> {
        let mut out = vec![(fence(self), self.center, 0.0f32)];
        let mut rng = Rng::new(self.seed ^ 0xC0E);
        for g in &self.pieces {
            let seed = rng.next_u64();
            let bp = match g.kind {
                CoveKind::Walk => walk(g.len, g.rise, seed),
                CoveKind::Dock => dock(seed, (g.pos.y - self.level) as f32),
                CoveKind::Reeds => reeds(seed),
                kind => piece(kind, seed),
            };
            out.push((bp, g.pos, g.yaw));
        }
        out
    }
}

// --- placing ------------------------------------------------------------------------------------------------------

/// Builds a cove at the seat of each goblin gang, on the nearest level ground, in a swamp if there is one near.
pub fn generate(map: &mut WorldMap) {
    let Some(goblin) = crate::society::data::races().iter().position(|r| r.id == "goblin") else {
        return;
    };
    let seats: Vec<(usize, f32)> = map
        .society
        .factions
        .iter()
        .filter(|f| f.race.index() == goblin)
        .map(|f| (f.seat.index(), f.territory_km2))
        .collect();
    for (k, territory) in seats {
        let site = map.society.sites[k].clone();
        let radius = (46.0 + territory as f64 * 30.0).clamp(48.0, 60.0);
        let Some(at) = find_site(map, site.pos, radius) else {
            log::warn!("no ground for the goblin cove {}", site.name);
            continue;
        };
        let seed = map.cfg.seed ^ (k as u64 * 0xA24B_AED4) ^ 0x6B1;
        let mut rng = Rng::new(seed);
        let pond = (radius * 0.44, rng.range(0.0, 6.0) as f64, rng.range(0.0, 6.0) as f64);
        let level = dig(map, at, radius, pond);
        let cove = layout(map, at, radius, level, pond, seed, site.name.clone(), k);
        map.society.sites[k].pos = at;
        // The ground loses its small scale detail once the cove is on the map: measure heights again.
        map.coves.push(cove);
        let n = map.coves.len() - 1;
        let ground: Vec<Option<f64>> = map.coves[n].pieces.iter().map(|p| p.kind.grounded().then(|| map.height_at(p.pos.x, p.pos.z) as f64)).collect();
        let deck = map.coves[n].deck();
        let starts: Vec<f64> = map.coves[n].pieces.iter().map(|p| map.height_at(p.pos.x, p.pos.z) as f64 + 0.05).collect();
        for ((p, y), start) in map.coves[n].pieces.iter_mut().zip(ground).zip(starts) {
            if let Some(y) = y {
                p.pos.y = y;
            }
            // Boardwalks that start on the bank.
            if p.kind == CoveKind::Walk && p.pos.y < deck - 0.01 {
                p.rise += (p.pos.y - start) as f32;
                p.pos.y = start;
            }
        }
        let c = &map.coves[n];
        let r = c.radius - 3.0;
        let posts: Vec<Vec<DVec3>> = c
            .fence
            .iter()
            .map(|&(a0, a1)| {
                let span = (a1 - a0).rem_euclid(TAU);
                let count = (span * r / 0.55) as usize;
                (0..=count)
                    .map(|k| {
                        let q = xz(c.center) + dir(a0 + span * k as f64 / count.max(1) as f64) * r;
                        DVec3::new(q.x, map.height_at(q.x, q.y) as f64, q.y)
                    })
                    .collect()
            })
            .collect();
        map.coves[n].fence_posts = posts;
    }
}

fn find_site(map: &WorldMap, near: DVec2, radius: f64) -> Option<DVec2> {
    let busy: Vec<(DVec2, f64)> = map
        .settlements
        .iter()
        .map(|s| (s.center, 250.0))
        .chain(map.dungeons.iter().map(|d| (DVec2::new(d.origin.x, d.origin.z), 120.0)))
        .chain(map.strongholds.iter().map(|h| (DVec2::new(h.origin.x, h.origin.z), 200.0)))
        .chain(map.cities.iter().map(|c| (DVec2::new(c.center.x, c.center.z), 200.0)))
        .chain(map.warcamps.iter().map(|w| (xz(w.center), w.radius + 80.0)))
        .chain(map.coves.iter().map(|c| (xz(c.center), c.radius + 80.0)))
        .collect();
    let mut fallback = None;
    let step = 24.0;
    for ring in 0..50 {
        let r = ring as f64 * step;
        let n = ((r * TAU / step) as usize).max(1);
        for k in 0..n {
            let p = near + dir(k as f64 / n as f64 * TAU) * r;
            if busy.iter().any(|(b, gap)| b.distance(p) < radius + gap) {
                continue;
            }
            let mut lo = f32::MAX;
            let mut hi = f32::MIN;
            let mut swamp = 0;
            let mut ok = true;
            'probe: for ri in 0..5 {
                for ai in 0..12 {
                    let q = p + dir(ai as f64 / 12.0 * TAU + ri as f64 * 0.3) * (ri as f64 * (radius + 10.0) / 4.0);
                    if !map.in_bounds(q.x, q.y) || map.water_at(q.x, q.y).is_some() {
                        ok = false;
                        break 'probe;
                    }
                    let h = map.height_at(q.x, q.y);
                    lo = lo.min(h);
                    hi = hi.max(h);
                    if map.biome_at(q.x, q.y) == crate::Biome::Swamp {
                        swamp += 1;
                    }
                }
            }
            if !ok || hi - lo > 9.0 || lo < 1.5 {
                continue;
            }
            if swamp >= 18 {
                return Some(p);
            }
            if fallback.is_none() {
                fallback = Some(p);
            }
        }
    }
    fallback
}

/// Levels the ground, turns it to swamp, digs the lagoon and fills it. Returns the water level.
fn dig(map: &mut WorldMap, at: DVec2, radius: f64, pond: (f64, f64, f64)) -> f64 {
    let mut sum = 0.0;
    let mut n = 0.0;
    for ri in 0..4 {
        for ai in 0..16 {
            let q = at + dir(ai as f64 / 16.0 * TAU) * (ri as f64 * radius / 4.0);
            sum += map.base_height_at(q.x, q.y);
            n += 1.0;
        }
    }
    let target = sum / n;
    let level = target as f64 - 0.45;
    let shore = |a: f64| pond.0 * (1.0 + 0.16 * (2.0 * a + pond.1).sin() + 0.1 * (3.0 * a + pond.2).sin());
    let cell = map.cfg.cell as f64;
    let reach = radius + 35.0;
    let (i0, i1) = (((at.x - reach) / cell).max(0.0) as usize, ((at.x + reach) / cell) as usize);
    let (j0, j1) = (((at.y - reach) / cell).max(0.0) as usize, ((at.y + reach) / cell) as usize);
    for j in j0..=j1.min(map.n - 1) {
        for i in i0..=i1.min(map.n - 1) {
            let k = map.idx(i, j);
            let p = DVec2::new(i as f64 * cell, j as f64 * cell);
            let d = p.distance(at);
            let w = (1.0 - smoothstep(radius as f32 * 0.8, reach as f32, d as f32)) * 0.85;
            map.height[k] += (target - map.height[k]) * w;
            if d < radius + 10.0 {
                map.biome[k] = crate::Biome::Swamp;
            }
            let e = shore((p.y - at.y).atan2(p.x - at.x));
            if d < e {
                let t = ((e - d) / e) as f32;
                map.height[k] = (level as f32 - 0.5 - 1.4 * smoothstep(0.0, 0.55, t)).min(map.height[k]);
            } else if d < e + 12.0 {
                let t = smoothstep(e as f32, e as f32 + 12.0, d as f32);
                map.height[k] = (level as f32 + 0.15) * (1.0 - t) + map.height[k] * t;
            }
            // Water over the banks too, so the shore is drawn where the ground rises out of it.
            if d < e + cell * 2.0 {
                map.water[k] = map.water[k].max(level as f32);
            }
        }
    }
    level
}

#[allow(clippy::too_many_arguments)]
fn layout(map: &WorldMap, at: DVec2, radius: f64, level: f64, pond: (f64, f64, f64), seed: u64, name: String, site: usize) -> GoblinCove {
    let mut rng = Rng::new(seed ^ 0x1A7);
    let ground = |p: DVec2| DVec3::new(p.x, map.height_at(p.x, p.y) as f64, p.y);
    let mut cove = GoblinCove { name, site, center: DVec3::new(at.x, level, at.y), seed, radius, level, pond, pieces: Vec::new(), paths: Vec::new(), fence: Vec::new(), fence_posts: Vec::new() };
    let deck = cove.deck();
    let on_deck = |p: DVec2| DVec3::new(p.x, deck, p.y);
    let push = |cove: &mut GoblinCove, kind: CoveKind, pos: DVec3, yaw: f32| cove.pieces.push(CovePiece { kind, pos, yaw, len: 0.0, rise: 0.0 });
    // A boardwalk from `a` (at height ya) to `b` (at height yb).
    let boardwalk = |cove: &mut GoblinCove, a: DVec2, ya: f64, b: DVec2, yb: f64| {
        let d = b - a;
        cove.pieces.push(CovePiece { kind: CoveKind::Walk, pos: DVec3::new(a.x, ya, a.y), yaw: yaw_to(d), len: d.length() as f32, rise: (yb - ya) as f32 });
    };

    let main = rng.range(0.0, TAU as f32) as f64;
    // The boss's shack in the middle, facing the way in.
    push(&mut cove, CoveKind::Boss, on_deck(at), yaw_to(dir(main)));
    // The causeway: a muddy path from the gate to the shore, a boardwalk on to the boss's platform.
    let gate = at + dir(main) * (radius - 3.0);
    push(&mut cove, CoveKind::Gate, ground(gate), yaw_to(dir(main)));
    let landing = at + dir(main) * (cove.shore(main) + 5.0);
    cove.paths.push((at + dir(main) * (radius + 25.0), landing));
    let boss_edge = edge_point(at, yaw_to(dir(main)), BOSS_HALF, dir(main));
    boardwalk(&mut cove, landing, map.height_at(landing.x, landing.y) as f64 + 0.05, boss_edge, deck);
    // The pier on the far side.
    let far = main + std::f64::consts::PI + rng.range(-0.4, 0.4) as f64;
    let pier_foot = at + dir(far) * (cove.shore(far) + 3.5);
    let pier_end = at + dir(far) * (cove.shore(far) - 8.0);
    boardwalk(&mut cove, pier_foot, map.height_at(pier_foot.x, pier_foot.y) as f64 + 0.05, pier_end, deck);
    cove.pieces.push(CovePiece { kind: CoveKind::Dock, pos: on_deck(pier_end), yaw: yaw_to(pier_end - pier_foot), len: 0.0, rise: 0.0 });
    cove.paths.push((pier_foot, at + dir(far) * (radius - 4.0)));

    // Shacks on the shore, a boardwalk from each to the boss's platform and between neighbours.
    let count = ((radius / 7.0).round() as usize).clamp(6, 9);
    let mut shacks: Vec<(DVec2, f32)> = Vec::new();
    for k in 0..count {
        let a = main + (k as f64 + 0.5) / count as f64 * TAU + rng.range(-0.12, 0.12) as f64;
        let near_way = [main, far].iter().any(|w| {
            let d = (a - w).rem_euclid(TAU);
            d.min(TAU - d) < 0.32
        });
        if near_way {
            continue;
        }
        let p = at + dir(a) * (cove.shore(a) + rng.range(-1.8, 0.6) as f64);
        let yaw = yaw_to(at - p);
        push(&mut cove, CoveKind::Shack, on_deck(p), yaw);
        let toward = (at - p).normalize();
        boardwalk(&mut cove, edge_point(p, yaw, SHACK_HALF, toward), deck, edge_point(at, yaw_to(dir(main)), BOSS_HALF, -toward), deck);
        shacks.push((p, yaw));
    }
    for k in 0..shacks.len() {
        let (p, py) = shacks[k];
        let (q, qy) = shacks[(k + 1) % shacks.len()];
        if shacks.len() > 2 && p.distance(q) < 24.0 {
            let d = (q - p).normalize();
            boardwalk(&mut cove, edge_point(p, py, SHACK_HALF, d), deck, edge_point(q, qy, SHACK_HALF, -d), deck);
        }
    }

    // On the banks: each tried at a few spots until it fits.
    let place = |cove: &mut GoblinCove, rng: &mut Rng, kind: CoveKind, off0: f64, off1: f64, face_center: bool| -> bool {
        let r = kind.radius();
        for _ in 0..60 {
            let a = rng.range(0.0, TAU as f32) as f64;
            let d = cove.shore(a) + rng.range(off0 as f32, off1 as f32) as f64;
            let p = at + dir(a) * d;
            let clear = d + r < radius - 4.0
                && map.in_bounds(p.x, p.y)
                && cove.pieces.iter().all(|g| match g.kind {
                    CoveKind::Walk => {
                        let (s, e) = GoblinCove::walk_ends(g);
                        seg_dist(p, s, e) > r + 1.5
                    }
                    _ => xz(g.pos).distance(p) > g.kind.radius() + r + 1.0,
                })
                && cove.path_distance(p.x, p.y) > r + PATH_WIDTH / 2.0 + 0.3;
            if clear {
                let yaw = if face_center { yaw_to(at - p) } else { rng.range(0.0, TAU as f32) };
                push(cove, kind, ground(p), yaw);
                return true;
            }
        }
        false
    };
    place(&mut cove, &mut rng, CoveKind::Workshop, 7.0, 16.0, true);
    place(&mut cove, &mut rng, CoveKind::Shaman, 6.0, 14.0, true);
    place(&mut cove, &mut rng, CoveKind::Lookout, 8.0, 18.0, false);
    for _ in 0..3 {
        place(&mut cove, &mut rng, CoveKind::Racks, 3.0, 6.0, true);
    }
    for _ in 0..2 {
        place(&mut cove, &mut rng, CoveKind::Totem, 5.0, 16.0, true);
    }
    place(&mut cove, &mut rng, CoveKind::Gibbet, 1.5, 3.0, true);
    for _ in 0..10 {
        place(&mut cove, &mut rng, CoveKind::Shrooms, 4.0, 22.0, false);
    }
    // Reeds standing in the shallows.
    for _ in 0..14 {
        let a = rng.range(0.0, TAU as f32) as f64;
        let p = at + dir(a) * (cove.shore(a) - rng.range(0.5, 3.5) as f64);
        let clear = cove.pieces.iter().all(|g| match g.kind {
            CoveKind::Walk => {
                let (s, e) = GoblinCove::walk_ends(g);
                seg_dist(p, s, e) > 2.5
            }
            _ => xz(g.pos).distance(p) > g.kind.radius() + 2.0,
        });
        if clear {
            push(&mut cove, CoveKind::Reeds, DVec3::new(p.x, map.height_at(p.x, p.y) as f64, p.y), rng.range(0.0, 6.0));
        }
    }
    // Bear traps on the approach, either side of the path.
    for k in 0..4 {
        let s = if k % 2 == 0 { 1.0 } else { -1.0 };
        let p = at + dir(main) * (radius + 4.0 + (k / 2) as f64 * 7.0) + dir(main).perp() * s * rng.range(1.8, 3.0) as f64;
        push(&mut cove, CoveKind::Trap, ground(p), rng.range(0.0, 6.0));
    }
    // The fence round the banks, open at the gate and where the pier path meets it.
    let gap = |a: f64, half: f64| (a - half / radius, a + half / radius);
    let (g0, g1) = gap(main, 2.2);
    let mut arcs = vec![(g1.rem_euclid(TAU), g0.rem_euclid(TAU))];
    let (p0, p1) = gap(far, 2.0);
    let (p0, p1) = (p0.rem_euclid(TAU), p1.rem_euclid(TAU));
    let mut split = Vec::new();
    for (a0, a1) in arcs.drain(..) {
        let span = (a1 - a0).rem_euclid(TAU);
        let (s0, s1) = ((p0 - a0).rem_euclid(TAU), (p1 - a0).rem_euclid(TAU));
        if s0 < span && s1 < span && s0 < s1 {
            split.push((a0, p0));
            split.push((p1, a1));
        } else {
            split.push((a0, a1));
        }
    }
    cove.fence = split;
    cove
}

// --- blueprints ---------------------------------------------------------------------------------------------------

fn around(a: f32, r: f32, y: f32) -> Vec3 {
    Vec3::new(a.sin() * r, y, a.cos() * r)
}

/// A crooked pole from `a` to `b`.
fn pole(bp: &mut Blueprint, a: Vec3, b: Vec3, r: f32, color: u32, solid: bool) {
    let d = b - a;
    bp.add(Shape::Prism { sides: 5, radius: r, half_h: d.length() / 2.0 }, (a + b) / 2.0, Quat::from_rotation_arc(Vec3::Y, d.normalize()), color, solid, PartKind::Exterior);
}

fn plank_color(rng: &mut Rng) -> u32 {
    [PLANK, PLANK, PLANK_DARK, PLANK_GREY][rng.below(4)]
}

/// A square deck of planks on stilts, its top at y = 0, `half` on a side, stilts reaching 3 m down.
fn platform(bp: &mut Blueprint, half: f32, rng: &mut Rng) {
    let e = PartKind::Exterior;
    bp.add(Shape::Box(Vec3::new(half, 0.12, half)), Vec3::Y * -0.12, Quat::IDENTITY, PLANK, true, PartKind::Collider);
    let n = (half * 2.0 / 0.32).round() as usize;
    for k in 0..n {
        let z = -half + (k as f32 + 0.5) * half * 2.0 / n as f32;
        let jag = rng.range(-0.12, 0.12);
        bp.add(Shape::Box(Vec3::new(half + jag, 0.04, 0.15)), Vec3::new(jag, -0.04, z), Quat::from_rotation_y(rng.range(-0.02, 0.02)), plank_color(rng), false, e);
    }
    for x in [-1.0f32, 1.0] {
        bp.add(Shape::Box(Vec3::new(0.1, 0.12, half)), Vec3::new(x * (half - 0.15), -0.2, 0.0), Quat::IDENTITY, PLANK_DARK, false, e);
    }
    let posts = if half > 4.0 { 4 } else { 2 };
    for i in 0..=posts {
        for j in 0..=posts {
            if i != 0 && i != posts && j != 0 && j != posts && rng.chance(0.5) {
                continue;
            }
            let p = Vec3::new(-half + 0.25 + i as f32 * (half * 2.0 - 0.5) / posts as f32, 0.0, -half + 0.25 + j as f32 * (half * 2.0 - 0.5) / posts as f32);
            let lean = Vec3::new(rng.range(-0.2, 0.2), 0.0, rng.range(-0.2, 0.2));
            pole(bp, p + lean - Vec3::Y * 3.2, p - Vec3::Y * 0.1, 0.11, PLANK_DARK, false);
        }
    }
}

/// A boardwalk along +z from the origin, `len` long, rising `rise` to its far end: uneven planks on two stringers,
/// crooked stilts, rope rails on leaning posts, a lantern now and then.
fn walk(len: f32, rise: f32, seed: u64) -> Blueprint {
    let mut rng = Rng::new(seed);
    let mut bp = Blueprint::default();
    let e = PartKind::Exterior;
    let at = |z: f32| rise * (z / len.max(0.01));
    let tilt = Quat::from_rotation_x(-rise.atan2(len));
    let slope_len = (len * len + rise * rise).sqrt();
    bp.add(Shape::Box(Vec3::new(0.7, 0.1, slope_len / 2.0)), Vec3::new(0.0, rise / 2.0 - 0.1, len / 2.0), tilt, PLANK, true, PartKind::Collider);
    for x in [-0.5f32, 0.5] {
        bp.add(Shape::Box(Vec3::new(0.07, 0.09, slope_len / 2.0)), Vec3::new(x, rise / 2.0 - 0.15, len / 2.0), tilt, PLANK_DARK, false, e);
    }
    let n = (len / 0.33).ceil().max(1.0) as usize;
    for k in 0..n {
        let z = (k as f32 + 0.5) * len / n as f32;
        if k > 2 && k + 3 < n && rng.chance(0.05) {
            continue;
        }
        let w = rng.range(0.6, 0.78);
        let off = rng.range(-0.08, 0.08);
        bp.add(Shape::Box(Vec3::new(w, 0.035, 0.14)), Vec3::new(off, at(z) - 0.035, z), tilt * Quat::from_rotation_y(rng.range(-0.06, 0.06)), plank_color(&mut rng), false, e);
    }
    let bays = (len / 2.6).ceil().max(1.0) as usize;
    let lamp_every = 3 + rng.below(2);
    for k in 0..=bays {
        let z = k as f32 * len / bays as f32;
        let y = at(z);
        for x in [-0.62f32, 0.62] {
            let lean = Vec3::new(rng.range(-0.15, 0.15), 0.0, rng.range(-0.15, 0.15));
            pole(&mut bp, Vec3::new(x, y - 3.2, z) + lean, Vec3::new(x, y - 0.1, z), 0.09, PLANK_DARK, false);
            if k > 0 && k < bays {
                pole(&mut bp, Vec3::new(x, y - 0.1, z), Vec3::new(x + rng.range(-0.08, 0.08), y + 0.95, z + rng.range(-0.08, 0.08)), 0.05, PLANK_DARK, false);
            }
        }
        if k > 0 && k < bays && k % lamp_every == 0 {
            let x = if k % 2 == 0 { 0.66 } else { -0.66 };
            let top = Vec3::new(x * 1.05, y + 2.3, z);
            pole(&mut bp, Vec3::new(x, y - 0.1, z), top, 0.05, PLANK_DARK, false);
            pole(&mut bp, top, top + Vec3::new(-x.signum() * 0.5, 0.15, 0.0), 0.035, PLANK_DARK, false);
            let hang = top + Vec3::new(-x.signum() * 0.45, -0.5, 0.0);
            bp.prop(hang, Vec3::new(0.15, 0.25, 0.15), 0.0, PropShape::GoblinLantern { color: 0x9aff7a }, false);
            bp.light(hang + Vec3::Y * 0.2, GREEN_LIGHT, 8.0, false, true);
        }
    }
    // Rope rails, between the inner posts only, so the ends stay open.
    if bays >= 2 {
        let (z0, z1) = (len / bays as f32, len - len / bays as f32);
        let rlen = ((z1 - z0).powi(2) + (at(z1) - at(z0)).powi(2)).sqrt();
        for x in [-0.62f32, 0.62] {
            bp.add(Shape::Box(Vec3::new(0.015, 0.015, rlen / 2.0)), Vec3::new(x, (at(z0) + at(z1)) / 2.0 + 0.88, (z0 + z1) / 2.0), tilt, 0x9a8458, false, e);
        }
    }
    bp
}

fn piece(kind: CoveKind, seed: u64) -> Blueprint {
    let mut rng = Rng::new(seed);
    let mut bp = Blueprint::default();
    match kind {
        CoveKind::Boss => boss(&mut bp, &mut rng),
        CoveKind::Shack => {
            platform(&mut bp, SHACK_HALF, &mut rng);
            shack(&mut bp, 1.7, 1.5, 2.3, &mut rng);
            if rng.chance(0.6) {
                blueprint::barrel(&mut bp, Vec3::new(1.9, 0.0, 1.9));
            }
            if rng.chance(0.5) {
                bp.prop(Vec3::new(-2.0, 0.0, 2.0), Vec3::new(0.25, 0.3, 0.25), 0.0, PropShape::Sack, true);
            }
        }
        CoveKind::Gate => gate(&mut bp, &mut rng),
        CoveKind::Workshop => workshop(&mut bp, &mut rng),
        CoveKind::Shaman => shaman(&mut bp, &mut rng),
        CoveKind::Racks => {
            bp.prop(Vec3::ZERO, Vec3::new(1.4, 1.0, 0.4), 0.0, PropShape::FishRack, true);
            if rng.chance(0.5) {
                bp.prop(Vec3::new(1.8, 0.0, 0.6), Vec3::new(0.35, 0.43, 0.35), 0.0, PropShape::Barrel, true);
            }
        }
        CoveKind::Shrooms => {
            let color = [0x6affd8, 0x9aff6a, 0xc88aff][rng.below(3)];
            bp.prop(Vec3::ZERO, Vec3::new(0.8, 0.3, 0.8), rng.range(0.0, 6.0), PropShape::GlowShrooms { color }, false);
            bp.light(Vec3::Y * 0.6, [0.5, 0.95, 0.85], 4.5, false, false);
        }
        CoveKind::Totem => bp.prop(Vec3::ZERO, Vec3::new(0.4, 1.8, 0.4), 0.0, PropShape::JunkTotem, true),
        CoveKind::Trap => bp.prop(Vec3::ZERO, Vec3::new(0.35, 0.1, 0.35), 0.0, PropShape::BearTrap, false),
        CoveKind::Gibbet => bp.prop(Vec3::ZERO, Vec3::new(0.3, 2.0, 0.3), 0.0, PropShape::Gibbet, true),
        CoveKind::Lookout => lookout(&mut bp, &mut rng),
        CoveKind::Walk | CoveKind::Dock | CoveKind::Reeds => {}
    }
    bp
}

/// A ramshackle shack standing on y = 0, `hw` by `hd` (half sizes) and `h` high at the front, door at +z: walls of
/// odd boards, a lean-to roof of reed thatch or rusty tin, a crooked chimney, a bedroll, a lantern and junk inside.
fn shack(bp: &mut Blueprint, hw: f32, hd: f32, h: f32, rng: &mut Rng) {
    let e = PartKind::Exterior;
    let s = PartKind::Structure;
    bp.half = glam::Vec2::new(hw, hd);
    let back_h = h - 0.4;
    let height_at = |z: f32| back_h + (h - back_h) * (z + hd) / (2.0 * hd);
    // Walls: odd boards outside, a lining inside, one box each for collision.
    let door_w = 0.55;
    let sides: [(Vec3, Vec3, f32); 4] = [
        (Vec3::new(-hw, 0.0, hd), Vec3::new(hw, 0.0, hd), 0.0),
        (Vec3::new(hw, 0.0, -hd), Vec3::new(-hw, 0.0, -hd), std::f32::consts::PI),
        (Vec3::new(hw, 0.0, hd), Vec3::new(hw, 0.0, -hd), std::f32::consts::FRAC_PI_2),
        (Vec3::new(-hw, 0.0, -hd), Vec3::new(-hw, 0.0, hd), -std::f32::consts::FRAC_PI_2),
    ];
    for (k, (a, b, out)) in sides.into_iter().enumerate() {
        let len = a.distance(b);
        let n = (len / 0.3).round() as usize;
        let normal = Vec3::new(out.sin(), 0.0, out.cos());
        for i in 0..n {
            let p = a.lerp(b, (i as f32 + 0.5) / n as f32);
            if k == 0 && p.x.abs() < door_w {
                continue;
            }
            let top = height_at(p.z) + rng.range(-0.08, 0.12);
            let c = p - normal * 0.06 + Vec3::Y * top / 2.0;
            bp.rotated(c, Vec3::new(len / n as f32 / 2.0 + 0.01, top / 2.0, 0.04), out + rng.range(-0.03, 0.03), plank_color(rng), false, e);
        }
        // Patches nailed across.
        for _ in 0..1 + rng.below(2) {
            let p = a.lerp(b, rng.range(0.2, 0.8));
            if k == 0 && p.x.abs() < door_w + 0.3 {
                continue;
            }
            let c = p + normal * 0.01 + Vec3::Y * rng.range(0.5, 1.6);
            bp.add(Shape::Box(Vec3::new(0.35, 0.09, 0.02)), c, Quat::from_rotation_y(out) * Quat::from_rotation_z(rng.range(-0.5, 0.5)), plank_color(rng), false, e);
        }
        let mid_h = height_at((a.z + b.z) / 2.0);
        if k == 0 {
            for sx in [-1.0f32, 1.0] {
                let span = (hw - door_w) / 2.0;
                bp.rotated(Vec3::new(sx * (door_w + span), mid_h / 2.0, hd - 0.2), Vec3::new(span, mid_h / 2.0, 0.02), 0.0, PLANK_DARK, false, s);
                bp.add(Shape::Box(Vec3::new(span, mid_h / 2.0, 0.08)), Vec3::new(sx * (door_w + span), mid_h / 2.0, hd - 0.06), Quat::IDENTITY, PLANK, true, PartKind::Collider);
            }
            bp.rotated(Vec3::new(0.0, (2.05 + h) / 2.0, hd - 0.06), Vec3::new(door_w + 0.05, (h - 2.05) / 2.0 + 0.05, 0.05), 0.0, PLANK_DARK, false, e);
            for sx in [-1.0f32, 1.0] {
                bp.rotated(Vec3::new(sx * door_w, 1.05, hd + 0.0), Vec3::new(0.05, 1.05, 0.06), 0.0, PLANK_DARK, false, e);
            }
        } else {
            let half_len = len / 2.0;
            let c = (a + b) / 2.0;
            bp.rotated(c - normal * 0.2 + Vec3::Y * mid_h / 2.0, Vec3::new(half_len - 0.2, mid_h / 2.0, 0.02), out, PLANK_DARK, false, s);
            bp.rotated(c - normal * 0.06 + Vec3::Y * mid_h / 2.0, Vec3::new(half_len, mid_h / 2.0, 0.08), out, PLANK, true, PartKind::Collider);
        }
    }
    // A small round window on a side.
    let wx = if rng.chance(0.5) { hw + 0.01 } else { -hw - 0.01 };
    bp.add(Shape::Prism { sides: 8, radius: 0.25, half_h: 0.03 }, Vec3::new(wx, 1.4, 0.0), Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), 0x1a1612, false, e);
    bp.cube(Vec3::new(-hw + 0.2, 0.005, -hd + 0.2), Vec3::new(hw - 0.2, 0.035, hd - 0.2), PLANK_DARK, false, s);
    // The roof: one slope from the front down to the back, overhanging.
    let slope = (h - back_h).atan2(2.0 * hd);
    let tin = rng.chance(0.45);
    let roof = if tin { TIN } else { REED };
    let span = (2.0 * hd + 0.9) / 2.0 / slope.cos();
    // Turned so the front (+z) is the high side.
    bp.add(Shape::Box(Vec3::new(hw + 0.4, 0.1, span)), Vec3::new(0.0, (h + back_h) / 2.0 + 0.12, 0.0), Quat::from_rotation_x(-slope), roof, false, PartKind::Roof);
    if tin {
        for _ in 0..3 {
            let x = rng.range(-hw, hw);
            let z = rng.range(-hd, hd);
            let y = height_at(z) + 0.24;
            bp.add(Shape::Box(Vec3::new(rng.range(0.3, 0.6), 0.02, rng.range(0.3, 0.5))), Vec3::new(x, y, z), Quat::from_rotation_x(-slope) * Quat::from_rotation_y(rng.range(-0.4, 0.4)), [TIN, PLANK_GREY][rng.below(2)], false, PartKind::Roof);
        }
    }
    // A crooked chimney pipe with a cap.
    let cx = rng.range(-hw * 0.6, hw * 0.6);
    let base = Vec3::new(cx, height_at(-hd * 0.5), -hd * 0.5);
    let top = base + Vec3::new(rng.range(-0.2, 0.2), 1.3, rng.range(-0.15, 0.15));
    pole(bp, base, top, 0.13, TIN, false);
    bp.add(Shape::Cone { sides: 6, radius: 0.24, height: 0.18 }, top + Vec3::Y * 0.1, Quat::IDENTITY, TIN, false, e);
    // Inside.
    bp.prop(Vec3::new(-hw + 0.65, 0.04, -0.1), Vec3::new(0.55, 0.2, 1.0), 0.0, PropShape::FurBed, true);
    blueprint::crate_box(bp, Vec3::new(hw - 0.5, 0.04, -hd + 0.5), rng.range(0.0, 1.0));
    if rng.chance(0.6) {
        bp.prop(Vec3::new(hw - 0.5, 0.04, 0.4), Vec3::new(0.25, 0.3, 0.25), 0.0, PropShape::Sack, true);
    }
    bp.prop(Vec3::new(0.3, h - 1.1, -0.2), Vec3::new(0.15, 0.25, 0.15), 0.0, PropShape::GoblinLantern { color: 0xffc86a }, false);
    bp.light(Vec3::new(0.3, h - 0.8, -0.2), WARM, 5.0, true, true);
    // A rag hung over the door.
    bp.add(Shape::Box(Vec3::new(0.3, 0.2, 0.01)), Vec3::new(rng.range(-0.3, 0.3), h - 0.35, hd + 0.08), Quat::from_rotation_z(rng.range(-0.2, 0.2)), RAGS[rng.below(3)], false, e);
}

/// The boss's platform and shack: a bigger shack with a second crooked storey stacked on top, rag flags on poles,
/// lanterns, and inside a throne of junk before a heap of loot.
fn boss(bp: &mut Blueprint, rng: &mut Rng) {
    let e = PartKind::Exterior;
    platform(bp, BOSS_HALF, rng);
    shack(bp, 3.0, 2.8, 2.9, rng);
    bp.lights.clear();
    bp.parts.retain(|p| !matches!(p.prop, Some(PropShape::FurBed) | Some(PropShape::Crate) | Some(PropShape::Sack) | Some(PropShape::GoblinLantern { .. })));
    // The upper storey: a smaller box sitting crooked on the roof, a tin roof, flags.
    let turn = rng.range(-0.12, 0.12);
    let rot = Quat::from_rotation_y(turn);
    let base = Vec3::new(-0.6, 3.05, -0.4);
    for (half, off, color) in [(Vec3::new(1.5, 1.0, 1.3), Vec3::Y * 1.0, PLANK_GREY), (Vec3::new(1.55, 0.05, 1.35), Vec3::Y * 2.05, PLANK_DARK)] {
        bp.add(Shape::Box(half), base + rot * off, rot, color, false, e);
    }
    bp.add(Shape::Box(Vec3::new(1.9, 0.08, 1.7)), base + rot * Vec3::new(0.0, 2.35, 0.0), rot * Quat::from_rotation_x(0.2), TIN, false, PartKind::Roof);
    for x in [-0.6f32, 0.6] {
        bp.add(Shape::Prism { sides: 8, radius: 0.22, half_h: 0.02 }, base + rot * Vec3::new(x, 1.2, 1.31), rot * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), 0xffd27a, false, PartKind::Glow);
    }
    // Stilts under the upper storey's corners rest on the roof; poles with rag flags.
    for (k, (x, z)) in [(-4.6f32, 4.6f32), (4.6, 4.6), (4.6, -4.6)].into_iter().enumerate() {
        let h = rng.range(4.5, 6.5);
        pole(bp, Vec3::new(x, -0.2, z), Vec3::new(x, h, z), 0.07, PLANK_DARK, false);
        bp.add(Shape::Box(Vec3::new(0.02, 0.35, 0.5)), Vec3::new(x, h - 0.45, z + 0.5), Quat::from_rotation_x(rng.range(-0.15, 0.15)), RAGS[k % 3], false, e);
    }
    // Lanterns at the front corners of the platform.
    for x in [-1.0f32, 1.0] {
        let top = Vec3::new(x * 4.4, 2.6, 4.4);
        pole(bp, Vec3::new(x * 4.4, -0.1, 4.4), top, 0.06, PLANK_DARK, false);
        bp.prop(top - Vec3::new(0.0, 0.55, 0.0) + Vec3::Z * 0.3, Vec3::new(0.15, 0.25, 0.15), 0.0, PropShape::GoblinLantern { color: 0x9aff7a }, false);
        pole(bp, top, top + Vec3::Z * 0.35, 0.03, PLANK_DARK, false);
        bp.light(top - Vec3::Y * 0.3 + Vec3::Z * 0.3, GREEN_LIGHT, 9.0, false, true);
    }
    // Inside: the throne at the back, loot heaped around it, lanterns.
    bp.prop(Vec3::new(0.0, 0.04, -1.9), Vec3::new(0.7, 1.1, 0.6), 0.0, PropShape::JunkThrone, true);
    bp.prop(Vec3::new(-1.9, 0.04, -1.8), Vec3::new(0.8, 0.4, 0.7), 0.4, PropShape::LootPile, true);
    bp.prop(Vec3::new(1.9, 0.04, -1.7), Vec3::new(0.8, 0.4, 0.7), -0.6, PropShape::LootPile, true);
    blueprint::rug(bp, Vec3::new(0.0, 0.04, 0.3), 1.2, 0.9, RAGS[2]);
    for x in [-1.8f32, 1.8] {
        bp.prop(Vec3::new(x, 1.7, 0.6), Vec3::new(0.15, 0.25, 0.15), 0.0, PropShape::GoblinLantern { color: 0xffc86a }, false);
        bp.light(Vec3::new(x, 2.0, 0.6), WARM, 6.0, true, true);
    }
    for _ in 0..3 {
        blueprint::crate_box(bp, Vec3::new(rng.range(-2.4, 2.4), 0.04, rng.range(0.8, 2.2)), rng.range(0.0, 1.5));
    }
    // A barrel and sacks out on the porch.
    blueprint::barrel(bp, Vec3::new(3.6, 0.0, 3.4));
    blueprint::barrel(bp, Vec3::new(4.2, 0.0, 2.6));
}

/// The gate: two crooked posts and a crossbar hung with pots, a skull, a rag banner and lanterns. Local +z is out.
fn gate(bp: &mut Blueprint, rng: &mut Rng) {
    let e = PartKind::Exterior;
    let posts = [Vec3::new(-2.2, 0.0, 0.0), Vec3::new(2.2, 0.0, 0.0)];
    let tops = [Vec3::new(-2.0, 3.6, 0.1), Vec3::new(2.15, 3.4, -0.1)];
    for k in 0..2 {
        pole(bp, posts[k] - Vec3::Y * 0.5, tops[k], 0.16, PLANK_DARK, true);
    }
    pole(bp, tops[0] + Vec3::new(-0.4, -0.3, 0.0), tops[1] + Vec3::new(0.4, -0.2, 0.0), 0.12, PLANK_DARK, false);
    pole(bp, tops[0] + Vec3::new(0.0, -0.8, 0.15), tops[1] + Vec3::new(0.0, -0.6, 0.15), 0.06, PLANK, false);
    bp.add(Shape::Box(Vec3::new(0.6, 0.45, 0.02)), Vec3::new(0.0, 2.75, 0.2), Quat::from_rotation_z(rng.range(-0.08, 0.08)), RAGS[rng.below(3)], false, e);
    bp.prop(Vec3::new(0.0, 3.3, 0.15), Vec3::new(0.12, 0.3, 0.12), 0.0, PropShape::SkullPike { height: 0.35 }, false);
    for (k, x) in [-1.3f32, -0.7, 0.8, 1.4].into_iter().enumerate() {
        let len = rng.range(0.3, 0.7);
        let top = Vec3::new(x, 3.3, 0.0);
        bp.add(Shape::Box(Vec3::new(0.006, len / 2.0, 0.006)), top - Vec3::Y * len / 2.0, Quat::IDENTITY, 0x2a2018, false, e);
        if k % 2 == 0 {
            bp.add(Shape::Prism { sides: 7, radius: 0.13, half_h: 0.1 }, top - Vec3::Y * (len + 0.1), Quat::IDENTITY, TIN, false, e);
        } else {
            bp.prop(top - Vec3::Y * (len + 0.4), Vec3::new(0.15, 0.25, 0.15), 0.0, PropShape::GoblinLantern { color: 0x9aff7a }, false);
            bp.light(top - Vec3::Y * (len + 0.2), GREEN_LIGHT, 8.0, false, true);
        }
    }
}

/// The tinker's workshop: an open shed with a tin roof, a workbench of tools, a scrap heap, barrels and a grindstone.
fn workshop(bp: &mut Blueprint, rng: &mut Rng) {
    let e = PartKind::Exterior;
    let (hw, hd) = (2.8f32, 2.0f32);
    for (x, z, h) in [(-hw, -hd, 3.0f32), (hw, -hd, 3.0), (-hw, hd, 2.4), (hw, hd, 2.4)] {
        pole(bp, Vec3::new(x, -0.3, z), Vec3::new(x + rng.range(-0.1, 0.1), h, z), 0.1, PLANK_DARK, true);
    }
    let slope = (0.6f32).atan2(hd * 2.0);
    bp.add(Shape::Box(Vec3::new(hw + 0.4, 0.06, hd + 0.5)), Vec3::new(0.0, 2.75, 0.0), Quat::from_rotation_x(slope), TIN, false, PartKind::Roof);
    for x in [-1.5f32, 0.2, 1.7] {
        bp.add(Shape::Box(Vec3::new(0.5, 0.02, 0.6)), Vec3::new(x, 2.84, rng.range(-1.0, 1.0)), Quat::from_rotation_x(slope) * Quat::from_rotation_y(rng.range(-0.3, 0.3)), [TIN, PLANK_GREY][rng.below(2)], false, PartKind::Roof);
    }
    // Back wall of boards.
    for k in 0..12 {
        let x = -hw + (k as f32 + 0.5) * hw * 2.0 / 12.0;
        let h = rng.range(2.0, 2.6);
        bp.rotated(Vec3::new(x, h / 2.0, -hd), Vec3::new(hw / 12.0 + 0.01, h / 2.0, 0.04), rng.range(-0.03, 0.03), plank_color(rng), false, e);
    }
    bp.add(Shape::Box(Vec3::new(hw, 1.2, 0.08)), Vec3::new(0.0, 1.2, -hd), Quat::IDENTITY, PLANK, true, PartKind::Collider);
    blueprint::table(bp, Vec3::new(-0.8, 0.0, -1.3), 1.2, 0.45);
    for (k, x) in [-1.6f32, -1.1, -0.4, 0.1].into_iter().enumerate() {
        let c = [blueprint::IRON, TIN, PLANK_DARK, 0x6a6e76][k];
        bp.deco(Vec3::new(x, 0.86, -1.3 + rng.range(-0.2, 0.2)), Vec3::new(rng.range(0.05, 0.15), 0.05, rng.range(0.05, 0.12)), c);
    }
    bp.prop(Vec3::new(1.6, 0.0, -0.8), Vec3::new(0.45, 0.4, 0.3), 0.4, PropShape::Anvil, true);
    bp.prop(Vec3::new(2.0, 0.0, 1.0), Vec3::new(0.5, 0.5, 0.5), 1.0, PropShape::Grindstone, true);
    bp.prop(Vec3::new(-hw - 2.0, 0.0, 0.5), Vec3::new(1.5, 0.8, 1.4), rng.range(0.0, 6.0), PropShape::ScrapHeap, true);
    blueprint::barrel(bp, Vec3::new(-2.2, 0.0, 1.5));
    blueprint::barrel(bp, Vec3::new(-1.5, 0.0, 1.8));
    bp.prop(Vec3::new(0.0, 2.0, 0.8), Vec3::new(0.15, 0.25, 0.15), 0.0, PropShape::GoblinLantern { color: 0xffc86a }, false);
    bp.light(Vec3::new(0.0, 2.2, 0.8), WARM, 8.0, false, true);
}

/// The shaman's place: a lean-to of reeds hung with bones and herbs, a great cauldron bubbling green on a fire
/// before it, a totem.
fn shaman(bp: &mut Blueprint, rng: &mut Rng) {
    let e = PartKind::Exterior;
    for x in [-1.8f32, 1.8] {
        pole(bp, Vec3::new(x, -0.3, -0.4), Vec3::new(x, 2.4, -0.4), 0.08, PLANK_DARK, true);
    }
    pole(bp, Vec3::new(-2.1, 2.35, -0.4), Vec3::new(2.1, 2.35, -0.4), 0.07, PLANK_DARK, false);
    let slope = (2.3f32).atan2(2.0);
    bp.add(Shape::Box(Vec3::new(2.2, 0.1, 1.55)), Vec3::new(0.0, 1.25, -1.4), Quat::from_rotation_x(-slope), REED, false, PartKind::Roof);
    for k in 0..6 {
        let x = -1.5 + k as f32 * 0.6;
        let len = rng.range(0.3, 0.6);
        bp.add(Shape::Box(Vec3::new(0.005, len / 2.0, 0.005)), Vec3::new(x, 2.3 - len / 2.0, -0.35), Quat::IDENTITY, 0x2a2018, false, e);
        let c = if k % 2 == 0 { 0x5a7a3a } else { 0xd6cbb0 };
        bp.add(Shape::Box(Vec3::new(0.06, 0.1, 0.03)), Vec3::new(x, 2.25 - len, -0.35), Quat::from_rotation_y(rng.range(0.0, 3.0)), c, false, e);
    }
    blueprint::rug(bp, Vec3::new(0.0, 0.02, -1.4), 1.0, 0.7, RAGS[0]);
    bp.prop(Vec3::new(0.0, 0.0, 1.6), Vec3::new(0.8, 0.6, 0.8), 0.0, PropShape::Cauldron, true);
    bp.light(Vec3::new(0.0, 1.3, 1.6), [0.6, 1.0, 0.4], 7.0, false, true);
    bp.light(Vec3::new(0.0, 0.4, 1.6), WARM, 5.0, false, true);
    bp.prop(Vec3::new(2.6, 0.0, 1.2), Vec3::new(0.4, 1.8, 0.4), 0.0, PropShape::JunkTotem, true);
    bp.prop(Vec3::new(-2.4, 0.0, 1.0), Vec3::new(0.8, 0.3, 0.8), 0.0, PropShape::GlowShrooms { color: 0xc88aff }, false);
}

/// A crow's nest: a tall crooked pole with rungs nailed up it and a little railed platform, a rag flag on top.
fn lookout(bp: &mut Blueprint, rng: &mut Rng) {
    let e = PartKind::Exterior;
    let h = rng.range(8.0, 9.5);
    let top = Vec3::new(rng.range(-0.3, 0.3), h, rng.range(-0.3, 0.3));
    pole(bp, Vec3::Y * -0.5, top, 0.15, PLANK_DARK, true);
    let rungs = (h / 0.4) as usize;
    for k in 1..rungs - 1 {
        let p = top * (k as f32 * 0.4 / h);
        bp.add(Shape::Box(Vec3::new(0.25, 0.025, 0.03)), p + Vec3::Z * 0.16, Quat::from_rotation_y(rng.range(-0.1, 0.1)), PLANK, false, e);
    }
    let floor = top - Vec3::Y * 0.6;
    bp.add(Shape::Box(Vec3::new(0.85, 0.06, 0.85)), floor, Quat::from_rotation_y(0.3), PLANK, true, e);
    for k in 0..4 {
        let a = k as f32 * std::f32::consts::FRAC_PI_2 + 0.3 + std::f32::consts::FRAC_PI_4;
        let c = floor + around(a, 1.15, 0.0);
        pole(bp, c, c + Vec3::Y * 0.9, 0.04, PLANK_DARK, false);
        bp.add(Shape::Box(Vec3::new(0.8, 0.03, 0.03)), floor + around(a + std::f32::consts::FRAC_PI_4, 0.82, 0.85), Quat::from_rotation_y(a + std::f32::consts::FRAC_PI_4 + std::f32::consts::FRAC_PI_2), PLANK_DARK, false, e);
    }
    pole(bp, top, top + Vec3::Y * 1.6, 0.04, PLANK_DARK, false);
    bp.add(Shape::Box(Vec3::new(0.02, 0.25, 0.45)), top + Vec3::new(0.0, 1.35, 0.45), Quat::IDENTITY, RAGS[rng.below(3)], false, e);
}

/// The end of the pier: mooring posts with rope, canoes tied alongside on the water `height` below the deck, a net
/// hung to dry.
fn dock(seed: u64, height: f32) -> Blueprint {
    let mut rng = Rng::new(seed);
    let mut bp = Blueprint::default();
    let e = PartKind::Exterior;
    platform(&mut bp, 1.8, &mut rng);
    for x in [-1.0f32, 1.0] {
        pole(&mut bp, Vec3::new(x * 2.1, -3.0, 1.2), Vec3::new(x * 2.1, 0.7, 1.2), 0.1, PLANK_DARK, false);
        bp.prop(Vec3::new(x * 2.9, -height - 0.1, rng.range(-1.5, 0.5)), Vec3::new(0.45, 0.25, 1.7), rng.range(-0.15, 0.15), PropShape::Canoe, false);
    }
    for x in [-0.9f32, 0.9] {
        pole(&mut bp, Vec3::new(x, 0.0, -1.5), Vec3::new(x, 2.0, -1.5), 0.05, PLANK_DARK, false);
    }
    bp.add(Shape::Box(Vec3::new(0.85, 0.75, 0.01)), Vec3::new(0.0, 1.2, -1.5), Quat::IDENTITY, 0x8a7a5a, false, e);
    blueprint::crate_box(&mut bp, Vec3::new(1.0, 0.0, 0.6), 0.3);
    bp
}

/// A clump of reeds and cattails standing in the shallows.
fn reeds(seed: u64) -> Blueprint {
    let mut rng = Rng::new(seed);
    let mut bp = Blueprint::default();
    bp.prop(Vec3::Y * -0.1, Vec3::new(1.0, 1.0, 1.0), rng.range(0.0, 6.0), PropShape::Reeds, false);
    bp
}

/// The crooked fence of stakes round the banks, in the cove's frame.
fn fence(cove: &GoblinCove) -> Blueprint {
    let mut bp = Blueprint::default();
    let mut rng = Rng::new(cove.seed ^ 0xFE);
    let c = cove.center;
    let local = |p: DVec3| Vec3::new((p.x - c.x) as f32, (p.y - c.y) as f32, (p.z - c.z) as f32);
    for posts in &cove.fence_posts {
        for (k, p) in posts.iter().enumerate() {
            let foot = local(*p);
            if rng.chance(0.85) {
                let h = rng.range(1.2, 1.9);
                let top = foot + Vec3::new(rng.range(-0.15, 0.15), h, rng.range(-0.15, 0.15));
                pole(&mut bp, foot - Vec3::Y * 0.4, top, rng.range(0.06, 0.09), plank_color(&mut rng), false);
                bp.add(Shape::Cone { sides: 5, radius: 0.07, height: 0.25 }, top, Quat::from_rotation_arc(Vec3::Y, (top - foot).normalize()), PLANK_DARK, false, PartKind::Exterior);
            }
            // A rail and a collision box every few stakes.
            if k >= 6 && (k % 6 == 0 || k + 1 == posts.len()) {
                let start = local(posts[k - if k % 6 == 0 { 6 } else { k % 6 }]);
                let d = foot - start;
                let mid = (foot + start) / 2.0;
                let yaw = Quat::from_rotation_y(d.x.atan2(d.z));
                bp.add(Shape::Box(Vec3::new(0.12, 0.8, d.length() / 2.0 + 0.1)), mid + Vec3::Y * 0.8, yaw, PLANK, true, PartKind::Collider);
                bp.add(Shape::Box(Vec3::new(0.025, 0.04, d.length() / 2.0)), mid + Vec3::Y * 0.9, yaw, PLANK_DARK, false, PartKind::Exterior);
            }
        }
    }
    bp
}

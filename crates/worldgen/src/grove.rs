//! Elven forest cities: the capital of each elven realm, built in and among great trees.
//!
//! A giant council tree stands in the middle with the council hall on a platform high in its trunk. Around it a
//! ring of home trees, each with a stair winding up the trunk to a platform of round tree houses, all joined by
//! bridges at the same height. On the ground: pale stone paths in through arched gates, a glowing moonwell,
//! market pavilions, a shrine to the Seraphine, gardens, lamps, an archery range and a few houses. The forest is
//! left standing between them.

use std::f64::consts::TAU;

use glam::{DVec2, DVec3, Quat, Vec3};

use crate::blueprint::{self, Blueprint, PartKind, PropShape, Shape};
use crate::map::{NO_WATER, WorldMap};
use crate::noise::smoothstep;
use crate::rng::Rng;

/// Height of the platforms and bridges above the city's center ground.
pub const DECK: f32 = 13.0;
pub const RADIUS: f64 = 112.0;
const PATH_WIDTH: f64 = 3.2;

pub(crate) const ELF_WOOD: u32 = 0xd2bc94;
pub(crate) const ELF_DARK: u32 = 0x9a8058;
pub(crate) const MARBLE: u32 = 0xe8e4da;
pub(crate) const SILVER: u32 = 0xc0c8d0;
pub(crate) const LEAF_ROOF: u32 = 0x5f8a3e;
pub(crate) const GOLD_ROOF: u32 = 0xb8923a;
const LAMP_LIGHT: [f32; 3] = [0.7, 0.9, 1.0];
const WARM: [f32; 3] = [1.0, 0.8, 0.55];

#[derive(Debug, Clone)]
pub struct GreatTree {
    /// Foot of the trunk, on the ground.
    pub pos: DVec3,
    pub trunk: f32,
    pub height: f32,
    /// Radius of the platform around the trunk.
    pub platform: f32,
    pub council: bool,
    /// Directions (yaw) bridges leave the platform in.
    pub bridges: Vec<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroundKind {
    Moonwell,
    Gate,
    Market,
    Shrine,
    Garden,
    Lamp,
    Range,
    House,
}

impl GroundKind {
    fn radius(self) -> f64 {
        match self {
            GroundKind::Moonwell => 7.0,
            GroundKind::Gate => 4.0,
            GroundKind::Market => 6.5,
            GroundKind::Shrine => 7.5,
            GroundKind::Garden => 4.0,
            GroundKind::Lamp => 0.8,
            GroundKind::Range => 9.0,
            GroundKind::House => 4.5,
        }
    }
}

#[derive(Debug, Clone)]
pub struct GroundPiece {
    pub kind: GroundKind,
    pub pos: DVec3,
    pub yaw: f32,
}

#[derive(Debug, Clone)]
pub struct ElvenCity {
    pub name: String,
    /// The society site (the realm's capital) this is the layout of.
    pub site: usize,
    /// Ground at the middle, under the council tree.
    pub center: DVec3,
    pub seed: u64,
    pub trees: Vec<GreatTree>,
    /// Pairs of trees joined by a bridge.
    pub bridges: Vec<(usize, usize)>,
    pub ground: Vec<GroundPiece>,
    /// Paved paths as segments.
    pub paths: Vec<(DVec2, DVec2)>,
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

impl ElvenCity {
    fn xz(p: DVec3) -> DVec2 {
        DVec2::new(p.x, p.z)
    }

    /// Absolute height of the platforms and bridges.
    pub fn deck(&self) -> f64 {
        self.center.y + DECK as f64
    }

    /// The two ends of a bridge, at the platforms' edges.
    pub fn bridge_ends(&self, k: usize) -> (DVec3, DVec3) {
        let (a, b) = self.bridges[k];
        let (ta, tb) = (&self.trees[a], &self.trees[b]);
        let d = (Self::xz(tb.pos) - Self::xz(ta.pos)).normalize();
        let pa = Self::xz(ta.pos) + d * (ta.platform as f64 - 0.4);
        let pb = Self::xz(tb.pos) - d * (tb.platform as f64 - 0.4);
        (DVec3::new(pa.x, self.deck(), pa.y), DVec3::new(pb.x, self.deck(), pb.y))
    }

    pub fn path_distance(&self, x: f64, z: f64) -> f64 {
        let p = DVec2::new(x, z);
        self.paths.iter().map(|(a, b)| seg_dist(p, *a, *b)).fold(f64::MAX, f64::min)
    }

    /// 1 inside the city, fading out around it: the ground is left without small scale detail.
    pub fn flat_influence(&self, x: f64, z: f64) -> f32 {
        let d = DVec2::new(x, z).distance(Self::xz(self.center)) as f32;
        1.0 - smoothstep(RADIUS as f32 * 0.85, RADIUS as f32 + 25.0, d)
    }

    /// Wild trees and rocks keep off paths, platforms, bridges and buildings; the rest of the forest stays.
    pub fn keeps_clear(&self, x: f64, z: f64) -> bool {
        let p = DVec2::new(x, z);
        if p.distance(Self::xz(self.center)) > RADIUS + 20.0 {
            return false;
        }
        self.path_distance(x, z) < PATH_WIDTH / 2.0 + 1.5
            || self.trees.iter().any(|t| Self::xz(t.pos).distance(p) < t.platform as f64 + 3.0)
            || self.ground.iter().any(|g| Self::xz(g.pos).distance(p) < g.kind.radius() + 1.5)
            || (0..self.bridges.len()).any(|k| {
                let (a, b) = self.bridge_ends(k);
                seg_dist(p, Self::xz(a), Self::xz(b)) < 5.0
            })
    }

    pub fn contains(&self, p: DVec3) -> bool {
        Self::xz(p).distance(Self::xz(self.center)) < RADIUS
    }

    /// Everything built, as blueprints with where they stand and which way they face.
    pub fn pieces(&self) -> Vec<(Blueprint, DVec3, f32)> {
        let mut out = Vec::new();
        let mut rng = Rng::new(self.seed);
        for t in &self.trees {
            let rel = (self.deck() - t.pos.y) as f32;
            out.push((tree(t, rel, rng.next_u64()), t.pos, 0.0));
        }
        for k in 0..self.bridges.len() {
            let (a, b) = self.bridge_ends(k);
            out.push((bridge(a.distance(b) as f32), a, yaw_to(Self::xz(b) - Self::xz(a))));
        }
        for g in &self.ground {
            out.push((ground(g.kind, rng.next_u64()), g.pos, g.yaw));
        }
        out
    }
}

// --- placing ------------------------------------------------------------------------------------------------------

/// Builds a city for each elven realm's capital, in the nearest stretch of forest that is level enough.
pub fn generate(map: &mut WorldMap) {
    let elf = crate::society::data::races().iter().position(|r| r.id == "elf");
    let capitals: Vec<usize> = map
        .society
        .sites
        .iter()
        .enumerate()
        .filter(|(_, s)| Some(s.race.index()) == elf && s.kind == crate::society::data::SiteKind::Capital)
        .map(|(k, _)| k)
        .collect();
    for k in capitals {
        let site = map.society.sites[k].clone();
        let Some(at) = find_site(map, site.pos) else {
            log::warn!("no forest for the elven city {}", site.name);
            continue;
        };
        level(map, at);
        let seed = map.cfg.seed ^ (k as u64 * 0x2545_F491) ^ 0xE1F;
        let city = layout(map, at, seed, map.society.factions[site.faction.index()].name.clone(), k);
        map.society.sites[k].pos = at;
        map.cities.push(city);
    }
}

fn wet(map: &WorldMap, p: DVec2) -> bool {
    !map.in_bounds(p.x, p.y) || map.water_at(p.x, p.y).is_some_and(|w| w > map.height_at(p.x, p.y) - 0.8)
}

fn find_site(map: &WorldMap, near: DVec2) -> Option<DVec2> {
    let busy: Vec<DVec2> = map
        .settlements
        .iter()
        .map(|s| s.center)
        .chain(map.dungeons.iter().map(|d| DVec2::new(d.origin.x, d.origin.z)))
        .chain(map.strongholds.iter().map(|h| DVec2::new(h.origin.x, h.origin.z)))
        .chain(map.cities.iter().map(|c| DVec2::new(c.center.x, c.center.z)))
        .collect();
    let step = 32.0;
    for ring in 0..60 {
        let r = ring as f64 * step;
        let n = ((r * TAU / step) as usize).max(1);
        for k in 0..n {
            let p = near + dir(k as f64 / n as f64 * TAU) * r;
            if busy.iter().any(|b| b.distance(p) < RADIUS * 2.0 + 200.0) || !map.in_bounds(p.x, p.y) {
                continue;
            }
            let mut lo = f32::MAX;
            let mut hi = f32::MIN;
            let mut forest = 0;
            let mut ok = true;
            for ri in 0..4 {
                for ai in 0..12 {
                    let q = p + dir(ai as f64 / 12.0 * TAU + ri as f64 * 0.3) * (ri as f64 * RADIUS / 3.0);
                    if wet(map, q) {
                        ok = false;
                        break;
                    }
                    let h = map.height_at(q.x, q.y);
                    lo = lo.min(h);
                    hi = hi.max(h);
                    if matches!(map.biome_at(q.x, q.y), crate::Biome::Forest | crate::Biome::Taiga) {
                        forest += 1;
                    }
                }
            }
            if ok && hi - lo < 16.0 && forest >= 30 {
                return Some(p);
            }
        }
    }
    None
}

/// Softens the ground under the city: halfway to its average height, fading out at the edge.
fn level(map: &mut WorldMap, at: DVec2) {
    let mut sum = 0.0;
    let mut n = 0.0;
    for ri in 0..4 {
        for ai in 0..16 {
            let q = at + dir(ai as f64 / 16.0 * TAU) * (ri as f64 * RADIUS / 4.0);
            sum += map.base_height_at(q.x, q.y);
            n += 1.0;
        }
    }
    let target = sum / n;
    let cell = map.cfg.cell as f64;
    let reach = RADIUS + 40.0;
    let (i0, i1) = (((at.x - reach) / cell).max(0.0) as usize, ((at.x + reach) / cell) as usize);
    let (j0, j1) = (((at.y - reach) / cell).max(0.0) as usize, ((at.y + reach) / cell) as usize);
    for j in j0..=j1.min(map.n - 1) {
        for i in i0..=i1.min(map.n - 1) {
            let k = map.idx(i, j);
            if map.water[k] > NO_WATER {
                continue;
            }
            let d = DVec2::new(i as f64 * cell, j as f64 * cell).distance(at) as f32;
            let w = (1.0 - smoothstep(RADIUS as f32 * 0.7, reach as f32, d)) * 0.6;
            map.height[k] += (target - map.height[k]) * w;
        }
    }
}

fn layout(map: &WorldMap, at: DVec2, seed: u64, name: String, site: usize) -> ElvenCity {
    let mut rng = Rng::new(seed);
    let ground = |p: DVec2| DVec3::new(p.x, map.height_at(p.x, p.y) as f64, p.y);
    let mut city = ElvenCity { name, site, center: ground(at), seed, trees: Vec::new(), bridges: Vec::new(), ground: Vec::new(), paths: Vec::new() };
    city.trees.push(GreatTree { pos: city.center, trunk: 5.5, height: 74.0, platform: 15.0, council: true, bridges: Vec::new() });

    // Home trees on a ring.
    let n = 7;
    let base = rng.range(0.0, TAU as f32) as f64;
    for k in 0..n {
        for _ in 0..6 {
            let a = base + k as f64 / n as f64 * TAU + rng.range(-0.18, 0.18) as f64;
            let p = at + dir(a) * rng.range(48.0, 58.0) as f64;
            if !wet(map, p) && city.trees.iter().all(|t| ElvenCity::xz(t.pos).distance(p) > 30.0) {
                let trunk = rng.range(2.8, 3.6);
                city.trees.push(GreatTree { pos: ground(p), trunk, height: rng.range(46.0, 58.0), platform: 10.5, council: false, bridges: Vec::new() });
                break;
            }
        }
    }
    // Bridges: around the ring between neighbours, and spokes in to the council tree.
    let ring: Vec<usize> = {
        let mut v: Vec<usize> = (1..city.trees.len()).collect();
        v.sort_by(|&a, &b| {
            let ang = |i: usize| {
                let d = ElvenCity::xz(city.trees[i].pos) - at;
                d.y.atan2(d.x)
            };
            ang(a).total_cmp(&ang(b))
        });
        v
    };
    for (k, &a) in ring.iter().enumerate() {
        let b = ring[(k + 1) % ring.len()];
        if a != b && ElvenCity::xz(city.trees[a].pos).distance(ElvenCity::xz(city.trees[b].pos)) < 52.0 {
            city.bridges.push((a, b));
        }
        if k % 2 == 0 {
            city.bridges.push((0, a));
        }
    }
    for k in 0..city.bridges.len() {
        let (a, b) = city.bridges[k];
        let d = ElvenCity::xz(city.trees[b].pos) - ElvenCity::xz(city.trees[a].pos);
        city.trees[a].bridges.push(yaw_to(d));
        city.trees[b].bridges.push(yaw_to(-d));
    }

    // Paths in from three gates to the plaza around the council tree, bending a little on the way.
    let plaza = 21.0;
    let gate_angle = base + TAU / (2.0 * n as f64);
    for g in 0..3 {
        let a = gate_angle + g as f64 * TAU / 3.0;
        let outer = at + dir(a) * (RADIUS - 6.0);
        let mid = at + dir(a + rng.range(-0.25, 0.25) as f64) * (RADIUS * 0.55);
        let inner = at + dir(a) * plaza;
        city.paths.push((outer, mid));
        city.paths.push((mid, inner));
        city.ground.push(GroundPiece { kind: GroundKind::Gate, pos: ground(outer), yaw: yaw_to(-dir(a)) });
        // Lamps along the way.
        for (p, q) in [(outer, mid), (mid, inner)] {
            let len = p.distance(q);
            let mut s = 8.0;
            let mut side = 1.0;
            while s < len - 4.0 {
                let t = (q - p) / len;
                let lamp = p + t * s + DVec2::new(-t.y, t.x) * side * (PATH_WIDTH / 2.0 + 0.8);
                city.ground.push(GroundPiece { kind: GroundKind::Lamp, pos: ground(lamp), yaw: 0.0 });
                side = -side;
                s += 13.0;
            }
        }
    }
    // A path around the plaza.
    for k in 0..16 {
        let (a0, a1) = (k as f64 / 16.0 * TAU, (k + 1) as f64 / 16.0 * TAU);
        city.paths.push((at + dir(a0) * plaza, at + dir(a1) * plaza));
    }

    // Ground buildings, each tried at a few spots until it fits.
    let place = |city: &mut ElvenCity, rng: &mut Rng, kind: GroundKind, r0: f64, r1: f64, face_center: bool| {
        for _ in 0..40 {
            let a = rng.range(0.0, TAU as f32) as f64;
            let p = at + dir(a) * rng.range(r0 as f32, r1 as f32) as f64;
            let r = kind.radius();
            let clear = !wet(map, p)
                && city.trees.iter().all(|t| ElvenCity::xz(t.pos).distance(p) > t.platform as f64 + r + 1.0)
                && city.ground.iter().all(|g| ElvenCity::xz(g.pos).distance(p) > g.kind.radius() + r + 1.5)
                && city.path_distance(p.x, p.y) > r + PATH_WIDTH / 2.0 + 0.5;
            if clear {
                let yaw = if face_center { yaw_to(at - p) } else { rng.range(0.0, TAU as f32) };
                city.ground.push(GroundPiece { kind, pos: ground(p), yaw });
                return;
            }
        }
    };
    place(&mut city, &mut rng, GroundKind::Moonwell, plaza + 9.0, plaza + 16.0, true);
    place(&mut city, &mut rng, GroundKind::Shrine, 30.0, 44.0, true);
    for _ in 0..3 {
        place(&mut city, &mut rng, GroundKind::Market, 26.0, 42.0, true);
    }
    for _ in 0..5 {
        place(&mut city, &mut rng, GroundKind::Garden, 24.0, 90.0, false);
    }
    for _ in 0..4 {
        place(&mut city, &mut rng, GroundKind::House, 66.0, 98.0, true);
    }
    place(&mut city, &mut rng, GroundKind::Range, 70.0, 98.0, true);
    for k in 0..8 {
        let a = k as f64 / 8.0 * TAU + 0.2;
        let p = at + dir(a) * (plaza + 2.4);
        if city.path_distance(p.x, p.y) > PATH_WIDTH / 2.0 + 0.3 {
            city.ground.push(GroundPiece { kind: GroundKind::Lamp, pos: ground(p), yaw: 0.0 });
        }
    }
    city
}

// --- blueprints ---------------------------------------------------------------------------------------------------

fn around(a: f32, r: f32, y: f32) -> Vec3 {
    Vec3::new(a.sin() * r, y, a.cos() * r)
}

fn angle_gap(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(std::f32::consts::TAU);
    d.min(std::f32::consts::TAU - d)
}

/// A ring of boxes between radii `r0` and `r1`, `segs` around, at height `y` (top), skipping segments for which
/// `skip(angle)` is true.
#[allow(clippy::too_many_arguments)]
fn ring(bp: &mut Blueprint, r0: f32, r1: f32, y: f32, thick: f32, segs: usize, color: u32, solid: bool, skip: impl Fn(f32) -> bool) {
    let mid = (r0 + r1) / 2.0;
    let half_t = mid * (std::f32::consts::PI / segs as f32).tan() * 1.04;
    for k in 0..segs {
        let a = (k as f32 + 0.5) / segs as f32 * std::f32::consts::TAU;
        if skip(a) {
            continue;
        }
        bp.rotated(around(a, mid, y - thick / 2.0), Vec3::new(half_t, thick / 2.0, (r1 - r0) / 2.0), a, color, solid, PartKind::Exterior);
    }
}

/// A slender railing on a circle of radius `r`, with gaps where `skip(angle)` is true.
fn railing(bp: &mut Blueprint, r: f32, y: f32, segs: usize, skip: impl Fn(f32) -> bool) {
    let half_t = r * (std::f32::consts::PI / segs as f32).tan();
    for k in 0..segs {
        let a = (k as f32 + 0.5) / segs as f32 * std::f32::consts::TAU;
        if skip(a) {
            continue;
        }
        bp.rotated(around(a, r, y + 0.95), Vec3::new(half_t, 0.04, 0.05), a, SILVER, true, PartKind::Exterior);
        bp.rotated(around(a, r, y + 0.5), Vec3::new(half_t, 0.02, 0.03), a, ELF_DARK, false, PartKind::Exterior);
        let post = (k as f32) / segs as f32 * std::f32::consts::TAU;
        bp.rotated(around(post, r, y + 0.5), Vec3::new(0.05, 0.5, 0.05), post, ELF_WOOD, true, PartKind::Exterior);
    }
}

/// A great tree: the tree itself, a stair winding up its trunk to the platform at `deck`, railings, struts,
/// lanterns and either tree houses or the council hall.
fn tree(t: &GreatTree, deck: f32, seed: u64) -> Blueprint {
    let mut rng = Rng::new(seed);
    let mut bp = Blueprint::default();
    let e = PartKind::Exterior;
    bp.prop(Vec3::ZERO, Vec3::new(t.trunk * 0.75, t.height / 2.0, t.trunk * 0.75), rng.range(0.0, 6.0), PropShape::GreatTree { height: t.height, trunk: t.trunk }, true);
    // The stair: treads spiralling up the trunk, an outer railing.
    let (r_in, r_out) = (t.trunk + 0.15, t.trunk + 1.6);
    let mid = (r_in + r_out) / 2.0;
    let steps = (deck / 0.28).ceil() as usize;
    let rise = deck / steps as f32;
    let turn = 0.55 / mid;
    let start = rng.range(0.0, std::f32::consts::TAU);
    for k in 0..steps {
        let a = start + k as f32 * turn;
        let top = (k + 1) as f32 * rise;
        bp.rotated(around(a, mid, top - 0.08), Vec3::new(0.32, 0.08, (r_out - r_in) / 2.0), a, ELF_WOOD, true, e);
        bp.rotated(around(a, r_in + 0.3, top - 0.45), Vec3::new(0.06, 0.32, 0.3), a, ELF_DARK, false, e);
        bp.rotated(around(a, r_out - 0.05, top + 0.95), Vec3::new(0.32, 0.03, 0.04), a, SILVER, true, e);
        if k % 3 == 0 {
            bp.rotated(around(a, r_out - 0.05, top + 0.47), Vec3::new(0.03, 0.47, 0.03), a, ELF_WOOD, true, e);
        }
    }
    let end = start + steps as f32 * turn;
    // The stair comes up through a gap in the inner part of the platform.
    let opening = |a: f32| {
        let back = (end - a).rem_euclid(std::f32::consts::TAU);
        back < turn * 12.0
    };
    ring(&mut bp, r_in, r_out, deck, 0.3, 28, ELF_WOOD, true, opening);
    ring(&mut bp, r_out, t.platform, deck, 0.3, 32, ELF_WOOD, true, |_| false);
    ring(&mut bp, t.platform - 0.3, t.platform + 0.15, deck + 0.04, 0.2, 32, ELF_DARK, false, |_| false);
    let bridge_gap = |a: f32| t.bridges.iter().any(|&b| angle_gap(a, b) < 1.7 / t.platform);
    railing(&mut bp, t.platform - 0.1, deck, 40, bridge_gap);
    // Struts from the trunk to the platform's underside.
    for k in 0..8 {
        let a = k as f32 / 8.0 * std::f32::consts::TAU + 0.2;
        let (p, q) = (around(a, t.trunk * 0.9, deck - 4.5), around(a, t.platform - 1.0, deck - 0.3));
        let d = q - p;
        bp.add(Shape::Box(Vec3::new(0.12, 0.12, d.length() / 2.0)), (p + q) / 2.0, Quat::from_rotation_arc(Vec3::Z, d.normalize()), ELF_DARK, false, e);
    }
    // Lanterns around the platform's edge.
    for k in 0..4 {
        let a = k as f32 / 4.0 * std::f32::consts::TAU + 0.4;
        if bridge_gap(a) {
            continue;
        }
        lamp_post(&mut bp, around(a, t.platform - 0.6, deck), false);
    }
    if t.council {
        council_hall(&mut bp, t, deck, &mut rng);
    } else {
        // Up to three tree houses around the trunk, away from the stair opening, the bridges and each other.
        let r = 2.1f32;
        let dist = t.platform - r - 0.6;
        let mut placed: Vec<f32> = Vec::new();
        for k in 0..16 {
            let a = k as f32 / 16.0 * std::f32::consts::TAU + start;
            let crowded = placed.iter().any(|&p| angle_gap(a, p) * dist < 2.0 * r + 1.2);
            if crowded || t.bridges.iter().any(|&b| angle_gap(a, b) < 0.55) || angle_gap(a, end) < 0.8 || placed.len() == 3 {
                continue;
            }
            pod(&mut bp, around(a, dist, deck), r, a + std::f32::consts::PI, &mut rng);
            placed.push(a);
        }
    }
    bp
}

/// The council hall around the great tree's trunk: a ring of slender columns under a leaf roof, benches, the
/// High Lord's seat and lanterns.
fn council_hall(bp: &mut Blueprint, t: &GreatTree, deck: f32, rng: &mut Rng) {
    let e = PartKind::Exterior;
    let r = t.trunk + 6.5;
    let h = 6.0;
    for k in 0..14 {
        let a = k as f32 / 14.0 * std::f32::consts::TAU;
        let p = around(a, r, deck);
        bp.add(Shape::Prism { sides: 8, radius: 0.22, half_h: h / 2.0 }, p + Vec3::Y * h / 2.0, Quat::IDENTITY, MARBLE, true, e);
        bp.add(Shape::Prism { sides: 8, radius: 0.32, half_h: 0.15 }, p + Vec3::Y * 0.15, Quat::IDENTITY, SILVER, false, e);
        bp.add(Shape::Prism { sides: 8, radius: 0.34, half_h: 0.2 }, p + Vec3::Y * (h - 0.2), Quat::IDENTITY, SILVER, false, e);
    }
    // The roof: a ring of sloped leaf panels from the trunk out past the columns, rising to the trunk.
    let (inner, outer) = (t.trunk + 0.2, r + 2.2);
    let rise = 2.8f32;
    let segs = 28;
    let slope = rise.atan2(outer - inner);
    let len = ((outer - inner).powi(2) + rise * rise).sqrt();
    for k in 0..segs {
        let a = (k as f32 + 0.5) / segs as f32 * std::f32::consts::TAU;
        let mid = (inner + outer) / 2.0;
        let half_t = mid * (std::f32::consts::PI / segs as f32).tan() * 1.25;
        let rot = Quat::from_rotation_y(a) * Quat::from_rotation_x(slope);
        bp.add(Shape::Box(Vec3::new(half_t, 0.12, len / 2.0)), around(a, mid, deck + h + rise / 2.0), rot, if k % 2 == 0 { LEAF_ROOF } else { GOLD_ROOF }, false, PartKind::Roof);
    }
    ring(bp, r - 0.4, r + 0.4, deck + h + 0.25, 0.3, 28, SILVER, false, |_| false);
    // Benches in a circle facing the trunk, the High Lord's seat on the far side from the stair.
    for k in 0..10 {
        let a = k as f32 / 10.0 * std::f32::consts::TAU + 0.3;
        let p = around(a, t.trunk + 3.6, deck);
        if k == 0 {
            bp.prop(p, Vec3::new(0.7, 1.3, 0.6), a + std::f32::consts::PI, PropShape::ElvenSeat, true);
            continue;
        }
        bp.rotated(p + Vec3::Y * 0.42, Vec3::new(1.0, 0.05, 0.25), a, ELF_WOOD, true, e);
        for s in [-0.8f32, 0.8] {
            let off = Quat::from_rotation_y(a) * Vec3::new(s, 0.0, 0.0);
            bp.rotated(p + off + Vec3::Y * 0.2, Vec3::new(0.05, 0.2, 0.2), a, ELF_DARK, false, e);
        }
    }
    for k in 0..6 {
        let a = k as f32 / 6.0 * std::f32::consts::TAU;
        let p = around(a, r - 1.5, deck + h - 0.3);
        bp.prop(p - Vec3::Y * 0.85, Vec3::new(0.15, 0.225, 0.15), 0.0, PropShape::Lantern, false);
        bp.cube(p - Vec3::new(0.01, 0.4, 0.01), p + Vec3::new(0.01, 0.0, 0.01), SILVER, false, e);
        bp.light(p - Vec3::Y * 0.6, WARM, 11.0, false, true);
    }
    blueprint::rug(bp, Vec3::new(0.0, deck, t.trunk + 4.0), 1.2, 1.0, [0x2e5a3a, 0x6a5a2a][(rng.next_u64() % 2) as usize]);
}

/// A slender elven lamp standing at `floor`.
fn lamp_post(bp: &mut Blueprint, floor: Vec3, ground: bool) {
    bp.prop(floor, Vec3::new(0.25, 1.6, 0.25), 0.0, PropShape::ElvenLamp, true);
    bp.light(floor + Vec3::new(0.0, 3.0, 0.0), LAMP_LIGHT, if ground { 11.0 } else { 9.0 }, false, true);
}

/// A round house: curved walls with a doorway facing `door` (yaw), a tiered leaf roof, a bed and a lantern.
fn pod(bp: &mut Blueprint, floor: Vec3, r: f32, door: f32, rng: &mut Rng) {
    let e = PartKind::Exterior;
    let segs = 10;
    let h = 2.7;
    let half_t = r * (std::f32::consts::PI / segs as f32).tan() * 1.03;
    for k in 0..segs {
        let a = door + k as f32 / segs as f32 * std::f32::consts::TAU;
        let c = floor + around(a, r, 0.0);
        if k == 0 {
            bp.rotated(c + Vec3::Y * (h - 0.25), Vec3::new(half_t, 0.25, 0.12), a, ELF_DARK, false, e);
            for s in [-1.0f32, 1.0] {
                let off = Quat::from_rotation_y(a) * Vec3::new(s * half_t, 0.0, 0.0);
                bp.rotated(c + off + Vec3::Y * h / 2.0, Vec3::new(0.1, h / 2.0, 0.14), a, SILVER, false, e);
            }
            continue;
        }
        bp.rotated(c + Vec3::Y * h / 2.0, Vec3::new(half_t, h / 2.0, 0.1), a, ELF_WOOD, true, e);
        // Thin vertical ribs give the curve a woven look.
        bp.rotated(floor + around(a - std::f32::consts::PI / segs as f32, r + 0.05, h / 2.0), Vec3::new(0.05, h / 2.0, 0.06), a, ELF_DARK, false, e);
        if k == segs / 2 {
            bp.rotated(floor + around(a, r + 0.01, 1.6), Vec3::new(0.35, 0.45, 0.02), a, 0x8fb4c8, false, e);
        }
    }
    let roof = [LEAF_ROOF, GOLD_ROOF][(rng.next_u64() % 2) as usize];
    bp.add(Shape::Cone { sides: segs as u8, radius: r + 0.8, height: 2.4 }, floor + Vec3::Y * h, Quat::from_rotation_y(door), roof, false, PartKind::Roof);
    bp.add(Shape::Cone { sides: segs as u8, radius: r * 0.55, height: 1.7 }, floor + Vec3::Y * (h + 1.6), Quat::from_rotation_y(door + 0.3), roof, false, PartKind::Roof);
    bp.cube(floor + Vec3::new(-0.03, h + 3.1, -0.03), floor + Vec3::new(0.03, h + 3.9, 0.03), SILVER, false, e);
    // Inside: a bed against the back wall, a little table and a lantern.
    let back = door + std::f32::consts::PI;
    bp.prop(floor + around(back, r - 1.2, 0.0), Vec3::new(0.5, 0.3, 1.05), back + std::f32::consts::FRAC_PI_2, PropShape::Bed { blanket: [0x3a6a4a, 0x6a5a8a, 0x8a7a3a][(rng.next_u64() % 3) as usize] }, true);
    blueprint::table(bp, floor + around(back + 1.6, r - 0.9, 0.0), 0.4, 0.35);
    bp.prop(floor + Vec3::Y * (h - 1.0), Vec3::new(0.15, 0.225, 0.15), 0.0, PropShape::Lantern, false);
    bp.light(floor + Vec3::Y * (h - 0.6), WARM, 6.0, false, true);
}

/// A bridge along +z from the origin, `length` long, its deck at y = 0: planks on stringers, posts and rails,
/// a lantern in the middle of long ones.
fn bridge(length: f32) -> Blueprint {
    let mut bp = Blueprint::default();
    let e = PartKind::Exterior;
    bp.cube(Vec3::new(-1.1, -0.25, -0.2), Vec3::new(1.1, 0.0, length + 0.2), ELF_WOOD, true, e);
    for x in [-1.15f32, 1.15] {
        bp.cube(Vec3::new(x - 0.08, -0.5, -0.2), Vec3::new(x + 0.08, -0.1, length + 0.2), ELF_DARK, false, e);
        bp.cube(Vec3::new(x - 0.04, 0.92, 0.0), Vec3::new(x + 0.04, 1.0, length), SILVER, true, e);
        bp.cube(Vec3::new(x - 0.02, 0.48, 0.0), Vec3::new(x + 0.02, 0.52, length), ELF_DARK, false, e);
        let n = (length / 2.5).ceil() as i32;
        for k in 0..=n {
            let z = k as f32 * length / n as f32;
            bp.cube(Vec3::new(x - 0.06, 0.0, z - 0.06), Vec3::new(x + 0.06, 1.05, z + 0.06), ELF_WOOD, true, e);
        }
    }
    let n = (length / 0.5) as i32;
    for k in 0..n {
        let z = (k as f32 + 0.5) * length / n as f32;
        bp.cube(Vec3::new(-1.05, 0.0, z - 0.02), Vec3::new(1.05, 0.015, z + 0.02), ELF_DARK, false, e);
    }
    if length > 18.0 {
        for x in [-1.15f32, 1.15] {
            lamp_post(&mut bp, Vec3::new(x, 0.0, length / 2.0), false);
        }
    }
    bp
}

/// What stands on the ground: local frame with +z facing the way the piece looks (to the center or out of a gate).
fn ground(kind: GroundKind, seed: u64) -> Blueprint {
    let mut rng = Rng::new(seed);
    let mut bp = Blueprint::default();
    let e = PartKind::Exterior;
    match kind {
        GroundKind::Lamp => lamp_post(&mut bp, Vec3::ZERO, true),
        GroundKind::Moonwell => {
            // A round pool of glowing water in a marble rim, a crystal spire rising from it.
            ring(&mut bp, 3.2, 4.0, 0.6, 1.2, 18, MARBLE, true, |_| false);
            ring(&mut bp, 3.1, 4.1, 0.68, 0.12, 18, SILVER, false, |_| false);
            bp.add(Shape::Prism { sides: 18, radius: 3.25, half_h: 0.15 }, Vec3::Y * 0.25, Quat::IDENTITY, 0x8fe8ff, false, PartKind::Glow);
            bp.add(Shape::Prism { sides: 6, radius: 0.35, half_h: 1.4 }, Vec3::Y * 1.6, Quat::IDENTITY, 0xc8f4ff, false, PartKind::Glow);
            bp.add(Shape::Cone { sides: 6, radius: 0.35, height: 1.0 }, Vec3::Y * 3.0, Quat::IDENTITY, 0xc8f4ff, false, PartKind::Glow);
            bp.light(Vec3::Y * 2.0, [0.55, 0.85, 1.0], 16.0, false, true);
            for k in 0..4 {
                let a = k as f32 / 4.0 * std::f32::consts::TAU + std::f32::consts::FRAC_PI_4;
                bp.prop(around(a, 5.6, 0.0), Vec3::new(0.25, 1.6, 0.25), 0.0, PropShape::ElvenLamp, true);
                bp.prop(around(a + 0.4, 5.4, 0.0), Vec3::new(1.4, 0.4, 1.4), rng.range(0.0, 6.0), PropShape::Flowers, false);
            }
        }
        GroundKind::Gate => {
            // Two slender pillars and a pointed arch of stones, silver leaves at the apex, lamps either side.
            for s in [-1.0f32, 1.0] {
                bp.add(Shape::Prism { sides: 8, radius: 0.5, half_h: 0.3 }, Vec3::new(s * 3.0, 0.3, 0.0), Quat::IDENTITY, MARBLE, true, e);
                bp.add(Shape::Prism { sides: 8, radius: 0.35, half_h: 3.0 }, Vec3::new(s * 3.0, 3.4, 0.0), Quat::IDENTITY, MARBLE, true, e);
                bp.add(Shape::Prism { sides: 8, radius: 0.45, half_h: 0.15 }, Vec3::new(s * 3.0, 6.45, 0.0), Quat::IDENTITY, SILVER, false, e);
                // The arch: two arcs meeting at a point above the middle.
                let center = Vec3::new(-s * 2.0, 6.5, 0.0);
                let radius = 5.0f32;
                let pts: Vec<Vec3> = (0..=8)
                    .map(|k| {
                        let a = k as f32 / 8.0 * 1.15;
                        center + Vec3::new(s * a.cos() * radius, a.sin() * radius, 0.0)
                    })
                    .collect();
                for w in pts.windows(2) {
                    let d = w[1] - w[0];
                    bp.add(Shape::Box(Vec3::new(d.length() / 2.0 + 0.04, 0.22, 0.28)), (w[0] + w[1]) / 2.0, Quat::from_rotation_z(d.y.atan2(d.x)), MARBLE, false, e);
                }
                bp.prop(Vec3::new(s * 4.4, 0.0, 0.8), Vec3::new(0.25, 1.6, 0.25), 0.0, PropShape::ElvenLamp, true);
                bp.light(Vec3::new(s * 4.4, 3.0, 0.8), LAMP_LIGHT, 11.0, false, true);
            }
            for k in 0..5 {
                let a = k as f32 * 0.6 - 1.2;
                bp.add(Shape::Box(Vec3::new(0.12, 0.45, 0.04)), Vec3::new(a.sin() * 0.5, 11.0 + a.cos() * 0.4, 0.3), Quat::from_rotation_z(-a), SILVER, false, e);
            }
        }
        GroundKind::Market => {
            // An open pavilion: six columns under a leaf roof, stalls of elven goods beneath.
            let r = 5.0;
            for k in 0..6 {
                let a = k as f32 / 6.0 * std::f32::consts::TAU + std::f32::consts::PI / 6.0;
                bp.add(Shape::Prism { sides: 8, radius: 0.2, half_h: 1.8 }, around(a, r, 1.8), Quat::IDENTITY, ELF_WOOD, true, e);
            }
            ring(&mut bp, 0.0, r + 0.2, 3.7, 0.15, 6, SILVER, false, |_| false);
            bp.add(Shape::Cone { sides: 12, radius: r + 1.4, height: 3.2 }, Vec3::Y * 3.6, Quat::IDENTITY, [LEAF_ROOF, GOLD_ROOF][(rng.next_u64() % 2) as usize], false, PartKind::Roof);
            bp.cube(Vec3::new(-0.03, 6.6, -0.03), Vec3::new(0.03, 7.6, 0.03), SILVER, false, e);
            let cloth = [0x3a6a4a, 0xe8e0c8, 0x6a5a8a, 0xb89a4a];
            for (k, x) in [-1.6f32, 1.6].into_iter().enumerate() {
                bp.prop(Vec3::new(x, 0.0, 0.0), Vec3::new(1.4, 1.25, 1.05), 0.0, PropShape::Stall { cloth: cloth[(rng.next_u64() % 4) as usize], goods: ((rng.next_u64() + k as u64) % 4) as u8 }, true);
            }
            bp.prop(Vec3::new(0.0, 3.6 - 0.85, 0.0), Vec3::new(0.15, 0.225, 0.15), 0.0, PropShape::Lantern, false);
            bp.light(Vec3::new(0.0, 3.0, 0.0), WARM, 9.0, false, true);
        }
        GroundKind::Shrine => {
            // A ring of marble columns joined at the top, around a statue of one of the Seraphine.
            let r = 5.5;
            for k in 0..8 {
                let a = k as f32 / 8.0 * std::f32::consts::TAU;
                if k == 0 {
                    continue;
                }
                bp.add(Shape::Prism { sides: 8, radius: 0.32, half_h: 2.5 }, around(a, r, 2.6), Quat::IDENTITY, MARBLE, true, e);
            }
            ring(&mut bp, r - 0.5, r + 0.5, 5.4, 0.45, 16, MARBLE, false, |_| false);
            ring(&mut bp, r - 0.55, r + 0.55, 5.55, 0.1, 16, SILVER, false, |_| false);
            bp.add(Shape::Prism { sides: 16, radius: r + 0.8, half_h: 0.1 }, Vec3::Y * 0.1, Quat::IDENTITY, MARBLE, true, e);
            bp.prop(Vec3::new(0.0, 0.2, 0.0), Vec3::new(1.0, 2.4, 1.0), 0.0, PropShape::SeraphStatue { height: 4.6 }, true);
            for k in 0..6 {
                let a = k as f32 / 6.0 * std::f32::consts::TAU + 0.3;
                let p = around(a, 2.2, 0.2);
                bp.deco(p + Vec3::Y * 0.12, Vec3::new(0.04, 0.12, 0.04), 0xf0ead8);
                bp.glow(p + Vec3::Y * 0.3, Vec3::new(0.025, 0.05, 0.025), 0xfff0c0);
            }
            bp.light(Vec3::new(0.0, 4.0, 1.5), [1.0, 0.95, 0.8], 11.0, false, true);
            bp.prop(Vec3::new(0.0, 0.2, 2.6), Vec3::new(1.4, 0.4, 1.4), 0.0, PropShape::Flowers, false);
        }
        GroundKind::Garden => {
            ring(&mut bp, 2.9, 3.3, 0.35, 0.35, 14, MARBLE, false, |_| false);
            bp.prop(Vec3::ZERO, Vec3::new(1.4, 0.4, 1.4), 0.0, PropShape::Flowers, false);
            for k in 0..3 {
                let a = k as f32 / 3.0 * std::f32::consts::TAU + rng.range(0.0, 1.0);
                bp.prop(around(a, 1.8, 0.0), Vec3::new(1.4, 0.4, 1.4), a, PropShape::Flowers, false);
            }
            bp.rotated(Vec3::new(0.0, 0.42, 4.2), Vec3::new(1.0, 0.05, 0.25), 0.0, ELF_WOOD, true, e);
        }
        GroundKind::House => {
            bp.add(Shape::Prism { sides: 12, radius: 3.4, half_h: 0.15 }, Vec3::Y * 0.15, Quat::IDENTITY, ELF_WOOD, true, e);
            pod(&mut bp, Vec3::Y * 0.3, 3.0, 0.0, &mut rng);
            bp.prop(Vec3::new(2.6, 0.0, 3.2), Vec3::new(1.4, 0.4, 1.4), 0.0, PropShape::Flowers, false);
        }
        GroundKind::Range => {
            // Targets at the far end of a lane, a rack of bows at the near end.
            for x in [-3.0f32, 0.0, 3.0] {
                bp.prop(Vec3::new(x, 0.0, -7.0), Vec3::new(0.7, 0.9, 0.3), 0.0, PropShape::Target, true);
            }
            bp.prop(Vec3::new(-4.0, 0.0, 7.0), Vec3::new(1.0, 0.95, 0.3), std::f32::consts::PI, PropShape::WeaponRack, true);
            for z in [-8.5f32, 8.5] {
                bp.cube(Vec3::new(-5.0, 0.0, z - 0.1), Vec3::new(5.0, 0.1, z + 0.1), ELF_DARK, false, e);
            }
        }
    }
    bp
}

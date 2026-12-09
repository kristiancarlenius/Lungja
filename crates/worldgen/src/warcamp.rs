//! Orc strongholds: the seat of each orc warband, a palisaded war camp out on the steppe or the badlands.
//!
//! A ring of sharpened logs with a walkway behind it and watchtowers along it, one or two gatehouses under great
//! tusks. Inside: a war fire in the middle, the warchief's long hall facing it, hide huts and tents, a fighting pit,
//! a forge, beast pens, totems, banners, drying racks, cages and skulls on pikes. Spiked barricades outside.

use std::f64::consts::TAU;

use glam::{DVec2, DVec3, Quat, Vec3};

use crate::blueprint::{self, Blueprint, PartKind, PropShape, Shape};
use crate::map::{NO_WATER, WorldMap};
use crate::noise::smoothstep;
use crate::rng::Rng;

pub(crate) const LOG: u32 = 0x7a6046;
pub(crate) const LOG_DARK: u32 = 0x5e4a36;
pub(crate) const HIDE: u32 = 0x9c7a56;
pub(crate) const HIDE_DARK: u32 = 0x6c4e36;
pub(crate) const WAR_RED: u32 = 0x8e2a1c;
pub(crate) const EARTH: u32 = 0x6e5a44;
pub(crate) const SAND: u32 = 0xb8a17a;
const FIRE: [f32; 3] = [1.0, 0.62, 0.3];

/// Height of the walkway behind the palisade and of the wall towers' floors, above the ground.
pub const WALKWAY: f32 = 3.4;
/// Height of the palisade logs above the ground, without their points.
const PALISADE: f32 = 4.6;
pub const GATE_FLOOR: f32 = 4.6;
const PATH_WIDTH: f64 = 3.0;
const LOG_GAP: f64 = 0.44;
/// Half the width of the opening in the palisade at a gate.
const GATE_HALF: f64 = 3.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampKind {
    Gate,
    Tower,
    Hall,
    Hut,
    Tent,
    Pit,
    Forge,
    Pen,
    WarFire,
    Totem,
    Pike,
    Banner,
    Rack,
    Cage,
    Spikes,
    Drum,
    Bones,
}

impl CampKind {
    fn radius(self) -> f64 {
        match self {
            CampKind::Gate => 8.0,
            CampKind::Tower => 5.0,
            CampKind::Hall => 12.5,
            CampKind::Hut => 4.2,
            CampKind::Tent => 3.0,
            CampKind::Pit => 9.5,
            CampKind::Forge => 5.5,
            CampKind::Pen => 6.5,
            CampKind::WarFire => 6.5,
            CampKind::Totem => 1.0,
            CampKind::Pike => 0.5,
            CampKind::Banner => 0.6,
            CampKind::Rack => 1.8,
            CampKind::Cage => 1.3,
            CampKind::Spikes => 2.0,
            CampKind::Drum => 1.4,
            CampKind::Bones => 1.4,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CampPiece {
    pub kind: CampKind,
    pub pos: DVec3,
    /// Local +z faces this way: out of the camp for gates and towers, towards the middle for buildings.
    pub yaw: f32,
}

#[derive(Debug, Clone)]
pub struct Warcamp {
    pub name: String,
    /// The society site (the warband's seat) this is the layout of.
    pub site: usize,
    /// Ground at the middle, under the war fire.
    pub center: DVec3,
    pub seed: u64,
    pub radius: f64,
    /// The palisade's line on the ground, a closed loop.
    pub wall: Vec<DVec3>,
    pub pieces: Vec<CampPiece>,
    /// Trampled dirt paths as segments.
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

fn xz(p: DVec3) -> DVec2 {
    DVec2::new(p.x, p.z)
}

impl Warcamp {
    pub fn path_distance(&self, x: f64, z: f64) -> f64 {
        let p = DVec2::new(x, z);
        self.paths.iter().map(|(a, b)| seg_dist(p, *a, *b)).fold(f64::MAX, f64::min)
    }

    /// 1 inside the walls, fading out around them: the ground is left without small scale detail.
    pub fn flat_influence(&self, x: f64, z: f64) -> f32 {
        let d = DVec2::new(x, z).distance(xz(self.center)) as f32;
        1.0 - smoothstep(self.radius as f32 + 2.0, self.radius as f32 + 30.0, d)
    }

    /// No trees or rocks inside the walls, on the paths or around what stands outside.
    pub fn keeps_clear(&self, x: f64, z: f64) -> bool {
        let p = DVec2::new(x, z);
        let d = p.distance(xz(self.center));
        if d > self.radius + 45.0 {
            return false;
        }
        d < self.radius + 6.0 || self.path_distance(x, z) < PATH_WIDTH / 2.0 + 1.5 || self.pieces.iter().any(|g| xz(g.pos).distance(p) < g.kind.radius() + 1.0)
    }

    pub fn contains(&self, p: DVec3) -> bool {
        xz(p).distance(xz(self.center)) < self.radius + 2.0
    }

    pub fn gates(&self) -> impl Iterator<Item = &CampPiece> {
        self.pieces.iter().filter(|p| p.kind == CampKind::Gate)
    }

    /// Everything built, as blueprints with where they stand and which way they face.
    pub fn pieces(&self) -> Vec<(Blueprint, DVec3, f32)> {
        let mut out: Vec<(Blueprint, DVec3, f32)> = self.palisade().into_iter().map(|bp| (bp, self.center, 0.0)).collect();
        let mut rng = Rng::new(self.seed ^ 0x0C);
        for g in &self.pieces {
            out.push((piece(g.kind, rng.next_u64()), g.pos, g.yaw));
        }
        out
    }

    /// The palisade in eight blueprints around the ring, each in the camp's frame: logs, the walkway behind them
    /// and collision.
    fn palisade(&self) -> Vec<Blueprint> {
        let gates: Vec<(DVec2, DVec2)> = self.gates().map(|g| (xz(g.pos), DVec2::new(g.yaw.sin() as f64, g.yaw.cos() as f64))).collect();
        let in_gate = |p: DVec2| {
            gates.iter().any(|(at, out)| {
                let d = p - *at;
                d.dot(*out).abs() < 4.0 && d.perp_dot(*out).abs() < GATE_HALF
            })
        };
        // The gate towers stand on the wall either side of the opening: no walkway into them.
        let by_gate = |p: DVec2| gates.iter().any(|(at, out)| (p - *at).dot(*out).abs() < 4.0 && (p - *at).perp_dot(*out).abs() < 7.8);
        // Logs along the loop: where, the ground there, or None for a gap.
        let mut logs: Vec<Option<(DVec2, f64)>> = Vec::new();
        let n = self.wall.len();
        let mut carry = 0.0;
        for k in 0..n {
            let (a, b) = (self.wall[k], self.wall[(k + 1) % n]);
            let len = xz(a).distance(xz(b));
            let mut s = carry;
            while s < len {
                let t = s / len;
                let p = xz(a).lerp(xz(b), t);
                logs.push(if in_gate(p) { None } else { Some((p, a.y + (b.y - a.y) * t)) });
                s += LOG_GAP;
            }
            carry = s - len;
        }
        let c = self.center;
        let local = |p: DVec2, y: f64| Vec3::new((p.x - c.x) as f32, (y - c.y) as f32, (p.y - c.z) as f32);
        let sector = |p: DVec2| (((p.y - c.z).atan2(p.x - c.x) + TAU) % TAU / TAU * 8.0) as usize % 8;
        let mut bps = vec![Blueprint::default(); 8];
        let mut rng = Rng::new(self.seed ^ 0x9A11);
        // Start right after a gap, so no run wraps around the end of the list.
        let start = logs.iter().position(|l| l.is_none()).unwrap_or(0);
        let mut run: Vec<(DVec2, f64)> = Vec::new();
        for i in 0..=logs.len() {
            let log = if i == logs.len() { None } else { logs[(start + i) % logs.len()] };
            let breaks = match (log, run.first()) {
                (None, _) => true,
                (Some((p, _)), Some((q, _))) => run.len() >= 7 || sector(p) != sector(*q),
                (Some(_), None) => false,
            };
            if breaks && !run.is_empty() {
                let bp = &mut bps[sector(run[0].0)];
                let walkway = !by_gate(run[0].0) && !by_gate(run[run.len() - 1].0);
                wall_run(bp, &run, xz(c), walkway, &local, &mut rng);
                run.clear();
            }
            if let Some(l) = log {
                run.push(l);
            }
        }
        bps
    }
}

/// A stretch of palisade: upright sharpened logs, a binding beam, the walkway on posts behind it, and one box to
/// stop anyone walking through.
fn wall_run(bp: &mut Blueprint, run: &[(DVec2, f64)], center: DVec2, walkway: bool, local: &impl Fn(DVec2, f64) -> Vec3, rng: &mut Rng) {
    let e = PartKind::Exterior;
    let low = run.iter().map(|r| r.1).fold(f64::MAX, f64::min);
    let avg = run.iter().map(|r| r.1).sum::<f64>() / run.len() as f64;
    for &(p, g) in run {
        let foot = local(p, g);
        let h = PALISADE + rng.range(-0.3, 0.4);
        let r = rng.range(0.19, 0.24);
        let color = if rng.chance(0.4) { LOG_DARK } else { LOG };
        let tilt = Quat::from_rotation_x(rng.range(-0.03, 0.03)) * Quat::from_rotation_z(rng.range(-0.03, 0.03));
        bp.add(Shape::Prism { sides: 6, radius: r, half_h: (h + 1.0) / 2.0 }, foot + Vec3::Y * (h - 1.0) / 2.0, tilt, color, false, e);
        bp.add(Shape::Cone { sides: 6, radius: r, height: rng.range(0.6, 0.9) }, foot + tilt * Vec3::Y * h, tilt, color, false, e);
        if rng.chance(0.06) {
            bp.add(Shape::Prism { sides: 6, radius: r + 0.02, half_h: 0.18 }, foot + Vec3::Y * 2.0, Quat::IDENTITY, WAR_RED, false, e);
        }
    }
    let (a, b) = (run[0].0, run[run.len() - 1].0);
    let along = (b - a).normalize_or(DVec2::X);
    let len = a.distance(b) as f32;
    let inward = (center - (a + b) / 2.0).normalize();
    let yaw = yaw_to(along);
    let mid = (a + b) / 2.0;
    let half_len = len / 2.0 + LOG_GAP as f32 / 2.0;
    // Collision.
    bp.add(Shape::Box(Vec3::new(0.25, (PALISADE + 1.0) / 2.0, half_len)), local(mid, low) + Vec3::Y * (PALISADE - 1.0) / 2.0, Quat::from_rotation_y(yaw), LOG, true, PartKind::Collider);
    // A beam lashed across the inside.
    let beam = local(mid + inward * 0.3, avg) + Vec3::Y * 1.1;
    bp.add(Shape::Box(Vec3::new(0.1, 0.12, half_len)), beam, Quat::from_rotation_y(yaw), LOG_DARK, false, e);
    if !walkway {
        return;
    }
    // The walkway: planks on posts, following the ground.
    let (ga, gb) = (run[0].1, run[run.len() - 1].1);
    let wa = local(a + inward * 1.0, ga) + Vec3::Y * WALKWAY;
    let wb = local(b + inward * 1.0, gb) + Vec3::Y * WALKWAY;
    let d = (wb - wa).normalize_or(Vec3::Z);
    let rot = Quat::from_rotation_arc(Vec3::Z, d);
    bp.add(Shape::Box(Vec3::new(0.7, 0.1, half_len + 0.05)), (wa + wb) / 2.0 - Vec3::Y * 0.1, rot, LOG, true, e);
    for k in 0..2 {
        let p = a + inward * 1.6 + along * (k as f64 * len as f64);
        let g = if k == 0 { ga } else { gb };
        let top = local(p, g) + Vec3::Y * (WALKWAY - 0.2);
        bp.add(Shape::Prism { sides: 5, radius: 0.12, half_h: (WALKWAY + 0.3) / 2.0 }, top - Vec3::Y * (WALKWAY + 0.3) / 2.0, Quat::IDENTITY, LOG_DARK, false, e);
    }
}

// --- placing ------------------------------------------------------------------------------------------------------

/// Builds a stronghold at the seat of each orc warband, on the nearest open, level ground.
pub fn generate(map: &mut WorldMap) {
    let Some(orc) = crate::society::data::races().iter().position(|r| r.id == "orc") else {
        return;
    };
    let seats: Vec<(usize, f32)> = map
        .society
        .factions
        .iter()
        .filter(|f| f.race.index() == orc)
        .map(|f| (f.seat.index(), f.territory_km2))
        .collect();
    for (k, territory) in seats {
        let site = map.society.sites[k].clone();
        let radius = (40.0 + territory as f64 * 40.0).clamp(42.0, 62.0);
        let Some(at) = find_site(map, site.pos, radius) else {
            log::warn!("no open ground for the orc stronghold {}", site.name);
            continue;
        };
        level(map, at, radius);
        let seed = map.cfg.seed ^ (k as u64 * 0x9E37_79B9) ^ 0x0C5;
        let camp = layout(map, at, radius, seed, site.name.clone(), k);
        map.society.sites[k].pos = at;
        // The ground inside loses its small scale detail once the camp is on the map: measure heights again.
        map.warcamps.push(camp);
        let n = map.warcamps.len() - 1;
        let ground = |m: &WorldMap, p: DVec3| DVec3::new(p.x, m.height_at(p.x, p.z) as f64, p.z);
        let c = &map.warcamps[n];
        let center = ground(map, c.center);
        let wall: Vec<DVec3> = c.wall.iter().map(|w| ground(map, *w)).collect();
        let pieces: Vec<DVec3> = c.pieces.iter().map(|p| ground(map, p.pos)).collect();
        let camp = &mut map.warcamps[n];
        camp.center = center;
        camp.wall = wall;
        for (p, pos) in camp.pieces.iter_mut().zip(pieces) {
            p.pos = pos;
        }
        let camp = camp.clone();
        settle(map, &camp);
    }
}

fn wet(map: &WorldMap, p: DVec2) -> bool {
    !map.in_bounds(p.x, p.y) || map.water_at(p.x, p.y).is_some_and(|w| w > map.height_at(p.x, p.y) - 1.0)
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
        .collect();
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
            let mut ok = true;
            'probe: for ri in 0..5 {
                for ai in 0..12 {
                    let q = p + dir(ai as f64 / 12.0 * TAU + ri as f64 * 0.3) * (ri as f64 * (radius + 12.0) / 4.0);
                    if wet(map, q) {
                        ok = false;
                        break 'probe;
                    }
                    let h = map.height_at(q.x, q.y);
                    lo = lo.min(h);
                    hi = hi.max(h);
                }
            }
            if ok && hi - lo < 11.0 {
                return Some(p);
            }
        }
    }
    None
}

/// Flattens the ground inside the walls to its average height, easing out beyond them.
fn level(map: &mut WorldMap, at: DVec2, radius: f64) {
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
    let cell = map.cfg.cell as f64;
    let reach = radius + 35.0;
    let (i0, i1) = (((at.x - reach) / cell).max(0.0) as usize, ((at.x + reach) / cell) as usize);
    let (j0, j1) = (((at.y - reach) / cell).max(0.0) as usize, ((at.y + reach) / cell) as usize);
    for j in j0..=j1.min(map.n - 1) {
        for i in i0..=i1.min(map.n - 1) {
            let k = map.idx(i, j);
            if map.water[k] > NO_WATER {
                continue;
            }
            let d = DVec2::new(i as f64 * cell, j as f64 * cell).distance(at) as f32;
            let w = (1.0 - smoothstep(radius as f32 * 0.8, reach as f32, d)) * 0.85;
            map.height[k] += (target - map.height[k]) * w;
        }
    }
}

/// Makes the ground level under each building, at the height it was placed at.
fn settle(map: &mut WorldMap, camp: &Warcamp) {
    let cell = map.cfg.cell as f64;
    for p in &camp.pieces {
        let r = match p.kind {
            CampKind::Hall => 12.5,
            CampKind::Pit => 8.5,
            CampKind::Hut => 4.0,
            CampKind::Tent => 3.0,
            CampKind::Forge => 4.5,
            CampKind::Pen => 6.5,
            CampKind::WarFire => 7.0,
            _ => continue,
        };
        // Fully flat a cell beyond the footprint, so the interpolated ground under it is flat too.
        let full = r + cell * 0.7;
        let reach = full + 6.0;
        let (i0, i1) = (((p.pos.x - reach) / cell).max(0.0) as usize, ((p.pos.x + reach) / cell) as usize);
        let (j0, j1) = (((p.pos.z - reach) / cell).max(0.0) as usize, ((p.pos.z + reach) / cell) as usize);
        for j in j0..=j1.min(map.n - 1) {
            for i in i0..=i1.min(map.n - 1) {
                let k = map.idx(i, j);
                if map.water[k] > NO_WATER {
                    continue;
                }
                let d = DVec2::new(i as f64 * cell, j as f64 * cell).distance(xz(p.pos)) as f32;
                let w = 1.0 - smoothstep(full as f32, reach as f32, d);
                map.height[k] += (p.pos.y as f32 - map.height[k]) * w;
            }
        }
    }
}

fn layout(map: &WorldMap, at: DVec2, radius: f64, seed: u64, name: String, site: usize) -> Warcamp {
    let mut rng = Rng::new(seed);
    let ground = |p: DVec2| DVec3::new(p.x, map.height_at(p.x, p.y) as f64, p.y);
    let mut camp = Warcamp { name, site, center: ground(at), seed, radius, wall: Vec::new(), pieces: Vec::new(), paths: Vec::new() };

    // The wall: a rough circle.
    let (p1, p2) = (rng.range(0.0, 6.0) as f64, rng.range(0.0, 6.0) as f64);
    let wall_r = |a: f64| radius * (1.0 + 0.035 * (2.0 * a + p1).sin() + 0.02 * (3.0 * a + p2).sin());
    let n = (TAU * radius / 3.0).ceil() as usize;
    for k in 0..n {
        let a = k as f64 / n as f64 * TAU;
        camp.wall.push(ground(at + dir(a) * wall_r(a)));
    }

    // Gates: the main one, and a back gate in bigger camps.
    let main = rng.range(0.0, TAU as f32) as f64;
    let mut gate_angles = vec![main];
    if radius > 50.0 {
        gate_angles.push(main + std::f64::consts::PI + rng.range(-0.5, 0.5) as f64);
    }
    for &a in &gate_angles {
        let p = at + dir(a) * wall_r(a);
        camp.pieces.push(CampPiece { kind: CampKind::Gate, pos: ground(p), yaw: yaw_to(dir(a)) });
        camp.paths.push((at + dir(a) * (wall_r(a) + 30.0), at + dir(a) * 7.0));
    }
    // Watchtowers along the wall, away from the gates.
    let towers = ((TAU * radius / 34.0).round() as usize).max(4);
    for k in 0..towers {
        let a = main + (k as f64 + 0.5) / towers as f64 * TAU;
        let near_gate = gate_angles.iter().any(|g| {
            let d = (a - g).rem_euclid(TAU);
            d.min(TAU - d) * radius < 14.0
        });
        if !near_gate {
            let p = at + dir(a) * (wall_r(a) - 1.2);
            camp.pieces.push(CampPiece { kind: CampKind::Tower, pos: ground(p), yaw: yaw_to(dir(a)) });
        }
    }

    // The war fire in the middle, the hall facing it from the far side.
    camp.pieces.push(CampPiece { kind: CampKind::WarFire, pos: camp.center, yaw: yaw_to(dir(main)) });
    let back = main + std::f64::consts::PI + rng.range(-0.35, 0.35) as f64;
    let hall_at = at + dir(back) * (radius * 0.24 + 12.0);
    camp.pieces.push(CampPiece { kind: CampKind::Hall, pos: ground(hall_at), yaw: yaw_to(at - hall_at) });
    camp.paths.push((at + dir(back) * 7.0, hall_at - dir(back) * 10.0));
    for k in 0..16 {
        let (a0, a1) = (k as f64 / 16.0 * TAU, (k + 1) as f64 / 16.0 * TAU);
        camp.paths.push((at + dir(a0) * 8.5, at + dir(a1) * 8.5));
    }
    // Totems and drums around the fire, banners before the hall.
    for k in 0..4 {
        let a = main + (k as f64 + 0.5) / 4.0 * TAU;
        camp.pieces.push(CampPiece { kind: CampKind::Totem, pos: ground(at + dir(a) * 10.5), yaw: yaw_to(-dir(a)) });
    }
    for s in [-1.0, 1.0] {
        let side = dir(back).perp() * s;
        let p = hall_at - dir(back) * 12.5 + side * 5.4;
        camp.pieces.push(CampPiece { kind: CampKind::Banner, pos: ground(p), yaw: yaw_to(-dir(back)) });
    }

    // Skulls on pikes along the way in from each gate.
    for &a in &gate_angles {
        for k in 0..6 {
            let s = if k % 2 == 0 { 1.0 } else { -1.0 };
            let along = wall_r(a) - 9.0 - (k / 2) as f64 * 7.0;
            let p = at + dir(a) * along + dir(a).perp() * s * (PATH_WIDTH / 2.0 + 0.9);
            camp.pieces.push(CampPiece { kind: CampKind::Pike, pos: ground(p), yaw: yaw_to(dir(a)) });
        }
        // Outside: pikes by the road and spiked barricades along the wall either side of the gate.
        for k in 0..4 {
            let s = if k % 2 == 0 { 1.0 } else { -1.0 };
            let p = at + dir(a) * (wall_r(a) + 8.0 + (k / 2) as f64 * 9.0) + dir(a).perp() * s * (PATH_WIDTH / 2.0 + 1.0);
            camp.pieces.push(CampPiece { kind: CampKind::Pike, pos: ground(p), yaw: yaw_to(dir(a)) });
        }
        for k in 0..6 {
            let s = if k % 2 == 0 { 1.0 } else { -1.0 };
            let b = a + s * (9.0 + (k / 2) as f64 * 6.0) / radius;
            let p = at + dir(b) * (wall_r(b) + 5.0);
            camp.pieces.push(CampPiece { kind: CampKind::Spikes, pos: ground(p), yaw: yaw_to(dir(b).perp()) });
        }
    }

    // Everything else, each tried at a few spots until it fits.
    let place = |camp: &mut Warcamp, rng: &mut Rng, kind: CampKind, r0: f64, r1: f64, face_center: bool| -> bool {
        let r = kind.radius();
        for _ in 0..60 {
            let a = rng.range(0.0, TAU as f32) as f64;
            let d = rng.range(r0 as f32, r1 as f32) as f64;
            let p = at + dir(a) * d;
            let clear = !wet(map, p)
                && d + r < wall_r(a) - 2.5
                && camp.pieces.iter().all(|g| xz(g.pos).distance(p) > g.kind.radius() + r + 1.0)
                && camp.path_distance(p.x, p.y) > r + PATH_WIDTH / 2.0 + 0.4;
            if clear {
                let yaw = if face_center { yaw_to(at - p) } else { rng.range(0.0, TAU as f32) };
                camp.pieces.push(CampPiece { kind, pos: ground(p), yaw });
                return true;
            }
        }
        false
    };
    place(&mut camp, &mut rng, CampKind::Pit, 18.0, radius - 10.0, true);
    place(&mut camp, &mut rng, CampKind::Forge, 16.0, radius - 6.0, true);
    place(&mut camp, &mut rng, CampKind::Pen, radius * 0.5, radius - 6.0, true);
    if radius > 50.0 {
        place(&mut camp, &mut rng, CampKind::Pen, radius * 0.5, radius - 6.0, true);
    }
    let huts = ((radius * radius / 170.0).round() as usize).clamp(8, 18);
    for _ in 0..huts {
        place(&mut camp, &mut rng, CampKind::Hut, 14.0, radius - 4.0, true);
    }
    for _ in 0..5 {
        place(&mut camp, &mut rng, CampKind::Tent, 12.0, radius - 3.0, true);
    }
    for _ in 0..4 {
        place(&mut camp, &mut rng, CampKind::Rack, 12.0, radius - 3.0, false);
    }
    for _ in 0..2 {
        place(&mut camp, &mut rng, CampKind::Cage, 12.0, radius - 3.0, true);
    }
    for _ in 0..4 {
        place(&mut camp, &mut rng, CampKind::Bones, 12.0, radius - 3.0, false);
    }
    // Drums by the pit.
    if let Some(pit) = camp.pieces.iter().find(|p| p.kind == CampKind::Pit).map(|p| xz(p.pos)) {
        let toward = (at - pit).normalize();
        for s in [-1.0, 1.0] {
            let p = pit + toward * 10.0 + toward.perp() * s * 3.0;
            if camp.path_distance(p.x, p.y) > PATH_WIDTH / 2.0 + 1.5 {
                camp.pieces.push(CampPiece { kind: CampKind::Drum, pos: ground(p), yaw: yaw_to(pit - p) });
            }
        }
    }
    // A few spikes scattered on the approaches.
    for _ in 0..8 {
        let a = rng.range(0.0, TAU as f32) as f64;
        if gate_angles.iter().any(|g| {
            let d = (a - g).rem_euclid(TAU);
            d.min(TAU - d) * radius < 26.0
        }) {
            continue;
        }
        let p = at + dir(a) * (wall_r(a) + rng.range(6.0, 14.0) as f64);
        if !wet(map, p) {
            camp.pieces.push(CampPiece { kind: CampKind::Spikes, pos: ground(p), yaw: yaw_to(dir(a).perp()) + rng.range(-0.3, 0.3) });
        }
    }
    camp
}

// --- blueprints ---------------------------------------------------------------------------------------------------

fn around(a: f32, r: f32, y: f32) -> Vec3 {
    Vec3::new(a.sin() * r, y, a.cos() * r)
}

/// A round log from `a` to `b`.
fn pole(bp: &mut Blueprint, a: Vec3, b: Vec3, r: f32, color: u32, solid: bool) {
    let d = b - a;
    bp.add(Shape::Prism { sides: 6, radius: r, half_h: d.length() / 2.0 }, (a + b) / 2.0, Quat::from_rotation_arc(Vec3::Y, d.normalize()), color, solid, PartKind::Exterior);
}

/// An upright log `h` tall from `foot`, sunk a little into the ground, with a sharpened point.
fn stake(bp: &mut Blueprint, foot: Vec3, h: f32, r: f32, color: u32) {
    bp.add(Shape::Prism { sides: 6, radius: r, half_h: (h + 0.4) / 2.0 }, foot + Vec3::Y * (h - 0.4) / 2.0, Quat::IDENTITY, color, false, PartKind::Exterior);
    bp.add(Shape::Cone { sides: 6, radius: r, height: r * 3.2 }, foot + Vec3::Y * h, Quat::IDENTITY, color, false, PartKind::Exterior);
}

/// A row of stakes from `a` to `b` (on the same floor), with a box to stop anyone falling through.
fn stake_row(bp: &mut Blueprint, a: Vec3, b: Vec3, h: f32, rng: &mut Rng) {
    let len = a.distance(b);
    let n = (len / 0.42).round().max(1.0) as usize;
    for k in 0..=n {
        let p = a.lerp(b, k as f32 / n as f32);
        stake(bp, p, h + rng.range(-0.15, 0.15), rng.range(0.13, 0.17), if rng.chance(0.4) { LOG_DARK } else { LOG });
    }
    let d = b - a;
    bp.add(Shape::Box(Vec3::new(0.15, h / 2.0, len / 2.0)), (a + b) / 2.0 + Vec3::Y * h / 2.0, Quat::from_rotation_y(d.x.atan2(d.z)), LOG, true, PartKind::Collider);
}

/// A straight stair of log treads rising along -z from the ground to `height`, its top edge at `top`.
fn stair(bp: &mut Blueprint, top: Vec3, height: f32) {
    let n = (height / 0.29).ceil() as usize;
    let rise = height / n as f32;
    let run = 0.32;
    for i in 0..n {
        let y = (i + 1) as f32 * rise;
        let z = top.z - (n - i) as f32 * run + run / 2.0;
        bp.add(Shape::Box(Vec3::new(0.6, 0.07, run / 2.0 + 0.03)), Vec3::new(top.x, y - 0.07, z), Quat::IDENTITY, LOG, true, PartKind::Exterior);
    }
    for s in [-1.0f32, 1.0] {
        let x = top.x + s * 0.64;
        pole(bp, Vec3::new(x, -0.2, top.z - n as f32 * run - 0.2), Vec3::new(x, height, top.z), 0.1, LOG_DARK, false);
    }
}

/// Four corner posts up to `roof_y`, a floor at `floor_y`, cross braces and a pyramid roof of hides.
fn tower_frame(bp: &mut Blueprint, c: Vec3, half: f32, floor_y: f32, roof_y: f32) {
    let e = PartKind::Exterior;
    for (x, z) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let p = c + Vec3::new(x * (half - 0.1), 0.0, z * (half - 0.1));
        pole(bp, p - Vec3::Y * 0.8, p + Vec3::Y * (roof_y + 0.2), 0.26, LOG_DARK, true);
    }
    bp.cube(c + Vec3::new(-half, floor_y - 0.22, -half), c + Vec3::new(half, floor_y, half), LOG, true, e);
    for k in 0..4 {
        let a = k as f32 * std::f32::consts::FRAC_PI_2;
        let (p, q) = (c + around(a, half - 0.1, 0.0) + around(a + std::f32::consts::FRAC_PI_2, half - 0.1, 0.0), c + around(a, half - 0.1, 0.0) - around(a + std::f32::consts::FRAC_PI_2, half - 0.1, 0.0));
        // Braces: an X under the floor on each side, and a beam round the top.
        pole(bp, p + Vec3::Y * 0.4, q + Vec3::Y * (floor_y - 0.3), 0.09, LOG_DARK, false);
        pole(bp, q + Vec3::Y * 0.4, p + Vec3::Y * (floor_y - 0.3), 0.09, LOG_DARK, false);
        pole(bp, p + Vec3::Y * roof_y, q + Vec3::Y * roof_y, 0.12, LOG_DARK, false);
    }
    bp.add(Shape::Cone { sides: 4, radius: half * 1.55, height: 2.2 }, c + Vec3::Y * (roof_y + 0.1), Quat::from_rotation_y(std::f32::consts::FRAC_PI_4), HIDE, false, PartKind::Roof);
    pole(bp, c + Vec3::Y * (roof_y + 1.6), c + Vec3::Y * (roof_y + 3.4), 0.07, LOG_DARK, false);
}

fn piece(kind: CampKind, seed: u64) -> Blueprint {
    let mut rng = Rng::new(seed);
    let mut bp = Blueprint::default();
    match kind {
        CampKind::Gate => gate(&mut bp, &mut rng),
        CampKind::Tower => {
            // The wall runs through the tower's outer half, at z = 1.2.
            tower_frame(&mut bp, Vec3::ZERO, 2.2, WALKWAY, WALKWAY + 2.6);
            stair(&mut bp, Vec3::new(1.2, 0.0, -2.2), WALKWAY);
            bp.prop(Vec3::new(-1.8, WALKWAY, -1.8), Vec3::new(0.15, 0.9, 0.15), 0.0, PropShape::SkullPike { height: 1.6 }, false);
        }
        CampKind::Hall => hall(&mut bp, &mut rng),
        CampKind::Hut => hut(&mut bp, &mut rng),
        CampKind::Tent => tent(&mut bp, &mut rng),
        CampKind::Pit => pit(&mut bp, &mut rng),
        CampKind::Forge => forge(&mut bp, &mut rng),
        CampKind::Pen => pen(&mut bp, &mut rng),
        CampKind::WarFire => {
            bp.prop(Vec3::ZERO, Vec3::new(1.5, 0.8, 1.5), rng.range(0.0, 6.0), PropShape::Bonfire, true);
            bp.light(Vec3::Y * 2.2, FIRE, 18.0, false, true);
            // Log benches in a ring, a roast on a spit.
            for k in 0..7 {
                let a = (k as f32 + 0.5) / 7.0 * std::f32::consts::TAU;
                if k == 0 {
                    continue;
                }
                let p = around(a, 5.0, 0.0);
                bp.add(Shape::Prism { sides: 6, radius: 0.28, half_h: 1.1 }, p + Vec3::Y * 0.26, Quat::from_rotation_y(a) * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), LOG, true, PartKind::Exterior);
            }
            bp.prop(around(0.45, 3.1, 0.0), Vec3::new(1.0, 0.7, 0.4), 0.45 + std::f32::consts::FRAC_PI_2, PropShape::RoastSpit, true);
            bp.light(around(0.45, 3.1, 0.8), FIRE, 6.0, false, true);
        }
        CampKind::Totem => bp.prop(Vec3::ZERO, Vec3::new(0.45, 3.0, 0.45), 0.0, PropShape::OrcTotem, true),
        CampKind::Pike => bp.prop(Vec3::ZERO, Vec3::new(0.12, 1.2, 0.12), rng.range(-0.4, 0.4), PropShape::SkullPike { height: 2.3 }, true),
        CampKind::Banner => bp.prop(Vec3::ZERO, Vec3::new(0.15, 3.0, 0.15), 0.0, PropShape::WarBanner { color: WAR_RED }, true),
        CampKind::Rack => bp.prop(Vec3::ZERO, Vec3::new(1.4, 1.1, 0.4), 0.0, PropShape::HideRack, true),
        CampKind::Cage => bp.prop(Vec3::ZERO, Vec3::new(0.9, 1.1, 0.9), 0.0, PropShape::Cage, true),
        CampKind::Spikes => bp.prop(Vec3::ZERO, Vec3::new(1.8, 0.7, 0.6), 0.0, PropShape::SpikeBarricade, true),
        CampKind::Drum => bp.prop(Vec3::ZERO, Vec3::new(0.7, 0.8, 0.7), 0.0, PropShape::WarDrum, true),
        CampKind::Bones => bp.prop(Vec3::ZERO, Vec3::new(1.0, 0.3, 1.0), rng.range(0.0, 6.0), PropShape::BonePile, false),
    }
    bp
}

/// A gatehouse: two towers either side of the opening, a lintel hung with skulls, the gates swung in, great tusks
/// arching over the way and fire baskets. Local +z is out of the camp, the palisade runs along x.
fn gate(bp: &mut Blueprint, rng: &mut Rng) {
    for s in [-1.0f32, 1.0] {
        let c = Vec3::new(s * 5.2, 0.0, 0.0);
        tower_frame(bp, c, 2.2, GATE_FLOOR, GATE_FLOOR + 2.7);
        stake_row(bp, c + Vec3::new(-2.1, GATE_FLOOR, 2.1), c + Vec3::new(2.1, GATE_FLOOR, 2.1), 1.2, rng);
        stake_row(bp, c + Vec3::new(s * 2.1, GATE_FLOOR, -2.1), c + Vec3::new(s * 2.1, GATE_FLOOR, 2.1), 1.2, rng);
        stair(bp, Vec3::new(s * 6.4, 0.0, -2.2), GATE_FLOOR);
        bp.prop(c + Vec3::new(-s * 1.7, GATE_FLOOR, 1.7), Vec3::new(0.15, 3.0, 0.15), 0.0, PropShape::WarBanner { color: WAR_RED }, false);
        bp.prop(Vec3::new(s * 4.2, 0.0, 3.2), Vec3::new(0.45, 0.9, 0.45), 0.0, PropShape::FireBasket, true);
        bp.light(Vec3::new(s * 4.2, 2.1, 3.2), FIRE, 12.0, false, true);
        // The gate leaf, swung in against the side of the opening.
        let x = s * 2.75;
        for k in 0..8 {
            let z = -0.4 - k as f32 * 0.42;
            stake(bp, Vec3::new(x, 0.0, z), 4.3 + if k % 2 == 0 { 0.15 } else { 0.0 }, 0.2, LOG);
        }
        for y in [0.9f32, 3.4] {
            bp.add(Shape::Box(Vec3::new(0.1, 0.12, 1.7)), Vec3::new(x - s * 0.24, y, -1.85), Quat::IDENTITY, LOG_DARK, false, PartKind::Exterior);
        }
        bp.add(Shape::Box(Vec3::new(0.22, 2.2, 1.7)), Vec3::new(x, 2.2, -1.85), Quat::IDENTITY, LOG, true, PartKind::Collider);
    }
    // The lintel over the opening, stakes and skulls on it.
    pole(bp, Vec3::new(-3.4, 5.4, 0.0), Vec3::new(3.4, 5.4, 0.0), 0.36, LOG_DARK, false);
    pole(bp, Vec3::new(-3.2, 5.0, 0.35), Vec3::new(3.2, 5.0, 0.35), 0.22, LOG, false);
    for k in 0..5 {
        let x = -2.4 + k as f32 * 1.2;
        bp.prop(Vec3::new(x, 5.7, 0.0), Vec3::new(0.12, 0.6, 0.12), 0.0, PropShape::SkullPike { height: 1.1 }, false);
    }
    bp.add(Shape::Box(Vec3::new(0.12, 0.6, 0.02)), Vec3::new(0.0, 4.6, 0.6), Quat::IDENTITY, WAR_RED, false, PartKind::Exterior);
    bp.prop(Vec3::new(0.0, 0.0, 2.2), Vec3::new(3.9, 4.0, 0.6), 0.0, PropShape::TuskArch { span: 7.8 }, false);
}

/// The warchief's long hall: walls of upright logs, a steep hide roof on rows of posts, crossed timbers at the
/// gable ends, tusks at the door. Inside: a long fire pit, tables and benches, the bone throne on a dais at the
/// back, banners, weapon racks and kegs. The door is at +z.
fn hall(bp: &mut Blueprint, rng: &mut Rng) {
    let s = PartKind::Structure;
    let (hw, hl, wall) = (6.0f32, 10.0f32, 3.8f32);
    bp.half = glam::Vec2::new(hw, hl);
    bp.cube(Vec3::new(-hw - 0.3, -1.2, -hl - 0.3), Vec3::new(hw + 0.3, 0.25, hl + 0.3), EARTH, true, s);
    // Walls: upright logs, a gap for the door.
    let mut wall_logs = |a: Vec3, b: Vec3, skip: &dyn Fn(Vec3) -> bool| {
        let n = (a.distance(b) / 0.44).round() as usize;
        for k in 0..=n {
            let p = a.lerp(b, k as f32 / n as f32);
            if skip(p) {
                continue;
            }
            let h = wall + 0.6 + rng.range(-0.1, 0.1);
            bp.add(Shape::Prism { sides: 6, radius: 0.23, half_h: h / 2.0 }, p + Vec3::Y * (h / 2.0 - 0.4), Quat::IDENTITY, if rng.chance(0.35) { LOG_DARK } else { LOG }, false, s);
        }
    };
    let door = |p: Vec3| p.x.abs() < 1.7;
    wall_logs(Vec3::new(-hw, 0.0, -hl), Vec3::new(hw, 0.0, -hl), &|_| false);
    wall_logs(Vec3::new(-hw, 0.0, hl), Vec3::new(hw, 0.0, hl), &door);
    wall_logs(Vec3::new(-hw, 0.0, -hl), Vec3::new(-hw, 0.0, hl), &|_| false);
    wall_logs(Vec3::new(hw, 0.0, -hl), Vec3::new(hw, 0.0, hl), &|_| false);
    let y = wall / 2.0 + 0.2;
    bp.add(Shape::Box(Vec3::new(hw, wall / 2.0, 0.24)), Vec3::new(0.0, y, -hl), Quat::IDENTITY, LOG, true, s);
    for x in [-1.0f32, 1.0] {
        bp.add(Shape::Box(Vec3::new(0.24, wall / 2.0, hl)), Vec3::new(x * hw, y, 0.0), Quat::IDENTITY, LOG, true, s);
        bp.add(Shape::Box(Vec3::new((hw - 1.7) / 2.0, wall / 2.0, 0.24)), Vec3::new(x * (hw + 1.7) / 2.0, y, hl), Quat::IDENTITY, LOG, true, s);
        // Door posts.
        pole(bp, Vec3::new(x * 1.85, -0.3, hl + 0.1), Vec3::new(x * 1.85, wall + 0.5, hl + 0.1), 0.32, LOG_DARK, true);
    }
    pole(bp, Vec3::new(-2.4, 3.4, hl + 0.2), Vec3::new(2.4, 3.4, hl + 0.2), 0.3, LOG_DARK, false);
    bp.cube(Vec3::new(-1.7, 3.1, hl - 0.2), Vec3::new(1.7, wall + 0.25, hl + 0.2), LOG, false, s);
    for x in [-1.0f32, 0.0, 1.0] {
        bp.prop(Vec3::new(x * 1.1, 3.55, hl + 0.35), Vec3::new(0.12, 0.45, 0.12), 0.0, PropShape::SkullPike { height: 0.8 }, false);
    }
    // Roof: a steep gable of hides, a ridge log, ribs down the slopes, crossed timbers at both ends.
    let (rw, rise, top) = (hw + 1.6, 5.4f32, wall + 0.25);
    // Two slopes as solid panels, so the roof is there from inside too, and closed gable ends over the walls.
    let slope = rise.atan2(rw);
    let len = (rw * rw + rise * rise).sqrt();
    for x in [-1.0f32, 1.0] {
        let normal = Vec3::new(x * rise, rw, 0.0) / len;
        let c = Vec3::new(x * rw / 2.0, top + rise / 2.0, 0.0) - normal * 0.12;
        bp.add(Shape::Box(Vec3::new(len / 2.0 + 0.1, 0.12, hl + 1.2)), c, Quat::from_rotation_z(-x * slope), HIDE_DARK, false, PartKind::Roof);
    }
    for z in [-1.0f32, 1.0] {
        bp.add(Shape::Gable { half_w: rw - 0.3, height: rise - 0.2, half_t: 0.12 }, Vec3::new(0.0, top, z * hl), Quat::IDENTITY, HIDE_DARK, false, PartKind::Roof);
    }
    pole(bp, Vec3::new(0.0, top + rise + 0.1, -hl - 1.4), Vec3::new(0.0, top + rise + 0.1, hl + 1.4), 0.22, LOG_DARK, false);
    let mut z = -hl;
    while z <= hl + 0.1 {
        for x in [-1.0f32, 1.0] {
            pole(bp, Vec3::new(x * (rw + 0.1), top - 0.05, z), Vec3::new(0.0, top + rise + 0.12, z), 0.11, LOG_DARK, false);
        }
        z += 2.5;
    }
    for zs in [-1.0f32, 1.0] {
        let z = zs * (hl + 1.25);
        for x in [-1.0f32, 1.0] {
            pole(bp, Vec3::new(x * 2.6, top + rise - 2.0, z), Vec3::new(-x * 1.4, top + rise + 2.2, z), 0.17, LOG_DARK, false);
        }
    }
    bp.prop(Vec3::new(0.0, 0.0, hl + 2.2), Vec3::new(2.8, 3.0, 0.5), 0.0, PropShape::TuskArch { span: 5.6 }, false);
    for x in [-1.0f32, 1.0] {
        bp.prop(Vec3::new(x * 3.4, 0.0, hl + 1.6), Vec3::new(0.45, 0.9, 0.45), 0.0, PropShape::FireBasket, true);
        bp.light(Vec3::new(x * 3.4, 2.1, hl + 1.6), FIRE, 10.0, false, true);
    }

    // Posts down the hall, beams across.
    let floor = 0.25;
    for z in [-6.0f32, -2.0, 2.0, 6.0] {
        for x in [-1.0f32, 1.0] {
            bp.add(Shape::Prism { sides: 8, radius: 0.28, half_h: (top - floor) / 2.0 }, Vec3::new(x * 3.0, (top + floor) / 2.0, z), Quat::IDENTITY, LOG_DARK, true, s);
            bp.prop(Vec3::new(x * 2.7, 2.0, z), Vec3::new(0.12, 0.35, 0.12), x * std::f32::consts::FRAC_PI_2, PropShape::SkullPike { height: 0.55 }, false);
        }
        bp.add(Shape::Box(Vec3::new(hw, 0.16, 0.16)), Vec3::new(0.0, top - 0.2, z), Quat::IDENTITY, LOG_DARK, false, s);
    }
    // The fire pit, tables and benches either side.
    bp.prop(Vec3::new(0.0, floor, 0.0), Vec3::new(0.9, 0.3, 4.2), 0.0, PropShape::FirePit { length: 8.0 }, true);
    for z in [-2.5f32, 2.5] {
        bp.light(Vec3::new(0.0, floor + 1.5, z), FIRE, 10.0, true, true);
    }
    for x in [-1.0f32, 1.0] {
        blueprint::table(bp, Vec3::new(x * 4.6, floor, 0.0), 0.45, 3.6);
        for bx in [x * 3.75, x * 5.45] {
            bp.add(Shape::Prism { sides: 6, radius: 0.2, half_h: 3.4 }, Vec3::new(bx, floor + 0.22, 0.0), Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), LOG, true, s);
        }
        blueprint::keg(bp, Vec3::new(x * 5.2, floor, 8.7), std::f32::consts::PI);
        bp.prop(Vec3::new(x * 5.6, floor, -6.0), Vec3::new(1.0, 0.95, 0.3), -x * std::f32::consts::FRAC_PI_2, PropShape::WeaponRack, true);
        bp.prop(Vec3::new(x * 2.0, floor + 0.35, -8.6), Vec3::new(0.45, 0.9, 0.45), 0.0, PropShape::FireBasket, true);
        bp.light(Vec3::new(x * 2.0, floor + 2.4, -8.4), FIRE, 7.0, true, true);
    }
    // The throne on a dais, a banner behind it, furs before it.
    bp.cube(Vec3::new(-2.6, floor, -hl + 0.25), Vec3::new(2.6, floor + 0.35, -hl + 3.0), LOG, true, s);
    bp.prop(Vec3::new(0.0, floor + 0.35, -hl + 1.4), Vec3::new(0.9, 1.4, 0.7), 0.0, PropShape::BoneThrone, true);
    bp.cube(Vec3::new(-1.3, 1.4, -hl + 0.26), Vec3::new(1.3, 3.6, -hl + 0.3), WAR_RED, false, s);
    bp.cube(Vec3::new(-0.35, 2.0, -hl + 0.3), Vec3::new(0.35, 2.9, -hl + 0.33), 0x2a2420, false, s);
    blueprint::rug(bp, Vec3::new(0.0, floor, -hl + 4.6), 1.4, 1.1, 0x6a4a30);
}

/// A round hut: walls of hides on a lattice, a cone roof with its poles crossing out of the top, a hide over the
/// doorway (at +z) pinned back. Furs to sleep on, a small fire ring, sacks and a pot inside.
fn hut(bp: &mut Blueprint, rng: &mut Rng) {
    let e = PartKind::Exterior;
    let r = rng.range(2.8, 3.5);
    let h = 2.0f32;
    let segs = 12;
    let half_t = r * (std::f32::consts::PI / segs as f32).tan() * 1.04;
    let hide = if rng.chance(0.5) { HIDE } else { HIDE_DARK };
    // Lit as indoors inside the lining, not out to the walls.
    bp.half = glam::Vec2::splat(r + 0.05);
    for k in 0..segs {
        let a = (k as f32 + 0.5) / segs as f32 * std::f32::consts::TAU;
        let c = around(a, r, 0.0);
        if k == 0 || k == segs - 1 {
            // The doorway.
            continue;
        }
        bp.rotated(c + Vec3::Y * h / 2.0, Vec3::new(half_t, h / 2.0, 0.08), a, hide, true, e);
        bp.rotated(around(a, r - 0.12, h / 2.0), Vec3::new(half_t * 0.97, h / 2.0, 0.02), a, hide, false, PartKind::Structure);
        let post = k as f32 / segs as f32 * std::f32::consts::TAU;
        pole(bp, around(post, r + 0.08, -0.2), around(post, r + 0.08, h + 0.1), 0.06, LOG_DARK, false);
    }
    for s in [-1.0f32, 1.0] {
        let a = s * std::f32::consts::TAU / segs as f32;
        pole(bp, around(a, r, -0.2), around(a, r, h + 0.1), 0.1, LOG_DARK, true);
        // The door hide, rolled and tied up beside the doorway.
        bp.rotated(around(a * 1.6, r + 0.15, h * 0.6), Vec3::new(0.22, h * 0.38, 0.12), a * 1.6, HIDE_DARK, false, e);
    }
    bp.add(Shape::Cone { sides: segs as u8, radius: r + 0.45, height: r * 0.95 }, Vec3::Y * (h - 0.1), Quat::from_rotation_y(std::f32::consts::PI / segs as f32), hide, false, PartKind::Roof);
    let apex = Vec3::Y * (h - 0.1 + r * 0.95);
    for k in 0..5 {
        let a = k as f32 / 5.0 * std::f32::consts::TAU + 0.3;
        pole(bp, around(a, r * 0.55, apex.y - r * 0.5), apex + around(a + std::f32::consts::PI, 0.45, 0.9), 0.05, LOG_DARK, false);
    }
    // A band of red paint and a skull over the door.
    bp.prop(around(0.0, r + 0.2, h + 0.15), Vec3::new(0.12, 0.35, 0.12), 0.0, PropShape::SkullPike { height: 0.55 }, false);
    // Inside.
    bp.add(Shape::Prism { sides: segs as u8, radius: r - 0.05, half_h: 0.05 }, Vec3::Y * 0.03, Quat::from_rotation_y(std::f32::consts::PI / segs as f32), EARTH, false, PartKind::Structure);
    blueprint::rug(bp, Vec3::new(0.0, 0.08, 1.3), 0.9, 0.6, HIDE);
    let back = std::f32::consts::PI;
    bp.prop(around(back + 0.7, r - 1.0, 0.0), Vec3::new(0.55, 0.2, 1.0), back + 0.7 + std::f32::consts::FRAC_PI_2, PropShape::FurBed, true);
    if rng.chance(0.6) {
        bp.prop(around(back - 0.9, r - 1.0, 0.0), Vec3::new(0.55, 0.2, 1.0), back - 0.9 + std::f32::consts::FRAC_PI_2, PropShape::FurBed, true);
    }
    for k in 0..7 {
        let a = k as f32 / 7.0 * std::f32::consts::TAU;
        bp.prop(around(a, 0.55, 0.0), Vec3::new(0.16, 0.12, 0.16), a, PropShape::Rock { size: 0.22 }, false);
    }
    for k in 0..6 {
        let p = Vec3::new(rng.range(-0.22, 0.22), 0.1, rng.range(-0.22, 0.22));
        let size = rng.range(0.04, 0.08);
        bp.add(Shape::Box(Vec3::new(size, size * 0.6, size * 1.4)), p, Quat::from_rotation_y(rng.range(0.0, 3.0)), if k % 2 == 0 { 0xd0581a } else { 0x8a2a08 }, false, PartKind::Glow);
    }
    bp.light(Vec3::Y * 0.8, FIRE, 6.0, true, true);
    blueprint::sack(bp, around(1.9, r - 0.6, 0.0));
    if rng.chance(0.5) {
        blueprint::crate_box(bp, around(-1.9, r - 0.65, 0.0), rng.range(0.0, 1.0));
    }
}

/// A long, low tent of hides on a ridge pole, the front open on poles. Local +z is the front.
fn tent(bp: &mut Blueprint, rng: &mut Rng) {
    let e = PartKind::Exterior;
    let hide = if rng.chance(0.5) { HIDE } else { HIDE_DARK };
    let (hw, hl, h) = (1.7f32, 2.2f32, 2.0f32);
    bp.add(Shape::Gable { half_w: hw, height: h, half_t: hl }, Vec3::ZERO, Quat::IDENTITY, hide, false, PartKind::Roof);
    bp.cube(Vec3::new(-1.1, 0.0, -hl + 0.1), Vec3::new(1.1, 0.9, hl - 0.1), hide, true, e);
    // The dark opening at the front.
    bp.add(Shape::Gable { half_w: hw * 0.55, height: h * 0.6, half_t: 0.02 }, Vec3::new(0.0, 0.0, hl + 0.01), Quat::IDENTITY, 0x1e1a16, false, e);
    for z in [-1.0f32, 1.0] {
        let zz = z * (hl + 0.25);
        pole(bp, Vec3::new(-0.8, 0.0, zz), Vec3::new(0.35, h + 0.6, zz), 0.06, LOG_DARK, false);
        pole(bp, Vec3::new(0.8, 0.0, zz), Vec3::new(-0.35, h + 0.6, zz), 0.06, LOG_DARK, false);
    }
    pole(bp, Vec3::new(0.0, h + 0.02, -hl - 0.4), Vec3::new(0.0, h + 0.02, hl + 0.4), 0.06, LOG_DARK, false);
    bp.prop(Vec3::new(1.2, 0.0, hl + 1.0), Vec3::new(0.25, 0.3, 0.25), 0.0, PropShape::Sack, true);
}

/// The fighting pit: a ring of stakes around a sand floor stained dark, two ways in, weapon racks, log seats
/// outside for the crowd. Local +z faces the camp's middle.
fn pit(bp: &mut Blueprint, rng: &mut Rng) {
    let e = PartKind::Exterior;
    let r = 7.5f32;
    bp.add(Shape::Prism { sides: 24, radius: r, half_h: 0.05 }, Vec3::Y * 0.04, Quat::IDENTITY, SAND, false, e);
    for _ in 0..6 {
        let p = Vec3::new(rng.range(-4.0, 4.0), 0.1, rng.range(-4.0, 4.0));
        bp.add(Shape::Prism { sides: 7, radius: rng.range(0.3, 0.8), half_h: 0.005 }, p, Quat::IDENTITY, 0x4a1e16, false, e);
    }
    // Two ways in, facing the middle and away from it.
    let way_in = |a: f32| {
        let d = a.rem_euclid(std::f32::consts::TAU);
        d.min(std::f32::consts::TAU - d) < 0.2 || (d - std::f32::consts::PI).abs() < 0.2
    };
    let n = 96;
    for k in 0..n {
        let a = k as f32 / n as f32 * std::f32::consts::TAU;
        if !way_in(a) {
            stake(bp, around(a, r, 0.0), 1.5 + rng.range(-0.1, 0.15), 0.17, if rng.chance(0.4) { LOG_DARK } else { LOG });
        }
    }
    let arcs = 24;
    for k in 0..arcs {
        let (a0, a1) = (k as f32 / arcs as f32 * std::f32::consts::TAU, (k + 1) as f32 / arcs as f32 * std::f32::consts::TAU);
        if way_in(a0) || way_in(a1) || way_in((a0 + a1) / 2.0) {
            continue;
        }
        let (p, q) = (around(a0, r, 0.0), around(a1, r, 0.0));
        let d = q - p;
        bp.add(Shape::Box(Vec3::new(0.15, 0.8, d.length() / 2.0 + 0.05)), (p + q) / 2.0 + Vec3::Y * 0.8, Quat::from_rotation_y(d.x.atan2(d.z)), LOG, true, PartKind::Collider);
    }
    for k in 0..8 {
        let a = (k as f32 + 0.5) / 8.0 * std::f32::consts::TAU;
        bp.prop(around(a, r + 0.3, 0.0), Vec3::new(0.12, 1.4, 0.12), a, PropShape::SkullPike { height: 2.8 }, false);
    }
    for a in [std::f32::consts::FRAC_PI_2, -std::f32::consts::FRAC_PI_2] {
        bp.prop(around(a, r - 0.6, 0.0), Vec3::new(1.0, 0.95, 0.3), a + std::f32::consts::PI, PropShape::WeaponRack, true);
    }
    // Seats for the crowd: logs on two sides.
    for a in [0.75f32, 2.35, -0.75, -2.35] {
        bp.add(Shape::Prism { sides: 6, radius: 0.28, half_h: 1.6 }, around(a, r + 1.6, 0.26), Quat::from_rotation_y(a) * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), LOG, true, e);
    }
}

/// An open forge under a lean-to of hides: a squat stone furnace glowing at the mouth, an anvil, a quench trough,
/// a grindstone, a rack of crude axes, a pile of ore. Local +z faces the camp's middle.
fn forge(bp: &mut Blueprint, rng: &mut Rng) {
    let e = PartKind::Exterior;
    let (hw, hd) = (3.4f32, 2.4f32);
    for (x, z, h) in [(-hw, -hd, 3.4f32), (hw, -hd, 3.4), (-hw, hd, 2.5), (hw, hd, 2.5)] {
        pole(bp, Vec3::new(x, -0.3, z), Vec3::new(x, h, z), 0.18, LOG_DARK, true);
    }
    let slope = (0.9f32).atan2(hd * 2.0);
    bp.add(Shape::Box(Vec3::new(hw + 0.5, 0.08, hd + 0.6)), Vec3::new(0.0, 3.05, 0.0), Quat::from_rotation_x(slope), HIDE_DARK, false, PartKind::Roof);
    // The furnace, against the back.
    let f = Vec3::new(-1.4, 0.0, -1.3);
    bp.add(Shape::Prism { sides: 8, radius: 1.0, half_h: 0.9 }, f + Vec3::Y * 0.9, Quat::IDENTITY, blueprint::STONE, true, e);
    bp.add(Shape::Prism { sides: 8, radius: 0.55, half_h: 0.9 }, f + Vec3::Y * 2.6, Quat::IDENTITY, blueprint::STONE, false, e);
    // The mouth: a dark opening with coals glowing at the bottom.
    bp.cube(f + Vec3::new(-0.38, 0.35, 0.8), f + Vec3::new(0.38, 1.0, 0.97), 0x1a1612, false, e);
    bp.glow(f + Vec3::new(0.0, 0.42, 0.99), Vec3::new(0.3, 0.07, 0.02), 0xc8480c);
    bp.glow(f + Vec3::new(0.0, 1.82, 0.0), Vec3::new(0.32, 0.03, 0.32), 0xa83a0a);
    bp.light(f + Vec3::new(0.0, 1.2, 1.4), FIRE, 9.0, false, true);
    bp.prop(Vec3::new(0.6, 0.0, 0.2), Vec3::new(0.45, 0.4, 0.3), 0.3, PropShape::Anvil, true);
    bp.cube(Vec3::new(1.6, 0.0, -1.9), Vec3::new(2.9, 0.6, -1.2), LOG_DARK, true, e);
    bp.cube(Vec3::new(1.7, 0.55, -1.8), Vec3::new(2.8, 0.58, -1.3), 0x2a3a40, false, e);
    bp.prop(Vec3::new(2.6, 0.0, 1.0), Vec3::new(0.5, 0.5, 0.5), rng.range(0.0, 1.0), PropShape::Grindstone, true);
    bp.prop(Vec3::new(-2.8, 0.0, 0.8), Vec3::new(0.3, 0.95, 1.0), std::f32::consts::FRAC_PI_2, PropShape::WeaponRack, true);
    bp.prop(Vec3::new(-0.2, 0.0, -1.9), Vec3::new(0.6, 0.4, 0.5), 0.0, PropShape::OrePile, false);
}

/// A pen of logs for war beasts: a rail fence with a gate at +z, a trough, a gnawed bone pile and a chain post.
fn pen(bp: &mut Blueprint, rng: &mut Rng) {
    let (hw, hd) = (5.0f32, 3.6f32);
    let corners = [Vec3::new(-hw, 0.0, -hd), Vec3::new(hw, 0.0, -hd), Vec3::new(hw, 0.0, hd), Vec3::new(-hw, 0.0, hd)];
    for k in 0..4 {
        let (a, b) = (corners[k], corners[(k + 1) % 4]);
        let len = a.distance(b);
        let n = (len / 2.0).ceil() as usize;
        for i in 0..n {
            let (p, q) = (a.lerp(b, i as f32 / n as f32), a.lerp(b, (i + 1) as f32 / n as f32));
            // The gate gap, in the middle of the front.
            if k == 2 && (p.x + q.x).abs() / 2.0 < 1.2 {
                continue;
            }
            pole(bp, p - Vec3::Y * 0.4, p + Vec3::Y * 1.7, 0.12, LOG_DARK, false);
            for y in [0.6f32, 1.3] {
                pole(bp, p + Vec3::Y * y, q + Vec3::Y * y + (q - p).normalize() * 0.1, 0.07, LOG, false);
            }
            let d = q - p;
            bp.add(Shape::Box(Vec3::new(0.1, 0.8, d.length() / 2.0)), (p + q) / 2.0 + Vec3::Y * 0.8, Quat::from_rotation_y(d.x.atan2(d.z)), LOG, true, PartKind::Collider);
        }
    }
    bp.cube(Vec3::new(-4.4, 0.0, -3.2), Vec3::new(-2.6, 0.4, -2.6), LOG_DARK, true, PartKind::Exterior);
    bp.prop(Vec3::new(2.5, 0.0, -1.5), Vec3::new(1.0, 0.3, 1.0), rng.range(0.0, 6.0), PropShape::BonePile, false);
    bp.prop(Vec3::new(-1.0, 0.0, 1.2), Vec3::new(1.0, 0.3, 1.0), rng.range(0.0, 6.0), PropShape::BonePile, false);
    pole(bp, Vec3::new(0.0, -0.3, -0.6), Vec3::new(0.0, 1.6, -0.6), 0.14, LOG_DARK, true);
    bp.add(Shape::Box(Vec3::new(0.02, 0.02, 0.8)), Vec3::new(0.0, 0.8, 0.1), Quat::from_rotation_x(-0.9), blueprint::IRON, false, PartKind::Exterior);
}

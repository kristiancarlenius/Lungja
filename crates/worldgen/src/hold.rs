//! Dwarven strongholds: the capital of each dwarven faction, carved into a mountainside.
//!
//! Outside, a terrace with two giant statues and braziers before a carved façade with a great rune-framed gate.
//! Inside, a pillared gate hall with a market and an armoury, a grand stair down into the mountain and a great
//! hall with lava channels and a throne. Off the great hall: a forge hall with a lava fall, a mead hall, living
//! quarters and a mine with crystals and a lava chasm.
//!
//! The local frame has its origin on the gate's threshold, +z out of the mountain. The gate hall sits in a block
//! where the terrain surface is cut away (`in_hole`); everything deeper lies under the mountain. Terrain collision
//! is switched off inside `volumes`.

use glam::{DVec2, DVec3, Quat, Vec2, Vec3};

use crate::blueprint::{
    self, BANNER_BLUE, BANNER_RED, Blueprint, DARK_WOOD, DWARF_DARK, DWARF_FLOOR, DWARF_STONE, GOLD, IRON, LAVA, MINE_ROCK, PartKind, PropShape, STONE,
    Shape,
};
use crate::map::{NO_WATER, WorldMap};
use crate::noise::smoothstep;
use crate::rng::Rng;

/// How far below the gate the great hall's floor lies.
pub const DEPTH: f32 = 12.0;
/// Where the terrain surface is cut away for the gate block (local x and z ranges).
const HOLE: (Vec2, Vec2) = (Vec2::new(-21.0, -42.0), Vec2::new(21.0, 0.0));
/// The terrace in front of the gate.
const TERRACE: (Vec2, Vec2) = (Vec2::new(-23.0, 0.0), Vec2::new(23.0, 22.0));
const RUNE: u32 = 0x56d8ff;
const FLAME: [f32; 3] = [1.35, 0.82, 0.4];
const LAVA_LIGHT: [f32; 3] = [1.0, 0.42, 0.12];

#[derive(Debug, Clone)]
pub struct Stronghold {
    pub name: String,
    /// The society site (the faction's capital) this is the layout of.
    pub site: usize,
    /// The gate's threshold.
    pub origin: DVec3,
    pub yaw: f32,
    pub seed: u64,
}

/// Each space inside, as (min, max) in the local frame, walls included. Terrain collision is off inside these, and
/// the mountain must stand at least `cover` above the top of each (except the gate block, which is in the hole).
fn spaces() -> [(Vec3, Vec3, f32); 7] {
    [
        (Vec3::new(-21.5, -4.0, -42.0), Vec3::new(21.5, 26.0, 0.0), f32::NAN),
        (Vec3::new(-6.0, -14.0, -57.0), Vec3::new(6.0, 10.0, -35.0), 1.5),
        (Vec3::new(-18.0, -14.0, -132.0), Vec3::new(18.0, 9.0, -54.0), 1.5),
        (Vec3::new(15.0, -14.0, -83.0), Vec3::new(49.0, 0.5, -53.0), 1.5),
        (Vec3::new(15.0, -26.0, -111.0), Vec3::new(65.0, -2.5, -89.0), 1.5),
        (Vec3::new(-47.0, -14.0, -83.0), Vec3::new(-15.0, -1.5, -53.0), 1.5),
        (Vec3::new(-49.0, -14.0, -112.0), Vec3::new(-15.0, -5.5, -88.0), 1.5),
    ]
}

impl Stronghold {
    pub fn rot(&self) -> Quat {
        Quat::from_rotation_y(self.yaw)
    }

    pub fn to_world(&self, local: Vec3) -> DVec3 {
        self.origin + (self.rot() * local).as_dvec3()
    }

    pub fn to_local(&self, p: DVec3) -> Vec3 {
        self.rot().inverse() * (p - self.origin).as_vec3()
    }

    fn local_xz(&self, x: f64, z: f64) -> Vec2 {
        let l = self.to_local(DVec3::new(x, self.origin.y, z));
        Vec2::new(l.x, l.z)
    }

    /// True where the gate block replaces the terrain surface.
    pub fn in_hole(&self, x: f64, z: f64) -> bool {
        let l = self.local_xz(x, z);
        l.cmpge(HOLE.0).all() && l.cmple(HOLE.1).all()
    }

    /// Distance from a point to the cut-away area.
    pub fn hole_distance(&self, x: f64, z: f64) -> f32 {
        let l = self.local_xz(x, z);
        (HOLE.0 - l).max(l - HOLE.1).max(Vec2::ZERO).length()
    }

    /// 1 on the terrace, fading out around it, so the ground there is left without small scale detail.
    pub fn flat_influence(&self, x: f64, z: f64) -> f32 {
        let l = self.local_xz(x, z);
        let d = (TERRACE.0 - l).max(l - TERRACE.1).max(Vec2::ZERO).length();
        1.0 - smoothstep(4.0, 20.0, d)
    }

    /// Trees and rocks keep off the terrace and the gate.
    pub fn keeps_clear(&self, x: f64, z: f64) -> bool {
        let l = self.local_xz(x, z);
        l.x.abs() < 32.0 && l.y > -45.0 && l.y < 34.0
    }

    /// True if a point is in or right in front of the stronghold, for naming where the player is.
    pub fn contains(&self, p: DVec3) -> bool {
        let l = self.to_local(p);
        l.z > 0.0 && l.z < 40.0 && l.x.abs() < 30.0 || self.volumes().iter().any(|(c, h)| (l - *c).abs().cmple(*h).all())
    }

    /// Boxes (center, half size) in the local frame where terrain collision is off.
    pub fn volumes(&self) -> Vec<(Vec3, Vec3)> {
        spaces().iter().map(|(lo, hi, _)| ((*lo + *hi) / 2.0, (*hi - *lo) / 2.0)).collect()
    }

    /// The parts, a blueprint per hall so each can be culled on its own.
    pub fn sections(&self) -> Vec<Blueprint> {
        let mut all = vec![gate(self.seed), stairs(), great_hall(self.seed), forge_hall(), mead_hall(self.seed), quarters(self.seed), mine(self.seed)];
        // Furniture inside the mountain is lit only by the hold's own fires.
        for bp in &mut all {
            for p in &mut bp.parts {
                if p.kind == PartKind::Furniture && p.pos.z < 0.0 {
                    p.kind = PartKind::Cave;
                }
            }
        }
        all
    }
}

// --- placing ------------------------------------------------------------------------------------------------------

/// Builds a stronghold for each dwarven faction's capital, at the nearest mountainside big enough to hold it.
pub fn generate(map: &mut WorldMap) {
    let dwarf = crate::society::data::races().iter().position(|r| r.id == "dwarf");
    let capitals: Vec<usize> = map
        .society
        .sites
        .iter()
        .enumerate()
        .filter(|(_, s)| Some(s.race.index()) == dwarf && s.kind == crate::society::data::SiteKind::Capital)
        .map(|(k, _)| k)
        .collect();
    for k in capitals {
        let site = &map.society.sites[k];
        let Some((at, out)) = find_site(map, site.pos) else {
            log::warn!("no mountainside for the stronghold {}", site.name);
            continue;
        };
        let h = Stronghold {
            name: map.society.factions[site.faction.index()].name.clone(),
            site: k,
            origin: DVec3::new(at.x, map.height_at(at.x, at.y) as f64, at.y),
            yaw: out.x.atan2(out.y) as f32,
            seed: map.cfg.seed ^ (k as u64 * 0x9E37_79B9) ^ 0xD3A2F,
        };
        map.society.sites[k].pos = at;
        carve(map, &h);
        map.strongholds.push(h);
    }
}

fn wet(map: &WorldMap, x: f64, z: f64) -> bool {
    !map.in_bounds(x, z) || map.water_at(x, z).is_some_and(|w| w > map.height_at(x, z) - 0.5)
}

/// A gate position and outward direction near `near`: a level spot before a mountainside that stands high enough
/// over every hall. The nearest such spot wins.
fn find_site(map: &WorldMap, near: DVec2) -> Option<(DVec2, DVec2)> {
    let busy: Vec<DVec2> = map.settlements.iter().map(|s| s.center).chain(map.dungeons.iter().map(|d| DVec2::new(d.origin.x, d.origin.z))).collect();
    let step = 24.0;
    for ring in 0..90 {
        let r = ring as f64 * step;
        let n = ((r * std::f64::consts::TAU / step) as usize).max(1);
        for k in 0..n {
            let a = k as f64 / n as f64 * std::f64::consts::TAU;
            let p = near + DVec2::new(a.cos(), a.sin()) * r;
            if !map.in_bounds(p.x, p.y) || wet(map, p.x, p.y) || busy.iter().any(|b| b.distance(p) < 450.0) {
                continue;
            }
            let gx = map.height_at(p.x + 8.0, p.y) - map.height_at(p.x - 8.0, p.y);
            let gz = map.height_at(p.x, p.y + 8.0) - map.height_at(p.x, p.y - 8.0);
            let grad = DVec2::new(gx as f64, gz as f64);
            if grad.length() < 16.0 * 0.15 {
                continue;
            }
            let up = grad.normalize();
            for turn in [0.0f64, 0.35, -0.35] {
                let (s, c) = turn.sin_cos();
                let up = DVec2::new(up.x * c - up.y * s, up.x * s + up.y * c);
                if fits(map, p, -up) {
                    return Some((p, -up));
                }
            }
        }
    }
    None
}

fn fits(map: &WorldMap, at: DVec2, out: DVec2) -> bool {
    let h0 = map.height_at(at.x, at.y);
    let side = DVec2::new(out.y, -out.x);
    let world = |l: Vec2| at + side * l.x as f64 + out * l.y as f64;
    // The terrace can be leveled: no water and no big steps.
    for zi in 0..5 {
        for xi in 0..5 {
            let l = Vec2::new(-22.0 + xi as f32 * 11.0, 2.0 + zi as f32 * 5.0);
            let p = world(l);
            if wet(map, p.x, p.y) || (map.height_at(p.x, p.y) - h0).abs() > 7.0 {
                return false;
            }
        }
    }
    // The mountain covers every hall.
    for (lo, hi, cover) in spaces() {
        if cover.is_nan() {
            continue;
        }
        let need = h0 + hi.y + cover;
        let (nx, nz) = (((hi.x - lo.x) / 7.0).ceil() as i32, ((hi.z - lo.z) / 7.0).ceil() as i32);
        for zi in 0..=nz {
            for xi in 0..=nx {
                let l = Vec2::new(lo.x + (hi.x - lo.x) * xi as f32 / nx as f32, lo.z + (hi.z - lo.z) * zi as f32 / nz as f32);
                let p = world(l);
                if !map.in_bounds(p.x, p.y) || map.height_at(p.x, p.y) < need || map.water_at(p.x, p.y).is_some() {
                    return false;
                }
            }
        }
    }
    true
}

/// Levels the terrace and the ground in front of it to the gate's height.
fn carve(map: &mut WorldMap, h: &Stronghold) {
    let target = h.origin.y as f32 - 0.05;
    let cell = map.cfg.cell as f64;
    let reach = 70.0;
    let (i0, i1) = (((h.origin.x - reach) / cell).max(0.0) as usize, ((h.origin.x + reach) / cell) as usize);
    let (j0, j1) = (((h.origin.z - reach) / cell).max(0.0) as usize, ((h.origin.z + reach) / cell) as usize);
    for j in j0..=j1.min(map.n - 1) {
        for i in i0..=i1.min(map.n - 1) {
            let l = h.local_xz(i as f64 * cell, j as f64 * cell);
            if l.y < -16.0 {
                continue;
            }
            // Inside the gate block the ground goes under the floor, so no terrain shows in the doorway.
            let (w, target) = if l.y < 0.5 {
                (1.0 - smoothstep(0.0, 3.0, (l.x.abs() - 21.0).max(0.0)), target - 1.5)
            } else {
                (1.0 - smoothstep(2.0, 18.0, (TERRACE.0 - l).max(l - TERRACE.1).max(Vec2::ZERO).length()), target)
            };
            let k = map.idx(i, j);
            if map.water[k] > NO_WATER || w <= 0.0 {
                continue;
            }
            map.height[k] += (target - map.height[k]) * w;
        }
    }
}

// --- building blocks ----------------------------------------------------------------------------------------------

/// A wall slab: `lo..hi` across its thickness, `a0..a1` along it, `y0..y1` high, with doorways cut through as
/// (from, to, top) along it.
#[allow(clippy::too_many_arguments)]
fn slab(bp: &mut Blueprint, along_x: bool, lo: f32, hi: f32, a0: f32, a1: f32, y0: f32, y1: f32, doors: &[(f32, f32, f32)], color: u32, kind: PartKind) {
    let mut piece = |a: f32, b: f32, y_a: f32, y_b: f32| {
        if b - a < 0.01 || y_b - y_a < 0.01 {
            return;
        }
        let (p, q) = if along_x { (Vec3::new(a, y_a, lo), Vec3::new(b, y_b, hi)) } else { (Vec3::new(lo, y_a, a), Vec3::new(hi, y_b, b)) };
        bp.cube(p, q, color, true, kind);
    };
    let mut cursor = a0;
    let mut doors = doors.to_vec();
    doors.sort_by(|x, y| x.0.total_cmp(&y.0));
    for (from, to, top) in doors {
        piece(cursor, from, y0, y1);
        piece(from, to, top, y1);
        cursor = to;
    }
    piece(cursor, a1, y0, y1);
}

/// Chamfered top corners and a glowing rune border on a doorway. `face` is the wall face's fixed coordinate and
/// `out` which way it faces.
#[allow(clippy::too_many_arguments)]
fn doorway(bp: &mut Blueprint, along_x: bool, center: f32, width: f32, y0: f32, height: f32, face: f32, out: f32, thick: f32) {
    let at = |a: f32, y: f32, o: f32| if along_x { Vec3::new(a, y, face + out * o) } else { Vec3::new(face + out * o, y, a) };
    let c = (width * 0.18).min(1.4);
    let rot = if along_x { Quat::from_rotation_z(std::f32::consts::FRAC_PI_4) } else { Quat::from_rotation_x(std::f32::consts::FRAC_PI_4) };
    for s in [-1.0f32, 1.0] {
        let half = if along_x { Vec3::new(c, c, thick / 2.0) } else { Vec3::new(thick / 2.0, c, c) };
        bp.add(Shape::Box(half), at(center + s * width / 2.0, y0 + height, -thick / 2.0), rot, DWARF_STONE, false, PartKind::Cave);
        // Runes up the jambs and across the lintel, on the face.
        let jamb = at(center + s * (width / 2.0 + 0.45), y0 + height / 2.0, 0.04);
        let half = if along_x { Vec3::new(0.06, height / 2.0 - 0.3, 0.03) } else { Vec3::new(0.03, height / 2.0 - 0.3, 0.06) };
        bp.glow(jamb, half, RUNE);
        let mut y = y0 + 0.6;
        while y < y0 + height - 0.5 {
            let h = if along_x { Vec3::new(0.16, 0.05, 0.03) } else { Vec3::new(0.03, 0.05, 0.16) };
            bp.glow(at(center + s * (width / 2.0 + 0.45), y, 0.05), h, RUNE);
            y += 0.9;
        }
    }
    let lintel = at(center, y0 + height + 0.45, 0.04);
    let half = if along_x { Vec3::new(width / 2.0 + 0.5, 0.06, 0.03) } else { Vec3::new(0.03, 0.06, width / 2.0 + 0.5) };
    bp.glow(lintel, half, RUNE);
}

/// A dwarven pillar: wide base, eight sided shaft with a gold band, stepped capital up to the ceiling.
fn pillar(bp: &mut Blueprint, at: Vec3, height: f32, radius: f32) {
    let rot = Quat::from_rotation_y(-std::f32::consts::FRAC_PI_8);
    let c = PartKind::Cave;
    let prism = |bp: &mut Blueprint, r: f32, y0: f32, y1: f32, color: u32, solid: bool| {
        bp.add(Shape::Prism { sides: 8, radius: r, half_h: (y1 - y0) / 2.0 }, at + Vec3::Y * (y0 + y1) / 2.0, rot, color, solid, c);
    };
    prism(bp, radius + 0.5, 0.0, 0.5, DWARF_DARK, true);
    prism(bp, radius + 0.3, 0.5, 1.0, DWARF_STONE, true);
    prism(bp, radius, 1.0, height - 1.4, DWARF_STONE, true);
    for y in [3.0, height - 3.0] {
        prism(bp, radius + 0.05, y, y + 0.3, GOLD, false);
    }
    bp.cube(at + Vec3::new(-radius - 0.5, height - 1.4, -radius - 0.5), at + Vec3::new(radius + 0.5, height - 0.6, radius + 0.5), DWARF_STONE, true, c);
    bp.cube(at + Vec3::new(-radius - 0.9, height - 0.6, -radius - 0.9), at + Vec3::new(radius + 0.9, height, radius + 0.9), DWARF_DARK, true, c);
}

fn brazier(bp: &mut Blueprint, floor: Vec3, indoor: bool) {
    bp.prop(floor, Vec3::new(0.45, 0.8, 0.45), 0.0, PropShape::Brazier, true);
    bp.light(floor + Vec3::Y * 2.0, FLAME, 15.0, indoor, true);
}

/// A fire bowl hanging from the ceiling at `ceiling`, its bowl `drop` meters below.
fn hanging_brazier(bp: &mut Blueprint, at: Vec3, ceiling: f32, drop: f32, radius: f32) {
    let floor = Vec3::new(at.x, ceiling - drop, at.z);
    bp.prop(floor, Vec3::new(0.6, 0.3, 0.6), 0.0, PropShape::HangingBrazier { chain: drop - 0.4 }, false);
    bp.light(floor + Vec3::Y * 1.0, FLAME, radius, true, true);
}

/// A banner hanging on a wall facing `facing` (+-x or +-z): cloth with a gold border stripe and emblem.
fn banner(bp: &mut Blueprint, at: Vec3, facing: Vec3, width: f32, length: f32, color: u32) {
    let k = PartKind::Cave;
    let flat = |w: f32, h: f32, t: f32| if facing.x != 0.0 { Vec3::new(t, h, w) } else { Vec3::new(w, h, t) };
    bp.cube(at - flat(width / 2.0 + 0.15, 0.06, 0.06) + facing * 0.06, at + flat(width / 2.0 + 0.15, 0.06, 0.06) + facing * 0.06, DARK_WOOD, false, k);
    let mid = at - Vec3::Y * length / 2.0 + facing * 0.08;
    bp.cube(mid - flat(width / 2.0, length / 2.0, 0.02), mid + flat(width / 2.0, length / 2.0, 0.02), color, false, k);
    for s in [-1.0f32, 1.0] {
        let side = mid + if facing.x != 0.0 { Vec3::Z } else { Vec3::X } * s * (width / 2.0 - 0.12) + facing * 0.02;
        bp.cube(side - flat(0.04, length / 2.0 - 0.1, 0.02), side + flat(0.04, length / 2.0 - 0.1, 0.02), GOLD, false, k);
    }
    let emblem = mid + Vec3::Y * length * 0.15 + facing * 0.03;
    bp.add(Shape::Box(flat(width * 0.2, width * 0.2, 0.02)), emblem, if facing.x != 0.0 { Quat::from_rotation_x(std::f32::consts::FRAC_PI_4) } else { Quat::from_rotation_z(std::f32::consts::FRAC_PI_4) }, GOLD, false, k);
}

/// A glowing rune line along a wall face, skipping doorways (from, to) along it.
#[allow(clippy::too_many_arguments)]
fn rune_line(bp: &mut Blueprint, along_x: bool, face: f32, out: f32, a0: f32, a1: f32, y: f32, skip: &[(f32, f32)]) {
    let mut cursor = a0;
    let mut bits: Vec<(f32, f32)> = Vec::new();
    for &(from, to) in skip {
        bits.push((cursor, from - 0.6));
        cursor = to + 0.6;
    }
    bits.push((cursor, a1));
    for (a, b) in bits {
        if b - a < 0.5 {
            continue;
        }
        let c = (a + b) / 2.0;
        let (center, half) = if along_x {
            (Vec3::new(c, y, face + out * 0.03), Vec3::new((b - a) / 2.0, 0.05, 0.02))
        } else {
            (Vec3::new(face + out * 0.03, y, c), Vec3::new(0.02, 0.05, (b - a) / 2.0))
        };
        bp.glow(center, half, RUNE);
    }
}

/// Floor, ceiling and four walls around an interior from `lo` to `hi` (inside measurements). Doorways per wall:
/// -x, +x, -z, +z.
fn shell(bp: &mut Blueprint, lo: Vec3, hi: Vec3, wall: f32, ceiling_color: u32, wall_color: u32, doors: [&[(f32, f32, f32)]; 4]) {
    shell_floor(bp, lo, hi, wall, wall_color);
    shell_walls(bp, lo, hi, wall, ceiling_color, wall_color, doors);
}

fn shell_floor(bp: &mut Blueprint, lo: Vec3, hi: Vec3, wall: f32, wall_color: u32) {
    bp.cube(Vec3::new(lo.x - wall, lo.y - 1.0, lo.z - wall), Vec3::new(hi.x + wall, lo.y, hi.z + wall), if wall_color == MINE_ROCK { MINE_ROCK } else { DWARF_FLOOR }, true, PartKind::Cave);
}

/// The walls and ceiling of `shell`, for rooms that lay their own floor.
fn shell_walls(bp: &mut Blueprint, lo: Vec3, hi: Vec3, wall: f32, ceiling_color: u32, wall_color: u32, doors: [&[(f32, f32, f32)]; 4]) {
    let c = PartKind::Cave;
    bp.cube(Vec3::new(lo.x - wall, hi.y, lo.z - wall), Vec3::new(hi.x + wall, hi.y + 1.5, hi.z + wall), ceiling_color, true, c);
    slab(bp, false, lo.x - wall, lo.x, lo.z, hi.z, lo.y, hi.y, doors[0], wall_color, c);
    slab(bp, false, hi.x, hi.x + wall, lo.z, hi.z, lo.y, hi.y, doors[1], wall_color, c);
    slab(bp, true, lo.z - wall, lo.z, lo.x - wall, hi.x + wall, lo.y, hi.y, doors[2], wall_color, c);
    slab(bp, true, hi.z, hi.z + wall, lo.x - wall, hi.x + wall, lo.y, hi.y, doors[3], wall_color, c);
}

// --- sections -----------------------------------------------------------------------------------------------------

/// Terrace, statues, the carved façade and great gate, and the gate hall behind it.
fn gate(seed: u64) -> Blueprint {
    let mut rng = Rng::new(seed);
    let mut bp = Blueprint::default();
    let (c, e) = (PartKind::Cave, PartKind::Exterior);
    let top = 24.0f32;
    let (dw, dh) = (5.0f32, 11.0f32);

    // The block: floor, front wall with the gate, side and back walls, a thick ceiling.
    bp.cube(Vec3::new(-21.0, -3.0, -42.0), Vec3::new(21.0, 0.0, 0.0), DWARF_FLOOR, true, c);
    slab(&mut bp, true, -7.0, 0.0, -21.0, 21.0, 0.0, top, &[(-dw, dw, dh)], DWARF_STONE, c);
    for s in [-1.0f32, 1.0] {
        bp.cube(Vec3::new(s * 14.0, 0.0, -42.0), Vec3::new(s * 21.0, top, -7.0), DWARF_STONE, true, c);
    }
    slab(&mut bp, true, -42.0, -35.0, -14.0, 14.0, 0.0, 16.0, &[(-4.0, 4.0, 9.0)], DWARF_STONE, c);
    bp.cube(Vec3::new(-14.0, 16.0, -42.0), Vec3::new(14.0, top, -7.0), DWARF_DARK, true, c);
    // Skins on the outside so it is lit by the sun.
    bp.cube(Vec3::new(-21.4, top, -42.0), Vec3::new(21.4, top + 0.5, 0.4), MINE_ROCK, false, e);
    for s in [-1.0f32, 1.0] {
        bp.cube(Vec3::new(s * 21.0, -1.0, -42.0), Vec3::new(s * 21.4, top, 0.4), DWARF_STONE, false, e);
    }
    slab(&mut bp, true, 0.0, 0.4, -21.4, 21.4, -1.0, top, &[(-dw, dw, dh)], DWARF_STONE, e);

    // Terrace with low walls, braziers and two giant statues.
    bp.cube(Vec3::new(TERRACE.0.x, -4.0, 0.0), Vec3::new(TERRACE.1.x, 0.03, TERRACE.1.y), DWARF_FLOOR, true, e);
    for s in [-1.0f32, 1.0] {
        bp.cube(Vec3::new(s * 22.4, 0.0, 0.4), Vec3::new(s * 23.0, 1.1, TERRACE.1.y), DWARF_STONE, true, e);
        bp.cube(Vec3::new(s * 22.3, 1.1, 0.4), Vec3::new(s * 23.1, 1.25, TERRACE.1.y), DWARF_DARK, false, e);
        for z in [7.0f32, 16.0] {
            brazier(&mut bp, Vec3::new(s * 20.5, 0.03, z), false);
        }
        bp.prop(Vec3::new(s * 12.5, 0.03, 5.0), Vec3::new(2.4, 6.0, 2.0), 0.0, PropShape::Statue { height: 12.0 }, true);
    }
    // Steps down from the front edge.
    for k in 0..3 {
        let z = TERRACE.1.y + k as f32 * 0.5;
        bp.cube(Vec3::new(-8.0, -3.0, z), Vec3::new(8.0, -0.3 * k as f32 - 0.3, z + 0.5), DWARF_FLOOR, true, e);
    }

    // The façade: a plinth band, pilasters with capitals, cornices with a carved frieze, a crenellated top.
    let front = 0.4f32;
    slab(&mut bp, true, front, front + 1.0, -21.4, 21.4, -1.0, 1.3, &[(-dw - 2.0, dw + 2.0, 1.3)], DWARF_DARK, e);
    for x in [-19.5f32, -14.5, -8.0, 8.0, 14.5, 19.5] {
        bp.cube(Vec3::new(x - 0.9, 1.3, front), Vec3::new(x + 0.9, 19.5, front + 1.0), DWARF_STONE, false, e);
        bp.cube(Vec3::new(x - 1.15, 19.5, front), Vec3::new(x + 1.15, 20.4, front + 1.3), DWARF_DARK, false, e);
        bp.cube(Vec3::new(x - 1.1, 1.3, front), Vec3::new(x + 1.1, 2.2, front + 1.25), DWARF_DARK, false, e);
    }
    for (y, depth) in [(13.4f32, 0.9f32), (20.4, 1.5)] {
        bp.cube(Vec3::new(-21.4, y, front), Vec3::new(21.4, y + 0.6, front + depth), DWARF_DARK, false, e);
    }
    bp.cube(Vec3::new(-21.4, 14.0, front), Vec3::new(21.4, 14.4, front + 0.5), GOLD, false, e);
    for k in 0..18 {
        let x = -20.25 + k as f32 * 2.38;
        bp.cube(Vec3::new(x - 0.6, top, front - 0.2), Vec3::new(x + 0.6, top + 1.4, front + 1.2), DWARF_STONE, false, e);
    }
    // The gate's stepped frame and rune border, a carved face above it.
    for (w, depth) in [(1.2f32, 1.5f32), (2.1, 1.0)] {
        for s in [-1.0f32, 1.0] {
            bp.cube(Vec3::new(s * dw, 0.0, front), Vec3::new(s * (dw + w), dh, front + depth), DWARF_DARK, false, e);
        }
        bp.cube(Vec3::new(-dw - w, dh, front), Vec3::new(dw + w, dh + 0.8 + w, front + depth), DWARF_DARK, false, e);
    }
    doorway(&mut bp, true, 0.0, dw * 2.0, 0.0, dh, front + 1.5, 1.0, 1.5);
    for p in &mut bp.parts {
        if p.kind == PartKind::Cave && p.pos.z > 0.0 {
            p.kind = e;
        }
    }
    let face = Vec3::new(0.0, 16.6, front + 0.5);
    for (half, at) in [
        (Vec3::new(2.6, 0.9, 0.5), Vec3::new(0.0, 2.6, 0.0)),
        (Vec3::new(2.0, 1.4, 0.6), Vec3::new(0.0, 1.2, 0.1)),
        (Vec3::new(2.2, 0.25, 0.75), Vec3::new(0.0, 0.7, 0.15)),
        (Vec3::new(0.4, 0.7, 0.9), Vec3::new(0.0, 0.2, 0.2)),
        (Vec3::new(1.7, 0.3, 0.8), Vec3::new(0.0, -0.6, 0.2)),
        (Vec3::new(2.0, 0.7, 0.7), Vec3::new(0.0, -1.4, 0.15)),
        (Vec3::new(1.4, 0.6, 0.65), Vec3::new(0.0, -2.4, 0.15)),
    ] {
        bp.cube(face + at - half, face + at + half, DWARF_STONE, false, e);
    }
    for x in [-0.9f32, 0.9] {
        bp.glow(face + Vec3::new(x, 0.45, 0.92), Vec3::new(0.3, 0.1, 0.03), 0xffb040);
    }
    bp.cube(face + Vec3::new(-2.7, 3.4, -0.3), face + Vec3::new(2.7, 3.6, 0.7), GOLD, false, e);
    // Banners between the pilasters.
    let color = [BANNER_BLUE, BANNER_RED][(rng.next_u64() % 2) as usize];
    for x in [-11.25f32, 11.25] {
        banner(&mut bp, Vec3::new(x, 12.8, front), Vec3::Z, 2.4, 7.5, color);
    }
    for p in &mut bp.parts {
        if p.pos.z > 0.0 && p.kind == PartKind::Cave {
            p.kind = e;
        }
    }

    // Inside: the open gates against the front wall, pillars, braziers, a market and an armoury.
    for s in [-1.0f32, 1.0] {
        bp.cube(Vec3::new(s * dw, 0.0, -7.6), Vec3::new(s * (dw + 4.9), dh - 0.2, -7.0), DWARF_DARK, true, c);
        for y in [2.0f32, 5.5, 9.0] {
            bp.cube(Vec3::new(s * (dw + 0.3), y - 0.12, -7.66), Vec3::new(s * (dw + 4.6), y + 0.12, -7.6), GOLD, false, c);
        }
        bp.add(Shape::Box(Vec3::new(0.02, 1.3, 1.3)), Vec3::new(s * (dw + 2.45), 5.5, -7.64), Quat::from_rotation_x(std::f32::consts::FRAC_PI_4) * Quat::from_rotation_y(std::f32::consts::FRAC_PI_2), GOLD, false, c);
        for z in [-13.0f32, -21.0, -29.0] {
            pillar(&mut bp, Vec3::new(s * 8.0, 0.0, z), 16.0, 1.3);
        }
        for z in [-12.0f32, -28.0] {
            brazier(&mut bp, Vec3::new(s * 4.0, 0.0, z), true);
        }
        // Market stalls along the walls.
        for (k, z) in [-12.5f32, -19.5, -26.5].into_iter().enumerate() {
            let cloth = [0x6a2a2a, 0x2a3a6a, 0x8a6a2a][(k + if s > 0.0 { 1 } else { 0 }) % 3];
            let goods = ((k + if s > 0.0 { 2 } else { 0 }) % 4) as u8;
            bp.prop(Vec3::new(s * 12.3, 0.0, z), Vec3::new(1.4, 1.25, 1.05), -s * std::f32::consts::FRAC_PI_2, PropShape::Stall { cloth, goods }, true);
        }
        // Armoury by the gate.
        bp.prop(Vec3::new(s * 13.4, 0.0, -10.0), Vec3::new(1.0, 0.9, 0.25), -s * std::f32::consts::FRAC_PI_2, PropShape::WeaponRack, true);
        for z in [-8.6f32, -32.5] {
            bp.prop(Vec3::new(s * 12.6, 0.0, z), Vec3::new(0.5, 1.0, 0.4), -s * std::f32::consts::FRAC_PI_2, PropShape::ArmorStand, true);
        }
        blueprint::crate_box(&mut bp, Vec3::new(s * 12.8, 0.0, -33.8), 0.2);
        blueprint::barrel(&mut bp, Vec3::new(s * 11.9, 0.0, -34.1));
        banner(&mut bp, Vec3::new(s * 14.0, 13.5, -17.0), Vec3::new(-s, 0.0, 0.0), 2.2, 6.5, color);
        banner(&mut bp, Vec3::new(s * 14.0, 13.5, -25.0), Vec3::new(-s, 0.0, 0.0), 2.2, 6.5, color);
        rune_line(&mut bp, false, s * 14.0, -s, -34.5, -7.5, 7.5, &[]);
    }
    for z in [-17.0f32, -26.0] {
        hanging_brazier(&mut bp, Vec3::new(0.0, 0.0, z), 16.0, 5.0, 18.0);
    }
    doorway(&mut bp, true, 0.0, 8.0, 0.0, 9.0, -35.0, 1.0, 1.0);
    rune_line(&mut bp, true, -35.0, 1.0, -14.0, 14.0, 7.5, &[(-4.0, 4.0)]);
    blueprint::rug(&mut bp, Vec3::new(0.0, 0.0, -20.0), 2.0, 12.0, 0x6a1e1e);
    bp
}

/// The grand stair from the gate hall down to the great hall, lit by torches.
fn stairs() -> Blueprint {
    let mut bp = Blueprint::default();
    let c = PartKind::Cave;
    let n = (DEPTH / 0.25) as usize;
    let (rise, run, z0) = (DEPTH / n as f32, 0.38f32, -35.0f32);
    for k in 0..n {
        let top = -((k + 1) as f32) * rise;
        let z = z0 - k as f32 * run;
        bp.cube(Vec3::new(-4.0, -DEPTH - 1.0, z - run), Vec3::new(4.0, top, z), DWARF_FLOOR, true, c);
        if k % 4 == 0 {
            let ceiling = 8.0 - k as f32 * rise;
            bp.cube(Vec3::new(-6.0, ceiling, z - 4.0 * run), Vec3::new(6.0, ceiling + 2.5, z + 0.01), DWARF_DARK, true, c);
        }
        if k % 10 == 5 {
            for s in [-1.0f32, 1.0] {
                bp.prop(Vec3::new(s * 3.8, top + 2.0, z), Vec3::new(0.2, 0.25, 0.1), -s * std::f32::consts::FRAC_PI_2, PropShape::Torch, false);
                bp.light(Vec3::new(s * 3.4, top + 2.4, z), FLAME, 9.0, true, true);
            }
        }
    }
    let end = z0 - n as f32 * run;
    bp.cube(Vec3::new(-4.0, -DEPTH - 1.0, -57.0), Vec3::new(4.0, -DEPTH, end), DWARF_FLOOR, true, c);
    for s in [-1.0f32, 1.0] {
        bp.cube(Vec3::new(s * 4.0, -DEPTH - 1.0, -57.0), Vec3::new(s * 6.0, 10.0, z0 + 0.01), DWARF_STONE, true, c);
        // Handrail blocks along each side.
        bp.cube(Vec3::new(s * 3.7, -DEPTH, -54.0), Vec3::new(s * 4.0, -DEPTH + 1.0, -53.0), GOLD, false, c);
        rune_line(&mut bp, false, s * 4.0, -s, end, z0, -2.0, &[]);
    }
    bp
}

/// The great hall: two rows of pillars, lava channels along the walls, a carpet up to the throne on its dais.
fn great_hall(seed: u64) -> Blueprint {
    let mut rng = Rng::new(seed ^ 0x6A11);
    let mut bp = Blueprint::default();
    let c = PartKind::Cave;
    let (y0, y1) = (-DEPTH, 6.0f32);
    let (z0, z1) = (-129.0f32, -57.0f32);
    let side_doors: &[(f32, f32, f32)] = &[(-103.0, -97.0, y0 + 7.0), (-71.0, -65.0, y0 + 7.0)];
    bp.cube(Vec3::new(-18.0, y0 - 1.0, z0 - 3.0), Vec3::new(18.0, y0 - 0.6, z1 + 3.0), DWARF_DARK, true, c);
    // Floor in strips: the middle, the lava channels with curbs, the walkways by the walls.
    bp.cube(Vec3::new(-12.0, y0 - 0.6, z0), Vec3::new(12.0, y0, z1), DWARF_FLOOR, true, c);
    for s in [-1.0f32, 1.0] {
        bp.cube(Vec3::new(s * 12.0, y0 - 0.6, z0), Vec3::new(s * 13.6, y0 - 0.12, z1), LAVA, true, c);
        bp.cube(Vec3::new(s * 13.6, y0 - 0.6, z0), Vec3::new(s * 15.0, y0, z1), DWARF_FLOOR, true, c);
        let mut z = z0;
        for &(from, to, _) in side_doors {
            for x in [11.8f32, 13.6] {
                bp.cube(Vec3::new(s * x, y0, z), Vec3::new(s * (x + 0.2), y0 + 0.15, from), DWARF_DARK, false, c);
            }
            bp.cube(Vec3::new(s * 11.8, y0 - 0.6, from), Vec3::new(s * 15.0, y0, to), DWARF_FLOOR, true, c);
            z = to;
        }
        for x in [11.8f32, 13.6] {
            bp.cube(Vec3::new(s * x, y0, z), Vec3::new(s * (x + 0.2), y0 + 0.15, z1), DWARF_DARK, false, c);
        }
        let mut z = z0 + 9.0;
        while z < z1 {
            bp.light(Vec3::new(s * 12.0, y0 + 1.2, z), LAVA_LIGHT, 13.0, true, false);
            z += 18.0;
        }
    }
    // Walls, ceiling, doors.
    shell_walls(&mut bp, Vec3::new(-15.0, y0, z0), Vec3::new(15.0, y1, z1), 3.0, DWARF_DARK, DWARF_STONE, [side_doors, side_doors, &[], &[(-4.0, 4.0, y0 + 8.0)]]);
    for s in [-1.0f32, 1.0] {
        for &(from, to, _) in side_doors {
            doorway(&mut bp, false, (from + to) / 2.0, to - from, y0, 7.0, s * 15.0, -s, 3.0);
        }
        rune_line(&mut bp, false, s * 15.0, -s, z0, z1, y0 + 9.0, &[]);
        rune_line(&mut bp, false, s * 15.0, -s, z0, z1, y0 + 2.2, &[(-103.0, -97.0), (-71.0, -65.0)]);
        for z in [-81.0f32, -90.0, -113.0] {
            banner(&mut bp, Vec3::new(s * 15.0, y0 + 14.0, z), Vec3::new(-s, 0.0, 0.0), 2.6, 8.0, [BANNER_BLUE, BANNER_RED][(rng.next_u64() % 2) as usize]);
        }
        for k in 0..6 {
            pillar(&mut bp, Vec3::new(s * 8.0, y0, -65.0 - k as f32 * 10.0), y1 - y0, 1.4);
        }
    }
    doorway(&mut bp, true, 0.0, 8.0, y0, 8.0, z1, 1.0, 3.0);
    for z in [-72.0f32, -92.0, -112.0] {
        hanging_brazier(&mut bp, Vec3::new(0.0, 0.0, z), y1, 6.5, 26.0);
    }
    blueprint::rug(&mut bp, Vec3::new(0.0, y0, -88.0), 1.3, 29.0, 0x6a1e1e);
    // The dais, the throne, statues and banners behind.
    for (k, (hx, zb)) in [(9.0f32, -119.5f32), (8.0, -120.5), (7.0, -121.5)].into_iter().enumerate() {
        let y = y0 + k as f32 * 0.35;
        bp.cube(Vec3::new(-hx, y, z0), Vec3::new(hx, y + 0.35, zb), DWARF_FLOOR, true, c);
    }
    let dais = y0 + 1.05;
    bp.prop(Vec3::new(0.0, dais, -126.0), Vec3::new(1.1, 2.1, 1.0), 0.0, PropShape::Throne, true);
    for s in [-1.0f32, 1.0] {
        bp.prop(Vec3::new(s * 10.3, y0, -124.5), Vec3::new(1.9, 4.5, 1.6), 0.0, PropShape::Statue { height: 9.0 }, true);
        brazier(&mut bp, Vec3::new(s * 5.8, dais, -122.6), true);
        banner(&mut bp, Vec3::new(s * 4.0, y0 + 13.5, z0), Vec3::Z, 2.2, 8.0, BANNER_BLUE);
    }
    banner(&mut bp, Vec3::new(0.0, y0 + 15.5, z0), Vec3::Z, 3.6, 10.0, BANNER_RED);
    bp
}

/// The forge hall: three great forges with hoods, anvils and troughs, a lava fall into a basin, racks of work.
fn forge_hall() -> Blueprint {
    let mut bp = Blueprint::default();
    let c = PartKind::Cave;
    let (y0, y1) = (-DEPTH, -1.0f32);
    let (lo, hi) = (Vec3::new(18.0, y0, -80.0), Vec3::new(46.0, y1, -56.0));
    shell(&mut bp, lo, hi, 3.0, DWARF_DARK, DWARF_STONE, [&[(-71.0, -65.0, y0 + 7.0)], &[], &[], &[]]);
    for (k, z) in [-62.0f32, -68.0, -74.0].into_iter().enumerate() {
        bp.cube(Vec3::new(43.0, y0, z - 1.6), Vec3::new(46.0, y0 + 1.1, z + 1.6), DWARF_DARK, true, c);
        bp.glow(Vec3::new(44.4, y0 + 1.13, z), Vec3::new(1.2, 0.03, 1.2), 0xff6a1a);
        for j in 0..4 {
            bp.glow(Vec3::new(43.9 + (j % 2) as f32 * 0.9, y0 + 1.18, z - 0.5 + (j / 2) as f32 * 1.0), Vec3::new(0.15, 0.06, 0.15), [0xffa53a, 0xffd070][j % 2]);
        }
        bp.add(Shape::Hip { half_len: 1.9, half_span: 1.6, rise: 1.6, thick: 0.15 }, Vec3::new(44.6, y0 + 3.4, z), Quat::from_rotation_y(std::f32::consts::FRAC_PI_2), DWARF_DARK, false, c);
        bp.cube(Vec3::new(44.0, y0 + 5.0, z - 0.6), Vec3::new(46.0, y1, z + 0.6), DWARF_DARK, false, c);
        bp.glow(Vec3::new(43.98, y0 + 6.5, z), Vec3::new(0.02, 1.0, 0.3), 0xff7a20);
        bp.light(Vec3::new(42.0, y0 + 1.8, z), [1.0, 0.45, 0.15], 10.0, true, true);
        bp.prop(Vec3::new(39.5, y0, z), Vec3::new(0.45, 0.42, 0.25), std::f32::consts::FRAC_PI_2, PropShape::Anvil, true);
        if k < 2 {
            let q = Vec3::new(36.0, y0, z - 3.0);
            bp.cube(q + Vec3::new(-0.6, 0.0, -0.4), q + Vec3::new(0.6, 0.6, 0.4), STONE, true, c);
            bp.cube(q + Vec3::new(-0.5, 0.5, -0.3), q + Vec3::new(0.5, 0.55, 0.3), 0x2a3a44, false, c);
        }
        for j in 0..6 {
            bp.deco(Vec3::new(41.2, y0 + 0.05 + (j / 3) as f32 * 0.08, z + 1.9 + (j % 3) as f32 * 0.14), Vec3::new(0.25, 0.035, 0.06), if k == 1 { GOLD } else { 0x5a5a60 });
        }
    }
    // A fall of lava from a cleft in the ceiling into a walled basin.
    bp.cube(Vec3::new(42.0, y0 - 0.5, -80.0), Vec3::new(46.0, y0 - 0.2, -76.0), LAVA, false, c);
    for (a, b) in [(Vec3::new(41.6, y0, -80.0), Vec3::new(42.0, y0 + 0.7, -75.6)), (Vec3::new(41.6, y0, -76.0), Vec3::new(46.0, y0 + 0.7, -75.6))] {
        bp.cube(a, b, DWARF_DARK, true, c);
    }
    bp.cube(Vec3::new(44.2, y0 - 0.2, -79.2), Vec3::new(45.8, y1, -78.6), LAVA, false, c);
    bp.light(Vec3::new(42.5, y0 + 2.0, -77.0), LAVA_LIGHT, 14.0, true, true);
    bp.prop(Vec3::new(22.5, y0, -60.0), Vec3::new(0.4, 0.5, 0.3), 0.3, PropShape::Grindstone, true);
    bp.prop(Vec3::new(22.5, y0, -76.5), Vec3::new(0.4, 0.5, 0.3), -0.2, PropShape::Grindstone, true);
    for (k, x) in [25.0f32, 29.0, 33.0].into_iter().enumerate() {
        let shape = if k == 1 { PropShape::ArmorStand } else { PropShape::WeaponRack };
        bp.prop(Vec3::new(x, y0, -56.35), Vec3::new(1.0, 0.95, 0.3), std::f32::consts::PI, shape, true);
    }
    for (k, x) in [21.0f32, 21.8, 22.6].into_iter().enumerate() {
        blueprint::crate_box(&mut bp, Vec3::new(x, y0, -79.4), k as f32 * 0.2);
    }
    bp.prop(Vec3::new(27.0, y0, -77.5), Vec3::new(0.55, 0.5, 0.8), std::f32::consts::FRAC_PI_2, PropShape::OreCart, true);
    hanging_brazier(&mut bp, Vec3::new(31.0, 0.0, -68.0), y1, 4.0, 16.0);
    bp
}

/// The mead hall: two long tables with benches, a bar before a wall of kegs, a great hearth.
fn mead_hall(seed: u64) -> Blueprint {
    let mut rng = Rng::new(seed ^ 0x3EAD);
    let mut bp = Blueprint::default();
    let c = PartKind::Cave;
    let (y0, y1) = (-DEPTH, -3.0f32);
    let (lo, hi) = (Vec3::new(-44.0, y0, -80.0), Vec3::new(-18.0, y1, -56.0));
    shell(&mut bp, lo, hi, 3.0, DWARF_DARK, DWARF_STONE, [&[], &[(-71.0, -65.0, y0 + 7.0)], &[], &[]]);
    let floor = |x: f32, z: f32| Vec3::new(x, y0, z);
    for z in [-64.0f32, -73.0] {
        blueprint::table(&mut bp, floor(-30.0, z), 7.5, 0.6);
        blueprint::bench(&mut bp, floor(-30.0, z - 1.05), true, 7.2);
        blueprint::bench(&mut bp, floor(-30.0, z + 1.05), true, 7.2);
        for k in 0..10 {
            let x = -36.5 + k as f32 * 1.45;
            bp.deco(Vec3::new(x, y0 + 0.86, z + if k % 2 == 0 { 0.3 } else { -0.3 }), Vec3::new(0.06, 0.08, 0.06), GOLD);
        }
        blueprint::candle(&mut bp, Vec3::new(-30.0, y0 + 0.79, z), FLAME);
    }
    // Kegs along the front wall behind a bar.
    for k in 0..9 {
        blueprint::keg(&mut bp, floor(-41.5 + k as f32 * 1.0, -56.5), std::f32::consts::PI);
        if k % 2 == 0 {
            blueprint::keg(&mut bp, floor(-41.0 + k as f32 * 1.0, -56.5) + Vec3::Y * 0.84, std::f32::consts::PI);
        }
    }
    blueprint::counter(&mut bp, floor(-37.0, -58.8), 5.0, -1.0);
    for k in 0..4 {
        blueprint::stool(&mut bp, floor(-40.5 + k as f32 * 2.2, -59.9));
    }
    // The hearth on the far wall.
    bp.cube(Vec3::new(-44.0, y0, -72.0), Vec3::new(-42.6, y0 + 4.5, -71.0), DWARF_DARK, true, c);
    bp.cube(Vec3::new(-44.0, y0, -65.0), Vec3::new(-42.6, y0 + 4.5, -64.0), DWARF_DARK, true, c);
    bp.cube(Vec3::new(-44.0, y0 + 3.5, -72.0), Vec3::new(-42.4, y0 + 4.6, -64.0), DWARF_STONE, false, c);
    bp.cube(Vec3::new(-44.0, y0, -71.0), Vec3::new(-43.0, y0 + 0.3, -65.0), DWARF_DARK, false, c);
    for (k, z) in [-69.5f32, -68.0, -66.5].into_iter().enumerate() {
        bp.glow(Vec3::new(-43.4, y0 + 0.5 + (k % 2) as f32 * 0.2, z), Vec3::new(0.25, 0.3 + (k % 2) as f32 * 0.2, 0.4), [0xff7a20, 0xffb040, 0xff6a1a][k]);
    }
    bp.light(Vec3::new(-41.0, y0 + 1.5, -68.0), FLAME, 14.0, true, true);
    for k in 0..3 {
        blueprint::barrel(&mut bp, floor(-19.0, -79.2 + k as f32 * 0.8));
    }
    for z in [-64.0f32, -73.0] {
        for x in [-35.0f32, -25.0] {
            blueprint::hanging_lantern(&mut bp, Vec3::new(x, y1 - 0.1, z), 13.0);
        }
    }
    for z in [-61.0f32, -75.0] {
        banner(&mut bp, Vec3::new(-44.0, y1 - 0.8, z), Vec3::X, 2.0, 5.0, [BANNER_BLUE, BANNER_RED][(rng.next_u64() % 2) as usize]);
    }
    bp
}

/// Living quarters: a corridor with four rooms on each side, each with a bed, chest, table and a candle.
fn quarters(seed: u64) -> Blueprint {
    let mut rng = Rng::new(seed ^ 0x9A27);
    let mut bp = Blueprint::default();
    let c = PartKind::Cave;
    let (y0, y1) = (-DEPTH, -7.0f32);
    let (x0, x1) = (-42.0f32, -18.0f32);
    let (cn, cs) = (-97.0f32, -103.0f32);
    let room = 6.0;
    let rooms: Vec<f32> = (0..4).map(|k| x0 + room * (k as f32 + 0.5)).collect();
    let doors: Vec<(f32, f32, f32)> = rooms.iter().map(|x| (x - 0.8, x + 0.8, y0 + 2.6)).collect();
    // Outer shell around rooms and corridor, then the corridor walls with doors and the walls between rooms.
    shell(&mut bp, Vec3::new(x0, y0, -109.0), Vec3::new(x1, y1, -91.0), 3.0, DWARF_DARK, DWARF_STONE, [&[], &[(cs, cn, y0 + 7.0)], &[], &[]]);
    slab(&mut bp, true, cn, cn + 0.6, x0, x1, y0, y1, &doors, DWARF_STONE, c);
    slab(&mut bp, true, cs - 0.6, cs, x0, x1, y0, y1, &doors, DWARF_STONE, c);
    for k in 1..4 {
        let x = x0 + room * k as f32;
        for (a, b) in [(cn + 0.6, -91.0), (-109.0, cs - 0.6)] {
            bp.cube(Vec3::new(x - 0.3, y0, a), Vec3::new(x + 0.3, y1, b), DWARF_STONE, true, c);
        }
    }
    let furs = [0x6a5038, 0x5a4a3a, 0x7a6048, 0x4a3a2e];
    for (k, &x) in rooms.iter().enumerate() {
        for (north, wall) in [(true, -91.0f32), (false, -109.0f32)] {
            let dir = if north { 1.0 } else { -1.0 };
            let floor = |dx: f32, dz: f32| Vec3::new(x + dx, y0, wall - dir * dz);
            let blanket = furs[(k + if north { 0 } else { 2 }) % furs.len()];
            // The bed lies with its head at the far wall.
            bp.prop(floor(-1.6, 1.15), Vec3::new(0.5, 0.3, 1.05), if north { std::f32::consts::PI } else { 0.0 }, PropShape::Bed { blanket }, true);
            blueprint::chest(&mut bp, floor(-1.6, 2.6), true);
            blueprint::table(&mut bp, floor(1.4, 1.0), 0.6, 0.4);
            blueprint::stool(&mut bp, floor(1.4, 1.9));
            blueprint::candle(&mut bp, floor(1.6, 1.0) + Vec3::Y * 0.79, FLAME);
            blueprint::rug(&mut bp, floor(0.2, 2.6), 1.0, 0.8, [0x6a1e1e, 0x1e3a5a, 0x3a5a2a][(rng.next_u64() % 3) as usize]);
            if rng.chance(0.5) {
                bp.prop(floor(2.3, 3.6), Vec3::new(1.0, 0.95, 0.25), if north { std::f32::consts::FRAC_PI_2 } else { -std::f32::consts::FRAC_PI_2 }, PropShape::WeaponRack, true);
            }
        }
    }
    for x in [-39.0f32, -27.0] {
        for (z, yaw) in [(cn - 0.15, std::f32::consts::PI), (cs + 0.15, 0.0)] {
            bp.prop(Vec3::new(x, y0 + 2.2, z), Vec3::new(0.2, 0.25, 0.1), yaw, PropShape::Torch, false);
        }
        bp.light(Vec3::new(x, y0 + 2.6, (cn + cs) / 2.0), FLAME, 9.0, true, true);
    }
    blueprint::rug(&mut bp, Vec3::new((x0 + x1) / 2.0, y0, (cn + cs) / 2.0), 11.0, 1.2, 0x4a2a1e);
    bp
}

/// The mine: rough rock, timber sets, rails with ore carts, glowing crystals, and a bridge over a lava chasm.
fn mine(seed: u64) -> Blueprint {
    let mut rng = Rng::new(seed ^ 0x313E);
    let mut bp = Blueprint::default();
    let c = PartKind::Cave;
    let (y0, y1) = (-DEPTH, -4.0f32);
    let (lo, hi) = (Vec3::new(18.0, y0, -108.0), Vec3::new(62.0, y1, -92.0));
    let (gap0, gap1) = (38.0f32, 46.0f32);
    // Shell without its floor across the chasm.
    bp.cube(Vec3::new(lo.x - 3.0, y1, lo.z - 3.0), Vec3::new(hi.x + 3.0, y1 + 1.5, hi.z + 3.0), MINE_ROCK, true, c);
    slab(&mut bp, false, lo.x - 3.0, lo.x, lo.z, hi.z, y0 - 14.0, y1, &[(-103.0, -97.0, y0 + 7.0)], MINE_ROCK, c);
    slab(&mut bp, false, hi.x, hi.x + 3.0, lo.z, hi.z, y0 - 14.0, y1, &[], MINE_ROCK, c);
    slab(&mut bp, true, lo.z - 3.0, lo.z, lo.x - 3.0, hi.x + 3.0, y0 - 14.0, y1, &[], MINE_ROCK, c);
    slab(&mut bp, true, hi.z, hi.z + 3.0, lo.x - 3.0, hi.x + 3.0, y0 - 14.0, y1, &[], MINE_ROCK, c);
    for (a, b) in [(lo.x, gap0), (gap1, hi.x)] {
        bp.cube(Vec3::new(a, y0 - 1.0, lo.z), Vec3::new(b, y0, hi.z), MINE_ROCK, true, c);
    }
    // The chasm: rock walls down to a lake of lava.
    bp.cube(Vec3::new(gap0, y0 - 13.0, lo.z), Vec3::new(gap1, y0 - 12.0, hi.z), MINE_ROCK, true, c);
    bp.cube(Vec3::new(gap0, y0 - 12.0, lo.z), Vec3::new(gap1, y0 - 11.6, hi.z), LAVA, false, c);
    for x in [gap0 - 1.0, gap1] {
        bp.cube(Vec3::new(x, y0 - 12.0, lo.z), Vec3::new(x + 1.0, y0 - 1.0, hi.z), MINE_ROCK, true, c);
    }
    for z in [-104.0f32, -96.0] {
        bp.light(Vec3::new(42.0, y0 - 8.0, z), LAVA_LIGHT, 14.0, true, true);
    }
    // A stone bridge with solid rails over it.
    bp.cube(Vec3::new(gap0 - 0.2, y0 - 1.2, -101.4), Vec3::new(gap1 + 0.2, y0, -98.6), DWARF_STONE, true, c);
    for z in [-101.4f32, -98.6] {
        bp.cube(Vec3::new(gap0, y0 + 0.9, z - 0.12), Vec3::new(gap1, y0 + 1.05, z + 0.12), IRON, true, c);
        let mut x = gap0;
        while x <= gap1 + 0.01 {
            bp.cube(Vec3::new(x - 0.08, y0, z - 0.08), Vec3::new(x + 0.08, y0 + 0.95, z + 0.08), IRON, true, c);
            x += 1.6;
        }
    }
    // Timber sets, rails and sleepers, carts.
    let mut x = lo.x + 3.0;
    while x < hi.x - 1.0 {
        if !(gap0 - 1.0..gap1 + 1.0).contains(&x) {
            for z in [lo.z + 0.3, hi.z - 0.3] {
                bp.cube(Vec3::new(x - 0.15, y0, z - 0.15), Vec3::new(x + 0.15, y1 - 0.4, z + 0.15), DARK_WOOD, true, c);
            }
            bp.cube(Vec3::new(x - 0.18, y1 - 0.4, lo.z), Vec3::new(x + 0.18, y1, hi.z), DARK_WOOD, false, c);
        }
        x += 6.0;
    }
    let mut x = lo.x + 0.3;
    while x < hi.x - 0.5 {
        bp.cube(Vec3::new(x - 0.1, y0 - 0.05, -100.75), Vec3::new(x + 0.1, y0 + 0.08, -99.25), DARK_WOOD, false, c);
        x += 0.6;
    }
    for z in [-100.5f32, -99.5] {
        bp.cube(Vec3::new(lo.x, y0 + 0.08, z - 0.04), Vec3::new(hi.x - 0.5, y0 + 0.16, z + 0.04), IRON, false, c);
    }
    for x in [28.0f32, 54.0] {
        bp.prop(Vec3::new(x, y0 + 0.16, -100.0), Vec3::new(0.8, 0.5, 0.55), std::f32::consts::FRAC_PI_2, PropShape::OreCart, true);
    }
    // Crystals in the walls, lighting the rock.
    let colors = [(0x5ad0ff, [0.35, 0.8, 1.0]), (0xb070ff, [0.7, 0.45, 1.0]), (0x60ffb0, [0.4, 1.0, 0.7])];
    for (k, (x, z)) in [(24.0f32, -92.6f32), (33.0, -107.4), (50.0, -92.6), (58.5, -107.4), (60.5, -95.0)].into_iter().enumerate() {
        let (color, light) = colors[(k + (rng.next_u64() % 3) as usize) % 3];
        let y = y0 + rng.range(0.0, 3.0);
        bp.prop(Vec3::new(x, y, z), Vec3::splat(0.5), rng.range(0.0, 6.0), PropShape::Crystal { color }, false);
        bp.light(Vec3::new(x, y + 1.0, z + if z < -100.0 { 1.0 } else { -1.0 }), light, 8.0, true, false);
    }
    // The face being worked: ore, gold in the rock, a lantern.
    bp.prop(Vec3::new(59.5, y0, -96.0), Vec3::new(1.1, 0.6, 1.1), 0.0, PropShape::OrePile, true);
    for k in 0..14 {
        let p = Vec3::new(hi.x - 0.02, y0 + rng.range(0.5, 6.5), rng.range(lo.z + 1.0, hi.z - 1.0));
        bp.deco(p, Vec3::new(0.04, rng.range(0.05, 0.12), rng.range(0.05, 0.15)), if k % 3 == 0 { 0x9ab0c0 } else { GOLD });
    }
    bp.prop(Vec3::new(21.5, y0, -95.5), Vec3::new(1.2, 0.5, 0.6), 0.2, PropShape::LogPile, true);
    blueprint::crate_box(&mut bp, Vec3::new(21.0, y0, -106.8), 0.1);
    blueprint::crate_box(&mut bp, Vec3::new(21.8, y0, -107.0), -0.3);
    blueprint::sack(&mut bp, Vec3::new(23.0, y0, -107.2));
    for x in [26.0f32, 52.0] {
        blueprint::hanging_lantern(&mut bp, Vec3::new(x, y1 - 0.4, -100.0), 9.0);
    }
    bp
}

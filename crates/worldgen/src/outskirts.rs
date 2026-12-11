//! What is built around a town: a stone wall on a ring with round towers and a gatehouse where each street
//! leaves, dirt roads out of the gates, a stone bridge over the nearest river and a mine dug into a nearby hill.

use std::f64::consts::TAU;

use glam::{DVec2, DVec3};

use crate::map::{NO_WATER, WorldMap};
use crate::noise::smoothstep;
use crate::settlement::{Layout, Road, Structure, StructureKind};

/// Distance between towers along the wall.
const TOWER_SPACING: f64 = 42.0;
/// Half the room a tower and a gatehouse take along the wall.
const TOWER_HALF: f64 = 3.8;
const GATE_HALF: f64 = 6.4;
/// The wall is built in pieces about this long, each standing on its own ground.
const WALL_PIECE: f64 = 4.0;
/// Wall thickness, for checking the ground on both faces.
const WALL_FACES: f64 = 1.6;
/// Rivers wider than this get no bridge.
const MAX_BRIDGE_WATER: f64 = 44.0;

fn dir(a: f64) -> DVec2 {
    DVec2::new(a.cos(), a.sin())
}

fn angle_of(v: DVec2) -> f64 {
    v.y.atan2(v.x).rem_euclid(TAU)
}

fn angle_gap(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(TAU);
    d.min(TAU - d)
}

/// Water stands above the ground here (or it is off the map).
fn wet(map: &WorldMap, p: DVec2) -> bool {
    !map.in_bounds(p.x, p.y) || map.water_at(p.x, p.y).is_some_and(|w| w > map.height_at(p.x, p.y) - 0.3)
}

fn h(map: &WorldMap, p: DVec2) -> f32 {
    map.height_at(p.x, p.y)
}

/// Yaw that turns a local +z axis to point along `v` (x, z).
fn yaw_z(v: DVec2) -> f32 {
    v.x.atan2(v.y) as f32
}

/// Yaw that turns a local +x axis to point along `v` (x, z).
fn yaw_x(v: DVec2) -> f32 {
    (-v.y).atan2(v.x) as f32
}

#[derive(Clone, Copy)]
struct Gate {
    angle: f64,
    at: DVec2,
    out: DVec2,
}

/// Builds the wall, gates, bridge and mine and their roads. Returns each gate and its outward direction.
pub(crate) fn build(lay: &mut Layout, polylines: &[Vec<DVec2>]) -> Vec<(DVec2, DVec2)> {
    let center = lay.town.center;
    let mut reach = lay.town.plaza_radius + 20.0;
    for b in &lay.town.buildings {
        for c in b.corners(0.0) {
            reach = reach.max(c.distance(center) + 9.0);
        }
    }
    for line in polylines {
        if let Some(end) = line.last() {
            reach = reach.max(end.distance(center) + 6.0);
        }
    }
    let radius = reach.min(lay.town.radius + 30.0);
    lay.town.wall_radius = radius;

    // A gate where each street meets the wall, and a road on out of it.
    let mut gates: Vec<Gate> = Vec::new();
    for line in polylines {
        let Some(&end) = line.last() else { continue };
        let angle = angle_of(end - center);
        if gates.iter().any(|g| angle_gap(g.angle, angle) * radius < 2.0 * GATE_HALF + 8.0) {
            continue;
        }
        let at = center + dir(angle) * radius;
        let blocked = (0..=10).any(|k| {
            let p = end.lerp(at, k as f64 / 10.0);
            lay.town.buildings.iter().any(|b| b.contains(p.x, p.y, 0.6))
        });
        if wet(lay.map, at) || blocked || (h(lay.map, at) - h(lay.map, end)).abs() > 6.0 {
            continue;
        }
        lay.town.roads.push(Road { a: end, b: at, paved: true, shown: true });
        let out = dir(angle);
        let mut p = at;
        for _ in 0..3 {
            let q = p + out * 12.0;
            if wet(lay.map, q) {
                break;
            }
            lay.town.roads.push(Road { a: p, b: q, paved: false, shown: true });
            p = q;
        }
        gates.push(Gate { angle, at, out });
    }

    let bridge = find_bridge(lay.map, center, radius);
    let mine = find_mine(lay.map, center, radius, bridge.map(|b| (b.0 + b.1) / 2.0));

    // Gatehouses, then towers spaced around the ring where there is room, then the wall between them.
    let mut nodes: Vec<(f64, f64)> = Vec::new();
    for g in &gates {
        let y = h(lay.map, g.at);
        let side = DVec2::new(-g.out.y, g.out.x);
        let mut low = 0.0f32;
        for (s, t) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0), (0.0, 0.0), (-1.0, 0.0), (1.0, 0.0)] {
            let p = g.at + side * (s * GATE_HALF) + g.out * (t * 3.2);
            low = low.min(h(lay.map, p) - y);
        }
        let seed = lay.rng.next_u64();
        lay.town.structures.push(Structure { kind: StructureKind::Gate { low }, pos: DVec3::new(g.at.x, y as f64, g.at.y), yaw: yaw_z(g.out), seed });
        nodes.push((g.angle, GATE_HALF));
    }
    let count = ((TAU * radius / TOWER_SPACING).round() as usize).max(8);
    let base = lay.rng.range(0.0, TAU as f32) as f64;
    for k in 0..count {
        let angle = (base + k as f64 / count as f64 * TAU).rem_euclid(TAU);
        if gates.iter().any(|g| angle_gap(g.angle, angle) * radius < GATE_HALF + TOWER_HALF + 8.0) {
            continue;
        }
        let at = center + dir(angle) * radius;
        let seed = lay.rng.next_u64();
        let roofed = lay.rng.chance(0.5);
        if wet(lay.map, at) {
            continue;
        }
        let y = h(lay.map, at);
        let low = (0..8)
            .map(|d| {
                let p = at + dir(d as f64 / 8.0 * TAU) * (TOWER_HALF + 0.4);
                h(lay.map, p) - y
            })
            .fold(0.0f32, f32::min);
        lay.town.structures.push(Structure { kind: StructureKind::Tower { low, roofed }, pos: DVec3::new(at.x, y as f64, at.y), yaw: yaw_z(dir(angle)), seed });
        nodes.push((angle, TOWER_HALF));
    }
    nodes.sort_by(|a, b| a.0.total_cmp(&b.0));
    for i in 0..nodes.len() {
        let (a0, h0) = nodes[i];
        let (a1, h1) = nodes[(i + 1) % nodes.len()];
        let (p, q) = (center + dir(a0) * radius, center + dir(a1) * radius);
        let d = (q - p).normalize();
        let (mut start, mut end) = (p + d * (h0 - 0.4), q - d * (h1 - 0.4));
        let mut along = (end - start).normalize();
        // Local +z must face out of town.
        if DVec2::new(-along.y, along.x).dot((start + end) / 2.0 - center) < 0.0 {
            std::mem::swap(&mut start, &mut end);
            along = -along;
        }
        let length = start.distance(end);
        if length < 1.0 {
            continue;
        }
        let out = DVec2::new(-along.y, along.x);
        let y0 = h(lay.map, start);
        let n = (length / WALL_PIECE).ceil() as usize;
        let piece = length / n as f64;
        let pieces = (0..n)
            .map(|j| {
                let mut hs = Vec::new();
                for f in [0.1, 0.5, 0.9] {
                    for s in [-WALL_FACES, WALL_FACES] {
                        let p = start + along * ((j as f64 + f) * piece) + out * s;
                        if wet(lay.map, p) {
                            return None;
                        }
                        hs.push(h(lay.map, p) - y0);
                    }
                }
                let low = hs.iter().copied().fold(f32::MAX, f32::min);
                let mean = hs.iter().sum::<f32>() / hs.len() as f32;
                Some((low, mean))
            })
            .collect();
        let seed = lay.rng.next_u64();
        lay.town.structures.push(Structure {
            kind: StructureKind::Wall { length: length as f32, pieces },
            pos: DVec3::new(start.x, y0 as f64, start.y),
            yaw: yaw_x(along),
            seed,
        });
    }

    if let Some((a, b, along)) = bridge {
        let seed = lay.rng.next_u64();
        if let Some(s) = bridge_between(lay.map, a, b, seed) {
            lay.town.structures.push(s);
        }
        if let Some(g) = nearest_gate(&gates, center, a) {
            road_to(lay, center, radius, g, a - along * 10.0);
            lay.town.roads.push(Road { a: a - along * 10.0, b: a, paved: false, shown: true });
        }
        let mut p = b;
        for _ in 0..3 {
            let q = p + along * 10.0;
            if wet(lay.map, q) {
                break;
            }
            lay.town.roads.push(Road { a: p, b: q, paved: false, shown: true });
            p = q;
        }
    }

    if let Some((at, out)) = mine {
        let seed = lay.rng.next_u64();
        let y = h(lay.map, at);
        lay.town.structures.push(Structure { kind: StructureKind::Mine, pos: DVec3::new(at.x, y as f64, at.y), yaw: yaw_z(out), seed });
        if let Some(g) = nearest_gate(&gates, center, at) {
            road_to(lay, center, radius, g, at + out * 12.0);
        }
    }

    gates.iter().map(|g| (g.at, g.out)).collect()
}

/// A stone bridge from one dry bank `a` to the other `b`, over the water between (a river, or the river at the
/// bottom of a gorge, when the bridge stands high on its arches).
pub(crate) fn bridge_between(map: &WorldMap, a: DVec2, b: DVec2, seed: u64) -> Option<Structure> {
    let along = (b - a).normalize_or_zero();
    if along == DVec2::ZERO {
        return None;
    }
    // Rest a little on each bank.
    let (a, b) = (a - along * 2.0, b + along * 2.0);
    let length = a.distance(b);
    let water = (0..=40).map(|k| a.lerp(b, k as f64 / 40.0)).map(|p| map.water_at(p.x, p.y).unwrap_or(NO_WATER)).fold(NO_WATER, f32::max);
    if water <= NO_WATER {
        return None;
    }
    let mid = (a + b) / 2.0;
    let samples = length.ceil() as usize + 1;
    let ground: Vec<f32> = (0..samples)
        .map(|k| {
            let p = a + along * (k as f64).min(length);
            let g = h(map, p);
            if wet(map, p) { g.min(water - 1.5) - water } else { g - water }
        })
        .collect();
    let wet_at: Vec<f64> = (0..samples).filter(|&k| wet(map, a + along * (k as f64).min(length))).map(|k| k as f64 - length / 2.0).collect();
    let wet_range = (*wet_at.first().unwrap_or(&-2.0) as f32, *wet_at.last().unwrap_or(&2.0) as f32);
    Some(Structure { kind: StructureKind::Bridge { length: length as f32, ground, wet: wet_range }, pos: DVec3::new(mid.x, water as f64, mid.y), yaw: yaw_z(along), seed })
}

fn nearest_gate(gates: &[Gate], center: DVec2, to: DVec2) -> Option<Gate> {
    let a = angle_of(to - center);
    gates.iter().copied().min_by(|x, y| angle_gap(x.angle, a).total_cmp(&angle_gap(y.angle, a)))
}

/// A dirt road from a gate to a point outside the wall, going around the town on a ring if it has to.
fn road_to(lay: &mut Layout, center: DVec2, radius: f64, gate: Gate, target: DVec2) {
    let ring = radius + 18.0;
    let mut p = gate.at + gate.out * 12.0;
    let goal = angle_of(target - center);
    let mut a = gate.angle;
    let turn = {
        let d = (goal - a).rem_euclid(TAU);
        if d < std::f64::consts::PI { 1.0 } else { -1.0 }
    };
    // Step around the ring until the target is roughly straight out.
    for _ in 0..80 {
        if angle_gap(a, goal) < 0.25 || target.distance(center) < ring {
            break;
        }
        a += turn * 0.12;
        let q = center + dir(a) * ring;
        lay.town.roads.push(Road { a: p, b: q, paved: false, shown: true });
        p = q;
    }
    lay.town.roads.push(Road { a: p, b: target, paved: false, shown: true });
}

/// The shortest crossing of a river near the town: the two dry ends and the direction from one to the other.
fn find_bridge(map: &WorldMap, center: DVec2, radius: f64) -> Option<(DVec2, DVec2, DVec2)> {
    let mut best: Option<(f64, (DVec2, DVec2, DVec2))> = None;
    for k in 0..72 {
        let angle = k as f64 / 72.0 * TAU;
        let out = dir(angle);
        // Walk out until the water starts.
        let mut shore = None;
        let mut s = radius + 12.0;
        while s < radius + 280.0 {
            if wet(map, center + out * s) {
                shore = Some(s - 3.0);
                break;
            }
            s += 3.0;
        }
        let Some(s) = shore else { continue };
        let bank = center + out * s;
        if wet(map, bank) {
            continue;
        }
        // Try a few headings across and keep the shortest.
        for t in -4..=4 {
            let d = dir(angle + t as f64 * 0.26);
            let mut far = None;
            let mut seen_water = false;
            let mut u = 1.0;
            while u < MAX_BRIDGE_WATER + 6.0 {
                let p = bank + d * u;
                if wet(map, p) {
                    seen_water = true;
                } else if seen_water {
                    far = Some(u);
                    break;
                }
                u += 1.0;
            }
            let Some(u) = far else { continue };
            // Solid ground beyond the far bank, and both ends outside the wall.
            let (a, b) = (bank - d * 5.0, bank + d * (u + 5.0));
            if wet(map, b) || wet(map, a) || wet(map, b + d * 4.0) || a.distance(center) < radius + 10.0 {
                continue;
            }
            let score = s - radius + 3.0 * u;
            if best.is_none_or(|(bs, _)| score < bs) {
                best = Some((score, (a, b, d)));
            }
        }
    }
    best.map(|(_, v)| v)
}

/// A place at the foot of a steep hill outside the wall, and the direction a mine there would face (downhill).
fn find_mine(map: &WorldMap, center: DVec2, radius: f64, avoid: Option<DVec2>) -> Option<(DVec2, DVec2)> {
    let mut r = radius + 35.0;
    while r < radius + 400.0 {
        for k in 0..72 {
            let p = center + dir(k as f64 / 72.0 * TAU + r * 0.01) * r;
            if !map.in_bounds(p.x, p.y) || wet(map, p) || avoid.is_some_and(|a| a.distance(p) < 50.0) {
                continue;
            }
            let gx = h(map, p + DVec2::X * 5.0) - h(map, p - DVec2::X * 5.0);
            let gz = h(map, p + DVec2::Y * 5.0) - h(map, p - DVec2::Y * 5.0);
            let grad = DVec2::new(gx as f64, gz as f64) / 10.0;
            if grad.length() < 0.25 {
                continue;
            }
            let up = grad.normalize();
            let side = DVec2::new(-up.y, up.x);
            let h0 = h(map, p);
            let rise = h(map, p + up * 12.0) - h0;
            let near = h(map, p + up * 6.0) - h0;
            let front = h(map, p - up * 9.0) - h0;
            let level_sides = [-4.0, 4.0].iter().all(|s| (h(map, p + side * *s) - h0).abs() < 1.8);
            let dry_around = (0..8).all(|d| !wet(map, p + dir(d as f64 / 8.0 * TAU) * 14.0));
            if rise > 5.0 && near > 2.0 && (-3.5..1.0).contains(&front) && level_sides && dry_around {
                return Some((p, -up));
            }
        }
        r += 12.0;
    }
    None
}

/// Levels the ground in front of each mine and pulls the hill back from its entrance.
pub(crate) fn carve(map: &mut WorldMap) {
    let mines: Vec<Structure> = map.settlements.iter().flat_map(|s| s.structures.iter()).filter(|s| matches!(s.kind, StructureKind::Mine)).cloned().collect();
    let cell = map.cfg.cell as f64;
    for m in mines {
        let target = m.pos.y as f32 - 0.15;
        let (sin, cos) = (m.yaw as f64).sin_cos();
        let reach = 26.0;
        let (i0, i1) = (((m.pos.x - reach) / cell).max(0.0) as usize, ((m.pos.x + reach) / cell) as usize);
        let (j0, j1) = (((m.pos.z - reach) / cell).max(0.0) as usize, ((m.pos.z + reach) / cell) as usize);
        for j in j0..=j1.min(map.n - 1) {
            for i in i0..=i1.min(map.n - 1) {
                let (dx, dz) = (i as f64 * cell - m.pos.x, j as f64 * cell - m.pos.z);
                // Into the mine's frame: x across, z out of the hill.
                let (lx, lz) = (dx * cos - dz * sin, dx * sin + dz * cos);
                let across = 1.0 - smoothstep(6.0, 12.0, lx.abs() as f32);
                // Only in front of the portal; the hill behind it stays.
                let along = smoothstep(1.0, 5.0, lz as f32) * (1.0 - smoothstep(14.0, 24.0, lz as f32));
                let w = across * along;
                let k = map.idx(i, j);
                if map.water[k] > NO_WATER || w <= 0.0 {
                    continue;
                }
                map.height[k] += (target - map.height[k]) * w;
            }
        }
    }
}

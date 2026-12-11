//! Ground marks: roads, streets, plazas, paths and trampled yards, painted into the terrain surface itself.
//!
//! Everything that lies flat on the ground is described here as a list of segments (with a half width) and discs,
//! collected from towns, elven cities, orc camps and goblin coves, with a grid to find the ones near a point. The
//! terrain carries, per vertex, where it lies relative to the nearest mark (`frame`), and the shader decides per
//! pixel what is road. Distances to a straight line change linearly, so they interpolate exactly across a terrain
//! triangle of any size: edges stay sharp at every level of detail and nothing floats above or sinks under the
//! ground.

use std::collections::HashMap;

use glam::{DVec2, Vec3};

use crate::map::WorldMap;
use crate::rng::{hash3, unit};
use crate::settlement::ROAD_WIDTH;

/// What a mark is made of. The shader picks color, material and how ragged the edge is from this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MarkKind {
    /// Town streets and the plaza.
    Cobble = 1,
    /// Dirt roads outside the walls, with wheel ruts.
    DirtRoad = 2,
    /// Trampled earth in orc camps.
    Earth = 3,
    /// Pale flagstones in elven cities.
    Flagstone = 4,
    /// Goblin mud.
    Mud = 5,
    /// A worn footpath from a door to the street, and mountain trails.
    Footpath = 6,
    /// A ploughed field: furrows along its length, with a crop on the ridges.
    Field = 7,
}

#[derive(Debug, Clone, Copy)]
pub struct GroundMark {
    pub a: DVec2,
    pub b: DVec2,
    /// Half the width for segments, the radius for discs.
    pub half: f32,
    pub kind: MarkKind,
    /// A disc around `a` rather than a segment.
    pub disc: bool,
}

impl GroundMark {
    fn seg(a: DVec2, b: DVec2, half: f32, kind: MarkKind) -> Self {
        Self { a, b, half, kind, disc: false }
    }

    fn disc(c: DVec2, r: f32, kind: MarkKind) -> Self {
        Self { a: c, b: c, half: r, kind, disc: true }
    }

    /// Signed distance from a point to the mark's edge: below zero inside.
    pub fn distance(&self, p: DVec2) -> f64 {
        if self.disc {
            return p.distance(self.a) - self.half as f64;
        }
        let ab = self.b - self.a;
        let t = ((p - self.a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
        (self.a + ab * t).distance(p) - self.half as f64
    }

    /// The mark's frame at a point, for a terrain vertex: (across, along, length, kind * 16 + half width).
    /// For a segment `across` is the signed distance from its center line and `along` the distance from `a`
    /// towards `b`; both are linear in the point. A disc gives its signed distance in `across` and a length
    /// below zero.
    pub fn frame(&self, p: DVec2) -> [f32; 4] {
        let code = self.kind as u8 as f32 * 16.0 + self.half.min(15.9);
        if self.disc {
            return [(p.distance(self.a) - self.half as f64) as f32, 0.0, -1.0, code];
        }
        let ab = self.b - self.a;
        let len = ab.length().max(1e-6);
        let d = ab / len;
        let q = p - self.a;
        [(d.x * q.y - d.y * q.x) as f32, q.dot(d) as f32, len as f32, code]
    }
}

const CELL: f64 = 32.0;

/// All ground marks in a world and a grid over them.
#[derive(Debug, Clone, Default)]
pub struct Marks {
    pub list: Vec<GroundMark>,
    grid: HashMap<(i32, i32), Vec<u32>>,
}

impl Marks {
    fn new(list: Vec<GroundMark>) -> Self {
        let mut grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (k, m) in list.iter().enumerate() {
            let pad = m.half as f64 + 4.0;
            let (lo, hi) = (m.a.min(m.b) - DVec2::splat(pad), m.a.max(m.b) + DVec2::splat(pad));
            for gz in (lo.y / CELL).floor() as i32..=(hi.y / CELL).floor() as i32 {
                for gx in (lo.x / CELL).floor() as i32..=(hi.x / CELL).floor() as i32 {
                    grid.entry((gx, gz)).or_default().push(k as u32);
                }
            }
        }
        Self { list, grid }
    }

    fn near(&self, p: DVec2) -> impl Iterator<Item = &GroundMark> {
        let key = ((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32);
        self.grid.get(&key).into_iter().flatten().map(|&k| &self.list[k as usize])
    }

    /// The mark nearest a point (most inside it), if one is within `reach` meters of its edge.
    pub fn nearest(&self, p: DVec2, reach: f64) -> Option<&GroundMark> {
        self.near(p).map(|m| (m, m.distance(p))).filter(|(_, d)| *d < reach).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(m, _)| m)
    }

    /// The two marks nearest a point within `reach` of their edges, nearest first.
    pub fn two_nearest(&self, p: DVec2, reach: f64) -> [Option<&GroundMark>; 2] {
        let mut best: [Option<(&GroundMark, f64)>; 2] = [None, None];
        for m in self.near(p) {
            let d = m.distance(p);
            if d >= reach {
                continue;
            }
            if best[0].is_none_or(|(_, b)| d < b) {
                best[1] = best[0];
                best[0] = Some((m, d));
            } else if best[1].is_none_or(|(_, b)| d < b) {
                best[1] = Some((m, d));
            }
        }
        best.map(|b| b.map(|(m, _)| m))
    }

    /// The nearest mark of one kind.
    pub fn nearest_of(&self, p: DVec2, kind: MarkKind) -> Option<&GroundMark> {
        self.near(p).filter(|m| m.kind == kind).min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
    }

    /// True if a point is on a mark or within `margin` of one.
    pub fn covers(&self, x: f64, z: f64, margin: f64) -> bool {
        let p = DVec2::new(x, z);
        self.near(p).any(|m| m.distance(p) < margin)
    }
}

/// Collects every mark in the world: once the towns, cities, camps and coves are laid out.
pub fn build(map: &WorldMap) -> Marks {
    let mut list = Vec::new();
    for town in &map.settlements {
        for f in &town.fields {
            // Segments paint a half width past each end, so the ends come in by that much.
            let along = f.dir * (f.length / 2.0 - f.half).max(0.5);
            list.push(GroundMark::seg(f.center - along, f.center + along, f.half.min(15.5) as f32, MarkKind::Field));
        }
        for r in &town.roads {
            if r.a.distance(r.b) < 0.01 || !r.shown {
                continue;
            }
            let kind = if r.paved { MarkKind::Cobble } else { MarkKind::DirtRoad };
            list.push(GroundMark::seg(r.a, r.b, ROAD_WIDTH / 2.0, kind));
        }
        if town.wall_radius > 0.0 {
            list.push(GroundMark::disc(town.center, town.plaza_radius as f32, MarkKind::Cobble));
        }
        // Footpaths worn from each door to the nearest street, wandering a little.
        for bld in &town.buildings {
            let front = bld.to_world(Vec3::new(0.0, 0.0, bld.depth / 2.0 + 0.4));
            let from = DVec2::new(front.x, front.z);
            let nearest = town
                .roads
                .iter()
                .map(|r| {
                    let ab = r.b - r.a;
                    let t = ((from - r.a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
                    r.a + ab * t
                })
                .min_by(|p, q| p.distance(from).total_cmp(&q.distance(from)));
            let Some(to) = nearest else { continue };
            let len = from.distance(to);
            if !(1.0..14.0).contains(&len) {
                continue;
            }
            let dir = (to - from) / len;
            let side = DVec2::new(-dir.y, dir.x);
            let n = (len / 2.5).ceil().max(1.0) as i32;
            let wobble = |k: i32| if k == 0 || k == n { 0.0 } else { (unit(hash3(bld.seed, k as i64, 3)) as f64 - 0.5) * 0.6 };
            let pts: Vec<DVec2> = (0..=n).map(|k| from + dir * (len * k as f64 / n as f64) + side * wobble(k)).collect();
            for w in pts.windows(2) {
                list.push(GroundMark::seg(w[0], w[1], 0.6, MarkKind::Footpath));
            }
        }
    }
    for c in &map.cities {
        for &(a, b) in &c.paths {
            list.push(GroundMark::seg(a, b, 1.6, MarkKind::Flagstone));
        }
    }
    for w in &map.warcamps {
        for &(a, b) in &w.paths {
            list.push(GroundMark::seg(a, b, 1.7, MarkKind::Earth));
        }
        list.push(GroundMark::disc(DVec2::new(w.center.x, w.center.z), 9.5, MarkKind::Earth));
    }
    for c in &map.coves {
        for &(a, b) in &c.paths {
            list.push(GroundMark::seg(a, b, 1.3, MarkKind::Mud));
        }
    }
    for r in &map.roads.routes {
        for (a, b) in r.segments() {
            if a.distance(b) > 0.01 {
                list.push(GroundMark::seg(a, b, r.kind.half(), r.kind.mark()));
            }
        }
    }
    Marks::new(list)
}

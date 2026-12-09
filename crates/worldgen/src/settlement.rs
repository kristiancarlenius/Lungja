use glam::{DVec2, DVec3, Vec2};

use crate::biome::Biome;
use crate::map::{NO_WATER, WorldMap};
use crate::names;
use crate::noise::smoothstep;
use crate::rng::Rng;

pub const ROAD_WIDTH: f32 = 5.0;

/// The look of a house. Each has its own size, number of floors and roof.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HouseStyle {
    /// One storey, timber framed, mostly thatched.
    Cottage,
    /// Narrow and deep, two storeys with an overhanging upper floor and its gable to the street.
    Townhouse,
    /// Long and low under a hipped roof, walls of dark boards.
    Longhouse,
    /// Large: stone below and timber above, a hipped roof with dormers.
    Manor,
}

impl HouseStyle {
    pub const ALL: [HouseStyle; 4] = [HouseStyle::Cottage, HouseStyle::Townhouse, HouseStyle::Longhouse, HouseStyle::Manor];

    fn pick(rng: &mut Rng) -> Self {
        Self::ALL[rng.weighted(&[0.4, 0.3, 0.15, 0.15]).unwrap_or(0)]
    }

    /// Width (along the street) and depth.
    pub fn size(self, rng: &mut Rng) -> (f32, f32) {
        match self {
            HouseStyle::Cottage => (rng.range(7.0, 9.0).round(), rng.range(6.0, 7.0).round()),
            HouseStyle::Townhouse => (rng.range(6.0, 7.0).round(), rng.range(8.0, 9.5).round()),
            HouseStyle::Longhouse => (rng.range(13.0, 15.0).round(), rng.range(6.0, 7.0).round()),
            HouseStyle::Manor => (rng.range(11.0, 12.5).round(), rng.range(9.0, 10.0).round()),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            HouseStyle::Cottage => "Cottage",
            HouseStyle::Townhouse => "Townhouse",
            HouseStyle::Longhouse => "Longhouse",
            HouseStyle::Manor => "Manor",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BuildingKind {
    House,
    Tavern,
    Smithy,
    Shop,
    Hall,
    Temple,
}

impl BuildingKind {
    pub fn name(self) -> &'static str {
        match self {
            BuildingKind::House => "House",
            BuildingKind::Tavern => "Tavern",
            BuildingKind::Smithy => "Smithy",
            BuildingKind::Shop => "General store",
            BuildingKind::Hall => "Town hall",
            BuildingKind::Temple => "Temple",
        }
    }

    fn size(self, style: HouseStyle, rng: &mut Rng) -> (f32, f32) {
        match self {
            BuildingKind::House => style.size(rng),
            BuildingKind::Tavern => (16.0, 11.0),
            BuildingKind::Smithy => (10.0, 9.0),
            BuildingKind::Shop => (10.0, 8.0),
            BuildingKind::Hall => (18.0, 13.0),
            BuildingKind::Temple => (12.0, 20.0),
        }
    }
}

/// A building's local frame: origin at the footprint center on the floor, +z is the front (door) side.
#[derive(Debug, Clone)]
pub struct Building {
    pub id: u32,
    pub kind: BuildingKind,
    /// Only used by houses.
    pub style: HouseStyle,
    pub pos: DVec3,
    pub yaw: f32,
    pub width: f32,
    pub depth: f32,
    pub foundation: f32,
    pub door_drop: f32,
    pub seed: u64,
}

impl Building {
    pub fn to_world(&self, local: glam::Vec3) -> DVec3 {
        self.pos + (glam::Quat::from_rotation_y(self.yaw) * local).as_dvec3()
    }

    pub(crate) fn corners(&self, margin: f32) -> [DVec2; 4] {
        let (hw, hd) = (self.width / 2.0 + margin, self.depth / 2.0 + margin);
        let rot = glam::Mat2::from_angle(-self.yaw);
        [(-hw, -hd), (hw, -hd), (hw, hd), (-hw, hd)].map(|(x, z)| {
            let v = rot * Vec2::new(x, z);
            DVec2::new(self.pos.x + v.x as f64, self.pos.z + v.y as f64)
        })
    }

    pub fn contains(&self, x: f64, z: f64, margin: f32) -> bool {
        let d = glam::Vec2::new((x - self.pos.x) as f32, (z - self.pos.z) as f32);
        let local = glam::Mat2::from_angle(self.yaw) * d;
        local.x.abs() <= self.width / 2.0 + margin && local.y.abs() <= self.depth / 2.0 + margin
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PropKind {
    Well,
    Stall,
    Lamp,
    Barrel,
    Crate,
    Bench,
}

#[derive(Debug, Clone)]
pub struct TownProp {
    pub kind: PropKind,
    /// Which of the kind's looks (a stall's cloth, for example).
    pub variant: u32,
    pub pos: DVec3,
    pub yaw: f32,
}

#[derive(Debug, Clone)]
pub struct Road {
    pub a: DVec2,
    pub b: DVec2,
    /// Cobbled inside the town walls, dirt outside.
    pub paved: bool,
}

/// Big pieces built around a town: its wall, towers and gates, a bridge over the nearest river and a mine.
/// Like buildings, the local frame is placed at `pos` and turned by `yaw`.
#[derive(Debug, Clone)]
pub struct Structure {
    pub kind: StructureKind,
    pub pos: DVec3,
    pub yaw: f32,
    pub seed: u64,
}

#[derive(Debug, Clone)]
pub enum StructureKind {
    /// A stretch of town wall from x = 0 to `length`, with +z facing out of town. Each piece covers an equal share
    /// of the length and holds the lowest and the average ground under it (relative to `pos`), or nothing where
    /// the wall stops for water.
    Wall { length: f32, pieces: Vec<Option<(f32, f32)>> },
    /// A round tower in the wall. `low` is the lowest ground around it, relative to `pos`.
    Tower { low: f32, roofed: bool },
    /// A gatehouse with the road passing through along z, +z facing out of town.
    Gate { low: f32 },
    /// A stone bridge along z from -length/2 to length/2, its origin on the water surface. `ground` is the bed or
    /// bank under it every meter from the start, and `wet` where the water is.
    Bridge { length: f32, ground: Vec<f32>, wet: (f32, f32) },
    /// A mine entrance dug into a hillside that rises towards -z.
    Mine,
}

impl Structure {
    pub fn to_world(&self, local: glam::Vec3) -> DVec3 {
        self.pos + (glam::Quat::from_rotation_y(self.yaw) * local).as_dvec3()
    }

    /// Trees and rocks keep this far away.
    fn clearance(&self) -> f64 {
        match &self.kind {
            StructureKind::Mine => 16.0,
            StructureKind::Bridge { length, .. } => *length as f64 / 2.0 + 6.0,
            _ => 0.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Settlement {
    pub name: String,
    pub center: DVec2,
    pub radius: f64,
    pub plaza_radius: f64,
    pub ground: f32,
    pub buildings: Vec<Building>,
    pub roads: Vec<Road>,
    pub props: Vec<TownProp>,
    pub structures: Vec<Structure>,
    /// Radius of the town wall's ring, 0 if there is none.
    pub wall_radius: f64,
}

fn seg_dist(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
    (a + ab * t - p).length()
}

impl Settlement {
    pub fn road_distance(&self, x: f64, z: f64) -> f64 {
        let p = DVec2::new(x, z);
        self.roads.iter().map(|r| seg_dist(p, r.a, r.b)).fold(f64::MAX, f64::min)
    }

    /// 1 in the town core, fading to 0 at the edge, and around the mine.
    pub fn influence(&self, x: f64, z: f64) -> f32 {
        let p = DVec2::new(x, z);
        let d = p.distance(self.center) as f32;
        let town = 1.0 - smoothstep(self.radius as f32 * 0.75, self.radius as f32 + 25.0, d);
        let mines = self
            .structures
            .iter()
            .filter(|s| matches!(s.kind, StructureKind::Mine))
            .map(|s| 1.0 - smoothstep(10.0, 24.0, DVec2::new(s.pos.x, s.pos.z).distance(p) as f32))
            .fold(0.0, f32::max);
        town.max(mines)
    }

    /// True where trees and rocks should not grow: the town, its wall, roads, the bridge and the mine.
    pub fn keeps_clear(&self, x: f64, z: f64) -> bool {
        let p = DVec2::new(x, z);
        let d = p.distance(self.center);
        if d < self.radius + 12.0 || (self.wall_radius > 0.0 && (d - self.wall_radius).abs() < 10.0) {
            return true;
        }
        if d > self.radius + 500.0 {
            return false;
        }
        self.road_distance(x, z) < ROAD_WIDTH as f64 / 2.0 + 1.5
            || self.structures.iter().any(|s| s.clearance() > 0.0 && DVec2::new(s.pos.x, s.pos.z).distance(p) < s.clearance())
    }
}

pub(crate) fn height_range(map: &WorldMap, pts: &[DVec2]) -> (f32, f32) {
    pts.iter().map(|p| map.height_at(p.x, p.y)).fold((f32::MAX, f32::MIN), |(lo, hi), h| (lo.min(h), hi.max(h)))
}

pub(crate) fn has_water(map: &WorldMap, p: DVec2) -> bool {
    !map.in_bounds(p.x, p.y) || map.water_at(p.x, p.y).is_some()
}

fn choose_site(map: &WorldMap) -> Option<DVec2> {
    let size = map.size() as f64;
    let mut best: Option<(f64, DVec2)> = None;
    let step = 32.0;
    let mut z = size * 0.2;
    while z < size * 0.8 {
        let mut x = size * 0.2;
        while x < size * 0.8 {
            let c = DVec2::new(x, z);
            x += step;
            if !matches!(map.biome_at(c.x, c.y), Biome::Grassland | Biome::Forest | Biome::Steppe | Biome::Taiga) {
                continue;
            }
            let h = map.base_height_at(c.x, c.y);
            if !(2.0..250.0).contains(&h) {
                continue;
            }
            let mut ring = vec![c];
            let mut wet = false;
            for r in [30.0, 60.0, 100.0] {
                for k in 0..12 {
                    let a = k as f64 / 12.0 * std::f64::consts::TAU;
                    let p = c + DVec2::new(a.cos(), a.sin()) * r;
                    if r < 80.0 && has_water(map, p) {
                        wet = true;
                    }
                    ring.push(p);
                }
            }
            if wet {
                continue;
            }
            let (lo, hi) = height_range(map, &ring);
            let mut near_water = false;
            for k in 0..16 {
                let a = k as f64 / 16.0 * std::f64::consts::TAU;
                if has_water(map, c + DVec2::new(a.cos(), a.sin()) * 160.0) {
                    near_water = true;
                }
            }
            let central = c.distance(DVec2::splat(size / 2.0)) / size;
            let score = -(hi - lo) as f64 + if near_water { 6.0 } else { 0.0 } - central * 20.0;
            if best.is_none_or(|(s, _)| score > s) {
                best = Some((score, c));
            }
        }
        z += step;
    }
    best.map(|(_, c)| c)
}

fn flatten(map: &mut WorldMap, center: DVec2, radius: f64) -> f32 {
    let mut sum = 0.0;
    let mut count = 0.0;
    for k in 0..24 {
        let a = k as f64 / 24.0 * std::f64::consts::TAU;
        for r in [0.0, 20.0, 40.0] {
            let p = center + DVec2::new(a.cos(), a.sin()) * r;
            sum += map.base_height_at(p.x, p.y);
            count += 1.0;
        }
    }
    let target = sum / count;
    let cell = map.cfg.cell as f64;
    let reach = radius + 40.0;
    let (i0, i1) = (((center.x - reach) / cell).max(0.0) as usize, ((center.x + reach) / cell) as usize);
    let (j0, j1) = (((center.y - reach) / cell).max(0.0) as usize, ((center.y + reach) / cell) as usize);
    for j in j0..=j1.min(map.n - 1) {
        for i in i0..=i1.min(map.n - 1) {
            let k = map.idx(i, j);
            if map.water[k] > NO_WATER {
                continue;
            }
            let d = DVec2::new(i as f64 * cell, j as f64 * cell).distance(center) as f32;
            let w = 1.0 - smoothstep(radius as f32 * 0.7, reach as f32, d);
            let h = map.height[k];
            map.height[k] = h + (target + (h - target) * 0.25 - h) * w;
        }
    }
    target
}

fn obb_overlap(a: &Building, b: &Building, margin: f32) -> bool {
    let ca = a.corners(margin);
    let cb = b.corners(margin);
    for poly in [&ca, &cb] {
        for i in 0..4 {
            let e = poly[(i + 1) % 4] - poly[i];
            let axis = DVec2::new(-e.y, e.x);
            let proj = |c: &[DVec2; 4]| c.iter().map(|p| p.dot(axis)).fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
            let (a0, a1) = proj(&ca);
            let (b0, b1) = proj(&cb);
            if a1 < b0 || b1 < a0 {
                return false;
            }
        }
    }
    true
}

pub(crate) struct Layout<'a> {
    pub map: &'a WorldMap,
    pub town: Settlement,
    pub rng: Rng,
    next_id: u32,
}

impl Layout<'_> {
    fn try_place(&mut self, kind: BuildingKind, style: HouseStyle, center: DVec2, yaw: f32, size: (f32, f32)) -> bool {
        let mut b = Building {
            id: self.next_id,
            kind,
            style,
            pos: DVec3::new(center.x, 0.0, center.y),
            yaw,
            width: size.0,
            depth: size.1,
            foundation: 0.0,
            door_drop: 0.0,
            seed: self.rng.next_u64(),
        };
        let corners = b.corners(0.0);
        let mut pts = corners.to_vec();
        pts.push(center);
        if pts.iter().any(|p| has_water(self.map, *p)) {
            return false;
        }
        let (lo, hi) = height_range(self.map, &pts);
        if hi - lo > 2.8 {
            return false;
        }
        if center.distance(self.town.center) < self.town.plaza_radius + 2.0 + (size.0.max(size.1) / 2.0) as f64 {
            return false;
        }
        for c in b.corners(0.6) {
            if self.town.road_distance(c.x, c.y) < ROAD_WIDTH as f64 / 2.0 || c.distance(self.town.center) < self.town.plaza_radius {
                return false;
            }
        }
        if self.town.buildings.iter().any(|o| obb_overlap(o, &b, 1.2)) {
            return false;
        }
        let floor = hi + 0.3;
        let front = b.to_world(glam::Vec3::new(0.0, 0.0, b.depth / 2.0 + 1.2));
        b.pos.y = floor as f64;
        b.foundation = floor - lo + 0.4;
        b.door_drop = (floor - self.map.height_at(front.x, front.z)).max(0.0);
        self.next_id += 1;
        self.town.buildings.push(b);
        true
    }
}

pub fn generate(map: &mut WorldMap) {
    let Some(center) = choose_site(map) else { return };
    let mut rng = Rng::new(map.cfg.seed ^ 0x70A1);
    let radius = 150.0;
    let ground = flatten(map, center, radius);
    let town = Settlement {
        name: names::town_name(&mut rng),
        center,
        radius,
        plaza_radius: 18.0,
        ground,
        buildings: Vec::new(),
        roads: Vec::new(),
        props: Vec::new(),
        structures: Vec::new(),
        wall_radius: 0.0,
    };
    map.settlements.push(town.clone());

    let mut lay = Layout { map, town, rng, next_id: 0 };

    let streets = 3 + (lay.rng.next_u64() % 2) as usize;
    let base = lay.rng.range(0.0, std::f32::consts::TAU) as f64;
    let mut angles = Vec::new();
    let mut polylines: Vec<Vec<DVec2>> = Vec::new();
    for k in 0..streets {
        let mut a = base + k as f64 / streets as f64 * std::f64::consts::TAU + lay.rng.range(-0.25, 0.25) as f64;
        angles.push(a);
        let mut p = center + DVec2::new(a.cos(), a.sin()) * lay.town.plaza_radius;
        let mut line = vec![center, p];
        for _ in 0..4 {
            a += lay.rng.range(-0.18, 0.18) as f64;
            let q = p + DVec2::new(a.cos(), a.sin()) * lay.rng.range(30.0, 36.0) as f64;
            if has_water(lay.map, q) || (lay.map.height_at(q.x, q.y) - lay.map.height_at(p.x, p.y)).abs() > 6.0 {
                break;
            }
            line.push(q);
            p = q;
        }
        for w in line.windows(2).skip(1) {
            lay.town.roads.push(Road { a: w[0], b: w[1], paved: true });
        }
        polylines.push(line);
    }

    let mut specials = vec![BuildingKind::Tavern, BuildingKind::Hall, BuildingKind::Temple, BuildingKind::Shop, BuildingKind::Smithy];
    let mut sorted = angles.clone();
    sorted.sort_by(f64::total_cmp);
    for i in 0..sorted.len() {
        let a0 = sorted[i];
        let a1 = if i + 1 < sorted.len() { sorted[i + 1] } else { sorted[0] + std::f64::consts::TAU };
        if a1 - a0 < 1.0 || specials.is_empty() {
            continue;
        }
        let mid = (a0 + a1) / 2.0;
        let kind = specials[0];
        let size = kind.size(HouseStyle::Cottage, &mut lay.rng);
        let dir = DVec2::new(mid.cos(), mid.sin());
        let dist = lay.town.plaza_radius + 3.5 + size.1 as f64 / 2.0;
        let yaw = (-dir.x).atan2(-dir.y) as f32;
        for extra in [0.0, 4.0, 8.0] {
            if lay.try_place(kind, HouseStyle::Cottage, center + dir * (dist + extra), yaw, size) {
                specials.remove(0);
                break;
            }
        }
    }

    for line in &polylines {
        let segs: Vec<(DVec2, DVec2)> = line.windows(2).skip(1).map(|w| (w[0], w[1])).collect();
        for side in [-1.0f64, 1.0] {
            for &(a, b) in &segs {
                let len = a.distance(b);
                let t = (b - a) / len;
                let normal = DVec2::new(-t.y, t.x) * side;
                let mut s = 3.0;
                while s < len - 2.0 {
                    let kind = specials.first().copied().unwrap_or(BuildingKind::House);
                    let style = if kind == BuildingKind::House { HouseStyle::pick(&mut lay.rng) } else { HouseStyle::Cottage };
                    let size = kind.size(style, &mut lay.rng);
                    let p = a + t * (s + size.0 as f64 / 2.0);
                    let c = p + normal * (ROAD_WIDTH as f64 / 2.0 + 3.0 + size.1 as f64 / 2.0 + 0.5);
                    let yaw = (-normal.x).atan2(-normal.y) as f32;
                    if lay.try_place(kind, style, c, yaw, size) {
                        if !specials.is_empty() {
                            specials.remove(0);
                        }
                        s += size.0 as f64 + lay.rng.range(2.5, 5.0) as f64;
                    } else {
                        s += 3.0;
                    }
                }
            }
        }
    }

    place_props(&mut lay, &angles, &polylines);
    let gates = crate::outskirts::build(&mut lay, &polylines);

    // Spawn on the road outside the first gate, looking at the town.
    let first = &polylines[0];
    let (a, b) = (first[first.len() - 2], first[first.len() - 1]);
    let out = match gates.first() {
        Some(&(g, dir)) => g + dir * 16.0,
        None => b + (b - a).normalize() * 14.0,
    };
    let spawn = if has_water(lay.map, out) { b } else { out };
    let spawn_h = lay.map.height_at(spawn.x, spawn.y);

    let town = lay.town;
    map.settlements[0] = town;
    map.spawn = [spawn.x as f32, spawn_h, spawn.y as f32];
    crate::outskirts::carve(map);
}

fn place_props(lay: &mut Layout, angles: &[f64], polylines: &[Vec<DVec2>]) {
    let center = lay.town.center;
    let ground = |m: &WorldMap, p: DVec2| DVec3::new(p.x, m.height_at(p.x, p.y) as f64, p.y);
    let mut props = vec![TownProp { kind: PropKind::Well, variant: 0, pos: ground(lay.map, center), yaw: 0.0 }];

    let free_angle = |a: f64| angles.iter().all(|s| {
        let d = (a - s).rem_euclid(std::f64::consts::TAU);
        d.min(std::f64::consts::TAU - d) > 0.45
    });
    let mut stalls = 0;
    for k in 0..16 {
        let a = k as f64 / 16.0 * std::f64::consts::TAU + 0.1;
        if stalls < 4 && free_angle(a) && lay.rng.chance(0.6) {
            let p = center + DVec2::new(a.cos(), a.sin()) * (lay.town.plaza_radius - 3.5);
            props.push(TownProp { kind: PropKind::Stall, variant: (lay.rng.next_u64() % 64) as u32, pos: ground(lay.map, p), yaw: (-a.cos()).atan2(-a.sin()) as f32 });
            stalls += 1;
        }
    }
    for k in 0..4 {
        let a = k as f64 / 4.0 * std::f64::consts::TAU + 0.4;
        if free_angle(a) {
            let p = center + DVec2::new(a.cos(), a.sin()) * (lay.town.plaza_radius - 0.8);
            props.push(TownProp { kind: PropKind::Lamp, variant: 0, pos: ground(lay.map, p), yaw: 0.0 });
            let q = center + DVec2::new((a + 0.25).cos(), (a + 0.25).sin()) * (lay.town.plaza_radius - 1.5);
            props.push(TownProp { kind: PropKind::Bench, variant: 0, pos: ground(lay.map, q), yaw: (-(a + 0.25).cos()).atan2(-(a + 0.25).sin()) as f32 });
        }
    }

    for line in polylines {
        let mut side = 1.0;
        let mut acc = 0.0;
        for w in line.windows(2).skip(1) {
            let (a, b) = (w[0], w[1]);
            let len = a.distance(b);
            let t = (b - a) / len;
            let n = DVec2::new(-t.y, t.x);
            let mut s = 12.0 - acc;
            while s < len {
                let p = a + t * s + n * side * (ROAD_WIDTH as f64 / 2.0 + 0.6);
                if !lay.town.buildings.iter().any(|b| b.contains(p.x, p.y, 0.8)) {
                    props.push(TownProp { kind: PropKind::Lamp, variant: 0, pos: ground(lay.map, p), yaw: 0.0 });
                }
                side = -side;
                s += 24.0;
            }
            acc = (len - (s - 24.0)).max(0.0);
        }
    }

    for b in &lay.town.buildings {
        let clutter: &[PropKind] = match b.kind {
            BuildingKind::Tavern => &[PropKind::Barrel, PropKind::Barrel, PropKind::Bench],
            BuildingKind::Smithy => &[PropKind::Barrel, PropKind::Crate, PropKind::Crate],
            BuildingKind::Shop => &[PropKind::Crate, PropKind::Barrel],
            BuildingKind::House => &[PropKind::Barrel],
            _ => &[],
        };
        for (i, &kind) in clutter.iter().enumerate() {
            if kind == PropKind::Barrel && b.kind == BuildingKind::House && !lay.rng.chance(0.4) {
                continue;
            }
            let x = b.width / 2.0 - 0.7 - i as f32 * 1.1 - if b.kind == BuildingKind::Temple { 4.5 } else { 0.0 };
            let local = glam::Vec3::new(x, 0.0, b.depth / 2.0 + 1.2);
            let w = b.to_world(local);
            let p = DVec2::new(w.x, w.z);
            props.push(TownProp { kind, variant: (lay.rng.next_u64() % 8) as u32, pos: ground(lay.map, p), yaw: b.yaw + lay.rng.range(-0.3, 0.3) });
        }
    }
    lay.town.props = props;
}

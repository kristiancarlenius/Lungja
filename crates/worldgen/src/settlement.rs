use glam::{DVec2, DVec3, Vec2};

use crate::biome::Biome;
use crate::map::{NO_WATER, WorldMap};
use crate::society::data::SiteKind;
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
    /// False for a stretch of the road network kept here only so houses stay off it (it is drawn as a route).
    pub shown: bool,
}

/// A ploughed field: a rectangle `length` long along `dir` (the way the furrows run) and `half` wide either side.
#[derive(Debug, Clone)]
pub struct Field {
    pub center: DVec2,
    pub dir: DVec2,
    pub length: f64,
    pub half: f64,
}

impl Field {
    pub fn contains(&self, p: DVec2, margin: f64) -> bool {
        let d = p - self.center;
        d.dot(self.dir).abs() <= self.length / 2.0 + margin && d.perp_dot(self.dir).abs() <= self.half + margin
    }

    fn corners(&self, margin: f64) -> [DVec2; 4] {
        let (u, v) = (self.dir * (self.length / 2.0 + margin), self.dir.perp() * (self.half + margin));
        [self.center - u - v, self.center + u - v, self.center + u + v, self.center - u + v]
    }
}

/// Whether two convex quads overlap (separating axes).
fn quads_overlap(a: &[DVec2; 4], b: &[DVec2; 4]) -> bool {
    for poly in [a, b] {
        for i in 0..4 {
            let e = poly[(i + 1) % 4] - poly[i];
            let axis = DVec2::new(-e.y, e.x);
            let proj = |c: &[DVec2; 4]| c.iter().map(|p| p.dot(axis)).fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
            let (a0, a1) = proj(a);
            let (b0, b1) = proj(b);
            if a1 < b0 || b1 < a0 {
                return false;
            }
        }
    }
    true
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
    /// A stone tower mill with a turning cap and four sails facing +z. `low` is the lowest ground around it.
    Windmill { low: f32 },
}

/// Where a windmill's sails turn, in its local frame, and the axis they turn about (local +z).
pub const WINDMILL_HUB: glam::Vec3 = glam::Vec3::new(0.0, 10.4, 3.1);

impl Structure {
    pub fn to_world(&self, local: glam::Vec3) -> DVec3 {
        self.pos + (glam::Quat::from_rotation_y(self.yaw) * local).as_dvec3()
    }

    /// Trees and rocks keep this far away.
    fn clearance(&self) -> f64 {
        match &self.kind {
            StructureKind::Mine => 16.0,
            StructureKind::Bridge { length, .. } => *length as f64 / 2.0 + 6.0,
            StructureKind::Windmill { .. } => 10.0,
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
    /// Radius of the town wall's ring, 0 if there is none (a hamlet).
    pub wall_radius: f64,
    /// Fields around the town.
    pub fields: Vec<Field>,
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
            || self.fields.iter().any(|f| f.contains(p, 2.0))
            || (d > self.radius && self.buildings.iter().any(|b| b.contains(x, z, 3.0)))
    }
}

pub(crate) fn height_range(map: &WorldMap, pts: &[DVec2]) -> (f32, f32) {
    pts.iter().map(|p| map.height_at(p.x, p.y)).fold((f32::MAX, f32::MIN), |(lo, hi), h| (lo.min(h), hi.max(h)))
}

pub(crate) fn has_water(map: &WorldMap, p: DVec2) -> bool {
    !map.in_bounds(p.x, p.y) || map.water_at(p.x, p.y).is_some()
}

/// How good a spot is for a walled town: flat, dry for 80 m, ideally near water. None if it will not do.
fn town_score(map: &WorldMap, c: DVec2) -> Option<f64> {
    if !matches!(map.biome_at(c.x, c.y), Biome::Grassland | Biome::Forest | Biome::Steppe | Biome::Taiga) {
        return None;
    }
    let h = map.base_height_at(c.x, c.y);
    if !(2.0..250.0).contains(&h) {
        return None;
    }
    let mut ring = vec![c];
    for r in [30.0, 60.0, 100.0] {
        for k in 0..12 {
            let a = k as f64 / 12.0 * std::f64::consts::TAU;
            let p = c + DVec2::new(a.cos(), a.sin()) * r;
            if r < 80.0 && has_water(map, p) {
                return None;
            }
            ring.push(p);
        }
    }
    let (lo, hi) = height_range(map, &ring);
    let near_water = (0..16).any(|k| {
        let a = k as f64 / 16.0 * std::f64::consts::TAU;
        has_water(map, c + DVec2::new(a.cos(), a.sin()) * 160.0)
    });
    Some(-(hi - lo) as f64 + if near_water { 6.0 } else { 0.0 })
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
            let Some(score) = town_score(map, c) else { continue };
            let central = c.distance(DVec2::splat(size / 2.0)) / size;
            let score = score - central * 20.0;
            if best.is_none_or(|(s, _)| score > s) {
                best = Some((score, c));
            }
        }
        z += step;
    }
    best.map(|(_, c)| c)
}

/// The best spot for a walled town within `reach` of `near`, clear of the towns, holds and crypts already there.
fn site_near(map: &WorldMap, near: DVec2, reach: f64) -> Option<DVec2> {
    let mut best: Option<(f64, DVec2)> = None;
    let step = 24.0;
    let n = (reach / step) as i32;
    for dj in -n..=n {
        for di in -n..=n {
            let c = near + DVec2::new(di as f64, dj as f64) * step;
            let d = c.distance(near);
            if d > reach || !map.in_bounds(c.x, c.y) {
                continue;
            }
            // Walled towns keep 1.4 km apart, leaving country between them for farms and hamlets.
            if map.settlements.iter().any(|s| s.center.distance(c) < 1400.0)
                || map.dungeons.iter().any(|g| DVec2::new(g.origin.x, g.origin.z).distance(c) < 400.0)
                || map.strongholds.iter().any(|h| DVec2::new(h.origin.x, h.origin.z).distance(c) < 450.0)
            {
                continue;
            }
            let Some(score) = town_score(map, c) else { continue };
            let score = score - d / reach * 8.0;
            if best.is_none_or(|(s, _)| score > s) {
                best = Some((score, c));
            }
        }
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

/// The first town, where the game starts.
pub fn generate(map: &mut WorldMap) {
    let Some(center) = choose_site(map) else { return };
    let mut rng = Rng::new(map.cfg.seed ^ 0x70A1);
    let name = names::town_name(&mut rng);
    let streets = 3 + (rng.next_u64() % 2) as usize;
    let (_, spawn) = build_town(map, center, name, rng.next_u64(), streets);
    map.spawn = spawn;
    crate::outskirts::carve(map);
}

/// A walled town at every human capital and town the society planned that has none yet, near where it was
/// planned. Capitals get four streets.
pub fn found_cities(map: &mut WorldMap) {
    let Some(human) = crate::society::data::race_by_name("human") else { return };
    let mut todo: Vec<usize> = (0..map.society.sites.len())
        .filter(|&k| {
            let s = &map.society.sites[k];
            s.race == human && s.layout.is_none() && matches!(s.kind, SiteKind::Capital | SiteKind::Town)
        })
        .collect();
    todo.sort_by_key(|&k| map.society.sites[k].kind != SiteKind::Capital);
    for k in todo {
        let site = &map.society.sites[k];
        let Some(center) = site_near(map, site.pos, 900.0).or_else(|| (site.kind == SiteKind::Capital).then(|| site_near(map, site.pos, 1800.0)).flatten()) else {
            log::info!("no room for the town of {}", site.name);
            continue;
        };
        let (name, capital) = (site.name.clone(), site.kind == SiteKind::Capital);
        let seed = map.cfg.seed ^ (k as u64).wrapping_mul(0x9E37_79B9) ^ 0x7051;
        let (li, _) = build_town(map, center, name, seed, if capital { 4 } else { 3 });
        let site = &mut map.society.sites[k];
        site.layout = Some(li);
        site.pos = center;
        log::info!("town of {} at ({:.0}, {:.0})", site.name, center.x, center.y);
    }
    crate::outskirts::carve(map);
}

/// Lays out a walled town of `streets` streets around `center`: its plaza, streets, houses and special buildings,
/// props, wall, gates, bridge and mine. Returns its index in `map.settlements` and a spot on the road outside the
/// first gate.
fn build_town(map: &mut WorldMap, center: DVec2, name: String, seed: u64, streets: usize) -> (usize, [f32; 3]) {
    let rng = Rng::new(seed);
    let radius = 150.0;
    let ground = flatten(map, center, radius);
    let town = Settlement {
        name,
        center,
        radius,
        plaza_radius: 18.0,
        ground,
        buildings: Vec::new(),
        roads: Vec::new(),
        props: Vec::new(),
        structures: Vec::new(),
        wall_radius: 0.0,
        fields: Vec::new(),
    };
    let li = map.settlements.len();
    map.settlements.push(town.clone());

    let mut lay = Layout { map, town, rng, next_id: li as u32 * 10_000 };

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
            lay.town.roads.push(Road { a: w[0], b: w[1], paved: true, shown: true });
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

    // A spot on the road outside the first gate, looking at the town.
    let first = &polylines[0];
    let (a, b) = (first[first.len() - 2], first[first.len() - 1]);
    let out = match gates.first() {
        Some(&(g, dir)) => g + dir * 16.0,
        None => b + (b - a).normalize() * 14.0,
    };
    let spawn = if has_water(lay.map, out) { b } else { out };
    let spawn_h = lay.map.height_at(spawn.x, spawn.y);

    map.settlements[li] = lay.town;
    (li, [spawn.x as f32, spawn_h, spawn.y as f32])
}

// --- the country around the towns --------------------------------------------------------------------------

/// Stretches of road near a point (the town's own and the road network's), for keeping fields and farms off them.
fn roads_near(map: &WorldMap, c: DVec2, reach: f64) -> Vec<(DVec2, DVec2, f64)> {
    let mut out: Vec<(DVec2, DVec2, f64)> = Vec::new();
    for r in &map.roads.routes {
        for (a, b) in r.segments() {
            if crate::roads::closest(c, a, b).distance(c) < reach {
                out.push((a, b, r.kind.half() as f64));
            }
        }
    }
    for s in &map.settlements {
        if s.center.distance(c) < reach + s.radius + 300.0 {
            for r in &s.roads {
                out.push((r.a, r.b, ROAD_WIDTH as f64 / 2.0));
            }
        }
    }
    out
}

/// Whether a rectangle (its corners) keeps `margin` meters off every road.
fn clear_of_roads(roads: &[(DVec2, DVec2, f64)], corners: &[DVec2; 4], margin: f64) -> bool {
    let center = (corners[0] + corners[2]) / 2.0;
    let reach = corners[0].distance(corners[2]) / 2.0;
    for &(a, b, half) in roads {
        if crate::roads::closest(center, a, b).distance(center) > reach + half + margin + 30.0 {
            continue;
        }
        // Along the road every few meters: inside the rectangle grown by the margin?
        let n = (a.distance(b) / 2.0).ceil().max(1.0) as usize;
        for s in 0..=n {
            let p = a.lerp(b, s as f64 / n as f64);
            let inside = (0..4).all(|i| {
                let (e0, e1) = (corners[i], corners[(i + 1) % 4]);
                (e1 - e0).perp_dot(p - e0) / (e1 - e0).length() >= -(half + margin)
            });
            if inside {
                return false;
            }
        }
    }
    true
}

impl Layout<'_> {
    /// A field here if the ground allows: dry, gently sloping, off the roads, off other fields and buildings.
    fn try_field(&mut self, f: Field, roads: &[(DVec2, DVec2, f64)]) -> bool {
        let corners = f.corners(0.0);
        let mut pts = corners.to_vec();
        pts.push(f.center);
        for i in 0..4 {
            pts.push((corners[i] + corners[(i + 1) % 4]) / 2.0);
        }
        if pts.iter().any(|p| has_water(self.map, *p) || !self.map.in_bounds(p.x, p.y)) {
            return false;
        }
        let (lo, hi) = height_range(self.map, &pts);
        if hi - lo > 2.0 + f.length.max(f.half * 2.0) as f32 * 0.08 {
            return false;
        }
        let grown = f.corners(3.0);
        if !clear_of_roads(roads, &corners, 3.0)
            || self.town.fields.iter().any(|o| quads_overlap(&o.corners(2.0), &grown))
            || self.town.buildings.iter().any(|b| quads_overlap(&b.corners(2.0), &grown))
            || self.map.settlements.iter().filter(|s| s.wall_radius <= 0.0 && s.center.distance(f.center) < 200.0).flat_map(|s| &s.buildings).any(|b| quads_overlap(&b.corners(2.0), &grown))
            || self.town.structures.iter().any(|s| f.contains(DVec2::new(s.pos.x, s.pos.z), s.clearance().max(6.0)))
            || self.map.settlements.iter().any(|s| s.wall_radius > 0.0 && corners.iter().any(|c| c.distance(s.center) < s.wall_radius + 22.0))
        {
            return false;
        }
        self.town.fields.push(f);
        true
    }

    /// A house standing on its own outside the town, off the roads and fields.
    fn try_farmhouse(&mut self, center: DVec2, yaw: f32, roads: &[(DVec2, DVec2, f64)]) -> bool {
        let style = if self.rng.chance(0.5) { HouseStyle::Longhouse } else { HouseStyle::Cottage };
        let size = style.size(&mut self.rng);
        let probe = Building { id: 0, kind: BuildingKind::House, style, pos: DVec3::new(center.x, 0.0, center.y), yaw, width: size.0, depth: size.1, foundation: 0.0, door_drop: 0.0, seed: 0 };
        if !clear_of_roads(roads, &probe.corners(0.0), 2.0) || self.town.fields.iter().any(|f| quads_overlap(&f.corners(1.5), &probe.corners(0.0))) {
            return false;
        }
        self.try_place(BuildingKind::House, style, center, yaw, size)
    }

    /// A windmill on the highest open ground among `candidates`, clear of roads, fields and buildings.
    fn windmill(&mut self, candidates: &[DVec2], roads: &[(DVec2, DVec2, f64)]) -> bool {
        let mut best: Option<(f32, DVec2)> = None;
        for &c in candidates {
            let ring: Vec<DVec2> = (0..8).map(|k| c + DVec2::new((k as f64 * 0.785).cos(), (k as f64 * 0.785).sin()) * 5.0).collect();
            if ring.iter().chain([&c]).any(|p| has_water(self.map, *p)) {
                continue;
            }
            let (lo, hi) = height_range(self.map, &ring);
            if hi - lo > 1.8 {
                continue;
            }
            let probe = [c + DVec2::new(-6.0, -6.0), c + DVec2::new(6.0, -6.0), c + DVec2::new(6.0, 6.0), c + DVec2::new(-6.0, 6.0)];
            if !clear_of_roads(roads, &probe, 4.0)
                || self.town.fields.iter().any(|f| f.contains(c, 9.0))
                || self.town.buildings.iter().any(|b| b.contains(c.x, c.y, 9.0))
                || self.town.structures.iter().any(|s| DVec2::new(s.pos.x, s.pos.z).distance(c) < s.clearance() + 12.0)
            {
                continue;
            }
            // Up on the rise: higher than the ground around it.
            let around: f32 = (0..8).map(|k| self.map.height_at(c.x + (k as f64 * 0.785).cos() * 40.0, c.y + (k as f64 * 0.785).sin() * 40.0)).sum::<f32>() / 8.0;
            let score = self.map.height_at(c.x, c.y) - around;
            if best.is_none_or(|(s, _)| score > s) {
                best = Some((score, c));
            }
        }
        let Some((_, c)) = best else { return false };
        let y = self.map.height_at(c.x, c.y);
        let low = (0..8).map(|k| self.map.height_at(c.x + (k as f64 * 0.785).cos() * 3.6, c.y + (k as f64 * 0.785).sin() * 3.6) - y).fold(0.0f32, f32::min);
        let yaw = self.rng.range(-0.6, 0.6) + std::f32::consts::FRAC_PI_4;
        let seed = self.rng.next_u64();
        self.town.structures.push(Structure { kind: StructureKind::Windmill { low }, pos: DVec3::new(c.x, y as f64, c.y), yaw, seed });
        true
    }
}

/// Fields, farmhouses and windmills outside the walls of every walled town.
pub fn farmland(map: &mut WorldMap) {
    for li in 0..map.settlements.len() {
        if map.settlements[li].wall_radius <= 0.0 {
            continue;
        }
        let town = map.settlements[li].clone();
        let seed = map.cfg.seed ^ (li as u64).wrapping_mul(0x51F1_E1D5) ^ 0xFA4;
        let roads = roads_near(map, town.center, town.wall_radius + 420.0);
        let mut lay = Layout { map, town, rng: Rng::new(seed), next_id: li as u32 * 10_000 + 5_000 };
        let (c, wall) = (lay.town.center, lay.town.wall_radius);
        // The roads leaving the town: fields line them.
        let mut ways: Vec<f64> = lay.town.structures.iter().filter(|s| matches!(s.kind, StructureKind::Gate { .. })).map(|s| (s.pos.z - c.y).atan2(s.pos.x - c.x)).collect();
        if ways.is_empty() {
            ways.push(0.0);
        }
        let want = 22 + lay.rng.below(10);
        let mut tries = 0;
        while lay.town.fields.len() < want && tries < 400 {
            tries += 1;
            let a = if lay.rng.chance(0.7) { *lay.rng.pick(&ways) + lay.rng.range(-0.7, 0.7) as f64 } else { lay.rng.range(0.0, std::f32::consts::TAU) as f64 };
            let r = wall + lay.rng.range(35.0, 330.0) as f64;
            let center = c + DVec2::new(a.cos(), a.sin()) * r;
            let radial = DVec2::new(a.cos(), a.sin());
            let dir = if lay.rng.chance(0.5) { radial } else { radial.perp() };
            let turn = lay.rng.range(-0.25, 0.25) as f64;
            let dir = DVec2::new(dir.x * turn.cos() - dir.y * turn.sin(), dir.x * turn.sin() + dir.y * turn.cos());
            let f = Field { center, dir, length: lay.rng.range(36.0, 70.0) as f64, half: lay.rng.range(9.0, 15.0) as f64 };
            lay.try_field(f, &roads);
        }
        // A farmhouse at the end of some of the fields.
        let mut houses = 0;
        let fields = lay.town.fields.clone();
        for f in &fields {
            if houses >= 9 || !lay.rng.chance(0.45) {
                continue;
            }
            let end = if lay.rng.chance(0.5) { 1.0 } else { -1.0 };
            let at = f.center + f.dir * end * (f.length / 2.0 + 9.0) + f.dir.perp() * lay.rng.range(-6.0, 6.0) as f64;
            let yaw = (f.dir.x * end).atan2(f.dir.y * end) as f32 + std::f32::consts::PI;
            if lay.try_farmhouse(at, yaw, &roads) {
                houses += 1;
            }
        }
        // Windmills up on the rises among the fields.
        let mills = 1 + lay.rng.below(3);
        for _ in 0..mills {
            let candidates: Vec<DVec2> = (0..60)
                .map(|_| {
                    let a = lay.rng.range(0.0, std::f32::consts::TAU) as f64;
                    c + DVec2::new(a.cos(), a.sin()) * (wall + lay.rng.range(40.0, 280.0) as f64)
                })
                .collect();
            lay.windmill(&candidates, &roads);
        }
        log::info!("{}: {} fields, {} farmhouses, {} windmills", lay.town.name, lay.town.fields.len(), houses, lay.town.structures.iter().filter(|s| matches!(s.kind, StructureKind::Windmill { .. })).count());
        map.settlements[li] = lay.town;
    }
}

/// Hamlets of five to eight houses along the roads between the towns, a well among them and a field or two behind,
/// sometimes a windmill. Each takes the place of a village or hamlet the society planned nearby, with its people.
pub fn hamlets(map: &mut WorldMap) {
    let mut rng = Rng::new(map.cfg.seed ^ 0x4A31E7);
    // Spots along the roads, every kilometer or so.
    let mut spots: Vec<(DVec2, DVec2)> = Vec::new();
    for route in map.roads.routes.iter().filter(|r| r.kind == crate::roads::RouteKind::Road) {
        let mut next = rng.range(300.0, 600.0) as f64;
        let mut walked = 0.0;
        for (w, bridged) in route.points.windows(2).zip(&route.bridged) {
            let len = w[0].distance(w[1]);
            while !bridged && walked + len >= next {
                let t = (next - walked) / len;
                spots.push((w[0].lerp(w[1], t), (w[1] - w[0]) / len));
                next += rng.range(450.0, 800.0) as f64;
            }
            walked += len;
            if *bridged {
                next = next.max(walked + 200.0);
            }
        }
    }
    let first = map.settlements.len();
    log::info!("{} spots for hamlets", spots.len());
    for (p, dir) in spots {
        if !hamlet_site(map, p, dir) {
            continue;
        }
        let seed = rng.next_u64();
        build_hamlet(map, p, dir, seed);
    }
    let built = map.settlements.len() - first;
    link_hamlets(map, first);
    log::info!("{built} hamlets along the roads");
}

/// Room for a hamlet: dry, fairly level along the road, and away from every other place.
fn hamlet_site(map: &WorldMap, p: DVec2, dir: DVec2) -> bool {
    let side = dir.perp();
    let mut pts = Vec::new();
    for s in [-50.0, -25.0, 0.0, 25.0, 50.0] {
        for t in [-22.0, 0.0, 22.0] {
            pts.push(p + dir * s + side * t);
        }
    }
    if pts.iter().any(|q| has_water(map, *q)) {
        log::debug!("hamlet at ({:.0}, {:.0}): water", p.x, p.y);
        return false;
    }
    let (lo, hi) = height_range(map, &pts);
    if hi - lo > 12.0 {
        log::debug!("hamlet at ({:.0}, {:.0}): {:.1} m of slope", p.x, p.y, hi - lo);
        return false;
    }
    let far = |q: DVec2, d: f64| q.distance(p) > d;
    let ok = map.settlements.iter().all(|s| far(s.center, s.radius + if s.wall_radius > 0.0 { 300.0 } else { 420.0 }))
        && map.strongholds.iter().all(|h| far(DVec2::new(h.origin.x, h.origin.z), 400.0))
        && map.dungeons.iter().all(|d| far(DVec2::new(d.origin.x, d.origin.z), 300.0))
        && map.warcamps.iter().all(|w| far(DVec2::new(w.center.x, w.center.z), w.radius + 400.0))
        && map.coves.iter().all(|c| far(DVec2::new(c.center.x, c.center.z), c.radius + 300.0))
        && map.cities.iter().all(|c| far(DVec2::new(c.center.x, c.center.z), 450.0))
        && map.roads.bridges.iter().all(|b| far(DVec2::new(b.pos.x, b.pos.z), 90.0));
    if !ok {
        log::debug!("hamlet at ({:.0}, {:.0}): too near another place", p.x, p.y);
    }
    ok
}

fn build_hamlet(map: &mut WorldMap, p: DVec2, dir: DVec2, seed: u64) {
    let mut rng = Rng::new(seed);
    let name = names::town_name(&mut rng);
    let roads = roads_near(map, p, 160.0);
    let town = Settlement {
        name,
        center: p,
        radius: 55.0,
        plaza_radius: 5.0,
        ground: map.height_at(p.x, p.y),
        buildings: Vec::new(),
        // The road through the hamlet, so houses keep off it and its people walk on it.
        roads: roads.iter().filter(|(a, b, _)| crate::roads::closest(p, *a, *b).distance(p) < 90.0).map(|&(a, b, _)| Road { a, b, paved: false, shown: false }).collect(),
        props: Vec::new(),
        structures: Vec::new(),
        wall_radius: 0.0,
        fields: Vec::new(),
    };
    let li = map.settlements.len();
    map.settlements.push(town.clone());
    let mut lay = Layout { map, town, rng, next_id: li as u32 * 10_000 };
    let want = 5 + lay.rng.below(4);
    let mut placed = 0;
    // Houses either side of the road, outward from the middle.
    'outer: for s in [0.0, 1.0, -1.0, 2.0, -2.0, 3.0, -3.0, 4.0, -4.0] {
        for side in [1.0f64, -1.0] {
            if placed >= want {
                break 'outer;
            }
            let along = s * 13.0 + if side > 0.0 { 0.0 } else { 6.5 };
            let q = p + dir * along;
            // The road's own direction where the house stands.
            let local = lay.town.roads.iter().min_by(|a, b| crate::roads::closest(q, a.a, a.b).distance(q).total_cmp(&crate::roads::closest(q, b.a, b.b).distance(q)));
            let (q, d) = match local {
                Some(r) => (crate::roads::closest(q, r.a, r.b), (r.b - r.a).normalize_or(dir)),
                None => (q, dir),
            };
            let normal = d.perp() * side;
            let style = [HouseStyle::Cottage, HouseStyle::Cottage, HouseStyle::Longhouse, HouseStyle::Townhouse][lay.rng.below(4)];
            let size = style.size(&mut lay.rng);
            let c = q + normal * (ROAD_WIDTH as f64 / 2.0 + 3.5 + size.1 as f64 / 2.0);
            let yaw = (-normal.x).atan2(-normal.y) as f32;
            if lay.try_place(BuildingKind::House, style, c, yaw, size) {
                placed += 1;
            }
        }
    }
    // A well by the road in the middle.
    let side = dir.perp() * if lay.rng.chance(0.5) { 1.0 } else { -1.0 };
    let well = p + side * (ROAD_WIDTH as f64 / 2.0 + 2.5) + dir * 3.0;
    if !lay.town.buildings.iter().any(|b| b.contains(well.x, well.y, 1.5)) {
        let y = lay.map.height_at(well.x, well.y) as f64;
        lay.town.props.push(TownProp { kind: PropKind::Well, variant: 0, pos: DVec3::new(well.x, y, well.y), yaw: 0.0 });
    }
    // A field or two behind the houses, sometimes a windmill.
    let road_list = roads.clone();
    for _ in 0..(2 + lay.rng.below(3)) {
        let side = if lay.rng.chance(0.5) { 1.0 } else { -1.0 };
        let center = p + dir * lay.rng.range(-45.0, 45.0) as f64 + dir.perp() * side * lay.rng.range(38.0, 60.0) as f64;
        let f = Field { center, dir: if lay.rng.chance(0.5) { dir } else { dir.perp() }, length: lay.rng.range(30.0, 50.0) as f64, half: lay.rng.range(8.0, 12.0) as f64 };
        lay.try_field(f, &road_list);
    }
    if lay.rng.chance(0.4) {
        let candidates: Vec<DVec2> = (0..24)
            .map(|_| {
                let a = lay.rng.range(0.0, std::f32::consts::TAU) as f64;
                p + DVec2::new(a.cos(), a.sin()) * lay.rng.range(45.0, 90.0) as f64
            })
            .collect();
        lay.windmill(&candidates, &road_list);
    }
    if placed < 3 {
        log::debug!("hamlet at ({:.0}, {:.0}): room for {placed} houses", p.x, p.y);
        // Not enough room after all.
        map.settlements.pop();
        return;
    }
    map.settlements[li] = lay.town;
}

/// Ties each new hamlet (from `first` on) to the nearest unbuilt village or hamlet of the human realm it stands in,
/// which moves there with its people and gives it its name; or makes it a new hamlet of that realm.
fn link_hamlets(map: &mut WorldMap, first: usize) {
    let Some(human) = crate::society::data::race_by_name("human") else { return };
    for li in first..map.settlements.len() {
        let p = map.settlements[li].center;
        let Some(owner) = map.society.atlas.owner_at(p).filter(|f| map.society.factions[f.index()].race == human) else { continue };
        let near = map
            .society
            .sites
            .iter()
            .enumerate()
            .filter(|(_, s)| s.faction == owner && s.layout.is_none() && matches!(s.kind, SiteKind::Village | SiteKind::Hamlet) && s.pos.distance(p) < 3000.0)
            .min_by(|a, b| a.1.pos.distance(p).total_cmp(&b.1.pos.distance(p)))
            .map(|(k, _)| k);
        match near {
            Some(k) => {
                let site = &mut map.society.sites[k];
                site.layout = Some(li);
                site.pos = p;
                map.settlements[li].name = site.name.clone();
            }
            None => {
                let id = crate::society::ids::SiteId(map.society.sites.len() as u32);
                let region = map.society.atlas.region_at(p);
                map.society.sites.push(crate::society::Site {
                    id,
                    name: map.settlements[li].name.clone(),
                    kind: SiteKind::Hamlet,
                    faction: owner,
                    race: human,
                    pos: p,
                    region,
                    coastal: false,
                    leader: None,
                    residents: Vec::new(),
                    layout: Some(li),
                });
                map.society.factions[owner.index()].sites.push(id);
            }
        }
    }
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

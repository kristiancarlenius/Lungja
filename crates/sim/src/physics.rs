use std::collections::HashMap;

use glam::{DVec3, Quat, Vec2, Vec3};
use worldgen::WorldMap;
use worldgen::blueprint::{self, Blueprint, RoofSpec};
use worldgen::settlement::PropKind;

pub const RADIUS: f32 = 0.35;
/// Default body height in meters.
pub const HEIGHT: f64 = 1.75;
/// Eyes sit at this share of the body height.
pub const EYE_RATIO: f64 = 0.925;
const STEP: f64 = 0.45;
const GRAVITY: f32 = 28.0;
const JUMP_SPEED: f32 = 7.2;
const GROUND_ACCEL: f32 = 45.0;
const AIR_ACCEL: f32 = 6.0;
const MAX_CLIMB: f32 = 0.85;
const GRID: f64 = 8.0;
const SUBSTEP: f32 = 1.0 / 120.0;

/// Box rotated around the vertical axis only.
#[derive(Clone, Copy, Debug)]
pub struct Obb {
    pub center: DVec3,
    pub half: Vec3,
    pub yaw: f32,
}

impl Obb {
    pub fn from_rot(center: DVec3, half: Vec3, rot: Quat) -> Self {
        let x = rot * Vec3::X;
        Self { center, half, yaw: (-x.z).atan2(x.x) }
    }

    fn top(&self) -> f64 {
        self.center.y + self.half.y as f64
    }

    fn bottom(&self) -> f64 {
        self.center.y - self.half.y as f64
    }

    pub fn local(&self, x: f64, z: f64) -> (f32, f32, f32, f32) {
        let (dx, dz) = ((x - self.center.x) as f32, (z - self.center.z) as f32);
        let (s, c) = self.yaw.sin_cos();
        (dx * c - dz * s, dx * s + dz * c, s, c)
    }

    fn covers(&self, x: f64, z: f64, margin: f32) -> bool {
        let (lx, lz, _, _) = self.local(x, z);
        lx.abs() <= self.half.x + margin && lz.abs() <= self.half.z + margin
    }

    pub fn contains(&self, p: DVec3, margin: f32) -> bool {
        self.covers(p.x, p.z, margin) && p.y >= self.bottom() - margin as f64 && p.y <= self.top() + margin as f64
    }

    /// Horizontal push that moves a circle out of this box, if they overlap.
    fn push_out(&self, x: f64, z: f64, r: f32) -> Option<(f64, f64)> {
        let (lx, lz, s, c) = self.local(x, z);
        let (hx, hz) = (self.half.x, self.half.z);
        let (cx, cz) = (lx.clamp(-hx, hx), lz.clamp(-hz, hz));
        let (dx, dz) = (lx - cx, lz - cz);
        let d2 = dx * dx + dz * dz;
        if d2 >= r * r {
            return None;
        }
        let (px, pz) = if d2 > 1e-8 {
            let d = d2.sqrt();
            (dx / d * (r - d), dz / d * (r - d))
        } else {
            let ox = hx - lx.abs() + r;
            let oz = hz - lz.abs() + r;
            if ox < oz { (ox * lx.signum(), 0.0) } else { (0.0, oz * lz.signum()) }
        };
        Some(((px * c + pz * s) as f64, (-px * s + pz * c) as f64))
    }
}

/// A pitched roof placed in the world.
#[derive(Clone, Copy, Debug)]
pub struct Roof {
    origin: DVec3,
    yaw: f32,
    spec: RoofSpec,
}

impl Roof {
    /// World height of the underside (a flat ceiling, if the roof has one) and top surface above a point, if covered.
    fn surfaces(&self, x: f64, z: f64) -> Option<(f64, f64)> {
        let d = Vec2::new((x - self.origin.x) as f32, (z - self.origin.z) as f32);
        let (s, c) = self.yaw.sin_cos();
        let (lx, lz) = (d.x * c - d.y * s, d.x * s + d.y * c);
        self.spec.underside(lx, lz).map(|u| {
            let slope = self.origin.y + u as f64;
            let under = self.spec.ceiling.map_or(slope, |h| self.origin.y + h as f64);
            (under, slope + self.spec.thickness as f64 + 0.1)
        })
    }
}

#[derive(Default)]
pub struct Colliders {
    boxes: Vec<Obb>,
    roofs: Vec<Roof>,
    volumes: Vec<Obb>,
    grid: HashMap<(i32, i32), Vec<u32>>,
    roof_grid: HashMap<(i32, i32), Vec<u32>>,
    volume_grid: HashMap<(i32, i32), Vec<u32>>,
}

fn cell(v: f64) -> i32 {
    (v / GRID).floor() as i32
}

impl Colliders {
    fn insert(grid: &mut HashMap<(i32, i32), Vec<u32>>, id: u32, b: &Obb) {
        let r = b.half.x.hypot(b.half.z) as f64;
        for gz in cell(b.center.z - r)..=cell(b.center.z + r) {
            for gx in cell(b.center.x - r)..=cell(b.center.x + r) {
                grid.entry((gx, gz)).or_default().push(id);
            }
        }
    }

    pub fn add(&mut self, b: Obb) {
        Self::insert(&mut self.grid, self.boxes.len() as u32, &b);
        self.boxes.push(b);
    }

    /// A region below the terrain surface, such as a dungeon room, where the heightmap is ignored.
    pub fn add_volume(&mut self, b: Obb) {
        Self::insert(&mut self.volume_grid, self.volumes.len() as u32, &b);
        self.volumes.push(b);
    }

    /// True under a roof: rain and snow do not fall here.
    pub fn sheltered(&self, p: DVec3) -> bool {
        self.underground(p)
            || self.roof_grid.get(&(cell(p.x), cell(p.z))).is_some_and(|ids| ids.iter().any(|&i| self.roofs[i as usize].surfaces(p.x, p.z).is_some_and(|(under, _)| under > p.y)))
    }

    pub fn underground(&self, p: DVec3) -> bool {
        self.volume_grid.get(&(cell(p.x), cell(p.z))).is_some_and(|ids| ids.iter().any(|&i| self.volumes[i as usize].contains(p, 0.0)))
    }

    /// Terrain height under a point, or far below when the point is underground.
    pub fn terrain(&self, map: &WorldMap, p: DVec3) -> f64 {
        if self.underground(p) {
            -1.0e6
        } else if map.in_bounds(p.x, p.z) {
            map.height_at(p.x, p.z) as f64
        } else {
            -50.0
        }
    }

    /// First solid point along a segment, as a fraction of its length.
    pub fn trace(&self, map: &WorldMap, from: DVec3, to: DVec3, step: f64) -> Option<f64> {
        let len = from.distance(to);
        let n = (len / step).ceil().max(1.0) as usize;
        (1..=n).map(|k| k as f64 / n as f64).find(|&t| {
            let p = from.lerp(to, t);
            self.blocks(p) || p.y < self.terrain(map, p)
        })
    }

    pub fn add_roof(&mut self, origin: DVec3, yaw: f32, spec: RoofSpec) {
        let id = self.roofs.len() as u32;
        let r = ((spec.half_len + spec.overhang).hypot(spec.half_span + spec.overhang)) as f64;
        for gz in cell(origin.z - r)..=cell(origin.z + r) {
            for gx in cell(origin.x - r)..=cell(origin.x + r) {
                self.roof_grid.entry((gx, gz)).or_default().push(id);
            }
        }
        self.roofs.push(Roof { origin, yaw, spec });
    }

    pub fn len(&self) -> usize {
        self.boxes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.boxes.is_empty()
    }

    fn ids(grid: &HashMap<(i32, i32), Vec<u32>>, p: DVec3, reach: f64) -> Vec<u32> {
        let mut ids: Vec<u32> = Vec::new();
        for gz in cell(p.z - reach)..=cell(p.z + reach) {
            for gx in cell(p.x - reach)..=cell(p.x + reach) {
                if let Some(v) = grid.get(&(gx, gz)) {
                    ids.extend_from_slice(v);
                }
            }
        }
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    fn near(&self, p: DVec3, boxes: &mut Vec<Obb>, roofs: &mut Vec<Roof>) {
        boxes.extend(Self::ids(&self.grid, p, 2.0).iter().map(|&i| self.boxes[i as usize]));
        roofs.extend(Self::ids(&self.roof_grid, p, 0.0).iter().map(|&i| self.roofs[i as usize]));
    }

    /// The height of the first thing overhead within `reach`: a roof's underside, or a floor, vault or ceiling.
    pub fn ceiling(&self, p: DVec3, reach: f64) -> Option<f64> {
        let key = (cell(p.x), cell(p.z));
        let roof = self.roof_grid.get(&key).and_then(|ids| ids.iter().filter_map(|&i| self.roofs[i as usize].surfaces(p.x, p.z)).map(|(under, _)| under).filter(|u| *u > p.y).min_by(f64::total_cmp));
        let boxes = self.grid.get(&key);
        let mut solid = None;
        let mut y = p.y;
        while boxes.is_some() && y < p.y + reach {
            y += 0.15;
            if boxes.is_some_and(|ids| ids.iter().any(|&i| self.boxes[i as usize].contains(DVec3::new(p.x, y, p.z), 0.0))) {
                solid = Some(y);
                break;
            }
        }
        match (roof, solid) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// True if a point is inside any solid box or roof slab.
    pub fn blocks(&self, p: DVec3) -> bool {
        let key = (cell(p.x), cell(p.z));
        self.grid.get(&key).is_some_and(|ids| ids.iter().any(|&i| self.boxes[i as usize].contains(p, 0.0)))
            || self.roof_grid.get(&key).is_some_and(|ids| {
                ids.iter().any(|&i| self.roofs[i as usize].surfaces(p.x, p.z).is_some_and(|(u, t)| p.y >= u && p.y <= t))
            })
    }

    pub fn add_blueprint(&mut self, bp: &Blueprint, origin: DVec3, yaw: f32) {
        let rot = Quat::from_rotation_y(yaw);
        for part in bp.parts.iter().filter(|p| p.solid) {
            if let Some(half) = part.shape.collision_half() {
                let center = origin + (rot * part.pos).as_dvec3();
                self.add(Obb::from_rot(center, half, rot * part.rot));
            }
        }
        for r in &bp.roofs {
            self.add_roof(origin, yaw, *r);
        }
    }

    /// Everything solid in the generated towns.
    pub fn for_world(map: &WorldMap) -> Self {
        let mut c = Self::default();
        for town in &map.settlements {
            for b in &town.buildings {
                c.add_blueprint(&blueprint::building(b), b.pos, b.yaw);
            }
            for s in &town.structures {
                c.add_blueprint(&blueprint::structure(s), s.pos, s.yaw);
            }
            let mut props: HashMap<(PropKind, u32), Blueprint> = HashMap::new();
            for p in &town.props {
                let bp = props.entry((p.kind, p.variant)).or_insert_with(|| blueprint::prop(p.kind, p.variant));
                let bp = bp.clone();
                c.add_blueprint(&bp, p.pos, p.yaw);
            }
        }
        for s in &map.roads.bridges {
            c.add_blueprint(&blueprint::structure(s), s.pos, s.yaw);
        }
        for city in &map.cities {
            for (bp, pos, yaw) in city.pieces() {
                c.add_blueprint(&bp, pos, yaw);
            }
        }
        for cove in &map.coves {
            for (bp, pos, yaw) in cove.pieces() {
                c.add_blueprint(&bp, pos, yaw);
            }
        }
        for camp in &map.warcamps {
            for (bp, pos, yaw) in camp.pieces() {
                c.add_blueprint(&bp, pos, yaw);
            }
        }
        for h in &map.strongholds {
            for bp in h.sections() {
                c.add_blueprint(&bp, h.origin, h.yaw);
            }
            for (center, half) in h.volumes() {
                c.add_volume(Obb::from_rot(h.to_world(center), half, h.rot()));
            }
        }
        for d in &map.dungeons {
            c.add_blueprint(&d.crypt(), d.crypt_origin(), d.crypt_yaw());
            c.add_blueprint(&d.underground(), d.origin, d.yaw);
            let rot = d.rot();
            for (center, half) in d.volumes() {
                c.add_volume(Obb::from_rot(d.to_world(center), half, rot));
            }
        }
        c
    }
}

pub struct Controller {
    pub feet: DVec3,
    pub vel: Vec3,
    pub on_ground: bool,
    pub flying: bool,
    pub swimming: bool,
    /// Body height in meters: what fits under a beam, and where the eyes are.
    pub height: f64,
    /// The hardest landing since this was last taken (downward speed, m/s), for fall damage. Water breaks a fall.
    pub impact: f32,
}

pub struct MoveInput {
    pub wish: Vec3,
    pub jump: bool,
}

fn terrain_slope(map: &WorldMap, x: f64, z: f64) -> Vec2 {
    let dx = map.height_at(x + 0.5, z) - map.height_at(x - 0.5, z);
    let dz = map.height_at(x, z + 0.5) - map.height_at(x, z - 0.5);
    Vec2::new(dx, dz)
}

impl Controller {
    pub fn new(feet: DVec3) -> Self {
        Self { feet, vel: Vec3::ZERO, on_ground: false, flying: false, swimming: false, height: HEIGHT, impact: 0.0 }
    }

    pub fn with_height(mut self, height: f64) -> Self {
        self.height = height;
        self
    }

    pub fn eye_height(&self) -> f64 {
        self.height * EYE_RATIO
    }

    pub fn eye(&self) -> DVec3 {
        self.feet + DVec3::Y * self.eye_height()
    }

    pub fn horizontal_speed(&self) -> f32 {
        Vec2::new(self.vel.x, self.vel.z).length()
    }

    pub fn update(&mut self, map: &WorldMap, statics: &Colliders, dynamic: &[Obb], input: &MoveInput, dt: f32) {
        if self.flying {
            self.vel = input.wish;
            self.feet += input.wish.as_dvec3() * dt as f64;
            let floor = statics.terrain(map, self.feet).max(-60.0);
            self.feet.y = self.feet.y.max(floor - 0.5);
            return;
        }

        let mut boxes = Vec::new();
        let mut roofs = Vec::new();
        statics.near(self.feet, &mut boxes, &mut roofs);
        if !statics.underground(self.feet + DVec3::Y * 0.5) {
            for g in worldgen::flora::near(map, self.feet.x, self.feet.z, 2.5) {
                if let Some(o) = worldgen::flora::obstacle(&g) {
                    let [x, y, z] = o.center;
                    boxes.push(Obb::from_rot(DVec3::new(x, y, z), Vec3::from(o.half), Quat::from_rotation_y(o.yaw)));
                }
            }
        }
        boxes.extend(dynamic.iter().filter(|b| b.center.distance(self.feet) < 6.0));

        if input.jump && (self.on_ground || self.swimming) {
            self.vel.y = if self.swimming { 4.0 } else { JUMP_SPEED };
            self.on_ground = false;
        }

        let steps = (dt / SUBSTEP).ceil().max(1.0) as i32;
        let h = dt / steps as f32;
        for _ in 0..steps {
            let under = statics.underground(self.feet + DVec3::Y * 0.5);
            self.substep(map, under, &boxes, &roofs, input.wish, h);
        }
    }

    fn substep(&mut self, map: &WorldMap, under: bool, boxes: &[Obb], roofs: &[Roof], wish: Vec3, h: f32) {
        let terrain = |x: f64, z: f64| if under { -1.0e6 } else { map.height_at(x, z) as f64 };
        let mut target = Vec2::new(wish.x, wish.z);
        if self.on_ground && !under && (self.feet.y - terrain(self.feet.x, self.feet.z)).abs() < 0.05 {
            let grad = terrain_slope(map, self.feet.x, self.feet.z);
            let steep = grad.length();
            if steep > 1e-4 {
                let up = grad / steep;
                let climb = target.dot(up);
                if steep > MAX_CLIMB {
                    if climb > 0.0 {
                        target -= up * climb;
                    }
                    target -= up * (steep - MAX_CLIMB) * 6.0;
                } else if climb > 0.0 {
                    target -= up * climb * (steep / MAX_CLIMB).min(1.0) * 0.6;
                }
            }
        }
        let accel = if self.on_ground || self.swimming { GROUND_ACCEL } else { AIR_ACCEL };
        let mut horiz = Vec2::new(self.vel.x, self.vel.z);
        let diff = target - horiz;
        let max = accel * h;
        horiz += if diff.length() > max { diff.normalize() * max } else { diff };
        self.vel.x = horiz.x;
        self.vel.z = horiz.y;

        self.feet.x += (self.vel.x * h) as f64;
        self.feet.z += (self.vel.z * h) as f64;
        for _ in 0..3 {
            for b in boxes {
                if b.top() > self.feet.y + STEP
                    && b.bottom() < self.feet.y + self.height
                    && let Some((dx, dz)) = b.push_out(self.feet.x, self.feet.z, RADIUS)
                {
                    self.feet.x += dx;
                    self.feet.z += dz;
                }
            }
        }

        self.vel.y -= GRAVITY * h;
        self.feet.y += (self.vel.y * h) as f64;

        let mut ground = terrain(self.feet.x, self.feet.z);
        for b in boxes {
            if b.top() <= self.feet.y + STEP && b.covers(self.feet.x, self.feet.z, RADIUS * 0.5) {
                ground = ground.max(b.top());
            }
            if self.vel.y > 0.0 && b.bottom() > self.feet.y + 0.5 && b.bottom() < self.feet.y + self.height && b.covers(self.feet.x, self.feet.z, 0.0) {
                self.vel.y = 0.0;
                self.feet.y = b.bottom() - self.height;
            }
        }
        for r in roofs {
            if let Some((under, top)) = r.surfaces(self.feet.x, self.feet.z) {
                if self.feet.y >= under - 0.3 {
                    if top <= self.feet.y + STEP {
                        ground = ground.max(top);
                    }
                } else if self.feet.y + self.height > under {
                    self.vel.y = self.vel.y.min(0.0);
                    self.feet.y = (under - self.height).max(ground);
                }
            }
        }

        self.swimming = false;
        if !under && let Some(w) = map.water_at(self.feet.x, self.feet.z) {
            let float = w as f64 - 1.35;
            if self.feet.y < float && ground < float {
                self.swimming = true;
                self.feet.y = float;
                self.vel.y = self.vel.y.max(0.0);
            }
        }

        if self.feet.y <= ground {
            if !self.on_ground && self.vel.y < 0.0 {
                self.impact = self.impact.max(-self.vel.y);
            }
            self.feet.y = ground;
            self.vel.y = 0.0;
            self.on_ground = true;
        } else if self.on_ground && self.vel.y <= 0.0 && self.feet.y - ground < STEP {
            self.feet.y = ground;
            self.vel.y = 0.0;
        } else {
            self.on_ground = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_landing_records_how_hard_it_was() {
        let map = worldgen::generate(worldgen::WorldConfig { seed: 3, size: 2048.0, ..Default::default() }, &|_, _| {});
        let colliders = Colliders::default();
        // Dropped from 10 m onto dry ground well away from anything built.
        let [x, _, z] = map.spawn;
        let (x, z) = ((x + 300.0) as f64, z as f64);
        let ground = map.height_at(x, z) as f64;
        assert!(map.water_at(x, z).is_none());
        let mut c = Controller::new(DVec3::new(x, ground + 10.0, z));
        for _ in 0..120 {
            c.update(&map, &colliders, &[], &MoveInput { wish: Vec3::ZERO, jump: false }, 1.0 / 60.0);
        }
        let expected = (2.0 * GRAVITY * 10.0).sqrt();
        assert!((c.impact - expected).abs() < 1.5, "landed at {:.1} m/s, expected about {expected:.1}", c.impact);
        // Standing still adds nothing more.
        let first = std::mem::take(&mut c.impact);
        assert!(first > 0.0);
        for _ in 0..30 {
            c.update(&map, &colliders, &[], &MoveInput { wish: Vec3::ZERO, jump: false }, 1.0 / 60.0);
        }
        assert_eq!(c.impact, 0.0);
    }

    #[test]
    fn trees_are_solid() {
        let map = worldgen::generate(worldgen::WorldConfig { seed: 3, size: 4096.0, ..Default::default() }, &|_, _| {});
        let colliders = Colliders::default();
        let n = (map.cfg.size as f64 / worldgen::flora::SPACING) as i64;
        let tree = (0..n * n)
            .filter_map(|k| worldgen::flora::at_cell(&map, k % n, k / n))
            .find(|g| {
                // On level ground, so the walk goes straight at it instead of sliding off down a slope.
                let level = [(-5.0, 0.0), (5.0, 0.0), (0.0, -2.0), (0.0, 2.0)].iter().all(|(dx, dz)| (map.height_at(g.x + dx, g.z + dz) - map.height_at(g.x, g.z)).abs() < 0.25);
                matches!(g.plant, worldgen::flora::Plant::Tree(worldgen::flora::TreeKind::Oak)) && level && worldgen::flora::near(&map, g.x, g.z, 6.0).len() == 1
            })
            .expect("no lone oak");
        let r = worldgen::flora::obstacle(&tree).unwrap().half[0] as f64;
        let start = DVec3::new(tree.x - 4.0, map.height_at(tree.x - 4.0, tree.z) as f64, tree.z);
        let mut c = Controller::new(start);
        for _ in 0..180 {
            c.update(&map, &colliders, &[], &MoveInput { wish: Vec3::X * 4.0, jump: false }, 1.0 / 60.0);
        }
        let gap = ((c.feet.x - tree.x).powi(2) + (c.feet.z - tree.z).powi(2)).sqrt();
        assert!(gap >= r + RADIUS as f64 - 0.05, "walked into the trunk: {gap:.2} m from its middle, trunk {r:.2} m");
        assert!(c.feet.x < tree.x, "walked through the tree");
    }

    #[test]
    fn push_out_of_rotated_box() {
        let b = Obb { center: DVec3::ZERO, half: Vec3::new(2.0, 1.0, 0.15), yaw: 0.7 };
        let (dx, dz) = b.push_out(0.0, 0.0, 0.35).expect("overlaps");
        let again = b.push_out(dx, dz, 0.35).map_or(0.0, |(x, z)| x.hypot(z));
        assert!(again < 1e-3);
        assert!(b.push_out(5.0, 5.0, 0.35).is_none());
    }

    #[test]
    fn yaw_roundtrip() {
        let b = Obb::from_rot(DVec3::ZERO, Vec3::ONE, Quat::from_rotation_y(1.2));
        assert!((b.yaw - 1.2).abs() < 1e-5);
    }

    #[test]
    fn roof_underside_peaks_at_ridge() {
        let spec = RoofSpec { ridge_x: true, half_len: 5.0, half_span: 4.0, eave: 3.0, rise: 3.0, overhang: 0.5, thickness: 0.3, hip: false, ceiling: None };
        assert_eq!(spec.underside(0.0, 0.0), Some(6.0));
        assert_eq!(spec.underside(0.0, 4.0), Some(3.0));
        assert!(spec.underside(0.0, 5.0).is_none());
    }

    #[test]
    fn jumping_from_tables_stays_under_ceilings() {
        let map = worldgen::generate(worldgen::WorldConfig { seed: 3, size: 4096.0, ..Default::default() }, &|_, _| {});
        let col = Colliders::for_world(&map);
        let mut checked = 0;
        for b in map.settlements.iter().flat_map(|t| &t.buildings) {
            let bp = blueprint::building(b);
            let rot = Quat::from_rotation_y(b.yaw);
            for part in bp.parts.iter().filter(|p| matches!(p.prop, Some(blueprint::PropShape::Table { .. }))) {
                let half = part.shape.collision_half().unwrap();
                let top = b.pos + (rot * (part.pos + Vec3::Y * half.y)).as_dvec3();
                let (mut boxes, mut roofs) = (Vec::new(), Vec::new());
                col.near(top, &mut boxes, &mut roofs);
                let flat = roofs.iter().filter(|r| r.surfaces(top.x, top.z).is_some()).filter_map(|r| r.spec.ceiling.map(|h| r.origin.y + h as f64));
                let Some(ceiling) = flat.filter(|&u| u > top.y).reduce(f64::min) else { continue };
                for dir in 0..8 {
                    let a = dir as f32 * std::f32::consts::FRAC_PI_4;
                    let mut c = Controller::new(top);
                    for f in 0..120 {
                        let wish = if f < 8 { Vec3::ZERO } else { Vec3::new(a.cos(), 0.0, a.sin()) };
                        c.update(&map, &col, &[], &MoveInput { wish, jump: true }, 1.0 / 60.0);
                        if c.feet.distance(top) < 1.5 {
                            assert!(c.feet.y + c.height <= ceiling + 0.01, "{:?}: head {:.2} m above the ceiling", b.kind, c.feet.y + c.height - ceiling);
                        }
                    }
                }
                checked += 1;
            }
        }
        assert!(checked > 10, "only {checked} tables under a roof");
    }
}


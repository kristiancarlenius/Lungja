use glam::{DVec2, DVec3, Vec3};

use crate::biome::Biome;
use crate::blueprint::{self, Blueprint, PartKind};
use crate::map::WorldMap;
use crate::names;
use crate::noise::smoothstep;
use crate::rng::{Rng, hash3, unit};
use crate::settlement::{Building, BuildingKind, PropKind, Road, Settlement, TownProp, obb_overlap};

const TAU: f64 = std::f64::consts::TAU;
/// Radius of the street where the spiral starts, just inside the gate.
pub const R0: f64 = 145.0;
/// Distance between two turns of the street, measured across.
pub const BAND: f64 = 34.0;
pub const TURNS: i64 = 3;
/// Height gained per turn of the street.
pub const RISE: f32 = 8.0;
pub const WALL_R: f64 = 166.0;
pub const STREET: f32 = 4.5;
const WALL_T: f64 = 3.0;
const WALL_H: f32 = 12.0;
const RETAIN: f64 = 5.5;
const BANK: f64 = 2.0;
const GATE_HALF: f64 = 3.0;
const INNER_GATE: f64 = TAU - 0.45;
const ALLEY_HALF: f64 = 1.3;
const STONE: u32 = 0x9a9488;
const WALL_STONE: u32 = 0xa8a294;
const SLATE: u32 = 0x4e5258;
const IRON: u32 = 0x3c3c40;

/// A walled city on a hill. One street winds up from the gate in a spiral, each turn held up by a
/// retaining wall, to the keep on the summit. Ground height is computed here rather than stored in the map grid,
/// so terraces and walls line up exactly.
#[derive(Debug, Clone)]
pub struct Castle {
    pub center: DVec2,
    pub base: f32,
    pub seed: u64,
    /// Stairways cutting between two turns: (lower turn, angle).
    pub alleys: Vec<(i64, f64)>,
}

fn wrap(a: f64) -> f64 {
    (a + std::f64::consts::PI).rem_euclid(TAU) - std::f64::consts::PI
}

fn shade(hex: u32, h: u64) -> u32 {
    let f = 0.9 + unit(h) * 0.2;
    let ch = |s: u32| ((((hex >> s) & 0xff) as f32 * f).clamp(0.0, 255.0) as u32) << s;
    ch(16) | ch(8) | ch(0)
}

impl Castle {
    pub fn polar(&self, x: f64, z: f64) -> (f64, f64) {
        let d = DVec2::new(x, z) - self.center;
        (d.length(), d.y.atan2(d.x).rem_euclid(TAU))
    }

    pub fn point(&self, r: f64, theta: f64) -> DVec2 {
        self.center + DVec2::new(theta.cos(), theta.sin()) * r
    }

    fn local(r: f64, theta: f64, y: f32) -> Vec3 {
        Vec3::new((theta.cos() * r) as f32, y, (theta.sin() * r) as f32)
    }

    /// Radius of the street's center line after turning `phi` radians from the gate.
    pub fn street_r(phi: f64) -> f64 {
        R0 - BAND / TAU * phi
    }

    fn boundary_r(m: i64, theta: f64) -> f64 {
        R0 - BAND * (m as f64 + 0.5 + theta / TAU)
    }

    /// Which turn of the street a point belongs to, and how far across it (-0.5 to 0.5, 0 on the street).
    pub fn band(&self, r: f64, theta: f64) -> (i64, f64) {
        let t = (R0 - r) / BAND - theta / TAU;
        let m = t.round();
        (m as i64, t - m)
    }

    pub fn band_height(&self, m: i64, theta: f64) -> f32 {
        if m < 0 {
            self.base
        } else if m >= TURNS {
            self.top()
        } else {
            self.base + RISE * (m as f32 + (theta / TAU) as f32)
        }
    }

    pub fn top(&self) -> f32 {
        self.base + RISE * TURNS as f32
    }

    pub fn height_polar(&self, r: f64, theta: f64) -> f32 {
        if r >= WALL_R {
            return self.base;
        }
        let (m, d) = self.band(r, theta);
        let e = BANK / BAND;
        let h = self.band_height(m, theta);
        if d > 0.5 - e {
            let s = smoothstep(-e as f32, e as f32, (d - 0.5) as f32);
            h + (self.band_height(m + 1, theta) - h) * s
        } else if d < -0.5 + e {
            let lo = self.band_height(m - 1, theta);
            lo + (h - lo) * smoothstep(-e as f32, e as f32, (d + 0.5) as f32)
        } else {
            h
        }
    }

    /// City ground height near a point and how strongly it replaces the natural terrain.
    pub fn ground(&self, x: f64, z: f64) -> Option<(f32, f32)> {
        let (r, theta) = self.polar(x, z);
        if r > WALL_R + 60.0 {
            return None;
        }
        let w = 1.0 - smoothstep((WALL_R + 6.0) as f32, (WALL_R + 55.0) as f32, r as f32);
        Some((self.height_polar(r, theta), w))
    }

    /// A point outside the main gate and the direction into the city.
    pub fn gate(&self) -> (DVec2, DVec2) {
        (self.point(WALL_R + 18.0, 0.0), DVec2::new(-1.0, 0.0))
    }

    /// True if nothing built stands here: not on a retaining wall, a stairway or in the gate passages.
    fn open_ground(&self, p: DVec2) -> bool {
        let (r, theta) = self.polar(p.x, p.y);
        if r > WALL_R - 4.0 {
            return false;
        }
        let t = (R0 - r) / BAND - theta / TAU;
        let wall = (RETAIN / 2.0 + 0.5) / BAND;
        if (-1..TURNS).any(|k| (t - (k as f64 + 0.5)).abs() < wall) {
            return false;
        }
        for &(m, a) in &self.alleys {
            if t > m as f64 - 0.05 && t < m as f64 + 1.05 && (wrap(theta - a) * r).abs() < ALLEY_HALF + 1.0 {
                return false;
            }
        }
        let (m, _) = self.band(r, theta);
        !(m == TURNS - 1 && (wrap(theta - INNER_GATE) * r).abs() < 6.0)
    }

    fn segment(bp: &mut Blueprint, a: Vec3, b: Vec3, y0: f32, y1: f32, thick: f32, color: u32) {
        let d = b - a;
        let len = (d.x * d.x + d.z * d.z).sqrt();
        let c = (a + b) / 2.0;
        let yaw = (-d.z).atan2(d.x);
        bp.rotated(Vec3::new(c.x, (y0 + y1) / 2.0, c.z), Vec3::new(len / 2.0 + 0.12, (y1 - y0) / 2.0, thick / 2.0), yaw, color, true, PartKind::Exterior);
    }

    fn round_tower(bp: &mut Blueprint, c: Vec3, radius: f32, y0: f32, height: f32, roof: bool) {
        for k in 0..4 {
            let yaw = k as f32 * std::f32::consts::FRAC_PI_8;
            bp.rotated(Vec3::new(c.x, (y0 + height) / 2.0, c.z), Vec3::new(radius * 0.92, (height - y0) / 2.0, radius * 0.92), yaw, WALL_STONE, true, PartKind::Exterior);
        }
        for k in 0..14 {
            let a = k as f32 / 14.0 * std::f32::consts::TAU;
            let p = c + Vec3::new(a.cos(), 0.0, a.sin()) * (radius - 0.35);
            bp.rotated(Vec3::new(p.x, height + 0.6, p.z), Vec3::new(0.45, 0.6, 0.3), -a - std::f32::consts::FRAC_PI_2, STONE, true, PartKind::Exterior);
        }
        for k in 0..3 {
            let a = k as f32 / 3.0 * std::f32::consts::TAU + 0.4;
            let p = c + Vec3::new(a.cos(), 0.0, a.sin()) * (radius - 0.02);
            bp.rotated(Vec3::new(p.x, height * 0.6, p.z), Vec3::new(0.1, 0.7, 0.1), -a, 0x1c1a18, false, PartKind::Exterior);
        }
        if roof {
            for layer in 0..6 {
                let f = 1.0 - layer as f32 / 6.0;
                let r = (radius + 0.4) * f;
                let y = height + 1.4 + layer as f32 * 1.0;
                for k in 0..2 {
                    bp.rotated(Vec3::new(c.x, y + 0.5, c.z), Vec3::new(r * 0.9, 0.5, r * 0.9), k as f32 * std::f32::consts::FRAC_PI_4, SLATE, false, PartKind::Roof);
                }
            }
        }
    }

    fn torch(bp: &mut Blueprint, at: Vec3) {
        bp.glow(at, Vec3::new(0.1, 0.16, 0.1), 0xffb050);
        bp.light(at + Vec3::Y * 0.3, [1.0, 0.62, 0.32], 10.0, false, true);
    }

    /// Curtain wall, towers, gates, retaining walls and stairways, in a frame centered on the city at base height.
    pub fn fortifications(&self) -> Blueprint {
        let mut bp = Blueprint::default();
        let y = |h: f32| h - self.base;

        let g = GATE_HALF / WALL_R;
        let rc = WALL_R + WALL_T / 2.0;
        let n = (TAU * rc / 6.0).ceil() as usize;
        for k in 0..n {
            let (t0, t1) = (g + (TAU - 2.0 * g) * k as f64 / n as f64, g + (TAU - 2.0 * g) * (k + 1) as f64 / n as f64);
            let color = shade(WALL_STONE, hash3(self.seed, k as i64, 1));
            Self::segment(&mut bp, Self::local(rc, t0, 0.0), Self::local(rc, t1, 0.0), -3.0, WALL_H, WALL_T as f32, color);
            let edge = WALL_R + WALL_T - 0.35;
            blueprint::crenels(&mut bp, Self::local(edge, t0, 0.0), Self::local(edge, t1, 0.0), WALL_H, STONE);
        }
        for k in 1..10 {
            let a = TAU * k as f64 / 10.0;
            Self::round_tower(&mut bp, Self::local(WALL_R + 1.8, a, 0.0), 4.2, -3.0, WALL_H + 4.0, k % 2 == 1);
        }
        for side in [-1.0f64, 1.0] {
            let a = side * (g + 4.6 / WALL_R);
            Self::round_tower(&mut bp, Self::local(WALL_R + 1.8, a, 0.0), 4.6, -3.0, WALL_H + 6.0, true);
            Self::torch(&mut bp, Self::local(WALL_R + WALL_T + 0.3, side * (g + 0.6 / WALL_R), 3.2));
        }
        Self::segment(&mut bp, Self::local(rc, -g, 0.0), Self::local(rc, g, 0.0), 6.2, WALL_H, WALL_T as f32 + 0.6, WALL_STONE);
        blueprint::crenels(&mut bp, Self::local(WALL_R + WALL_T - 0.35, -g, 0.0), Self::local(WALL_R + WALL_T - 0.35, g, 0.0), WALL_H, STONE);
        for k in 0..7 {
            let a = -g + 2.0 * g * (k as f64 + 0.5) / 7.0;
            let p = Self::local(WALL_R + WALL_T + 0.1, a, 6.0);
            bp.cube(p - Vec3::new(0.06, 0.5, 0.06), p + Vec3::new(0.06, 0.5, 0.06), IRON, false, PartKind::Exterior);
        }

        for m in -1..TURNS {
            let mid_r = Self::boundary_r(m, std::f64::consts::PI);
            let steps = (TAU * mid_r / 2.5).ceil() as usize;
            let cut: Vec<(f64, f64)> = self
                .alleys
                .iter()
                .filter(|a| a.0 == m)
                .map(|a| {
                    let w = (ALLEY_HALF + 0.05) / Self::boundary_r(m, a.1);
                    (a.1 - w, a.1 + w)
                })
                .collect();
            for k in 0..steps {
                let (t0, t1) = (TAU * k as f64 / steps as f64, TAU * (k + 1) as f64 / steps as f64);
                let mut pieces = vec![(t0, t1)];
                for &(c0, c1) in &cut {
                    pieces = pieces
                        .into_iter()
                        .flat_map(|(a, b)| {
                            if b <= c0 || a >= c1 {
                                vec![(a, b)]
                            } else {
                                [(a, c0), (c1, b)].into_iter().filter(|(x, y)| y - x > 1e-4).collect()
                            }
                        })
                        .collect();
                }
                for (a, b) in pieces {
                    let mid = (a + b) / 2.0;
                    let (lo, hi) = (y(self.band_height(m, mid)), y(self.band_height(m + 1, mid)));
                    if hi - lo < 0.5 || (m == TURNS - 1 && mid > INNER_GATE - 0.05) {
                        continue;
                    }
                    let (ra, rb) = (Self::boundary_r(m, a), Self::boundary_r(m, b));
                    let color = shade(STONE, hash3(self.seed ^ 0x3E7, m, k as i64));
                    Self::segment(&mut bp, Self::local(ra, a, 0.0), Self::local(rb, b, 0.0), lo - 1.5, hi, RETAIN as f32, color);
                    if hi - lo > 1.2 {
                        let off = RETAIN / 2.0 - 0.35;
                        let (pa, pb) = (Self::local(ra + off, a, 0.0), Self::local(rb + off, b, 0.0));
                        Self::segment(&mut bp, pa, pb, hi, hi + 1.1, 0.7, color);
                        let citadel = m == TURNS - 1 || (m == TURNS - 2 && mid > INNER_GATE);
                        if citadel {
                            blueprint::crenels(&mut bp, pa, pb, hi + 1.1, STONE);
                        }
                    }
                }
            }
        }

        for &(m, a) in &self.alleys {
            let lo = y(self.band_height(m, a));
            let hi = y(self.band_height(m + 1, a));
            let start = Self::street_r(TAU * m as f64 + a) - STREET as f64 / 2.0;
            let end = Self::boundary_r(m, a) - RETAIN / 2.0 - 0.3;
            let count = ((hi - lo) / 0.25).ceil().max(1.0) as usize;
            let run = (start - end) / count as f64;
            for k in 0..count {
                let (r_out, r_in) = (start - k as f64 * run, start - (k + 1) as f64 * run);
                let top = lo + (k + 1) as f32 * (hi - lo) / count as f32;
                Self::segment(&mut bp, Self::local(r_out, a, 0.0), Self::local(r_in, a, 0.0), lo - 0.5, top, (ALLEY_HALF * 2.0) as f32, shade(0x8a8478, k as u64));
            }
        }

        let gate_phi = TAU * (TURNS - 1) as f64 + INNER_GATE;
        let h = y(self.band_height(TURNS - 1, INNER_GATE));
        let (r_out, r_in) = (Self::boundary_r(TURNS - 2, INNER_GATE), Self::boundary_r(TURNS - 1, INNER_GATE));
        let rc = Self::street_r(gate_phi);
        for (a, b) in [(r_in, rc - 2.2), (rc + 2.2, r_out)] {
            Self::segment(&mut bp, Self::local(a, INNER_GATE, 0.0), Self::local(b, INNER_GATE, 0.0), h - 1.5, h + 8.0, 2.5, WALL_STONE);
        }
        Self::segment(&mut bp, Self::local(rc - 2.2, INNER_GATE, 0.0), Self::local(rc + 2.2, INNER_GATE, 0.0), h + 4.6, h + 8.0, 2.5, WALL_STONE);
        blueprint::crenels(&mut bp, Self::local(r_in, INNER_GATE, 0.0), Self::local(r_out, INNER_GATE, 0.0), h + 8.0, STONE);
        for side in [-1.0f64, 1.0] {
            let c = Self::local(rc + side * 4.4, INNER_GATE, 0.0);
            bp.cube(c + Vec3::new(-2.1, h - 1.5, -2.1), c + Vec3::new(2.1, h + 11.0, 2.1), WALL_STONE, true, PartKind::Exterior);
            for (p, q) in [((-2.1, -2.1), (2.1, -2.1)), ((2.1, -2.1), (2.1, 2.1)), ((2.1, 2.1), (-2.1, 2.1)), ((-2.1, 2.1), (-2.1, -2.1))] {
                blueprint::crenels(&mut bp, c + Vec3::new(p.0, 0.0, p.1), c + Vec3::new(q.0, 0.0, q.1), h + 11.0, STONE);
            }
            blueprint::spire(&mut bp, c, 1.8, h + 12.2, 4.5, SLATE);
            for t in [-1.6f64, 1.6] {
                Self::torch(&mut bp, Self::local(rc + side * 2.0, INNER_GATE + t / rc, h + 3.0));
            }
        }
        bp
    }
}

struct Builder {
    castle: Castle,
    town: Settlement,
    rng: Rng,
    next_id: u32,
}

impl Builder {
    fn ground(&self, p: DVec2) -> f32 {
        let (r, theta) = self.castle.polar(p.x, p.y);
        self.castle.height_polar(r, theta)
    }

    fn place(&mut self, kind: BuildingKind, center: DVec2, yaw: f32, size: (f32, f32)) -> bool {
        let mut b = Building {
            id: self.next_id,
            kind,
            pos: DVec3::new(center.x, 0.0, center.y),
            yaw,
            width: size.0,
            depth: size.1,
            foundation: 0.0,
            door_drop: 0.0,
            seed: self.rng.next_u64(),
        };
        let mut pts = b.corners(0.3).to_vec();
        pts.push(center);
        if pts.iter().any(|p| !self.castle.open_ground(*p)) {
            return false;
        }
        if b.corners(0.2).iter().any(|c| self.town.road_clearance(c.x, c.y) < 0.0) {
            return false;
        }
        if self.town.buildings.iter().any(|o| obb_overlap(o, &b, 0.12)) {
            return false;
        }
        let heights: Vec<f32> = pts.iter().map(|p| self.ground(*p)).collect();
        let (lo, hi) = heights.iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
        if hi - lo > 1.2 {
            return false;
        }
        let floor = hi + 0.25;
        let front = b.to_world(Vec3::new(0.0, 0.0, b.depth / 2.0 + 1.0));
        b.pos.y = floor as f64;
        b.foundation = floor - lo + 0.4;
        b.door_drop = (floor - self.ground(DVec2::new(front.x, front.z))).max(0.0);
        self.next_id += 1;
        self.town.buildings.push(b);
        true
    }

    /// Lines both sides of every turn of the street with houses, fronts facing the street.
    fn houses(&mut self) {
        let mut specials = vec![BuildingKind::Tavern, BuildingKind::Smithy, BuildingKind::Shop, BuildingKind::Shop, BuildingKind::Tavern];
        for side in [1.0f64, -1.0] {
            let end = TAU * TURNS as f64 - (TAU - INNER_GATE) - 0.12;
            let mut phi = 0.16;
            while phi < end {
                let kind = if self.rng.chance(0.06) && !specials.is_empty() { specials.remove(0) } else { BuildingKind::Townhouse };
                let size = kind.size(&mut self.rng);
                let off = STREET as f64 / 2.0 + 0.5 + size.1 as f64 / 2.0;
                let r = Castle::street_r(phi) + side * off;
                let half = size.0 as f64 / 2.0 / r;
                let theta = phi + half;
                let p = self.castle.point(r, theta);
                let normal = DVec2::new(theta.cos(), theta.sin()) * side;
                let yaw = (-normal.x).atan2(-normal.y) as f32;
                let skip = self.rng.chance(0.07);
                if !skip && self.place(kind, p, yaw, size) {
                    phi += (size.0 as f64 + self.rng.range(0.15, 0.9) as f64) / r;
                } else {
                    if kind != BuildingKind::Townhouse {
                        specials.insert(0, kind);
                    }
                    phi += if skip { 5.0 } else { 1.5 } / r;
                }
            }
        }
    }

    fn summit(&mut self) {
        let top = self.castle.top() as f64;
        let mut keep = Building {
            id: self.next_id,
            kind: BuildingKind::Keep,
            pos: DVec3::new(self.castle.center.x, top + 0.3, self.castle.center.y),
            yaw: std::f32::consts::FRAC_PI_2,
            width: 18.0,
            depth: 18.0,
            foundation: 1.2,
            door_drop: 0.3,
            seed: self.rng.next_u64(),
        };
        keep.pos.x -= 3.0;
        self.next_id += 1;
        self.town.buildings.push(keep);
        for (kind, a) in [(BuildingKind::Temple, 1.9f64), (BuildingKind::Hall, 4.2)] {
            for r in [30.0, 28.0, 33.0, 26.0, 36.0] {
                let p = self.castle.point(r, a);
                let to = self.castle.center - p;
                let yaw = (to.x).atan2(to.y) as f32;
                let size = kind.size(&mut self.rng);
                if self.place(kind, p, yaw, size) {
                    break;
                }
            }
        }
    }

    fn roads(&mut self) {
        let mut pts = Vec::new();
        let mut phi = 0.0;
        let end = TAU * TURNS as f64;
        while phi < end {
            pts.push(self.castle.point(Castle::street_r(phi), phi));
            phi += 3.0 / Castle::street_r(phi);
        }
        pts.push(self.castle.point(Castle::street_r(end), end));
        for w in pts.windows(2) {
            self.town.roads.push(Road { a: w[0], b: w[1], width: STREET });
        }
        let gate_out = self.castle.point(WALL_R + WALL_T + 8.0, 0.0);
        self.town.roads.push(Road { a: gate_out, b: self.castle.point(R0, 0.0), width: 5.0 });
        let summit = self.castle.point(Castle::street_r(end), 0.0);
        self.town.roads.push(Road { a: summit, b: self.castle.point(7.0, 0.0), width: 5.0 });
    }

    fn props(&mut self) {
        let c = self.castle.clone();
        let ground = |p: DVec2| DVec3::new(p.x, c.height_polar(p.distance(c.center), c.polar(p.x, p.y).1) as f64, p.y);
        let well = c.point(16.0, 0.9);
        self.town.props.push(TownProp { kind: PropKind::Well, pos: ground(well), yaw: 0.0 });
        for k in 0..6 {
            let a = 3.0 + k as f64 * 0.42;
            let r = (Castle::boundary_r(-1, a) + WALL_R) / 2.0;
            let p = c.point(r, a);
            if !c.open_ground(p) {
                continue;
            }
            let yaw = (-a.cos()).atan2(-a.sin()) as f32 + std::f32::consts::FRAC_PI_2;
            let kind = if k % 3 == 2 { PropKind::Barrel } else { PropKind::Stall };
            self.town.props.push(TownProp { kind, pos: ground(p), yaw });
        }
        let doors: Vec<(DVec3, f32)> = self
            .town
            .buildings
            .iter()
            .filter(|b| b.kind == BuildingKind::Townhouse)
            .map(|b| (b.to_world(Vec3::new(b.width / 2.0 - 0.5, 0.0, b.depth / 2.0 + 0.45)), b.yaw))
            .collect();
        for (p, yaw) in doors {
            if self.rng.chance(0.25) {
                let q = DVec2::new(p.x, p.z);
                if self.town.road_clearance(q.x, q.y) > -0.3 {
                    self.town.props.push(TownProp { kind: PropKind::Barrel, pos: ground(q), yaw });
                }
            }
        }
    }
}

fn site_ok(map: &WorldMap, c: DVec2) -> Option<(f32, f32)> {
    let size = map.size() as f64;
    if c.x < WALL_R + 300.0 || c.y < WALL_R + 300.0 || c.x > size - WALL_R - 300.0 || c.y > size - WALL_R - 300.0 {
        return None;
    }
    if !matches!(map.biome_at(c.x, c.y), Biome::Grassland | Biome::Forest | Biome::Steppe | Biome::Taiga) {
        return None;
    }
    let mut sum = 0.0;
    let mut n = 0.0;
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for r in [0.0, 50.0, 100.0, 150.0, 200.0, 240.0] {
        for k in 0..16 {
            let a = k as f64 / 16.0 * TAU;
            let p = c + DVec2::new(a.cos(), a.sin()) * r;
            if map.water_at(p.x, p.y).is_some() {
                return None;
            }
            let h = map.height_at(p.x, p.y);
            if r <= WALL_R {
                sum += h;
                n += 1.0;
            }
            lo = lo.min(h);
            hi = hi.max(h);
        }
    }
    let base = sum / n;
    (2.0..280.0).contains(&base).then_some((base, hi - lo))
}

/// Founds a castle city some way from the first town.
pub fn generate(map: &mut WorldMap) {
    let Some(town) = map.settlements.first() else { return };
    let home = town.center;
    let mut rng = Rng::new(map.cfg.seed ^ 0xCA57);
    let mut best: Option<(f32, DVec2, f32)> = None;
    for r in [1100.0, 1400.0, 1700.0, 2000.0, 2400.0] {
        for k in 0..20 {
            let a = k as f64 / 20.0 * TAU;
            let c = home + DVec2::new(a.cos(), a.sin()) * r;
            if let Some((base, spread)) = site_ok(map, c) {
                let score = -spread - (r as f32 - 1400.0).abs() * 0.01;
                if best.is_none_or(|b| score > b.0) {
                    best = Some((score, c, base));
                }
            }
        }
    }
    let Some((_, center, base)) = best else {
        log::warn!("no site found for a castle city");
        return;
    };
    let mut alleys = Vec::new();
    for m in 0..TURNS - 1 {
        alleys.push((m, rng.range(0.8, 2.4) as f64));
        alleys.push((m, rng.range(3.8, 5.4) as f64));
    }
    let castle = Castle { center, base: base + 1.0, seed: rng.next_u64(), alleys };
    let name = format!("{} Castle", names::town_name(&mut rng));
    let town = Settlement {
        name,
        center,
        radius: WALL_R + 6.0,
        plaza_radius: 22.0,
        ground: castle.top(),
        buildings: Vec::new(),
        roads: Vec::new(),
        props: Vec::new(),
        castle: None,
    };
    let mut b = Builder { castle, town, rng, next_id: 10_000 };
    b.roads();
    b.summit();
    b.houses();
    b.props();
    let mut town = b.town;
    log::info!("castle city {} with {} buildings at {:.0} {:.0}", town.name, town.buildings.len(), center.x, center.y);
    town.castle = Some(b.castle);
    map.settlements.push(town);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn castle() -> Castle {
        Castle { center: DVec2::ZERO, base: 10.0, seed: 1, alleys: vec![(0, 1.5)] }
    }

    #[test]
    fn spiral_street_climbs_smoothly() {
        let c = castle();
        let mut last = c.base;
        let mut phi = 0.0;
        while phi < TAU * TURNS as f64 {
            let p = c.point(Castle::street_r(phi), phi);
            let h = c.height_polar(p.length(), c.polar(p.x, p.y).1);
            assert!((h - last).abs() < 0.2, "jump at phi {phi}: {last} -> {h}");
            last = h;
            phi += 0.01;
        }
        assert!((last - c.top()).abs() < 0.3);
    }

    #[test]
    fn terraces_step_up_inward() {
        let c = castle();
        let theta = 1.0;
        let outer = c.height_polar(Castle::street_r(theta), theta);
        let inner = c.height_polar(Castle::street_r(theta + TAU), theta);
        assert!((inner - outer - RISE).abs() < 0.01);
        assert!(!c.open_ground(c.point(Castle::boundary_r(0, theta), theta)));
    }

    #[test]
    fn fortifications_are_well_formed() {
        let bp = castle().fortifications();
        assert!(bp.parts.len() > 500);
        for p in &bp.parts {
            if let crate::blueprint::Shape::Box(h) = p.shape {
                assert!(h.min_element() > 0.0);
            }
        }
    }
}

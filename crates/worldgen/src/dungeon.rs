use std::cmp::Ordering;
use std::collections::{BinaryHeap, VecDeque};

use glam::{DVec2, DVec3, Quat, Vec2, Vec3};

use crate::blueprint::{self, Blueprint, PartKind, Shape};
use crate::map::WorldMap;
use crate::noise::smoothstep;
use crate::rng::{Rng, hash3, unit};

pub const TILE: f32 = 4.0;
/// Height of the crypt floor above the first underground level.
pub const DEPTH: f32 = 16.0;
pub const W: usize = 26;
pub const H: usize = 34;
const ENTRY_X: usize = 13;
const ENTRY_STAIRS: usize = 8;
const SHAFT: usize = 3;
const STAIR_DROP: f32 = 2.0;
const STEPS: usize = 6;
const CORRIDOR: f32 = 3.4;
const UPPER: f32 = 0.0;
const LOWER: f32 = -6.0;
/// Nothing underground reaches above this. The crypt plinth covers the rest.
const CAP: f32 = DEPTH - 1.9;
const PLINTH_MARGIN: f32 = 6.0;
const CRYPT_HALF: Vec2 = Vec2::new(6.0, 8.0);

/// Grid directions: 0 is +x, 1 is +z, 2 is -x, 3 is -z.
pub const DIRS: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stair {
    /// Direction you walk to go down.
    pub down: u8,
    pub hi: f32,
    pub lo: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Solid,
    Entry,
    Upper,
    Lower,
    Link,
}

#[derive(Debug, Clone, Copy)]
pub struct Cell {
    pub group: Group,
    pub floor: f32,
    pub ceil: f32,
    pub stair: Option<Stair>,
    /// Open to the crypt above: no ceiling.
    pub shaft: bool,
    pub room: Option<u8>,
}

impl Default for Cell {
    fn default() -> Self {
        Self { group: Group::Solid, floor: 0.0, ceil: 0.0, stair: None, shaft: false, room: None }
    }
}

impl Cell {
    pub fn open(&self) -> bool {
        self.group != Group::Solid
    }

    pub fn low(&self) -> f32 {
        self.stair.map_or(self.floor, |s| s.lo)
    }

    /// Floor height where this tile meets its neighbor in direction `d`, if you can walk across that edge.
    pub fn edge(&self, d: u8) -> Option<f32> {
        match self.stair {
            None => Some(self.floor),
            Some(s) if d == s.down => Some(s.lo),
            Some(s) if d == (s.down + 2) % 4 => Some(s.hi),
            Some(_) => None,
        }
    }

    /// Floor height at a point inside the tile, fx and fz in 0..1.
    pub fn floor_at(&self, fx: f32, fz: f32) -> f32 {
        match self.stair {
            None => self.floor,
            Some(s) => {
                let t = match s.down {
                    0 => fx,
                    1 => fz,
                    2 => 1.0 - fx,
                    _ => 1.0 - fz,
                };
                s.hi - (s.hi - s.lo) * t.clamp(0.0, 1.0)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomKind {
    Entry,
    Plain,
    Tomb,
    Hall,
    Boss,
}

#[derive(Debug, Clone, Copy)]
pub struct Room {
    pub x0: usize,
    pub z0: usize,
    pub w: usize,
    pub d: usize,
    pub kind: RoomKind,
}

impl Room {
    fn overlaps(&self, o: &Room, gap: usize) -> bool {
        self.x0 < o.x0 + o.w + gap && o.x0 < self.x0 + self.w + gap && self.z0 < o.z0 + o.d + gap && o.z0 < self.z0 + self.d + gap
    }

    fn tiles(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        (self.z0..self.z0 + self.d).flat_map(move |j| (self.x0..self.x0 + self.w).map(move |i| (i, j)))
    }

    fn center(&self) -> Vec2 {
        Vec2::new((self.x0 as f32 + self.w as f32 / 2.0) * TILE, (self.z0 as f32 + self.d as f32 / 2.0) * TILE)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Foe {
    Skeleton,
    Guard,
    Archer,
    Lord,
}

#[derive(Debug, Clone, Copy)]
pub struct FoeSpawn {
    pub foe: Foe,
    pub pos: Vec3,
    pub yaw: f32,
}

/// An underground crypt: a tile grid of rooms on two levels below a small stone building.
/// Local frame: x and z in meters from the grid corner, y = 0 is the upper level floor.
#[derive(Debug, Clone)]
pub struct Dungeon {
    pub name: String,
    pub seed: u64,
    pub origin: DVec3,
    pub yaw: f32,
    pub cells: Vec<Cell>,
    pub rooms: Vec<Room>,
    pub foes: Vec<FoeSpawn>,
    pub chest: (Vec3, f32),
}

fn idx(i: usize, j: usize) -> usize {
    j * W + i
}

fn step(i: usize, j: usize, d: u8) -> Option<(usize, usize)> {
    let (dx, dz) = DIRS[d as usize];
    let (ni, nj) = (i as i32 + dx, j as i32 + dz);
    (ni >= 0 && nj >= 0 && (ni as usize) < W && (nj as usize) < H).then_some((ni as usize, nj as usize))
}

fn tile_center(i: usize, j: usize) -> Vec2 {
    Vec2::new((i as f32 + 0.5) * TILE, (j as f32 + 0.5) * TILE)
}

impl Dungeon {
    pub fn cell(&self, i: usize, j: usize) -> &Cell {
        &self.cells[idx(i, j)]
    }

    pub fn rot(&self) -> Quat {
        Quat::from_rotation_y(self.yaw)
    }

    pub fn to_world(&self, local: Vec3) -> DVec3 {
        self.origin + (self.rot() * local).as_dvec3()
    }

    pub fn to_local(&self, p: DVec3) -> Vec3 {
        self.rot().inverse() * (p - self.origin).as_vec3()
    }

    pub fn crypt_origin(&self) -> DVec3 {
        self.to_world(Vec3::new((ENTRY_X as f32 + 0.5) * TILE, DEPTH, CRYPT_HALF.y))
    }

    pub fn crypt_yaw(&self) -> f32 {
        self.yaw + std::f32::consts::PI
    }

    /// Point on the plinth in front of the crypt door, facing it.
    pub fn entrance(&self) -> (DVec3, DVec3) {
        let front = self.to_world(Vec3::new((ENTRY_X as f32 + 0.5) * TILE, DEPTH, -3.5));
        let door = self.to_world(Vec3::new((ENTRY_X as f32 + 0.5) * TILE, DEPTH, 0.0));
        (front, (door - front).normalize())
    }

    pub fn passable(&self, i: usize, j: usize, d: u8) -> Option<(usize, usize)> {
        let (ni, nj) = step(i, j, d)?;
        let (a, b) = (self.cell(i, j), self.cell(ni, nj));
        if !a.open() || !b.open() {
            return None;
        }
        let (ea, eb) = (a.edge(d)?, b.edge((d + 2) % 4)?);
        ((ea - eb).abs() < 0.6).then_some((ni, nj))
    }

    /// The open tile containing a world point, if the point is inside the dungeon.
    pub fn tile_at(&self, p: DVec3) -> Option<(usize, usize)> {
        let l = self.to_local(p);
        if l.x < 0.0 || l.z < 0.0 {
            return None;
        }
        let (i, j) = ((l.x / TILE) as usize, (l.z / TILE) as usize);
        if i >= W || j >= H {
            return None;
        }
        let c = self.cell(i, j);
        let top = if c.shaft { DEPTH + 4.0 } else { c.ceil };
        (c.open() && l.y > c.low() - 3.0 && l.y < top).then_some((i, j))
    }

    /// World position of the middle of a tile at floor height.
    pub fn tile_point(&self, i: usize, j: usize) -> DVec3 {
        let c = tile_center(i, j);
        self.to_world(Vec3::new(c.x, self.cell(i, j).floor_at(0.5, 0.5), c.y))
    }

    pub fn floor_at(&self, p: DVec3) -> Option<f64> {
        let (i, j) = self.tile_at(p)?;
        let l = self.to_local(p);
        let local = self.cell(i, j).floor_at(l.x / TILE - i as f32, l.z / TILE - j as f32);
        Some(self.origin.y + local as f64)
    }

    fn plinth_local(&self) -> (Vec2, Vec2) {
        let c = Vec2::new((ENTRY_X as f32 + 0.5) * TILE, CRYPT_HALF.y);
        (c, CRYPT_HALF + Vec2::splat(PLINTH_MARGIN))
    }

    /// Distance from a world point to the plinth rectangle, 0 inside.
    pub fn plinth_distance(&self, x: f64, z: f64) -> f32 {
        let l = self.to_local(DVec3::new(x, self.origin.y, z));
        let (c, half) = self.plinth_local();
        let d = (Vec2::new(l.x, l.z) - c).abs() - half;
        d.max(Vec2::ZERO).length()
    }

    /// True if the plinth covers this point, so the terrain surface should not be drawn there.
    pub fn in_plinth(&self, x: f64, z: f64) -> bool {
        let l = self.to_local(DVec3::new(x, self.origin.y, z));
        let (c, half) = self.plinth_local();
        let d = (Vec2::new(l.x, l.z) - c).abs();
        d.x < half.x && d.y < half.y
    }

    pub fn flat_influence(&self, x: f64, z: f64) -> f32 {
        1.0 - smoothstep(4.0, 30.0, self.plinth_distance(x, z))
    }

    fn neighbors(&self, i: usize, j: usize) -> impl Iterator<Item = &Cell> + '_ {
        (0..4u8).filter_map(move |d| step(i, j, d)).map(|(a, b)| self.cell(a, b)).filter(|c| c.open())
    }

    fn ceil_top(&self, i: usize, j: usize) -> f32 {
        let c = self.cell(i, j);
        let hi = self.neighbors(i, j).map(|n| n.ceil).fold(c.ceil, f32::max);
        (hi + 0.5).min(CAP)
    }

    fn floor_bottom(&self, i: usize, j: usize) -> f32 {
        let c = self.cell(i, j);
        self.neighbors(i, j).map(|n| n.low()).fold(c.low(), f32::min) - 0.5
    }

    /// Boxes, local to the dungeon, where the terrain surface is ignored by physics.
    pub fn volumes(&self) -> Vec<(Vec3, Vec3)> {
        let mut out = Vec::new();
        for j in 0..H {
            for i in 0..W {
                let c = self.cell(i, j);
                if !c.open() {
                    continue;
                }
                let lo = self.floor_bottom(i, j) - 1.0;
                let hi = if c.shaft { DEPTH + 3.0 } else { self.ceil_top(i, j) };
                let p = tile_center(i, j);
                out.push((Vec3::new(p.x, (lo + hi) / 2.0, p.y), Vec3::new(TILE / 2.0, (hi - lo) / 2.0, TILE / 2.0)));
            }
        }
        out
    }

    /// Highest point of the underground structure above a tile, for checking it stays below the terrain.
    fn top_over(&self, i: usize, j: usize) -> Option<f32> {
        let c = self.cell(i, j);
        if c.open() && !c.shaft {
            return Some(self.ceil_top(i, j));
        }
        if !c.open() && self.neighbors(i, j).next().is_some() {
            let hi = self.neighbors(i, j).map(|n| n.ceil).fold(f32::MIN, f32::max);
            return Some((hi + 0.5).min(CAP));
        }
        None
    }

    pub fn crypt(&self) -> Blueprint {
        blueprint::crypt(self.seed)
    }

    /// Walls, floors, ceilings, stairs and furnishings, in the dungeon's local frame.
    pub fn underground(&self) -> Blueprint {
        let mut bp = Blueprint::default();
        let cave = PartKind::Cave;
        let add = |bp: &mut Blueprint, min: Vec3, max: Vec3, color: u32, solid: bool, kind: PartKind| {
            let half = (max - min) / 2.0;
            bp.parts.push(blueprint::Part { shape: Shape::Box(half), pos: min + half, rot: Quat::IDENTITY, color, solid, kind, prop: None });
        };
        let shade = |hex: u32, h: u64, amount: f32| -> u32 {
            let f = 1.0 + (unit(h) - 0.5) * amount;
            let ch = |s: u32| ((((hex >> s) & 0xff) as f32 * f).clamp(0.0, 255.0) as u32) << s;
            ch(16) | ch(8) | ch(0)
        };

        for j in 0..H {
            for i in 0..W {
                let c = *self.cell(i, j);
                let (x0, z0) = (i as f32 * TILE, j as f32 * TILE);
                let (x1, z1) = (x0 + TILE, z0 + TILE);
                let h = hash3(self.seed, i as i64, j as i64);
                if c.open() {
                    let bottom = self.floor_bottom(i, j);
                    match c.stair {
                        Some(s) => {
                            for k in 0..STEPS {
                                let top = s.hi - k as f32 * (s.hi - s.lo) / STEPS as f32;
                                let (a, b) = (k as f32 / STEPS as f32 * TILE, (k + 1) as f32 / STEPS as f32 * TILE);
                                let (min, max) = match s.down {
                                    0 => (Vec3::new(x0 + a, bottom, z0), Vec3::new(x0 + b, top, z1)),
                                    1 => (Vec3::new(x0, bottom, z0 + a), Vec3::new(x1, top, z0 + b)),
                                    2 => (Vec3::new(x1 - b, bottom, z0), Vec3::new(x1 - a, top, z1)),
                                    _ => (Vec3::new(x0, bottom, z1 - b), Vec3::new(x1, top, z1 - a)),
                                };
                                add(&mut bp, min, max, shade(0x6a6358, h ^ k as u64, 0.12), true, cave);
                            }
                        }
                        None => {
                            for (qx, qz) in [(0.0, 0.0), (0.5, 0.0), (0.0, 0.5), (0.5, 0.5)] {
                                let (a, b) = (x0 + qx * TILE, z0 + qz * TILE);
                                let hq = hash3(self.seed ^ 0xF1, (a * 2.0) as i64, (b * 2.0) as i64);
                                add(&mut bp, Vec3::new(a, bottom, b), Vec3::new(a + TILE / 2.0, c.floor, b + TILE / 2.0), shade(0x6e675c, hq, 0.22), true, cave);
                            }
                        }
                    }
                    if !c.shaft {
                        let top = self.ceil_top(i, j);
                        if top > c.ceil {
                            add(&mut bp, Vec3::new(x0, c.ceil, z0), Vec3::new(x1, top, z1), shade(0x4a453e, h, 0.15), true, cave);
                        }
                    }
                } else if self.neighbors(i, j).next().is_some() {
                    let lo = self.neighbors(i, j).map(|n| n.low()).fold(f32::MAX, f32::min) - 0.5;
                    let hi = (self.neighbors(i, j).map(|n| n.ceil).fold(f32::MIN, f32::max) + 0.5).min(CAP);
                    add(&mut bp, Vec3::new(x0, lo, z0), Vec3::new(x1, hi, z1), shade(0x5d5850, h, 0.25), true, cave);
                }
            }
        }
        self.furnish(&mut bp);
        bp
    }

    fn furnish(&self, bp: &mut Blueprint) {
        let mut rng = Rng::new(self.seed ^ 0xDEC0);
        let cave = PartKind::Cave;
        let cube = |bp: &mut Blueprint, center: Vec3, half: Vec3, color: u32, solid: bool, kind: PartKind| {
            bp.parts.push(blueprint::Part { shape: Shape::Box(half), pos: center, rot: Quat::IDENTITY, color, solid, kind, prop: None });
        };
        let torch = |bp: &mut Blueprint, at: Vec3, out: Vec3| {
            cube(bp, at - out * 0.12, Vec3::new(0.05, 0.05, 0.05) + out.abs() * 0.1, 0x2c2c30, false, PartKind::Cave);
            cube(bp, at + Vec3::Y * 0.22, Vec3::splat(0.08), 0xffb050, false, PartKind::Glow);
            cube(bp, at + Vec3::Y * 0.36, Vec3::splat(0.05), 0xffe0a0, false, PartKind::Glow);
            bp.lights.push(blueprint::LightSpot { pos: at + out * 0.4 + Vec3::Y * 0.3, color: [1.0, 0.6, 0.28], radius: 10.0, indoor: true, flicker: true });
        };
        let brazier = |bp: &mut Blueprint, at: Vec3| {
            cube(bp, at + Vec3::Y * 0.45, Vec3::new(0.25, 0.45, 0.25), 0x3a3a3e, true, PartKind::Cave);
            cube(bp, at + Vec3::Y * 0.95, Vec3::new(0.45, 0.08, 0.45), 0x2c2c30, false, PartKind::Cave);
            cube(bp, at + Vec3::Y * 1.12, Vec3::new(0.3, 0.12, 0.3), 0xff9a40, false, PartKind::Glow);
            cube(bp, at + Vec3::Y * 1.3, Vec3::new(0.15, 0.12, 0.15), 0xffd080, false, PartKind::Glow);
            bp.lights.push(blueprint::LightSpot { pos: at + Vec3::Y * 1.8, color: [1.0, 0.55, 0.22], radius: 15.0, indoor: true, flicker: true });
        };

        for j in 0..H {
            for i in 0..W {
                let c = self.cell(i, j);
                if !c.open() || c.stair.is_some() {
                    continue;
                }
                let in_room = c.room.is_some();
                let h = hash3(self.seed ^ 0x70C, i as i64, j as i64);
                let every = if in_room { 3 } else { 4 };
                if h % every != 0 {
                    continue;
                }
                for d in 0..4u8 {
                    let closed = step(i, j, d).is_none_or(|(a, b)| !self.cell(a, b).open());
                    if closed {
                        let (dx, dz) = DIRS[d as usize];
                        let out = Vec3::new(-dx as f32, 0.0, -dz as f32);
                        let p = tile_center(i, j);
                        let at = Vec3::new(p.x, c.floor + 2.3, p.y) - out * (TILE / 2.0 - 0.08);
                        torch(bp, at, out);
                        break;
                    }
                }
            }
        }

        for room in &self.rooms {
            let floor = self.cell(room.x0, room.z0 + room.d - 1).floor;
            let ceil = self.cell(room.x0, room.z0 + room.d - 1).ceil;
            if room.w >= 5 && room.d >= 5 {
                for gz in (room.z0 + 2..room.z0 + room.d - 1).step_by(2) {
                    for gx in (room.x0 + 2..room.x0 + room.w - 1).step_by(2) {
                        let p = Vec3::new(gx as f32 * TILE, 0.0, gz as f32 * TILE);
                        let half = Vec3::new(0.45, (ceil - floor) / 2.0, 0.45);
                        cube(bp, p + Vec3::Y * (floor + half.y), half, 0x777064, true, cave);
                        cube(bp, p + Vec3::Y * (floor + 0.2), Vec3::new(0.62, 0.2, 0.62), 0x6a6358, true, cave);
                        cube(bp, p + Vec3::Y * (ceil - 0.2), Vec3::new(0.62, 0.2, 0.62), 0x6a6358, false, cave);
                    }
                }
            }
            let doorway = |i: usize, j: usize| {
                (0..4u8).any(|d| step(i, j, d).is_some_and(|(a, b)| self.cell(a, b).open() && self.cell(a, b).room != self.cell(i, j).room))
            };
            match room.kind {
                RoomKind::Tomb => {
                    for j in room.z0 + 1..room.z0 + room.d - 1 {
                        for (i, side) in [(room.x0, -1.0f32), (room.x0 + room.w - 1, 1.0)] {
                            if doorway(i, j) || self.cell(i, j).floor != floor {
                                continue;
                            }
                            let p = tile_center(i, j);
                            let at = Vec3::new(p.x + side * 0.6, floor, p.y);
                            cube(bp, at + Vec3::Y * 0.4, Vec3::new(1.05, 0.4, 0.5), 0x8a8478, true, cave);
                            cube(bp, at + Vec3::Y * 0.86, Vec3::new(1.12, 0.06, 0.56), 0x9a9488, true, cave);
                        }
                    }
                }
                RoomKind::Boss => {
                    let back = room.z0 + room.d - 1;
                    let mid = room.x0 + room.w / 2;
                    let p = Vec3::new(mid as f32 * TILE, floor, (back as f32 + 1.0) * TILE);
                    cube(bp, p + Vec3::new(0.0, 0.3, -1.0), Vec3::new(1.6, 0.3, 1.0), 0x6a6358, true, cave);
                    cube(bp, p + Vec3::new(0.0, 1.2, -0.5), Vec3::new(0.8, 0.6, 0.5), 0x4e4a44, true, cave);
                    cube(bp, p + Vec3::new(0.0, 2.4, -0.15), Vec3::new(0.8, 1.2, 0.15), 0x4e4a44, false, cave);
                    for side in [-1.0f32, 1.0] {
                        cube(bp, p + Vec3::new(side * 3.2, 3.2, -0.12), Vec3::new(0.7, 2.2, 0.05), 0x6a1c1c, false, cave);
                        brazier(bp, p + Vec3::new(side * 5.5, 0.0, -3.0));
                    }
                }
                RoomKind::Hall => {
                    for (fx, fz) in [(0.6, 1.6), (room.w as f32 - 0.6, 1.6), (0.6, room.d as f32 - 0.6), (room.w as f32 - 0.6, room.d as f32 - 0.6)] {
                        brazier(bp, Vec3::new((room.x0 as f32 + fx) * TILE, LOWER, (room.z0 as f32 + fz) * TILE));
                    }
                }
                RoomKind::Entry => {
                    for side in [-1.0f32, 1.0] {
                        let at = Vec3::new((ENTRY_X as f32 + 0.5 + side * 1.0) * TILE, floor, (room.z0 as f32 + 0.6) * TILE);
                        brazier(bp, at);
                    }
                }
                RoomKind::Plain => {}
            }
            for (i, j) in room.tiles() {
                if rng.chance(0.18) && !doorway(i, j) && self.cell(i, j).stair.is_none() {
                    let p = tile_center(i, j) + Vec2::new(rng.range(-1.4, 1.4), rng.range(-1.4, 1.4));
                    let fl = self.cell(i, j).floor;
                    if rng.chance(0.5) {
                        for k in 0..5 {
                            let o = Vec3::new(rng.range(-0.4, 0.4), 0.04 + k as f32 * 0.02, rng.range(-0.4, 0.4));
                            let half = if k % 2 == 0 { Vec3::new(0.3, 0.03, 0.04) } else { Vec3::new(0.04, 0.03, 0.25) };
                            cube(bp, Vec3::new(p.x, fl, p.y) + o, half, 0xd8d0b8, false, cave);
                        }
                        cube(bp, Vec3::new(p.x + 0.2, fl + 0.12, p.y), Vec3::splat(0.12), 0xe0d8c0, false, cave);
                    } else {
                        cube(bp, Vec3::new(p.x, fl + 0.3, p.y), Vec3::new(0.22, 0.3, 0.22), 0x8a5a3a, true, cave);
                        cube(bp, Vec3::new(p.x, fl + 0.64, p.y), Vec3::new(0.14, 0.05, 0.14), 0x6a4430, false, cave);
                    }
                }
            }
        }
    }
}

struct Builder {
    cells: Vec<Cell>,
    rooms: Vec<Room>,
}

#[derive(Clone, Copy, PartialEq)]
struct Visit {
    cost: f32,
    i: usize,
    j: usize,
    dir: u8,
}

impl Eq for Visit {}
impl PartialOrd for Visit {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Visit {
    fn cmp(&self, other: &Self) -> Ordering {
        other.cost.total_cmp(&self.cost)
    }
}

fn reserved(i: usize, j: usize) -> bool {
    (ENTRY_X - 2..=ENTRY_X + 2).contains(&i) && j <= ENTRY_STAIRS
}

impl Builder {
    fn cell(&self, i: usize, j: usize) -> &Cell {
        &self.cells[idx(i, j)]
    }

    fn place(&mut self, rng: &mut Rng, kind: RoomKind, w: usize, d: usize, z_range: (usize, usize)) -> Option<usize> {
        for _ in 0..300 {
            let x0 = 1 + (rng.next_u64() % (W - w - 1) as u64) as usize;
            let (zl, zh) = (z_range.0, z_range.1.min(H - d - 1));
            if zh < zl {
                return None;
            }
            let z0 = zl + (rng.next_u64() % (zh - zl + 1) as u64) as usize;
            let room = Room { x0, z0, w, d, kind };
            if self.rooms.iter().any(|o| o.overlaps(&room, 2)) || room.tiles().any(|(i, j)| reserved(i, j)) {
                continue;
            }
            self.rooms.push(room);
            return Some(self.rooms.len() - 1);
        }
        None
    }

    fn fill(&mut self, r: usize, group: Group, floor: f32, ceil: f32) {
        let room = self.rooms[r];
        for (i, j) in room.tiles() {
            self.cells[idx(i, j)] = Cell { group, floor, ceil, stair: None, shaft: false, room: Some(r as u8) };
        }
    }

    fn usable(&self, i: usize, j: usize, group: Group) -> bool {
        if i == 0 || j == 0 || i >= W - 1 || j >= H - 1 || reserved(i, j) {
            return false;
        }
        let c = self.cell(i, j);
        if c.open() {
            return c.group == group && c.stair.is_none();
        }
        (0..4u8).filter_map(|d| step(i, j, d)).all(|(a, b)| {
            let n = self.cell(a, b);
            !n.open() || n.group == group
        })
    }

    /// Digs the cheapest corridor between two sets of tiles, preferring straight runs and existing passages.
    fn connect(&mut self, from: &[(usize, usize)], to: &[(usize, usize)], group: Group, floor: f32) -> bool {
        let mut best = vec![f32::MAX; W * H * 5];
        let mut prev: Vec<Option<(usize, usize, u8)>> = vec![None; W * H * 5];
        let key = |i: usize, j: usize, d: u8| idx(i, j) * 5 + d as usize;
        let mut heap = BinaryHeap::new();
        for &(i, j) in from {
            best[key(i, j, 4)] = 0.0;
            heap.push(Visit { cost: 0.0, i, j, dir: 4 });
        }
        let mut found = None;
        while let Some(v) = heap.pop() {
            if v.cost > best[key(v.i, v.j, v.dir)] {
                continue;
            }
            if to.contains(&(v.i, v.j)) {
                found = Some((v.i, v.j, v.dir));
                break;
            }
            for d in 0..4u8 {
                let Some((ni, nj)) = step(v.i, v.j, d) else { continue };
                if !to.contains(&(ni, nj)) && !self.usable(ni, nj, group) {
                    continue;
                }
                let open = self.cell(ni, nj).open();
                let turn = if v.dir != 4 && v.dir != d { 0.8 } else { 0.0 };
                let cost = v.cost + if open { 0.35 } else { 1.0 } + turn;
                let k = key(ni, nj, d);
                if cost < best[k] {
                    best[k] = cost;
                    prev[k] = Some((v.i, v.j, v.dir));
                    heap.push(Visit { cost, i: ni, j: nj, dir: d });
                }
            }
        }
        let Some((mut i, mut j, mut d)) = found else { return false };
        while let Some((pi, pj, pd)) = prev[key(i, j, d)] {
            let c = &mut self.cells[idx(i, j)];
            if !c.open() {
                *c = Cell { group, floor, ceil: floor + CORRIDOR, stair: None, shaft: false, room: None };
            }
            (i, j, d) = (pi, pj, pd);
        }
        true
    }

    fn room_tiles(&self, r: usize, group: Group) -> Vec<(usize, usize)> {
        self.rooms[r].tiles().filter(|&(i, j)| self.cell(i, j).group == group && self.cell(i, j).stair.is_none()).collect()
    }

    /// Connects every node to the tree, nearest first, then adds one extra loop.
    fn link(&mut self, rng: &mut Rng, nodes: &[Vec<(usize, usize)>], group: Group, floor: f32) -> bool {
        let center = |n: &Vec<(usize, usize)>| {
            let s = n.iter().fold(Vec2::ZERO, |a, &(i, j)| a + tile_center(i, j));
            s / n.len() as f32
        };
        let mut done = vec![0usize];
        let mut left: Vec<usize> = (1..nodes.len()).collect();
        while !left.is_empty() {
            let (k, a, b) = left
                .iter()
                .enumerate()
                .flat_map(|(k, &l)| done.iter().map(move |&d| (k, d, l)))
                .min_by(|x, y| center(&nodes[x.1]).distance(center(&nodes[x.2])).total_cmp(&center(&nodes[y.1]).distance(center(&nodes[y.2]))))
                .unwrap();
            if !self.connect(&nodes[a], &nodes[b], group, floor) {
                return false;
            }
            done.push(b);
            left.remove(k);
        }
        if nodes.len() > 2 {
            let a = (rng.next_u64() % nodes.len() as u64) as usize;
            let b = (a + 1 + (rng.next_u64() % (nodes.len() as u64 - 1)) as usize) % nodes.len();
            self.connect(&nodes[a], &nodes[b], group, floor);
        }
        true
    }
}

fn layout(rng: &mut Rng) -> Option<(Vec<Cell>, Vec<Room>)> {
    let mut b = Builder { cells: vec![Cell::default(); W * H], rooms: Vec::new() };
    for k in 1..=ENTRY_STAIRS {
        let hi = DEPTH - STAIR_DROP * (k - 1) as f32;
        let shaft = k <= SHAFT;
        let ceil = if shaft { DEPTH - 0.55 } else { hi + CORRIDOR };
        b.cells[idx(ENTRY_X, k)] = Cell { group: Group::Entry, floor: hi - STAIR_DROP / 2.0, ceil, stair: Some(Stair { down: 1, hi, lo: hi - STAIR_DROP }), shaft, room: None };
    }

    b.rooms.push(Room { x0: ENTRY_X - 3, z0: ENTRY_STAIRS + 1, w: 7, d: 5, kind: RoomKind::Entry });
    let hall = b.place(rng, RoomKind::Hall, 6, 6, (17, H - 13))?;
    let boss = b.place(rng, RoomKind::Boss, 6, 5, (H - 7, H - 6))?;
    let mut upper = Vec::new();
    for _ in 0..2 {
        let (w, d) = (3 + (rng.next_u64() % 3) as usize, 3 + (rng.next_u64() % 3) as usize);
        let kind = if rng.chance(0.5) { RoomKind::Tomb } else { RoomKind::Plain };
        upper.push(b.place(rng, kind, w, d, (8, H - 12))?);
    }
    let mut lower = Vec::new();
    for _ in 0..2 {
        let (w, d) = (3 + (rng.next_u64() % 3) as usize, 3 + (rng.next_u64() % 3) as usize);
        let kind = if rng.chance(0.6) { RoomKind::Tomb } else { RoomKind::Plain };
        lower.push(b.place(rng, kind, w, d, (14, H - 6))?);
    }

    b.fill(0, Group::Upper, UPPER, 5.5);
    for &r in &upper {
        b.fill(r, Group::Upper, UPPER, 4.6);
    }
    for &r in &lower {
        b.fill(r, Group::Lower, LOWER, LOWER + 4.6);
    }
    b.fill(boss, Group::Lower, LOWER, LOWER + 8.0);
    b.fill(hall, Group::Lower, LOWER, 6.0);
    let h = b.rooms[hall];
    for k in 0..h.w {
        let c = &mut b.cells[idx(h.x0 + k, h.z0)];
        match k {
            0 | 1 => {
                c.group = Group::Upper;
                c.floor = UPPER;
            }
            2..=4 => {
                let hi = UPPER - STAIR_DROP * (k - 2) as f32;
                c.group = Group::Link;
                c.floor = hi - STAIR_DROP / 2.0;
                c.stair = Some(Stair { down: 0, hi, lo: hi - STAIR_DROP });
            }
            _ => {}
        }
    }

    let balcony = vec![(h.x0, h.z0), (h.x0 + 1, h.z0)];
    let mut nodes = vec![b.room_tiles(0, Group::Upper)];
    nodes.extend(upper.iter().map(|&r| b.room_tiles(r, Group::Upper)));
    nodes.push(balcony);
    if !b.link(rng, &nodes, Group::Upper, UPPER) {
        return None;
    }
    let mut nodes = vec![b.room_tiles(hall, Group::Lower)];
    nodes.extend(lower.iter().map(|&r| b.room_tiles(r, Group::Lower)));
    nodes.push(b.room_tiles(boss, Group::Lower));
    if !b.link(rng, &nodes, Group::Lower, LOWER) {
        return None;
    }
    Some((b.cells, b.rooms))
}

/// Every open tile reachable by walking from the top of the stairs.
fn reachable(d: &Dungeon) -> bool {
    let mut seen = vec![false; W * H];
    let mut queue = VecDeque::from([(ENTRY_X, 1)]);
    seen[idx(ENTRY_X, 1)] = true;
    while let Some((i, j)) = queue.pop_front() {
        for dir in 0..4u8 {
            if let Some((a, b)) = d.passable(i, j, dir)
                && !seen[idx(a, b)]
            {
                seen[idx(a, b)] = true;
                queue.push_back((a, b));
            }
        }
    }
    d.cells.iter().enumerate().all(|(k, c)| !c.open() || seen[k])
}

fn populate(d: &mut Dungeon, rng: &mut Rng) {
    let mut used = Vec::new();
    let mut spot = |d: &Dungeon, rng: &mut Rng, room: &Room, foe: Foe, back: bool| -> Option<FoeSpawn> {
        for _ in 0..40 {
            let i = room.x0 + (rng.next_u64() % room.w as u64) as usize;
            let j = if back { room.z0 + room.d - 1 - (rng.next_u64() % 2) as usize } else { room.z0 + (rng.next_u64() % room.d as u64) as usize };
            let c = d.cell(i, j);
            if !c.open() || c.stair.is_some() || used.contains(&(i, j)) || c.room.is_none() {
                continue;
            }
            if room.kind == RoomKind::Hall && j == room.z0 {
                continue;
            }
            used.push((i, j));
            let p = tile_center(i, j) + Vec2::new(rng.range(-0.8, 0.8), rng.range(-0.8, 0.8));
            let to = room.center() - p;
            return Some(FoeSpawn { foe, pos: Vec3::new(p.x, c.floor + 0.05, p.y), yaw: to.x.atan2(to.y) });
        }
        None
    };
    let rooms = d.rooms.clone();
    for room in &rooms {
        let list: &[(Foe, bool)] = match room.kind {
            RoomKind::Entry => &[(Foe::Skeleton, true), (Foe::Guard, true)],
            RoomKind::Plain => &[(Foe::Skeleton, false), (Foe::Archer, true)],
            RoomKind::Tomb => &[(Foe::Skeleton, false), (Foe::Guard, false)],
            RoomKind::Hall => &[(Foe::Skeleton, false), (Foe::Skeleton, false), (Foe::Guard, false), (Foe::Archer, true), (Foe::Archer, true)],
            RoomKind::Boss => &[(Foe::Lord, true), (Foe::Skeleton, false), (Foe::Archer, true)],
        };
        for &(foe, back) in list {
            if let Some(s) = spot(d, rng, room, foe, back) {
                d.foes.push(s);
            }
        }
        if room.kind == RoomKind::Boss {
            let mid = room.x0 + room.w / 2;
            let back = room.z0 + room.d - 1;
            let c = d.cell(mid, back);
            d.chest = (Vec3::new(mid as f32 * TILE, c.floor, back as f32 * TILE + 1.2), std::f32::consts::PI);
        }
    }
    let corridors: Vec<(usize, usize)> = (0..W * H).filter(|&k| d.cells[k].open() && d.cells[k].room.is_none() && d.cells[k].group != Group::Entry).map(|k| (k % W, k / W)).collect();
    for _ in 0..3 {
        if corridors.is_empty() {
            break;
        }
        let (i, j) = corridors[(rng.next_u64() % corridors.len() as u64) as usize];
        if used.contains(&(i, j)) {
            continue;
        }
        used.push((i, j));
        let p = tile_center(i, j);
        d.foes.push(FoeSpawn { foe: Foe::Skeleton, pos: Vec3::new(p.x, d.cell(i, j).floor + 0.05, p.y), yaw: rng.range(0.0, std::f32::consts::TAU) });
    }
}

const PREFIX: &[&str] = &["Barrow", "Crypt", "Tomb", "Ossuary", "Catacombs"];
const NAMES: &[&str] = &["Graymoor", "Hollowmere", "Ashfell", "Duskwatch", "Coldharrow", "Vennhal", "Bleakstone", "Morrowdeep"];

/// Builds a dungeon layout, deterministic for a seed. The origin and yaw are set when it is placed.
pub fn design(seed: u64) -> Dungeon {
    let mut attempt = 0u64;
    loop {
        let mut rng = Rng::new(seed ^ 0xD0_6E0 ^ attempt.wrapping_mul(0x9E37_79B9));
        attempt += 1;
        let Some((cells, rooms)) = layout(&mut rng) else { continue };
        let name = format!("{} of {}", PREFIX[(rng.next_u64() % PREFIX.len() as u64) as usize], NAMES[(rng.next_u64() % NAMES.len() as u64) as usize]);
        let mut d = Dungeon { name, seed: rng.next_u64(), origin: DVec3::ZERO, yaw: 0.0, cells, rooms, foes: Vec::new(), chest: (Vec3::ZERO, 0.0) };
        if !reachable(&d) {
            continue;
        }
        populate(&mut d, &mut rng);
        return d;
    }
}

/// Finds a spot near the first town where the whole dungeon fits under the ground, then flattens the entrance.
pub fn generate(map: &mut WorldMap) {
    let Some(town) = map.settlements.first() else { return };
    let (tc, tr) = (town.center, town.radius);
    let mut d = design(map.cfg.seed);
    let size = map.size() as f64;
    let mut candidates = Vec::new();
    for r in [320.0, 400.0, 480.0, 560.0, 650.0, 750.0, 900.0] {
        for k in 0..24 {
            let a = k as f64 / 24.0 * std::f64::consts::TAU;
            candidates.push(tc + DVec2::new(a.cos(), a.sin()) * r);
        }
    }
    for c in candidates {
        for q in 0..4 {
            let yaw = q as f32 * std::f32::consts::FRAC_PI_2;
            if let Some(origin) = fits(map, &d, c, yaw, tc, tr, size) {
                d.origin = origin;
                d.yaw = yaw;
                flatten(map, &d);
                if fits_after_flatten(map, &d) {
                    log::info!("dungeon '{}' at {:.0} {:.0}", d.name, c.x, c.y);
                    map.dungeons.push(d);
                    return;
                }
                log::warn!("dungeon site failed after flattening");
            }
        }
    }
    log::warn!("no site found for a dungeon");
}

fn place(crypt: DVec2, yaw: f32, floor: f64) -> DVec3 {
    let local = Vec3::new((ENTRY_X as f32 + 0.5) * TILE, DEPTH, CRYPT_HALF.y);
    let off = (Quat::from_rotation_y(yaw) * local).as_dvec3();
    DVec3::new(crypt.x - off.x, floor - DEPTH as f64, crypt.y - off.z)
}

fn fits(map: &WorldMap, d: &Dungeon, crypt: DVec2, yaw: f32, town: DVec2, town_r: f64, size: f64) -> Option<DVec3> {
    let mut sum = 0.0;
    let mut n = 0.0;
    for (dx, dz) in [(0.0, 0.0), (8.0, 0.0), (-8.0, 0.0), (0.0, 8.0), (0.0, -8.0), (6.0, 6.0), (-6.0, -6.0)] {
        let (x, z) = (crypt.x + dx, crypt.y + dz);
        if !map.in_bounds(x, z) || map.water_at(x, z).is_some() {
            return None;
        }
        sum += map.height_at(x, z) as f64;
        n += 1.0;
    }
    let floor = sum / n + 0.4;
    if floor < 4.0 {
        return None;
    }
    let mut probe = d.clone();
    probe.origin = place(crypt, yaw, floor);
    probe.yaw = yaw;
    let target = floor - 0.4;
    for j in 0..H {
        for i in 0..W {
            let Some(top) = probe.top_over(i, j) else { continue };
            let top = probe.origin.y + top as f64 + 1.2;
            for (fx, fz) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.5)] {
                let p = probe.to_world(Vec3::new((i as f32 + fx) * TILE, 0.0, (j as f32 + fz) * TILE));
                if p.x < 0.0 || p.z < 0.0 || p.x >= size || p.z >= size || DVec2::new(p.x, p.z).distance(town) < town_r + 40.0 {
                    return None;
                }
                if map.water_at(p.x, p.z).is_some() {
                    return None;
                }
                let w = 1.0 - smoothstep(8.0, 38.0, probe.plinth_distance(p.x, p.z)) as f64;
                let h = map.height_at(p.x, p.z) as f64 * (1.0 - w) + target * w;
                if h < top {
                    return None;
                }
            }
        }
    }
    Some(probe.origin)
}

fn fits_after_flatten(map: &WorldMap, d: &Dungeon) -> bool {
    for j in 0..H {
        for i in 0..W {
            let Some(top) = d.top_over(i, j) else { continue };
            let top = d.origin.y + top as f64 + 0.4;
            for (fx, fz) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.5)] {
                let p = d.to_world(Vec3::new((i as f32 + fx) * TILE, 0.0, (j as f32 + fz) * TILE));
                if (map.height_at(p.x, p.z) as f64) < top {
                    return false;
                }
            }
        }
    }
    true
}

fn flatten(map: &mut WorldMap, d: &Dungeon) {
    let target = (d.origin.y + DEPTH as f64 - 0.4) as f32;
    let cell = map.cfg.cell as f64;
    let c = d.crypt_origin();
    let reach = 70.0;
    let (i0, i1) = (((c.x - reach) / cell).max(0.0) as usize, ((c.x + reach) / cell) as usize);
    let (j0, j1) = (((c.z - reach) / cell).max(0.0) as usize, ((c.z + reach) / cell) as usize);
    for j in j0..=j1.min(map.n - 1) {
        for i in i0..=i1.min(map.n - 1) {
            let (x, z) = (i as f64 * cell, j as f64 * cell);
            let w = 1.0 - smoothstep(8.0, 38.0, d.plinth_distance(x, z));
            let k = map.idx(i, j);
            map.height[k] += (target - map.height[k]) * w;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn designs_are_connected_and_stable() {
        for seed in 0..12 {
            let a = design(seed);
            let b = design(seed);
            assert_eq!(a.name, b.name);
            assert_eq!(a.foes.len(), b.foes.len());
            assert!(reachable(&a));
            assert!(a.foes.len() >= 10, "seed {seed}: {} foes", a.foes.len());
            assert!(a.rooms.iter().any(|r| r.kind == RoomKind::Boss));
            for bp in [a.underground(), a.crypt()] {
                assert!(!bp.parts.is_empty());
                for p in &bp.parts {
                    if let Shape::Box(half) = p.shape {
                        assert!(half.min_element() > 0.0, "seed {seed}: box with size {half}");
                    }
                }
            }
        }
    }

    #[test]
    fn stairs_meet_the_floor() {
        let d = design(5);
        assert!(d.passable(ENTRY_X, ENTRY_STAIRS, 1).is_some());
        assert!(d.passable(ENTRY_X, 1, 1).is_some());
    }
}

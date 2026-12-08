use glam::{Quat, Vec2, Vec3};

use crate::rng::Rng;
use crate::settlement::{Building, BuildingKind, PropKind};

#[derive(Debug, Clone, Copy)]
pub enum Shape {
    Box(Vec3),
    /// Triangle in local XY (base on y = 0 from -half_w to half_w, apex at height), extruded along z.
    Gable { half_w: f32, height: f32, half_t: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
    Structure,
    Roof,
    Furniture,
    Exterior,
    /// Light sources such as flames and lantern glass: drawn unlit and bright.
    Glow,
    /// Underground: no sun or sky light at all.
    Cave,
}

#[derive(Debug, Clone)]
pub struct Part {
    pub shape: Shape,
    pub pos: Vec3,
    pub rot: Quat,
    pub color: u32,
    pub solid: bool,
    pub kind: PartKind,
}

#[derive(Debug, Clone)]
pub struct DoorSlot {
    pub hinge: Vec3,
    pub yaw: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone)]
pub struct LightSpot {
    pub pos: Vec3,
    pub color: [f32; 3],
    pub radius: f32,
    pub indoor: bool,
    pub flicker: bool,
}

/// Gable roof description in the building's local frame, used for collision.
#[derive(Debug, Clone, Copy)]
pub struct RoofSpec {
    pub ridge_x: bool,
    pub half_len: f32,
    pub half_span: f32,
    pub eave: f32,
    pub rise: f32,
    pub overhang: f32,
    pub thickness: f32,
}

impl RoofSpec {
    /// Height of the roof's underside above a local point, if the point is under the roof.
    pub fn underside(&self, x: f32, z: f32) -> Option<f32> {
        let (l, s) = if self.ridge_x { (x, z) } else { (z, x) };
        if l.abs() > self.half_len + self.overhang || s.abs() > self.half_span + self.overhang {
            return None;
        }
        Some(self.eave + self.rise * (1.0 - s.abs() / self.half_span))
    }
}

#[derive(Debug, Clone, Default)]
pub struct Blueprint {
    pub parts: Vec<Part>,
    pub doors: Vec<DoorSlot>,
    pub lights: Vec<LightSpot>,
    pub half: Vec2,
    pub wall_top: f32,
    pub roofs: Vec<RoofSpec>,
}

const T: f32 = 0.3;
const PLASTER: u32 = 0xe6dcc3;
const TIMBER: u32 = 0x4a3020;
const STONE: u32 = 0x8e8a82;
const STONE_WALL: u32 = 0xa39d90;
const PLANKS: u32 = 0x8a6440;
const DARK_WOOD: u32 = 0x5e4028;
const IRON: u32 = 0x3c3c40;
const THATCH: u32 = 0xb0955a;

pub const DOOR_WIDTH: f32 = 1.3;
pub const DOOR_HEIGHT: f32 = 2.6;
pub const DOOR_OPEN_ANGLE: f32 = 1.75;

impl Blueprint {
    fn add(&mut self, shape: Shape, pos: Vec3, rot: Quat, color: u32, solid: bool, kind: PartKind) {
        self.parts.push(Part { shape, pos, rot, color, solid, kind });
    }

    fn cube(&mut self, a: Vec3, b: Vec3, color: u32, solid: bool, kind: PartKind) {
        let (min, max) = (a.min(b), a.max(b));
        let half = (max - min) / 2.0;
        self.add(Shape::Box(half), min + half, Quat::IDENTITY, color, solid, kind);
    }

    fn rotated(&mut self, center: Vec3, half: Vec3, yaw: f32, color: u32, solid: bool, kind: PartKind) {
        self.add(Shape::Box(half), center, Quat::from_rotation_y(yaw), color, solid, kind);
    }

    fn furniture(&mut self, center: Vec3, half: Vec3, color: u32) {
        self.cube(center - half, center + half, color, true, PartKind::Furniture);
    }

    fn deco(&mut self, center: Vec3, half: Vec3, color: u32) {
        self.cube(center - half, center + half, color, false, PartKind::Furniture);
    }

    fn glow(&mut self, center: Vec3, half: Vec3, color: u32) {
        self.cube(center - half, center + half, color, false, PartKind::Glow);
    }

    fn light(&mut self, pos: Vec3, color: [f32; 3], radius: f32, indoor: bool, flicker: bool) {
        self.lights.push(LightSpot { pos, color, radius, indoor, flicker });
    }
}

struct Opening {
    center: f32,
    width: f32,
    bottom: f32,
    top: f32,
}

/// A straight wall along x (if `along_x`) or z at the fixed coordinate. Opening heights are relative to `y0`.
struct WallSpec {
    along_x: bool,
    fixed: f32,
    span: (f32, f32),
    y0: f32,
    height: f32,
    color: u32,
    outward: f32,
}

impl WallSpec {
    fn at(&self, along: f32, y: f32, out: f32) -> Vec3 {
        let f = self.fixed + self.outward * out;
        if self.along_x { Vec3::new(along, y, f) } else { Vec3::new(f, y, along) }
    }

    fn half(&self, along: f32, y: f32, thick: f32) -> Vec3 {
        if self.along_x { Vec3::new(along, y, thick) } else { Vec3::new(thick, y, along) }
    }
}

fn wall(bp: &mut Blueprint, w: &WallSpec, openings: &[Opening]) {
    let mut piece = |lo: f32, hi: f32, y0: f32, y1: f32| {
        if hi - lo < 0.01 || y1 - y0 < 0.01 {
            return;
        }
        let c = w.at((lo + hi) / 2.0, w.y0 + (y0 + y1) / 2.0, 0.0);
        let h = w.half((hi - lo) / 2.0, (y1 - y0) / 2.0, T / 2.0);
        bp.cube(c - h, c + h, w.color, true, PartKind::Structure);
    };
    let mut cursor = w.span.0;
    let mut ops: Vec<&Opening> = openings.iter().collect();
    ops.sort_by(|x, y| x.center.total_cmp(&y.center));
    for o in ops {
        let (l, r) = (o.center - o.width / 2.0, o.center + o.width / 2.0);
        piece(cursor, l, 0.0, w.height);
        piece(l, r, 0.0, o.bottom);
        piece(l, r, o.top, w.height);
        cursor = r;
    }
    piece(cursor, w.span.1, 0.0, w.height);
}

fn window_frames(bp: &mut Blueprint, w: &WallSpec, openings: &[Opening], shutter: u32) {
    let out = T / 2.0 + 0.05;
    for o in openings.iter().filter(|o| o.bottom > 0.1) {
        let c = w.at(o.center, w.y0 + o.bottom - 0.06, out);
        let h = w.half(o.width / 2.0 + 0.12, 0.06, 0.1);
        bp.cube(c - h, c + h, DARK_WOOD, false, PartKind::Exterior);
        let c = w.at(o.center, w.y0 + o.top + 0.08, out - 0.02);
        let h = w.half(o.width / 2.0 + 0.15, 0.08, 0.06);
        bp.cube(c - h, c + h, TIMBER, false, PartKind::Exterior);
        for side in [-1.0f32, 1.0] {
            let c = w.at(o.center + side * (o.width / 2.0 + 0.3), w.y0 + (o.bottom + o.top) / 2.0, out);
            let h = w.half(0.27, (o.top - o.bottom) / 2.0, 0.03);
            bp.cube(c - h, c + h, shutter, false, PartKind::Exterior);
        }
    }
}

/// Exposed timber frame on the outside of a wall: rails, studs and corner braces.
fn timber(bp: &mut Blueprint, w: &WallSpec, openings: &[Opening], from: f32) {
    let out = T / 2.0 + 0.03;
    let (a, b) = w.span;
    let ext = PartKind::Exterior;
    for y in [from + 0.08, w.height - 0.1] {
        let c = w.at((a + b) / 2.0, w.y0 + y, out);
        let h = w.half((b - a) / 2.0, 0.09, 0.05);
        bp.cube(c - h, c + h, TIMBER, false, ext);
    }
    let blocked = |x: f32, margin: f32| openings.iter().any(|o| (x - o.center).abs() < o.width / 2.0 + margin);
    let mut studs = Vec::new();
    for o in openings {
        studs.push(o.center - o.width / 2.0 - 0.09);
        studs.push(o.center + o.width / 2.0 + 0.09);
    }
    let count = ((b - a) / 1.4).round().max(1.0) as i32;
    for k in 1..count {
        let x = a + (b - a) * k as f32 / count as f32;
        if !blocked(x, 0.35) && studs.iter().all(|s| (s - x).abs() > 0.5) {
            studs.push(x);
        }
    }
    let (y_lo, y_hi) = (from + 0.08, w.height - 0.1);
    for x in studs {
        let c = w.at(x, w.y0 + (y_lo + y_hi) / 2.0, out);
        let h = w.half(0.09, (y_hi - y_lo) / 2.0, 0.05);
        bp.cube(c - h, c + h, TIMBER, false, ext);
    }
    let panel = 1.3f32.min((b - a) / 3.0);
    for (end, dir) in [(a + 0.2, 1.0f32), (b - 0.2, -1.0)] {
        let x1 = end + dir * panel;
        if blocked(end, 0.1) || blocked(x1, 0.1) || y_hi - y_lo < 1.0 {
            continue;
        }
        let (dx, dy) = (x1 - end, y_hi - y_lo);
        let len = (dx * dx + dy * dy).sqrt();
        let c = w.at((end + x1) / 2.0, w.y0 + (y_lo + y_hi) / 2.0, out);
        let rot = if w.along_x { Quat::from_rotation_z(dy.atan2(dx)) } else { Quat::from_rotation_x(-dy.atan2(dx)) };
        let half = if w.along_x { Vec3::new(len / 2.0, 0.08, 0.04) } else { Vec3::new(0.04, 0.08, len / 2.0) };
        bp.add(Shape::Box(half), c, rot, TIMBER, false, ext);
    }
}

fn windows_along(len: f32, avoid: Option<(f32, f32)>, bottom: f32, top: f32, width: f32, rng: &mut Rng) -> Vec<Opening> {
    let mut out = Vec::new();
    let count = ((len - 1.5) / 3.4).floor().max(0.0) as i32;
    for k in 0..count {
        let c = -len / 2.0 + (k as f32 + 0.5) * len / count as f32;
        if avoid.is_some_and(|(a, w)| (c - a).abs() < w) || rng.chance(0.12) {
            continue;
        }
        out.push(Opening { center: c, width, bottom, top });
    }
    out
}

fn sign(bp: &mut Blueprint, at: Vec3, color: u32) {
    let ext = PartKind::Exterior;
    bp.cube(at + Vec3::new(-0.05, 0.0, 0.0), at + Vec3::new(0.05, 0.08, 1.0), IRON, false, ext);
    bp.cube(at + Vec3::new(-0.04, -0.75, 0.3), at + Vec3::new(0.04, -0.05, 0.95), color, false, ext);
}

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Timber,
    Stone,
}

pub fn building(b: &Building) -> Blueprint {
    let mut rng = Rng::new(b.seed);
    let (hw, hd) = (b.width / 2.0, b.depth / 2.0);
    let style = if matches!(b.kind, BuildingKind::Temple | BuildingKind::Hall) { Style::Stone } else { Style::Timber };
    let two_storey = match b.kind {
        BuildingKind::House => rng.chance(0.55),
        BuildingKind::Tavern | BuildingKind::Shop => true,
        _ => false,
    };
    let ground_h = match b.kind {
        BuildingKind::Temple => 7.5,
        BuildingKind::Hall => 6.2,
        BuildingKind::Tavern => 4.2,
        _ => 3.8,
    };
    let upper_h = if two_storey { 3.2 } else { 0.0 };
    let jetty = if two_storey { 0.45 } else { 0.0 };
    let wall_top = ground_h + upper_h;

    let mut bp = Blueprint { half: Vec2::new(hw, hd), wall_top: ground_h, ..Default::default() };
    let shutter = [0x4f6b3a, 0x6b3a2e, 0x3a4f6b, 0x6b5a2e][(rng.next_u64() % 4) as usize];
    let plaster = [PLASTER, 0xefe6d2, 0xd9c49a, 0xe0c8b8, 0xd8d2bc][(rng.next_u64() % 5) as usize];
    let wall_color = if style == Style::Stone { STONE_WALL } else { plaster };

    bp.cube(Vec3::new(-hw - 0.1, -b.foundation, -hd - 0.1), Vec3::new(hw + 0.1, -0.12, hd + 0.1), STONE, true, PartKind::Exterior);
    bp.cube(Vec3::new(-hw + T, -0.2, -hd + T), Vec3::new(hw - T, 0.0, hd - T), PLANKS, true, PartKind::Structure);

    let door_x = if b.kind == BuildingKind::House && b.width > 8.5 { rng.range(-1.0, 1.0) } else { 0.0 };
    let (win_b, win_t, win_w) = if b.kind == BuildingKind::Temple { (2.2, 5.2, 0.8) } else { (1.1, 2.4, 1.1) };
    let door = Opening { center: door_x, width: DOOR_WIDTH + 0.1, bottom: 0.0, top: DOOR_HEIGHT + 0.05 };
    let mut front = windows_along(b.width, Some((door_x, 2.0)), win_b, win_t, win_w, &mut rng);
    front.push(door);
    let back = windows_along(b.width, None, win_b, win_t, win_w, &mut rng);
    let left = windows_along(b.depth - 2.0 * T, None, win_b, win_t, win_w, &mut rng);
    let right = windows_along(b.depth - 2.0 * T, Some((-hd / 2.0, 1.8)), win_b, win_t, win_w, &mut rng);

    let ground_walls = [
        (WallSpec { along_x: true, fixed: hd - T / 2.0, span: (-hw, hw), y0: 0.0, height: ground_h, color: wall_color, outward: 1.0 }, front),
        (WallSpec { along_x: true, fixed: -hd + T / 2.0, span: (-hw, hw), y0: 0.0, height: ground_h, color: wall_color, outward: -1.0 }, back),
        (WallSpec { along_x: false, fixed: -hw + T / 2.0, span: (-hd + T, hd - T), y0: 0.0, height: ground_h, color: wall_color, outward: -1.0 }, left),
        (WallSpec { along_x: false, fixed: hw - T / 2.0, span: (-hd + T, hd - T), y0: 0.0, height: ground_h, color: wall_color, outward: 1.0 }, right),
    ];
    for (w, ops) in &ground_walls {
        wall(&mut bp, w, ops);
        window_frames(&mut bp, w, ops, shutter);
        if style == Style::Timber && !two_storey {
            timber(&mut bp, w, ops, 0.9);
        }
        let band = w.half((w.span.1 - w.span.0) / 2.0 + 0.06, 0.5, T / 2.0 + 0.06);
        let doors: Vec<&Opening> = ops.iter().filter(|o| o.bottom < 0.1).collect();
        if doors.is_empty() {
            let c = w.at((w.span.0 + w.span.1) / 2.0, 0.38, 0.0);
            bp.cube(c - band, c + band, STONE, false, PartKind::Exterior);
        } else {
            for d in doors {
                for (lo, hi) in [(w.span.0, d.center - d.width / 2.0), (d.center + d.width / 2.0, w.span.1)] {
                    let c = w.at((lo + hi) / 2.0, 0.38, 0.0);
                    let h = w.half((hi - lo) / 2.0, 0.5, T / 2.0 + 0.06);
                    bp.cube(c - h, c + h, STONE, false, PartKind::Exterior);
                }
            }
        }
    }
    bp.cube(Vec3::new(door_x - DOOR_WIDTH / 2.0, -0.12, hd - T), Vec3::new(door_x + DOOR_WIDTH / 2.0, 0.0, hd), DARK_WOOD, true, PartKind::Structure);

    let (top_hd, roof_base) = if two_storey {
        bp.cube(Vec3::new(-hw + T, ground_h - 0.25, -hd + T), Vec3::new(hw - T, ground_h, hd - T), PLANKS, true, PartKind::Structure);
        for z in [hd, -hd] {
            let s = z.signum();
            bp.cube(Vec3::new(-hw, ground_h - 0.25, z.min(z + s * jetty)), Vec3::new(hw, ground_h, z.max(z + s * jetty)), DARK_WOOD, false, PartKind::Exterior);
            let n = (b.width / 0.9) as i32;
            for k in 0..=n {
                let x = -hw + 0.15 + k as f32 * (b.width - 0.3) / n as f32;
                bp.cube(Vec3::new(x - 0.08, ground_h - 0.4, z + s * jetty - 0.06), Vec3::new(x + 0.08, ground_h - 0.2, z + s * jetty + 0.06), TIMBER, false, PartKind::Exterior);
            }
        }
        let uhd = hd + jetty;
        let mut win = |len: f32, avoid| windows_along(len, avoid, 0.9, 2.0, 1.0, &mut rng);
        let upper = [
            (WallSpec { along_x: true, fixed: uhd - T / 2.0, span: (-hw, hw), y0: ground_h, height: upper_h, color: plaster, outward: 1.0 }, win(b.width, None)),
            (WallSpec { along_x: true, fixed: -uhd + T / 2.0, span: (-hw, hw), y0: ground_h, height: upper_h, color: plaster, outward: -1.0 }, win(b.width, None)),
            (WallSpec { along_x: false, fixed: -hw + T / 2.0, span: (-uhd + T, uhd - T), y0: ground_h, height: upper_h, color: plaster, outward: -1.0 }, win(2.0 * uhd - 2.0 * T, None)),
            (WallSpec { along_x: false, fixed: hw - T / 2.0, span: (-uhd + T, uhd - T), y0: ground_h, height: upper_h, color: plaster, outward: 1.0 }, win(2.0 * uhd - 2.0 * T, Some((-hd / 2.0, 1.8)))),
        ];
        for (w, ops) in &upper {
            wall(&mut bp, w, ops);
            window_frames(&mut bp, w, ops, shutter);
            timber(&mut bp, w, ops, 0.0);
        }
        (uhd, wall_top)
    } else {
        (hd, ground_h)
    };

    for (x, z) in [(-hw, -hd), (hw, -hd), (hw, hd), (-hw, hd)] {
        let c = Vec3::new(x - x.signum() * 0.12, ground_h / 2.0, z - z.signum() * 0.12);
        let color = if style == Style::Stone { STONE } else { TIMBER };
        let thick = if style == Style::Stone { 0.35 } else { 0.2 };
        bp.cube(c - Vec3::new(thick, ground_h / 2.0, thick), c + Vec3::new(thick, ground_h / 2.0, thick), color, false, PartKind::Exterior);
    }
    let dc = Vec3::new(door_x, DOOR_HEIGHT + 0.15, hd + 0.04);
    bp.cube(dc - Vec3::new(0.9, 0.12, 0.12), dc + Vec3::new(0.9, 0.12, 0.12), TIMBER, false, PartKind::Exterior);

    if b.door_drop > 0.3 {
        let n = (b.door_drop / 0.28).floor() as i32;
        let rise = b.door_drop / (n + 1) as f32;
        for k in 0..n {
            let top = -(k + 1) as f32 * rise;
            let z0 = hd + 0.1 + k as f32 * 0.4;
            bp.cube(Vec3::new(door_x - 1.1, -b.door_drop - 0.4, z0), Vec3::new(door_x + 1.1, top, z0 + 0.4), STONE, true, PartKind::Exterior);
        }
    }

    let roof_color = match (b.kind, style) {
        (_, Style::Stone) => 0x55504a,
        (BuildingKind::House, _) if rng.chance(0.6) => THATCH,
        _ => [0x8c4a32, 0x7a3b2e, 0x6b4a3a, 0x5b5560][(rng.next_u64() % 4) as usize],
    };
    roof(&mut bp, b.width, 2.0 * top_hd, roof_base, roof_color, wall_color, &mut rng);

    if matches!(b.kind, BuildingKind::House | BuildingKind::Tavern | BuildingKind::Smithy | BuildingKind::Hall | BuildingKind::Shop) {
        let c = Vec3::new(hw - 0.6, 0.0, -hd / 2.0);
        let top = bp.roofs[0].eave + bp.roofs[0].rise + 1.2;
        bp.cube(Vec3::new(c.x - 0.5, roof_base - 0.5, c.z - 0.5), Vec3::new(c.x + 0.5, top, c.z + 0.5), STONE, false, PartKind::Exterior);
        bp.cube(Vec3::new(c.x - 0.6, top - 0.2, c.z - 0.6), Vec3::new(c.x + 0.6, top, c.z + 0.6), STONE, false, PartKind::Exterior);
    }

    if b.kind == BuildingKind::Temple {
        bell_tower(&mut bp, Vec3::new(hw - 2.2, 0.0, hd - 2.2));
        for side in [-1.0f32, 1.0] {
            let n = (b.depth / 4.0) as i32;
            for k in 0..=n {
                let z = -hd + 1.0 + k as f32 * (b.depth - 2.0) / n as f32;
                if side > 0.0 && z > hd - 4.6 {
                    continue;
                }
                let x = side * (hw + 0.35);
                bp.cube(Vec3::new(x - 0.4, -0.12, z - 0.4), Vec3::new(x + 0.4, ground_h * 0.7, z + 0.4), STONE, true, PartKind::Exterior);
            }
        }
    }
    match b.kind {
        BuildingKind::Tavern => sign(&mut bp, Vec3::new(door_x - 1.4, DOOR_HEIGHT + 0.6, hd), 0x8a2f2f),
        BuildingKind::Smithy => sign(&mut bp, Vec3::new(door_x - 1.4, DOOR_HEIGHT + 0.6, hd), 0x404048),
        BuildingKind::Shop => sign(&mut bp, Vec3::new(door_x - 1.4, DOOR_HEIGHT + 0.6, hd), 0x2f6a3a),
        _ => {}
    }

    bp.doors.push(DoorSlot { hinge: Vec3::new(door_x - DOOR_WIDTH / 2.0, 0.0, hd - T / 2.0), yaw: 0.0, width: DOOR_WIDTH, height: DOOR_HEIGHT });
    bp.light(Vec3::new(door_x + 1.1, 2.9, hd + 0.4), [1.0, 0.72, 0.4], 8.0, false, true);
    bp.glow(Vec3::new(door_x + 1.1, 2.85, hd + 0.32), Vec3::new(0.11, 0.17, 0.11), 0xffd28a);

    furnish(&mut bp, b, ground_h, door_x, &mut rng);
    bp
}

const SLATE: u32 = 0x4e5258;

/// Stone crypt over a dungeon stairwell. Front (door) at +z, the stairwell opening runs from the back wall to z = 4.
pub fn crypt(seed: u64) -> Blueprint {
    let mut rng = Rng::new(seed);
    let (hw, hd, t, height) = (6.0f32, 8.0f32, 0.6f32, 6.4f32);
    let mut bp = Blueprint { half: Vec2::new(hw, hd), wall_top: height, ..Default::default() };
    let (s, e) = (PartKind::Structure, PartKind::Exterior);
    let (hole_x, hole_z0, hole_z1) = (2.0f32, -hd, 4.0f32);

    let plinth = [
        (Vec3::new(-12.0, -2.0, -14.0), Vec3::new(-hole_x, -0.1, 14.0)),
        (Vec3::new(hole_x, -2.0, -14.0), Vec3::new(12.0, -0.1, 14.0)),
        (Vec3::new(-hole_x, -2.0, -14.0), Vec3::new(hole_x, -0.1, hole_z0)),
        (Vec3::new(-hole_x, -2.0, hole_z1), Vec3::new(hole_x, -0.1, 14.0)),
    ];
    for (a, b) in plinth {
        bp.cube(a, b, 0x8a857a, true, e);
    }
    let inner = (hw - t, hd - t);
    for (a, b) in [
        (Vec3::new(-inner.0, -0.3, -inner.1), Vec3::new(-hole_x, 0.0, inner.1)),
        (Vec3::new(hole_x, -0.3, -inner.1), Vec3::new(inner.0, 0.0, inner.1)),
        (Vec3::new(-hole_x, -0.3, hole_z1), Vec3::new(hole_x, 0.0, inner.1)),
        (Vec3::new(-0.8, -0.3, inner.1), Vec3::new(0.8, 0.0, hd + 0.2)),
    ] {
        bp.cube(a, b, 0x6e6a62, true, s);
    }

    let wall = STONE_WALL;
    bp.cube(Vec3::new(-hw, -0.1, -hd), Vec3::new(hw, height, -hd + t), wall, true, s);
    for side in [-1.0f32, 1.0] {
        let (x0, x1) = if side < 0.0 { (-hw, -hw + t) } else { (hw - t, hw) };
        bp.cube(Vec3::new(x0, -0.1, -hd + t), Vec3::new(x1, height, hd - t), wall, true, s);
        let dx = DOOR_WIDTH / 2.0;
        let (a, b) = if side < 0.0 { (-hw, -dx) } else { (dx, hw) };
        bp.cube(Vec3::new(a, -0.1, hd - t), Vec3::new(b, height, hd), wall, true, s);
        for z in [-hd, hd] {
            bp.cube(Vec3::new(side * hw - 0.5, -0.1, z - 0.5), Vec3::new(side * hw + 0.5, height + 0.3, z + 0.5), STONE, true, e);
        }
        bp.cube(Vec3::new(side * (hole_x + 0.3), 0.0, -hd + t), Vec3::new(side * hole_x, 1.0, hole_z1), STONE, true, s);
        bp.cube(Vec3::new(side * (hole_x + 0.35), 1.0, -hd + t), Vec3::new(side * (hole_x - 0.05), 1.1, hole_z1), 0x6e6a62, false, s);
        for z in [-4.0f32, 0.0] {
            let c = Vec3::new(side * 3.9, 0.0, z);
            bp.cube(c + Vec3::new(-0.55, 0.0, -1.1), c + Vec3::new(0.55, 0.8, 1.1), 0x8a8478, true, PartKind::Furniture);
            bp.cube(c + Vec3::new(-0.6, 0.8, -1.15), c + Vec3::new(0.6, 0.92, 1.15), 0x9a9488, true, PartKind::Furniture);
        }
        bp.cube(Vec3::new(side * (hw - t) - side * 0.15 - 0.05, 2.7, -0.05), Vec3::new(side * (hw - t) - side * 0.15 + 0.05, 2.9, 0.05), IRON, false, PartKind::Furniture);
        bp.glow(Vec3::new(side * (hw - t - 0.2), 3.05, 0.0), Vec3::splat(0.09), 0xffb050);
        bp.light(Vec3::new(side * (hw - t - 0.6), 3.2, 0.0), [1.0, 0.6, 0.3], 9.0, true, true);

        let b = Vec3::new(side * 2.2, -0.1, hd + 2.2);
        bp.cube(b + Vec3::new(-0.3, 0.0, -0.3), b + Vec3::new(0.3, 1.0, 0.3), STONE, true, e);
        bp.cube(b + Vec3::new(-0.45, 1.0, -0.45), b + Vec3::new(0.45, 1.12, 0.45), IRON, false, e);
        bp.glow(b + Vec3::new(0.0, 1.3, 0.0), Vec3::new(0.25, 0.15, 0.25), 0xff9a40);
        bp.light(b + Vec3::new(0.0, 1.9, 0.0), [1.0, 0.6, 0.28], 10.0, false, true);
    }
    bp.cube(Vec3::new(-DOOR_WIDTH / 2.0, DOOR_HEIGHT + 0.05, hd - t), Vec3::new(DOOR_WIDTH / 2.0, height, hd), wall, true, s);
    bp.cube(Vec3::new(-1.2, DOOR_HEIGHT + 0.05, hd), Vec3::new(1.2, DOOR_HEIGHT + 0.45, hd + 0.25), STONE, false, e);
    bp.doors.push(DoorSlot { hinge: Vec3::new(-DOOR_WIDTH / 2.0, 0.0, hd - t / 2.0), yaw: 0.0, width: DOOR_WIDTH, height: DOOR_HEIGHT });
    roof(&mut bp, hw * 2.0, hd * 2.0, height, SLATE, STONE_WALL, &mut rng);
    bp
}

fn bell_tower(bp: &mut Blueprint, c: Vec3) {
    let (half, height) = (2.0, 15.0);
    let solid = PartKind::Exterior;
    bp.cube(Vec3::new(c.x - half, -0.12, c.z - half), Vec3::new(c.x + half, height - 3.0, c.z + half), STONE_WALL, true, solid);
    for (sx, sz) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let p = Vec3::new(c.x + sx * (half - 0.35), height - 1.5, c.z + sz * (half - 0.35));
        bp.cube(p - Vec3::new(0.35, 1.5, 0.35), p + Vec3::new(0.35, 1.5, 0.35), STONE_WALL, false, solid);
    }
    bp.cube(Vec3::new(c.x - 0.5, height - 2.6, c.z - 0.5), Vec3::new(c.x + 0.5, height - 1.4, c.z + 0.5), 0xa07a30, false, solid);
    bp.cube(Vec3::new(c.x - half - 0.2, height - 0.2, c.z - half - 0.2), Vec3::new(c.x + half + 0.2, height, c.z + half + 0.2), STONE, false, solid);
    for k in 0..4 {
        let rot = Quat::from_rotation_y(k as f32 * std::f32::consts::FRAC_PI_2);
        let rise: f32 = 4.5;
        let slope = (rise * rise + (half + 0.3).powi(2)).sqrt();
        let pitch = rise.atan2(half + 0.3);
        let center = Vec3::new(0.0, height + rise / 2.0, (half + 0.3) / 2.0);
        bp.add(Shape::Box(Vec3::new((half + 0.3) * 0.55, 0.1, slope / 2.0)), c + rot * center, rot * Quat::from_rotation_x(pitch), 0x55504a, false, PartKind::Roof);
    }
}

fn roof(bp: &mut Blueprint, width: f32, depth: f32, base: f32, color: u32, gable_color: u32, rng: &mut Rng) {
    let ridge_x = width >= depth;
    let (length, span) = if ridge_x { (width, depth) } else { (depth, width) };
    let pitch = rng.range(0.7, 0.85);
    let rise = span / 2.0 * pitch.tan();
    let slope = ((span / 2.0).powi(2) + rise * rise).sqrt();
    let frame = if ridge_x { Quat::IDENTITY } else { Quat::from_rotation_y(std::f32::consts::FRAC_PI_2) };
    let thatch = color == THATCH;
    let (overhang, thick) = if thatch { (0.7, 0.2) } else { (0.5, 0.12) };

    for side in [1.0f32, -1.0] {
        let rot = Quat::from_rotation_x(pitch * side);
        let outward = Vec3::new(0.0, -rise, side * span / 2.0) / slope;
        let center = Vec3::new(0.0, base + rise / 2.0 + thick, side * span / 4.0) + outward * overhang / 2.0;
        let half = Vec3::new(length / 2.0 + overhang * 0.7, thick, slope / 2.0 + overhang / 2.0);
        bp.add(Shape::Box(half), frame * center, frame * rot, color, false, PartKind::Roof);
    }
    for end in [1.0f32, -1.0] {
        let pos = Vec3::new(end * (length / 2.0 - T / 2.0), base, 0.0);
        let rot = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        bp.add(Shape::Gable { half_w: span / 2.0, height: rise, half_t: T / 2.0 }, frame * pos, frame * rot, gable_color, false, PartKind::Structure);
    }
    let ridge = Vec3::new(0.0, base + rise + thick, 0.0);
    let ridge_color = if thatch { 0x8a7040 } else { TIMBER };
    bp.add(Shape::Box(Vec3::new(length / 2.0 + overhang * 0.7, 0.16, 0.16)), frame * ridge, frame, ridge_color, false, PartKind::Roof);
    bp.roofs.push(RoofSpec { ridge_x, half_len: length / 2.0, half_span: span / 2.0, eave: base, rise, overhang: overhang * 0.7, thickness: thick * 2.0 });
}

fn hearth(bp: &mut Blueprint, b: &Building, color: [f32; 3]) {
    let (hw, hd) = (b.width / 2.0, b.depth / 2.0);
    let c = Vec3::new(hw - T - 0.45, 0.0, -hd / 2.0);
    bp.furniture(Vec3::new(c.x, 0.6, c.z), Vec3::new(0.45, 0.6, 0.8), STONE);
    bp.glow(Vec3::new(c.x - 0.47, 0.35, c.z), Vec3::new(0.03, 0.25, 0.45), 0xff8a2a);
    bp.furniture(Vec3::new(c.x, 1.35, c.z), Vec3::new(0.35, 0.15, 0.7), STONE);
    bp.light(Vec3::new(c.x - 0.9, 0.8, c.z), color, 9.0, true, true);
}

fn table(bp: &mut Blueprint, c: Vec3, hx: f32, hz: f32) {
    bp.furniture(Vec3::new(c.x, 0.75, c.z), Vec3::new(hx, 0.04, hz), PLANKS);
    for (sx, sz) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        bp.furniture(Vec3::new(c.x + sx * (hx - 0.08), 0.36, c.z + sz * (hz - 0.08)), Vec3::new(0.05, 0.36, 0.05), DARK_WOOD);
    }
}

fn stool(bp: &mut Blueprint, c: Vec3) {
    bp.furniture(Vec3::new(c.x, 0.23, c.z), Vec3::new(0.2, 0.23, 0.2), DARK_WOOD);
}

fn bed(bp: &mut Blueprint, c: Vec3, along_x: bool, blanket: u32) {
    let (hx, hz) = if along_x { (1.0, 0.5) } else { (0.5, 1.0) };
    bp.furniture(Vec3::new(c.x, 0.2, c.z), Vec3::new(hx, 0.2, hz), DARK_WOOD);
    bp.deco(Vec3::new(c.x, 0.45, c.z), Vec3::new(hx - 0.05, 0.06, hz - 0.05), blanket);
    let p = if along_x { Vec3::new(c.x - hx + 0.3, 0.55, c.z) } else { Vec3::new(c.x, 0.55, c.z - hz + 0.3) };
    bp.deco(p, Vec3::new(0.22, 0.06, 0.22), 0xf0ead8);
}

fn shelf(bp: &mut Blueprint, c: Vec3, along_x: bool, rng: &mut Rng) {
    let half = if along_x { Vec3::new(0.8, 1.0, 0.2) } else { Vec3::new(0.2, 1.0, 0.8) };
    bp.furniture(Vec3::new(c.x, 1.0, c.z), half, DARK_WOOD);
    for level in [0.55, 1.05, 1.55] {
        for k in -2..=2 {
            if rng.chance(0.4) {
                continue;
            }
            let off = k as f32 * 0.3;
            let p = if along_x { Vec3::new(c.x + off, level + 0.12, c.z + 0.12 * half.z.signum()) } else { Vec3::new(c.x, level + 0.12, c.z + off) };
            let colors = [0x8a2f2f, 0x2f5a8a, 0x3f7a3a, 0xb08a3a, 0x7a5a8a];
            bp.deco(p, Vec3::splat(0.1), colors[(rng.next_u64() % 5) as usize]);
        }
    }
}

fn barrel(bp: &mut Blueprint, c: Vec3) {
    bp.furniture(Vec3::new(c.x, 0.45, c.z), Vec3::new(0.32, 0.45, 0.32), 0x7a5230);
    bp.deco(Vec3::new(c.x, 0.7, c.z), Vec3::new(0.34, 0.04, 0.34), IRON);
    bp.deco(Vec3::new(c.x, 0.2, c.z), Vec3::new(0.34, 0.04, 0.34), IRON);
}

fn rug(bp: &mut Blueprint, c: Vec3, hx: f32, hz: f32, color: u32) {
    bp.deco(Vec3::new(c.x, 0.01, c.z), Vec3::new(hx, 0.01, hz), color);
}

fn furnish(bp: &mut Blueprint, b: &Building, height: f32, door_x: f32, rng: &mut Rng) {
    let (ix, iz) = (b.width / 2.0 - T, b.depth / 2.0 - T);
    let blanket = [0x8a3a3a, 0x3a5a8a, 0x5a7a3a, 0x8a6a3a][(rng.next_u64() % 4) as usize];
    let warm = [1.0, 0.64, 0.38];
    match b.kind {
        BuildingKind::House => {
            hearth(bp, b, warm);
            bed(bp, Vec3::new(-ix + 1.1, 0.0, -iz + 0.6), true, blanket);
            if b.width > 7.0 {
                bed(bp, Vec3::new(-ix + 0.6, 0.0, 0.5), false, blanket);
            }
            table(bp, Vec3::new(0.3, 0.0, -0.3), 0.6, 0.45);
            bp.glow(Vec3::new(0.5, 0.86, -0.3), Vec3::new(0.03, 0.07, 0.03), 0xfff0c0);
            bp.light(Vec3::new(0.5, 1.1, -0.3), [1.0, 0.75, 0.5], 6.0, true, true);
            stool(bp, Vec3::new(-0.6, 0.0, -0.3));
            stool(bp, Vec3::new(1.2, 0.0, -0.3));
            bp.furniture(Vec3::new(-ix + 0.5, 0.3, iz - 0.4), Vec3::new(0.4, 0.3, 0.3), 0x6a4a2a);
            shelf(bp, Vec3::new(0.5, 0.0, -iz + 0.2), true, rng);
            rug(bp, Vec3::new(door_x, 0.0, iz - 1.6), 0.8, 0.6, blanket);
            if rng.chance(0.6) {
                barrel(bp, Vec3::new(ix - 0.4, 0.0, iz - 0.5));
            }
        }
        BuildingKind::Tavern => {
            hearth(bp, b, warm);
            bp.furniture(Vec3::new(-ix + 2.5, 0.55, -iz + 1.6), Vec3::new(2.0, 0.55, 0.3), DARK_WOOD);
            bp.furniture(Vec3::new(-ix + 0.8, 0.55, -iz + 0.9), Vec3::new(0.3, 0.55, 0.6), DARK_WOOD);
            for k in 0..4 {
                barrel(bp, Vec3::new(-ix + 0.5 + k as f32 * 0.75, 0.0, -iz + 0.45));
            }
            for (x, z) in [(-1.5, 1.5), (1.5, 1.5), (-1.5, -0.8), (2.0, -1.2)] {
                table(bp, Vec3::new(x, 0.0, z), 0.7, 0.5);
                for (sx, sz) in [(-1.0, 0.0), (1.0, 0.0), (0.0, 1.0)] {
                    stool(bp, Vec3::new(x + sx * 1.0, 0.0, z + sz * 0.85));
                }
            }
            for k in 0..3 {
                bp.deco(Vec3::new(-ix + 1.5 + k as f32 * 0.5, 1.15, -iz + 1.6), Vec3::new(0.06, 0.08, 0.06), 0xc0a060);
            }
            bp.light(Vec3::new(0.0, height - 0.6, 0.0), [1.0, 0.8, 0.6], 10.0, true, false);
            bp.deco(Vec3::new(0.0, height - 0.55, 0.0), Vec3::new(0.6, 0.05, 0.6), DARK_WOOD);
        }
        BuildingKind::Smithy => {
            let c = Vec3::new(ix - 0.6, 0.0, -iz / 2.0);
            bp.furniture(Vec3::new(c.x - 0.2, 0.5, c.z), Vec3::new(0.7, 0.5, 0.9), STONE);
            bp.glow(Vec3::new(c.x - 0.2, 1.02, c.z), Vec3::new(0.5, 0.03, 0.6), 0xff6a1a);
            bp.light(Vec3::new(c.x - 1.2, 1.4, c.z), [1.0, 0.45, 0.15], 9.0, true, true);
            bp.furniture(Vec3::new(0.0, 0.35, -0.5), Vec3::new(0.25, 0.35, 0.2), STONE);
            bp.furniture(Vec3::new(0.0, 0.78, -0.5), Vec3::new(0.45, 0.08, 0.18), IRON);
            bp.furniture(Vec3::new(-ix + 0.25, 1.0, 0.0), Vec3::new(0.15, 1.0, 1.2), DARK_WOOD);
            for k in -2..=2 {
                bp.deco(Vec3::new(-ix + 0.45, 1.2, k as f32 * 0.45), Vec3::new(0.03, 0.6, 0.05), 0x9aa0a8);
            }
            barrel(bp, Vec3::new(ix - 0.5, 0.0, iz - 0.6));
            table(bp, Vec3::new(-1.0, 0.0, -iz + 0.6), 0.9, 0.4);
        }
        BuildingKind::Shop => {
            hearth(bp, b, warm);
            bp.furniture(Vec3::new(0.0, 0.5, -0.2), Vec3::new(1.8, 0.5, 0.35), DARK_WOOD);
            shelf(bp, Vec3::new(-1.0, 0.0, -iz + 0.2), true, rng);
            shelf(bp, Vec3::new(1.0, 0.0, -iz + 0.2), true, rng);
            shelf(bp, Vec3::new(-ix + 0.2, 0.0, 0.5), false, rng);
            for k in 0..3 {
                bp.furniture(Vec3::new(-ix + 0.5 + k as f32 * 0.7, 0.3, iz - 0.6), Vec3::splat(0.3), 0x9a7040);
            }
        }
        BuildingKind::Hall => {
            hearth(bp, b, warm);
            table(bp, Vec3::new(0.0, 0.0, 0.3), 0.8, 2.8);
            for k in -3..=3 {
                stool(bp, Vec3::new(-1.2, 0.0, 0.3 + k as f32 * 0.8));
                stool(bp, Vec3::new(1.2, 0.0, 0.3 + k as f32 * 0.8));
            }
            bp.furniture(Vec3::new(0.0, 0.15, -iz + 1.0), Vec3::new(1.5, 0.15, 0.8), STONE);
            bp.furniture(Vec3::new(0.0, 0.8, -iz + 0.9), Vec3::new(0.45, 0.5, 0.4), DARK_WOOD);
            bp.furniture(Vec3::new(0.0, 1.5, -iz + 0.6), Vec3::new(0.45, 0.5, 0.1), DARK_WOOD);
            for x in [-2.5, 2.5] {
                bp.deco(Vec3::new(x, 2.4, -iz + 0.05), Vec3::new(0.5, 1.2, 0.03), 0x7a2020);
            }
            rug(bp, Vec3::new(0.0, 0.0, 0.3), 1.6, 3.6, 0x6a2a2a);
            bp.light(Vec3::new(0.0, height - 0.8, 0.0), [1.0, 0.8, 0.6], 11.0, true, false);
        }
        BuildingKind::Temple => {
            bp.furniture(Vec3::new(0.0, 0.5, -iz + 1.2), Vec3::new(1.0, 0.5, 0.5), 0xd8d0c0);
            bp.deco(Vec3::new(0.0, 1.05, -iz + 1.2), Vec3::new(0.8, 0.05, 0.4), 0xe8e0f0);
            for x in [-0.7, 0.7] {
                bp.glow(Vec3::new(x, 1.25, -iz + 1.2), Vec3::new(0.04, 0.15, 0.04), 0xfff4d0);
            }
            for row in 0..5 {
                for x in [-1.8, 1.8] {
                    bp.furniture(Vec3::new(x, 0.25, -iz + 3.2 + row as f32 * 1.5), Vec3::new(1.2, 0.25, 0.25), DARK_WOOD);
                }
            }
            rug(bp, Vec3::new(0.0, 0.0, 1.0), 0.6, iz - 1.0, 0x3a4a8a);
            bp.light(Vec3::new(0.0, 1.6, -iz + 1.6), [1.0, 0.85, 0.6], 10.0, true, true);
            bp.light(Vec3::new(0.0, height - 0.8, 2.0), [0.9, 0.8, 0.7], 9.0, true, false);
        }
    }
}

/// Parts for small props in the streets, in the prop's local frame.
pub fn prop(kind: PropKind) -> Blueprint {
    let mut bp = Blueprint::default();
    let ext = PartKind::Exterior;
    match kind {
        PropKind::Well => {
            for k in 0..8 {
                let a = k as f32 / 8.0 * std::f32::consts::TAU;
                bp.rotated(Vec3::new(a.cos() * 1.1, 0.45, a.sin() * 1.1), Vec3::new(0.2, 0.45, 0.48), -a, STONE, true, ext);
            }
            bp.cube(Vec3::new(-0.9, 0.0, -0.9), Vec3::new(0.9, 0.2, 0.9), 0x2a4a6a, false, ext);
            for x in [-1.1, 1.1] {
                bp.cube(Vec3::new(x - 0.08, 0.9, -0.08), Vec3::new(x + 0.08, 2.6, 0.08), TIMBER, false, ext);
            }
            bp.cube(Vec3::new(-1.2, 2.5, -0.06), Vec3::new(1.2, 2.62, 0.06), TIMBER, false, ext);
            for side in [1.0f32, -1.0] {
                bp.add(Shape::Box(Vec3::new(1.4, 0.06, 0.8)), Vec3::new(0.0, 2.85, side * 0.55), Quat::from_rotation_x(side * 0.6), 0x8c4a32, false, PartKind::Roof);
            }
            bp.cube(Vec3::new(-0.15, 1.6, -0.15), Vec3::new(0.15, 1.9, 0.15), 0x7a5230, false, ext);
        }
        PropKind::Stall => {
            for (x, z) in [(-1.2, -0.8), (1.2, -0.8), (-1.2, 0.8), (1.2, 0.8)] {
                bp.cube(Vec3::new(x - 0.06, 0.0, z - 0.06), Vec3::new(x + 0.06, 2.2, z + 0.06), TIMBER, true, ext);
            }
            bp.cube(Vec3::new(-1.3, 0.8, 0.3), Vec3::new(1.3, 0.9, 0.9), PLANKS, true, ext);
            bp.cube(Vec3::new(-1.3, 0.0, 0.85), Vec3::new(1.3, 0.8, 0.9), PLANKS, false, ext);
            let cloth = [0xb04040, 0x4060b0, 0xc0a040, 0x40905a];
            bp.add(Shape::Box(Vec3::new(1.4, 0.03, 1.0)), Vec3::new(0.0, 2.3, 0.0), Quat::from_rotation_x(0.2), cloth[0], false, PartKind::Roof);
            for (k, &c) in cloth.iter().enumerate() {
                bp.cube(Vec3::new(-1.0 + k as f32 * 0.6, 0.9, 0.45), Vec3::new(-0.75 + k as f32 * 0.6, 1.05, 0.7), c, false, ext);
            }
        }
        PropKind::Lamp => {
            bp.cube(Vec3::new(-0.08, 0.0, -0.08), Vec3::new(0.08, 2.8, 0.08), DARK_WOOD, true, ext);
            bp.cube(Vec3::new(-0.04, 2.7, -0.04), Vec3::new(0.45, 2.78, 0.04), DARK_WOOD, false, ext);
            bp.glow(Vec3::new(0.42, 2.46, 0.0), Vec3::new(0.12, 0.16, 0.12), 0xffd28a);
            bp.light(Vec3::new(0.42, 2.3, 0.0), [1.0, 0.75, 0.45], 11.0, false, true);
        }
        PropKind::Barrel => barrel(&mut bp, Vec3::ZERO),
        PropKind::Crate => {
            bp.furniture(Vec3::new(0.0, 0.35, 0.0), Vec3::splat(0.35), 0x9a7040);
            for p in &mut bp.parts {
                p.kind = ext;
            }
        }
        PropKind::Bench => {
            bp.cube(Vec3::new(-0.9, 0.42, -0.2), Vec3::new(0.9, 0.5, 0.2), PLANKS, true, ext);
            for x in [-0.75, 0.75] {
                bp.cube(Vec3::new(x - 0.06, 0.0, -0.18), Vec3::new(x + 0.06, 0.42, 0.18), DARK_WOOD, true, ext);
            }
        }
    }
    for p in &mut bp.parts {
        if p.kind == PartKind::Furniture {
            p.kind = ext;
        }
    }
    bp
}

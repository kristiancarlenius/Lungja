//! Trees, bushes, fallen logs and rocks: where each one stands, worked out from the world seed so the renderer
//! draws them and the physics collides with them in exactly the same places, with nothing to store or send.
//!
//! The ground is cut into `SPACING` cells, each holding at most one thing. Forests are thick, with dense stands
//! and clearings; grasslands are open plains of tall grass with a rare grove.

use crate::biome::Biome;
use crate::map::WorldMap;
use crate::rng::{hash3, unit};

/// Meters between vegetation cells.
pub const SPACING: f64 = 4.0;
/// How many shapes of each tree and rock there are.
pub const VARIANTS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TreeKind {
    Oak,
    Pine,
    SnowyPine,
    Birch,
    Willow,
    Dead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RockKind {
    Bare,
    Mossy,
    Snowy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Plant {
    Tree(TreeKind),
    Bush,
    /// A fallen trunk lying along its yaw, in forests.
    Log,
    Rock(RockKind),
}

#[derive(Clone, Copy, Debug)]
pub struct Growth {
    pub plant: Plant,
    pub x: f64,
    pub z: f64,
    /// Ground height under it.
    pub y: f32,
    pub scale: f32,
    pub yaw: f32,
    pub variant: usize,
    /// Brightness, around 1.
    pub tint: f32,
}

/// Something solid: a box `half` in size around `center` (its bottom on the ground), turned by `yaw`.
#[derive(Clone, Copy, Debug)]
pub struct Obstacle {
    pub center: [f64; 3],
    pub half: [f32; 3],
    pub yaw: f32,
}

fn smooth(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

/// Smooth value noise in 0..1 with features about `scale` meters across.
fn value(seed: u64, x: f64, z: f64, scale: f64) -> f32 {
    let (fx, fz) = (x / scale, z / scale);
    let (ix, iz) = (fx.floor() as i64, fz.floor() as i64);
    let (tx, tz) = (smooth(fx - ix as f64), smooth(fz - iz as f64));
    let c = |dx: i64, dz: i64| unit(hash3(seed, ix + dx, iz + dz)) as f64;
    let a = c(0, 0) + (c(1, 0) - c(0, 0)) * tx;
    let b = c(0, 1) + (c(1, 1) - c(0, 1)) * tx;
    (a + (b - a) * tz) as f32
}

/// How thickly trees grow here compared to the biome's average: dense stands and clearings in forests, a rare
/// grove on the plains.
fn cover(seed: u64, biome: Biome, x: f64, z: f64) -> f32 {
    let n = value(seed ^ 0xC10, x, z, 90.0) * 0.7 + value(seed ^ 0xC11, x, z, 23.0) * 0.3;
    match biome {
        Biome::Forest | Biome::Taiga => 0.25 + 1.25 * ((n - 0.28) / 0.4).clamp(0.0, 1.0),
        Biome::Grassland | Biome::Steppe => {
            if n > 0.8 {
                14.0
            } else {
                0.25
            }
        }
        _ => 0.5 + n,
    }
}

/// Trees, rocks and bushes per cell, by biome: (trees, share of conifers, rocks, bushes).
fn density(b: Biome) -> (f32, f32, f32, f32) {
    match b {
        Biome::Grassland => (0.004, 0.15, 0.004, 0.035),
        Biome::Steppe => (0.002, 0.0, 0.009, 0.02),
        Biome::Forest => (0.52, 0.25, 0.007, 0.07),
        Biome::Taiga => (0.46, 0.95, 0.013, 0.03),
        Biome::Swamp => (0.1, 0.1, 0.0, 0.08),
        Biome::Badlands => (0.0, 0.0, 0.022, 0.01),
        Biome::Tundra => (0.006, 1.0, 0.018, 0.01),
        Biome::Alpine => (0.012, 1.0, 0.035, 0.0),
        Biome::Beach => (0.0, 0.0, 0.0045, 0.0),
        Biome::Snow => (0.0, 1.0, 0.009, 0.0),
        Biome::Ocean | Biome::Lake => (0.0, 0.0, 0.0, 0.0),
    }
}

/// What grows in one cell, if anything.
pub fn at_cell(map: &WorldMap, gx: i64, gz: i64) -> Option<Growth> {
    let seed = map.cfg.seed ^ 0x7EE5;
    let h = hash3(seed, gx, gz);
    let jx = unit(h.rotate_left(13)) as f64;
    let jz = unit(h.rotate_left(29)) as f64;
    let (x, z) = ((gx as f64 + jx) * SPACING, (gz as f64 + jz) * SPACING);
    if !map.in_bounds(x, z) {
        return None;
    }
    let biome = map.biome_at(x, z);
    let (trees, pines, rocks, bushes) = density(biome);
    let roll = unit(h);
    // Cheap tests first: most cells hold nothing.
    let woods = if trees > 0.0 { trees * cover(seed, biome, x, z) } else { 0.0 };
    let logs = if matches!(biome, Biome::Forest | Biome::Taiga) { woods * 0.1 } else { 0.0 };
    if roll >= woods + logs + rocks + bushes {
        return None;
    }
    let y = map.height_at(x, z);
    if y < 0.5 || map.water_at(x, z).is_some_and(|w| w > y - 0.5) {
        return None;
    }
    let [sx, _, sz] = map.spawn;
    if (x - sx as f64).powi(2) + (z - sz as f64).powi(2) < 45.0 * 45.0 || map.keeps_clear(x, z) || map.dungeons.iter().any(|d| d.plinth_distance(x, z) < 8.0) {
        return None;
    }
    let slope = ((map.height_at(x + 1.0, z) - map.height_at(x - 1.0, z)).abs() + (map.height_at(x, z + 1.0) - map.height_at(x, z - 1.0)).abs()) * 0.5;
    let pick = |salt: u32| unit(h.rotate_left(salt));
    let cold = matches!(biome, Biome::Snow | Biome::Tundra | Biome::Alpine) || (biome == Biome::Taiga && y > map.cfg.max_height * 0.35);
    let plant = if roll < woods {
        if slope > 0.9 {
            return None;
        }
        Plant::Tree(match biome {
            Biome::Swamp => if pick(41) < 0.55 { TreeKind::Willow } else { TreeKind::Dead },
            Biome::Badlands | Biome::Steppe => if pick(41) < 0.6 { TreeKind::Dead } else { return Some(grow(Plant::Bush, h, x, z, y)) },
            Biome::Tundra => if pick(41) < 0.3 { TreeKind::Dead } else { TreeKind::SnowyPine },
            _ if cold => TreeKind::SnowyPine,
            _ if pick(41) < pines => TreeKind::Pine,
            Biome::Forest | Biome::Grassland => if pick(43) < 0.3 { TreeKind::Birch } else { TreeKind::Oak },
            _ => TreeKind::Oak,
        })
    } else if roll < woods + logs {
        Plant::Log
    } else if roll < woods + logs + rocks {
        Plant::Rock(if cold {
            RockKind::Snowy
        } else if matches!(biome, Biome::Forest | Biome::Taiga | Biome::Swamp) || pick(47) < 0.25 {
            RockKind::Mossy
        } else {
            RockKind::Bare
        })
    } else {
        Plant::Bush
    };
    Some(grow(plant, h, x, z, y))
}

fn grow(plant: Plant, h: u64, x: f64, z: f64, y: f32) -> Growth {
    Growth {
        plant,
        x,
        z,
        y,
        scale: 0.7 + unit(h.rotate_left(7)) * 0.7,
        yaw: unit(h.rotate_left(53)) * std::f32::consts::TAU,
        variant: (h % VARIANTS as u64) as usize,
        tint: 0.85 + unit(h.rotate_left(19)) * 0.3,
    }
}

/// Everything growing within `reach` of a point.
pub fn near(map: &WorldMap, x: f64, z: f64, reach: f64) -> Vec<Growth> {
    let (x0, x1) = (((x - reach) / SPACING).floor() as i64 - 1, ((x + reach) / SPACING).floor() as i64);
    let (z0, z1) = (((z - reach) / SPACING).floor() as i64 - 1, ((z + reach) / SPACING).floor() as i64);
    let mut out = Vec::new();
    for gz in z0..=z1 {
        for gx in x0..=x1 {
            if let Some(g) = at_cell(map, gx, gz)
                && (g.x - x).abs() <= reach + 2.5
                && (g.z - z).abs() <= reach + 2.5
            {
                out.push(g);
            }
        }
    }
    out
}

/// Length of a fallen log, by variant (the renderer builds them to match).
pub fn log_length(variant: usize) -> f32 {
    3.2 + (variant % 2) as f32
}

/// Diameter of a rock, by variant (the renderer builds them to match).
pub fn rock_size(variant: usize) -> f32 {
    1.0 + variant as f32 * 0.35
}

/// The solid part of something growing: a tree's trunk, a log, a rock. Bushes can be walked through.
pub fn obstacle(g: &Growth) -> Option<Obstacle> {
    let s = g.scale;
    let (half, lift) = match g.plant {
        Plant::Bush => return None,
        Plant::Tree(kind) => {
            let r = match kind {
                TreeKind::Oak => 0.36,
                TreeKind::Pine | TreeKind::SnowyPine => 0.26,
                TreeKind::Birch => 0.18,
                TreeKind::Willow => 0.46,
                TreeKind::Dead => 0.28,
            } * s;
            ([r, 2.5, r], 2.5)
        }
        Plant::Log => {
            let r = 0.28 * s;
            ([log_length(g.variant) * 0.5 * s, r, r], r - 0.1)
        }
        Plant::Rock(_) => {
            let size = rock_size(g.variant) * s;
            ([size * 0.4, size * 0.3, size * 0.4], size * 0.3 - 0.15)
        }
    };
    Some(Obstacle { center: [g.x, g.y as f64 + lift as f64, g.z], half, yaw: g.yaw })
}

//! The prop library: trees, rocks, logs, barrels, crates, sacks, kegs, market stalls, an anvil and grindstone,
//! mine carts and ore, dwarven statues, braziers, a throne, armour stands, weapon racks and crystals, elven great trees,
//! lamps, a Seraph statue, flowers, archery targets and a seat, orc totems, skull pikes, a bone throne, war banners and
//! drums, tusk arches, cages, barricades, hide racks, bonfires and fire baskets, goblin canoes, fish racks, scrap
//! heaps, a cauldron, glowing mushrooms, tin lanterns, junk totems, traps, a gibbet, reeds, loot and a junk throne,
//! lamps, torches, furniture, carpets, windows and walls.
//!
//! Everything is generated low poly geometry with a seed for variation. Surfaces carry a material
//! (`engine::mesh::material`) so the shader can add bark, grain, weave, bricks and so on, and any prop can get
//! moss or snow on top with `MeshData::with_overlay`. Sizes are in meters, standing on y = 0.

use engine::glam::{Quat, Vec3};
use engine::mesh::{MeshData, material as mat};
use worldgen::rng::Rng;

use crate::assets::rgb;

// --- building blocks ----------------------------------------------------------------------------------------

/// Recomputes flat normals after moving vertices.
fn renormal(m: &mut MeshData) {
    for tri in m.vertices.chunks_mut(3) {
        let p: Vec<Vec3> = tri.iter().map(|v| Vec3::from(v.pos)).collect();
        let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
        for v in tri {
            v.normal = n.into();
        }
    }
}

/// Pushes every vertex in or out by a noise of its position. Vertices at the same place move together, so the
/// surface stays closed.
pub(crate) fn lumpy(mut m: MeshData, amount: f32, seed: u64) -> MeshData {
    for v in &mut m.vertices {
        let p = Vec3::from(v.pos);
        let key = (p * 1000.0).round();
        let h = worldgen::rng::hash3(seed, key.x as i64 * 31 + key.y as i64, key.z as i64);
        let k = 1.0 + (worldgen::rng::unit(h) - 0.5) * 2.0 * amount;
        v.pos = (p * k).into();
    }
    renormal(&mut m);
    m
}

/// A rounder sphere than the plain icosahedron: one subdivision step.
pub(crate) fn ball(radius: f32, color: Vec3) -> MeshData {
    let base = MeshData::icosphere(1.0, color);
    let mut m = MeshData::default();
    for tri in base.vertices.chunks(3) {
        let (a, b, c) = (Vec3::from(tri[0].pos), Vec3::from(tri[1].pos), Vec3::from(tri[2].pos));
        let (ab, bc, ca) = ((a + b).normalize(), (b + c).normalize(), (c + a).normalize());
        for (x, y, z) in [(a, ab, ca), (ab, b, bc), (ca, bc, c), (ab, bc, ca)] {
            m.tri(x * radius, y * radius, z * radius, color);
        }
    }
    m
}

pub(crate) fn place(m: &mut MeshData, part: MeshData, material: f32, rot: Quat, at: Vec3) {
    m.append_transformed(&part.with_material(material), rot, 1.0, at, Vec3::ONE);
}

fn boxed(half: Vec3, color: u32) -> MeshData {
    MeshData::cuboid(half, rgb(color))
}

/// A cylinder or cone from `a` to `b`.
pub(crate) fn limb(m: &mut MeshData, a: Vec3, b: Vec3, r0: f32, r1: f32, sides: u32, color: Vec3, material: f32) {
    let d = b - a;
    let rot = Quat::from_rotation_arc(Vec3::Y, d.normalize());
    place(m, MeshData::frustum(sides, r0, r1, d.length(), color), material, rot, a);
}

pub(crate) fn vary(c: u32, rng: &mut Rng, amount: f32) -> Vec3 {
    rgb(c) * (1.0 - amount + rng.f32() * amount * 2.0)
}

// --- trees ----------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tree {
    Oak,
    Pine,
    SnowyPine,
    Birch,
    Willow,
    Dead,
    Bush,
}

impl Tree {
    pub const ALL: [Tree; 7] = [Tree::Oak, Tree::Pine, Tree::SnowyPine, Tree::Birch, Tree::Willow, Tree::Dead, Tree::Bush];
}

pub fn tree(kind: Tree, seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0x7EE);
    let mut m = MeshData::default();
    match kind {
        Tree::Oak => {
            let h = rng.range(3.0, 4.0);
            let lean = Vec3::new(rng.range(-0.3, 0.3), 0.0, rng.range(-0.3, 0.3));
            limb(&mut m, Vec3::ZERO, Vec3::Y * h + lean, 0.38, 0.24, 7, vary(0x5a4030, &mut rng, 0.1), mat::BARK);
            for k in 0..3 {
                let a = k as f32 * 2.1 + rng.f32();
                let from = Vec3::Y * h * 0.75 + lean * 0.75;
                let to = from + Vec3::new(a.cos() * 1.4, rng.range(0.6, 1.2), a.sin() * 1.4);
                limb(&mut m, from, to, 0.14, 0.07, 5, rgb(0x5a4030), mat::BARK);
            }
            let top = Vec3::Y * (h + 1.0) + lean;
            for k in 0..6 {
                let a = k as f32 * 1.1 + rng.f32() * 0.8;
                let r = if k == 0 { 0.0 } else { rng.range(0.9, 1.5) };
                let at = top + Vec3::new(a.cos() * r, rng.range(-0.5, 0.8), a.sin() * r);
                let blob = lumpy(MeshData::icosphere(rng.range(1.3, 2.0), vary(0x4f8a3a, &mut rng, 0.12)), 0.2, seed + k);
                place(&mut m, blob, mat::LEAVES, Quat::IDENTITY, at);
            }
        }
        Tree::Pine | Tree::SnowyPine => {
            let tiers = rng.int(4, 6);
            let trunk = rng.range(1.0, 1.6);
            limb(&mut m, Vec3::ZERO, Vec3::Y * (trunk + 1.0), 0.24, 0.14, 6, rgb(0x4a3424), mat::BARK);
            let mut y = trunk;
            let mut r = rng.range(1.9, 2.4);
            let start = m.vertices.len();
            for t in 0..tiers {
                let hgt = rng.range(1.6, 2.1);
                let last = t == tiers - 1;
                let cone = MeshData::frustum(8, r, if last { 0.0 } else { r * 0.28 }, hgt * if last { 1.4 } else { 1.0 }, vary(0x2f5a35, &mut rng, 0.1));
                let twist = Quat::from_rotation_y(rng.range(0.0, 1.0));
                place(&mut m, lumpy(cone, 0.08, seed + t as u64), mat::LEAVES, twist, Vec3::Y * y);
                y += hgt * 0.62;
                r *= 0.76;
            }
            if kind == Tree::SnowyPine {
                m.set_material_from(start, mat::LEAVES + mat::SNOW);
            }
        }
        Tree::Birch => {
            let h = rng.range(5.0, 7.0);
            let lean = Vec3::new(rng.range(-0.4, 0.4), 0.0, rng.range(-0.4, 0.4));
            limb(&mut m, Vec3::ZERO, Vec3::Y * h + lean, 0.17, 0.08, 6, rgb(0xe9e5dc), mat::BARK);
            for k in 0..4 {
                let t = 0.55 + k as f32 * 0.12;
                let at = (Vec3::Y * h + lean) * t + Vec3::new(rng.range(-0.6, 0.6), 0.6, rng.range(-0.6, 0.6));
                let blob = lumpy(MeshData::icosphere(1.05, vary(0x7fb04a, &mut rng, 0.12)), 0.2, seed + k).scaled(Vec3::new(rng.range(0.8, 1.1), 1.35, rng.range(0.8, 1.1)));
                place(&mut m, blob, mat::LEAVES, Quat::IDENTITY, at);
            }
        }
        Tree::Willow => {
            let h = rng.range(2.2, 2.8);
            limb(&mut m, Vec3::ZERO, Vec3::Y * h, 0.45, 0.32, 7, rgb(0x4e4030), mat::BARK);
            let crown = Vec3::Y * (h + 0.8);
            let dome = lumpy(ball(2.6, rgb(0x6f8f3a)), 0.12, seed).scaled(Vec3::new(1.0, 0.55, 1.0));
            place(&mut m, dome, mat::LEAVES, Quat::IDENTITY, crown);
            // Hanging curtains of thin branches around the rim.
            for k in 0..14 {
                let a = k as f32 / 14.0 * std::f32::consts::TAU + rng.f32() * 0.2;
                let rim = crown + Vec3::new(a.cos() * 2.35, -0.2, a.sin() * 2.35);
                let len = rng.range(1.6, 2.6);
                let strand = boxed(Vec3::new(0.16, len / 2.0, 0.05), 0x7a9a42);
                place(&mut m, strand, mat::LEAVES, Quat::from_rotation_y(-a), rim - Vec3::Y * len / 2.0);
            }
        }
        Tree::Dead => {
            let h = rng.range(3.5, 5.0);
            let color = rgb(0x6a5a48);
            limb(&mut m, Vec3::ZERO, Vec3::Y * h, 0.28, 0.1, 6, color, mat::BARK);
            for k in 0..5 {
                let a = k as f32 * 1.3 + rng.f32();
                let from = Vec3::Y * h * rng.range(0.45, 0.9);
                let to = from + Vec3::new(a.cos() * rng.range(1.0, 1.8), rng.range(0.4, 1.4), a.sin() * rng.range(1.0, 1.8));
                limb(&mut m, from, to, 0.1, 0.03, 4, color, mat::BARK);
                let tip = to + Vec3::new(rng.range(-0.6, 0.6), rng.range(0.3, 0.8), rng.range(-0.6, 0.6));
                limb(&mut m, (from + to) / 2.0, tip, 0.05, 0.015, 4, color, mat::BARK);
            }
        }
        Tree::Bush => {
            for k in 0..3 {
                let at = Vec3::new(rng.range(-0.5, 0.5), 0.45, rng.range(-0.5, 0.5));
                let blob = lumpy(MeshData::icosphere(rng.range(0.6, 0.85), vary(0x4a7a35, &mut rng, 0.12)), 0.2, seed + k).scaled(Vec3::new(1.0, 0.75, 1.0));
                place(&mut m, blob, mat::LEAVES, Quat::IDENTITY, at);
            }
        }
    }
    m.without_bottoms()
}

// --- rocks and wood ---------------------------------------------------------------------------------------

/// A boulder about `size` meters across. Add moss or snow with `with_overlay`.
pub fn rock(size: f32, seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0x40C);
    let squash = Vec3::new(rng.range(0.85, 1.2), rng.range(0.55, 0.8), rng.range(0.85, 1.2));
    let m = lumpy(ball(size / 2.0, vary(0x7d776f, &mut rng, 0.08)), 0.22, seed).scaled(squash);
    m.with_material(mat::ROCK).translated(Vec3::Y * size * 0.25)
}

/// Fallen log lying along x, with broken branch stubs.
pub fn log(length: f32, seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0x106);
    let r = rng.range(0.22, 0.34);
    let mut m = MeshData::default();
    let bark = vary(0x5e4632, &mut rng, 0.1);
    limb(&mut m, Vec3::new(-length / 2.0, r, 0.0), Vec3::new(length / 2.0, r, 0.0), r, r * 0.85, 8, bark, mat::BARK);
    // Cut ends show the lighter wood.
    for (x, side) in [(-length / 2.0, -1.0f32), (length / 2.0, 1.0)] {
        let cap = MeshData::frustum(8, r * if side > 0.0 { 0.85 } else { 1.0 } * 0.92, 0.0, 0.02, rgb(0xb08a5a));
        place(&mut m, cap, mat::WOOD, Quat::from_rotation_z(-side * std::f32::consts::FRAC_PI_2), Vec3::new(x, r, 0.0));
    }
    for k in 0..2 {
        let x = rng.range(-length / 3.0, length / 3.0);
        let a = rng.range(0.0, std::f32::consts::TAU);
        let from = Vec3::new(x, r, 0.0) + Vec3::new(0.0, a.sin() * r, a.cos() * r) * 0.8;
        let to = from + Vec3::new(rng.range(-0.2, 0.2), a.sin() * 0.5, a.cos() * 0.5);
        limb(&mut m, from, to, 0.07, 0.04, 4, bark, mat::BARK);
        let _ = k;
    }
    m
}

/// Six logs stacked 3, 2, 1.
pub fn log_pile(seed: u64) -> MeshData {
    let mut m = MeshData::default();
    let mut k = 0;
    for (row, count) in [3, 2, 1].into_iter().enumerate() {
        for i in 0..count {
            let z = (i as f32 - (count - 1) as f32 / 2.0) * 0.56;
            m.append(&log(2.2, seed + k).translated(Vec3::new(0.0, row as f32 * 0.46, z)));
            k += 1;
        }
    }
    m
}

/// A barrel with bulging staves and iron hoops.
pub fn barrel(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0xBA2);
    let wood = vary(0x8a6440, &mut rng, 0.1);
    let mut m = MeshData::default();
    let profile = [(0.0, 0.3), (0.25, 0.36), (0.6, 0.36), (0.85, 0.3)];
    for w in profile.windows(2) {
        let ((y0, r0), (y1, r1)) = (w[0], w[1]);
        place(&mut m, MeshData::frustum(12, r0, r1, y1 - y0, wood), mat::WOOD, Quat::IDENTITY, Vec3::Y * y0);
    }
    place(&mut m, MeshData::frustum(12, 0.28, 0.28, 0.01, rgb(0x6a4a2c)), mat::WOOD, Quat::IDENTITY, Vec3::Y * 0.85);
    for y in [0.06, 0.3, 0.55, 0.78] {
        let r = if (0.2..0.65).contains(&y) { 0.37 } else { 0.32 };
        place(&mut m, MeshData::frustum(12, r, r, 0.035, rgb(0x3c3c40)), mat::METAL, Quat::IDENTITY, Vec3::Y * y);
    }
    m.without_bottoms()
}

// --- trade and craft ----------------------------------------------------------------------------------------------

/// A plank crate 0.7 m on a side: board faces, darker battens on every edge and a cross brace on each side.
pub fn crate_box(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0xC2A7);
    let wood = vary(0x9a7040, &mut rng, 0.1);
    let dark = wood * 0.7;
    let (h, e) = (0.35f32, 0.04f32);
    let mut m = MeshData::default();
    place(&mut m, MeshData::cuboid(Vec3::splat(h - 0.01), wood), mat::WOOD, Quat::IDENTITY, Vec3::Y * h);
    let o = h - e + 0.012;
    for sx in [-1.0f32, 1.0] {
        for sz in [-1.0f32, 1.0] {
            place(&mut m, MeshData::cuboid(Vec3::new(e, h, e), dark), mat::WOOD, Quat::IDENTITY, Vec3::new(sx * o, h, sz * o));
        }
    }
    for y in [e, 2.0 * h - e] {
        for s in [-1.0f32, 1.0] {
            place(&mut m, MeshData::cuboid(Vec3::new(h, e, e), dark), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, y, s * o));
            place(&mut m, MeshData::cuboid(Vec3::new(e, e, h), dark), mat::WOOD, Quat::IDENTITY, Vec3::new(s * o, y, 0.0));
        }
    }
    let diag = (h - 2.0 * e) * std::f32::consts::SQRT_2;
    for s in [-1.0f32, 1.0] {
        let tilt = s * std::f32::consts::FRAC_PI_4;
        place(&mut m, MeshData::cuboid(Vec3::new(diag, 0.035, 0.015), dark), mat::WOOD, Quat::from_rotation_z(tilt), Vec3::new(0.0, h, s * (h + 0.006)));
        place(&mut m, MeshData::cuboid(Vec3::new(0.015, 0.035, diag), dark), mat::WOOD, Quat::from_rotation_x(tilt), Vec3::new(s * (h + 0.006), h, 0.0));
    }
    m
}

/// A smith's anvil on a tree stump, the horn along +x and a hammer lying on the face. About 0.87 m tall.
pub fn anvil() -> MeshData {
    let mut m = MeshData::default();
    place(&mut m, MeshData::frustum(9, 0.3, 0.26, 0.45, rgb(0x6a4a2c)), mat::BARK, Quat::IDENTITY, Vec3::ZERO);
    place(&mut m, MeshData::frustum(9, 0.255, 0.255, 0.012, rgb(0xa08058)), mat::WOOD, Quat::IDENTITY, Vec3::Y * 0.45);
    let (iron, face) = (rgb(0x34343a), rgb(0x5a5a62));
    let y = 0.46;
    for (half, at, color) in [
        (Vec3::new(0.2, 0.05, 0.14), 0.05, iron),
        (Vec3::new(0.1, 0.07, 0.08), 0.17, iron),
        (Vec3::new(0.24, 0.05, 0.11), 0.29, iron),
        (Vec3::new(0.26, 0.035, 0.11), 0.375, face),
    ] {
        place(&mut m, MeshData::cuboid(half, color), mat::METAL, Quat::IDENTITY, Vec3::Y * (y + at));
    }
    limb(&mut m, Vec3::new(0.25, y + 0.37, 0.0), Vec3::new(0.54, y + 0.39, 0.0), 0.085, 0.0, 6, iron, mat::METAL);
    place(&mut m, MeshData::cuboid(Vec3::new(0.08, 0.035, 0.07), iron), mat::METAL, Quat::IDENTITY, Vec3::new(-0.32, y + 0.375, 0.0));
    limb(&mut m, Vec3::new(-0.16, y + 0.425, 0.04), Vec3::new(0.12, y + 0.43, 0.08), 0.015, 0.015, 5, rgb(0x7a5634), mat::WOOD);
    place(&mut m, MeshData::cuboid(Vec3::new(0.035, 0.03, 0.065), face), mat::METAL, Quat::from_rotation_y(-0.14), Vec3::new(0.14, y + 0.44, 0.08));
    m
}

/// A grindstone in a wooden frame with a crank, over a little water trough.
pub fn grindstone() -> MeshData {
    let mut m = MeshData::default();
    let wood = rgb(0x6e4a2c);
    for z in [-0.18f32, 0.18] {
        for x in [-0.3f32, 0.3] {
            limb(&mut m, Vec3::new(x, 0.0, z), Vec3::new(x * 0.2, 0.62, z), 0.03, 0.03, 4, wood, mat::WOOD);
        }
    }
    place(&mut m, MeshData::cuboid(Vec3::new(0.3, 0.07, 0.12), rgb(0x5e4028)), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, 0.2, 0.0));
    place(&mut m, MeshData::cuboid(Vec3::new(0.26, 0.02, 0.09), rgb(0x2a3a44)), mat::PLAIN, Quat::IDENTITY, Vec3::new(0.0, 0.27, 0.0));
    let wheel = MeshData::frustum(14, 0.33, 0.33, 0.1, rgb(0x9a948a));
    place(&mut m, wheel, mat::ROCK, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), Vec3::new(0.0, 0.58, -0.05));
    limb(&mut m, Vec3::new(0.0, 0.58, -0.25), Vec3::new(0.0, 0.58, 0.25), 0.025, 0.025, 5, rgb(0x34343a), mat::METAL);
    limb(&mut m, Vec3::new(0.0, 0.58, 0.25), Vec3::new(0.0, 0.42, 0.27), 0.02, 0.02, 4, rgb(0x34343a), mat::METAL);
    limb(&mut m, Vec3::new(0.0, 0.42, 0.27), Vec3::new(0.0, 0.42, 0.38), 0.025, 0.025, 5, wood, mat::WOOD);
    m
}

/// A market stall facing +z: posts, a counter with a paneled front, goods on it and a striped awning with a
/// scalloped edge. `goods`: 0 produce, 1 bread, 2 cloth, 3 pottery.
pub fn stall(cloth: u32, goods: u8, seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0x57A1);
    let wood = vary(0x7a5634, &mut rng, 0.08);
    let mut m = MeshData::default();
    let (hx, hz) = (1.3f32, 0.95f32);
    for (x, z, h) in [(-hx, hz, 2.15f32), (hx, hz, 2.15), (-hx, -hz, 2.55), (hx, -hz, 2.55)] {
        place(&mut m, MeshData::cuboid(Vec3::new(0.05, h / 2.0, 0.05), wood), mat::WOOD, Quat::IDENTITY, Vec3::new(x, h / 2.0, z));
    }
    let top = 0.92;
    place(&mut m, MeshData::cuboid(Vec3::new(hx + 0.06, 0.03, 0.4), wood * 1.08), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, top, hz - 0.38));
    place(&mut m, MeshData::cuboid(Vec3::new(hx, top / 2.0 - 0.02, 0.02), wood * 0.85), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, top / 2.0, hz));
    for s in [-1.0f32, 1.0] {
        place(&mut m, MeshData::cuboid(Vec3::new(0.02, top / 2.0 - 0.02, 0.38), wood * 0.85), mat::WOOD, Quat::IDENTITY, Vec3::new(s * hx, top / 2.0, hz - 0.38));
    }
    place(&mut m, MeshData::cuboid(Vec3::new(hx - 0.05, 0.02, 0.2), wood), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, 1.35, -hz + 0.22));

    // Awning: stripes sloping down to the front, then a scalloped valance.
    let cream = rgb(0xeee4cc);
    let color = rgb(cloth);
    let (yb, yf, zb, zf) = (2.6f32, 2.2f32, -hz - 0.1, hz + 0.5);
    let len = ((zf - zb).powi(2) + (yb - yf).powi(2)).sqrt();
    let angle = (yb - yf).atan2(zf - zb);
    let n = 7;
    let w = 2.0 * (hx + 0.15) / n as f32;
    for i in 0..n {
        let x = -(hx + 0.15) + (i as f32 + 0.5) * w;
        let c = if i % 2 == 0 { color } else { cream };
        place(&mut m, MeshData::cuboid(Vec3::new(w / 2.0, 0.015, len / 2.0), c), mat::CLOTH, Quat::from_rotation_x(angle), Vec3::new(x, (yb + yf) / 2.0 + 0.04, (zb + zf) / 2.0));
    }
    place(&mut m, MeshData::cuboid(Vec3::new(hx + 0.15, 0.06, 0.012), color), mat::CLOTH, Quat::IDENTITY, Vec3::new(0.0, yf - 0.02, zf));
    let from = m.vertices.len();
    for i in 0..n * 2 {
        let (xa, xb) = (-(hx + 0.15) + i as f32 * w / 2.0, -(hx + 0.15) + (i + 1) as f32 * w / 2.0);
        let c = if (i / 2) % 2 == 0 { color } else { cream };
        let (a, b, t) = (Vec3::new(xa, yf - 0.07, zf), Vec3::new(xb, yf - 0.07, zf), Vec3::new((xa + xb) / 2.0, yf - 0.22, zf));
        m.tri(a, t, b, c);
        m.tri(a, b, t, c);
    }
    m.set_material_from(from, mat::CLOTH);

    // Goods on the counter.
    let on = |x: f32, z: f32| Vec3::new(x, top + 0.03, hz - 0.38 + z);
    match goods {
        0 => {
            for (k, x) in [-0.8f32, 0.0, 0.8].into_iter().enumerate() {
                place(&mut m, MeshData::frustum(8, 0.2, 0.24, 0.12, rgb(0xa08050)), mat::WOOD, Quat::IDENTITY, on(x, 0.0));
                let fruit = [0xb8302a, 0x7aa83a, 0xe08a2a][k];
                for j in 0..7 {
                    let a = j as f32 * 0.9 + k as f32;
                    let r = if j == 0 { 0.0 } else { 0.12 };
                    place(&mut m, ball(0.055, rgb(fruit) * rng.range(0.85, 1.1)), mat::PLAIN, Quat::IDENTITY, on(x + a.cos() * r, a.sin() * r) + Vec3::Y * if j == 0 { 0.17 } else { 0.12 });
                }
            }
        }
        1 => {
            for k in 0..9 {
                let p = on(-1.0 + k as f32 * 0.25, if k % 2 == 0 { -0.1 } else { 0.12 });
                let loaf = lumpy(ball(1.0, rgb(0xc89a58) * rng.range(0.85, 1.05)), 0.08, seed + k).scaled(Vec3::new(0.12, 0.07, 0.08));
                place(&mut m, loaf, mat::PLAIN, Quat::from_rotation_y(rng.range(-0.4, 0.4)), p + Vec3::Y * 0.06);
            }
        }
        2 => {
            let colors = [0x8a2a24, 0x2a4a8a, 0xd8c890, 0x3a6a3a, 0x6a3a6a, 0xc08a3a];
            for k in 0..6 {
                let bolt = MeshData::frustum(8, 0.075, 0.075, 0.55, rgb(colors[k]));
                place(&mut m, bolt, mat::CLOTH, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), on(-1.0 + k as f32 * 0.4, -0.27) + Vec3::Y * 0.075);
            }
        }
        _ => {
            for k in 0..6 {
                let c = rgb([0xa0583a, 0x7a6a5a, 0x8a4a2a][k % 3]) * rng.range(0.9, 1.1);
                let p = on(-1.0 + k as f32 * 0.4, 0.0);
                place(&mut m, MeshData::frustum(8, 0.07, 0.12, 0.12, c), mat::PLAIN, Quat::IDENTITY, p);
                place(&mut m, MeshData::frustum(8, 0.12, 0.05, 0.14, c), mat::PLAIN, Quat::IDENTITY, p + Vec3::Y * 0.12);
                place(&mut m, MeshData::frustum(8, 0.05, 0.06, 0.06, c), mat::PLAIN, Quat::IDENTITY, p + Vec3::Y * 0.26);
            }
        }
    }
    m.append(&crate_box(seed).scaled(Vec3::splat(0.75)).translated(Vec3::new(-0.6, 0.0, -0.45)));
    m.append(&sack(seed + 1).translated(Vec3::new(0.5, 0.0, -0.5)));
    m
}

/// A barrel on its side in a cradle, its tap towards +z.
pub fn keg(seed: u64) -> MeshData {
    let mut m = MeshData::default();
    m.append_transformed(&barrel(seed), Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), 1.0, Vec3::new(0.0, 0.42, -0.425), Vec3::ONE);
    let wood = rgb(0x5e4028);
    for z in [-0.25f32, 0.25] {
        place(&mut m, MeshData::cuboid(Vec3::new(0.4, 0.06, 0.06), wood), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, 0.06, z));
        for x in [-0.3f32, 0.3] {
            place(&mut m, MeshData::cuboid(Vec3::new(0.06, 0.08, 0.06), wood), mat::WOOD, Quat::IDENTITY, Vec3::new(x, 0.18, z));
        }
    }
    let brass = rgb(0xb08a3a);
    place(&mut m, MeshData::cuboid(Vec3::new(0.03, 0.03, 0.06), brass), mat::METAL, Quat::IDENTITY, Vec3::new(0.0, 0.25, 0.47));
    place(&mut m, MeshData::cuboid(Vec3::new(0.02, 0.05, 0.02), brass), mat::METAL, Quat::IDENTITY, Vec3::new(0.0, 0.21, 0.52));
    m
}

/// A tied burlap sack, about 0.65 m tall.
pub fn sack(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0x5AC);
    let cloth = vary(0xb09a70, &mut rng, 0.08);
    let mut body = lumpy(ball(1.0, cloth), 0.1, seed).scaled(Vec3::new(0.24, 0.3, 0.2));
    renormal(&mut body);
    let mut m = MeshData::default();
    place(&mut m, body, mat::CLOTH, Quat::from_rotation_y(rng.range(0.0, std::f32::consts::TAU)), Vec3::Y * 0.27);
    place(&mut m, MeshData::frustum(6, 0.08, 0.05, 0.1, cloth * 0.92), mat::CLOTH, Quat::IDENTITY, Vec3::Y * 0.52);
    place(&mut m, MeshData::frustum(6, 0.056, 0.056, 0.025, rgb(0x6a5a3a)), mat::PLAIN, Quat::IDENTITY, Vec3::Y * 0.56);
    place(&mut m, MeshData::frustum(6, 0.05, 0.08, 0.06, cloth * 0.92), mat::CLOTH, Quat::IDENTITY, Vec3::Y * 0.6);
    m
}

/// Lumps of ore with bits of metal glinting in them, for carts and piles.
fn ore_lumps(m: &mut MeshData, half: Vec3, at: Vec3, seed: u64) {
    let mut rng = Rng::new(seed ^ 0x04E);
    let mut heap = lumpy(ball(1.0, rgb(0x4a4642)), 0.25, seed).scaled(half);
    renormal(&mut heap);
    place(m, heap, mat::ROCK, Quat::IDENTITY, at);
    let metals = [0xd0a040, 0xc06a3a, 0x9ab0c0];
    for k in 0..(half.x * half.z * 40.0) as usize + 4 {
        let a = rng.range(0.0, std::f32::consts::TAU);
        let r = rng.range(0.0, 0.85);
        let y = half.y * (1.0 - r * r).max(0.0).sqrt();
        let p = at + Vec3::new(a.cos() * r * half.x, y, a.sin() * r * half.z);
        let nugget = MeshData::cuboid(Vec3::splat(rng.range(0.025, 0.05)), rgb(metals[k % 3]));
        place(m, nugget, mat::METAL, Quat::from_rotation_y(a), p);
    }
}

/// A mine cart full of ore on four iron wheels, for rails 1 m apart along z.
pub fn ore_cart(seed: u64) -> MeshData {
    let mut m = MeshData::default();
    let (wood, iron) = (rgb(0x5e4028), rgb(0x34343a));
    for x in [-0.5f32, 0.5] {
        for z in [-0.42f32, 0.42] {
            let wheel = MeshData::frustum(10, 0.2, 0.2, 0.06, iron);
            place(&mut m, wheel, mat::METAL, Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), Vec3::new(x + x.signum() * 0.03, 0.2, z));
        }
    }
    for z in [-0.42f32, 0.42] {
        place(&mut m, MeshData::cuboid(Vec3::new(0.5, 0.025, 0.025), iron), mat::METAL, Quat::IDENTITY, Vec3::new(0.0, 0.2, z));
    }
    let shape = |r0: f32, r1: f32, h: f32, c: Vec3| MeshData::frustum(4, r0, r1, h, c).scaled(Vec3::new(0.85, 1.0, 1.15));
    let turn = Quat::from_rotation_y(std::f32::consts::FRAC_PI_4);
    place(&mut m, shape(0.6, 0.75, 0.5, wood), mat::WOOD, turn, Vec3::Y * 0.28);
    for (y, r) in [(0.3f32, 0.625f32), (0.7, 0.735)] {
        place(&mut m, shape(r + 0.02, r + 0.02, 0.05, iron), mat::METAL, turn, Vec3::Y * y);
    }
    ore_lumps(&mut m, Vec3::new(0.38, 0.17, 0.5), Vec3::Y * 0.76, seed);
    m
}

/// A heap of ore beside a mine.
pub fn ore_pile(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0x9E);
    let mut m = MeshData::default();
    ore_lumps(&mut m, Vec3::new(1.0, 0.55, 0.95), Vec3::Y * 0.05, seed);
    for k in 0..8 {
        let a = rng.range(0.0, std::f32::consts::TAU);
        let r = rng.range(0.9, 1.25);
        let size = rng.range(0.15, 0.3);
        let mut lump = lumpy(ball(size, rgb(0x55504a)), 0.25, seed + k);
        renormal(&mut lump);
        place(&mut m, lump, mat::ROCK, Quat::IDENTITY, Vec3::new(a.cos() * r, size * 0.6, a.sin() * r));
    }
    m
}

// --- dwarven -------------------------------------------------------------------------------------------------------

const DWARF_STONE: u32 = 0x8d867c;
const GOLD: u32 = 0xc8a040;

/// A carved stone dwarf on a plinth, both hands resting on a war hammer planted head down in front of him. `height`
/// is the whole figure with its plinth.
pub fn dwarf_statue(height: f32, seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0xD3A);
    let stone = vary(DWARF_STONE, &mut rng, 0.05);
    let dark = stone * 0.82;
    let gold = rgb(GOLD);
    let mut m = MeshData::default();
    let put = |m: &mut MeshData, half: Vec3, at: Vec3, color: Vec3, material: f32| place(m, MeshData::cuboid(half, color), material, Quat::IDENTITY, at);
    let st = mat::STONE_WALL;
    // Plinth.
    put(&mut m, Vec3::new(2.0, 1.0, 1.7), Vec3::Y * 1.0, dark, st);
    put(&mut m, Vec3::new(2.2, 0.15, 1.9), Vec3::Y * 2.0, stone, st);
    // Boots, robe, belt and chest.
    for x in [-0.8f32, 0.8] {
        put(&mut m, Vec3::new(0.65, 0.45, 0.95), Vec3::new(x, 2.6, 0.25), dark, st);
    }
    let block = |r0: f32, r1: f32, h: f32, c: Vec3| MeshData::frustum(4, r0, r1, h, c).scaled(Vec3::new(1.0, 1.0, 0.68));
    let turn = Quat::from_rotation_y(std::f32::consts::FRAC_PI_4);
    place(&mut m, block(2.4, 1.9, 3.4, stone), st, turn, Vec3::Y * 2.6);
    put(&mut m, Vec3::new(1.75, 0.32, 1.15), Vec3::Y * 6.1, dark, st);
    put(&mut m, Vec3::new(0.45, 0.36, 0.1), Vec3::new(0.0, 6.1, 1.2), gold, mat::METAL);
    place(&mut m, block(2.0, 2.55, 2.6, stone), st, turn, Vec3::Y * 6.4);
    // Shoulders and arms reaching down to the hammer.
    for s in [-1.0f32, 1.0] {
        place(&mut m, MeshData::cuboid(Vec3::new(0.85, 0.5, 0.95), dark), st, Quat::from_rotation_z(s * -0.3), Vec3::new(s * 2.0, 8.7, 0.0));
        limb(&mut m, Vec3::new(s * 2.15, 8.4, 0.1), Vec3::new(s * 2.0, 6.9, 0.7), 0.5, 0.45, 4, stone, st);
        limb(&mut m, Vec3::new(s * 2.0, 6.9, 0.7), Vec3::new(s * 0.45, 6.25, 1.55), 0.45, 0.38, 4, stone, st);
        put(&mut m, Vec3::new(0.32, 0.32, 0.32), Vec3::new(s * 0.38, 6.2, 1.6), dark, st);
    }
    // The hammer: head on the plinth, handle up into the hands.
    limb(&mut m, Vec3::new(0.0, 2.6, 1.6), Vec3::new(0.0, 6.7, 1.6), 0.16, 0.16, 6, dark, st);
    put(&mut m, Vec3::new(1.0, 0.5, 0.55), Vec3::new(0.0, 2.65, 1.6), dark, st);
    put(&mut m, Vec3::new(1.03, 0.08, 0.58), Vec3::new(0.0, 2.65, 1.6), gold, mat::METAL);
    // Head: helmet with a crest and gold rim, heavy brow, nose and a long stepped beard with braids.
    put(&mut m, Vec3::new(0.95, 1.0, 0.9), Vec3::Y * 9.7, stone, st);
    place(&mut m, MeshData::frustum(8, 1.08, 0.55, 1.0, dark), st, Quat::IDENTITY, Vec3::Y * 10.25);
    place(&mut m, MeshData::frustum(8, 1.12, 1.12, 0.16, gold), mat::METAL, Quat::IDENTITY, Vec3::Y * 10.18);
    put(&mut m, Vec3::new(0.14, 0.42, 0.95), Vec3::Y * 11.35, gold, mat::METAL);
    put(&mut m, Vec3::new(0.98, 0.16, 0.14), Vec3::new(0.0, 10.0, 0.9), dark, st);
    put(&mut m, Vec3::new(0.18, 0.32, 0.22), Vec3::new(0.0, 9.6, 1.0), stone, st);
    for x in [-0.42f32, 0.42] {
        put(&mut m, Vec3::new(0.16, 0.07, 0.05), Vec3::new(x, 9.82, 0.92), rgb(0x3a3632), st);
    }
    put(&mut m, Vec3::new(0.72, 0.13, 0.16), Vec3::new(0.0, 9.28, 1.05), dark, st);
    for (half, at) in [
        (Vec3::new(0.98, 0.5, 0.36), Vec3::new(0.0, 8.95, 0.85)),
        (Vec3::new(0.86, 0.6, 0.36), Vec3::new(0.0, 8.15, 1.0)),
        (Vec3::new(0.66, 0.55, 0.32), Vec3::new(0.0, 7.3, 1.15)),
        (Vec3::new(0.42, 0.45, 0.26), Vec3::new(0.0, 6.6, 1.3)),
    ] {
        put(&mut m, half, at, stone * 0.95, st);
    }
    for x in [-0.55f32, 0.55] {
        limb(&mut m, Vec3::new(x, 8.6, 1.05), Vec3::new(x * 0.8, 6.6, 1.25), 0.12, 0.09, 4, stone * 0.95, st);
        place(&mut m, MeshData::frustum(6, 0.14, 0.14, 0.14, gold), mat::METAL, Quat::IDENTITY, Vec3::new(x * 0.82, 6.75, 1.23));
    }
    let s = height / 11.6;
    m.scaled(Vec3::splat(s))
}

/// A standing brazier: a squat stone pillar carrying an iron bowl of burning coals. About 1.6 m tall.
pub fn brazier() -> MeshData {
    let mut m = MeshData::default();
    let stone = rgb(DWARF_STONE);
    place(&mut m, MeshData::cuboid(Vec3::new(0.38, 0.12, 0.38), stone * 0.85), mat::STONE_WALL, Quat::IDENTITY, Vec3::Y * 0.12);
    place(&mut m, MeshData::frustum(8, 0.25, 0.2, 0.85, stone), mat::STONE_WALL, Quat::IDENTITY, Vec3::Y * 0.24);
    bowl(&mut m, Vec3::Y * 1.05, 1.0);
    m
}

/// An iron fire bowl with glowing coals and flames, its bottom at `at`.
fn bowl(m: &mut MeshData, at: Vec3, size: f32) {
    let iron = rgb(0x2e2e32);
    place(m, MeshData::frustum(8, 0.2 * size, 0.48 * size, 0.32 * size, iron), mat::METAL, Quat::IDENTITY, at);
    place(m, MeshData::frustum(8, 0.5 * size, 0.5 * size, 0.05 * size, rgb(GOLD)), mat::METAL, Quat::IDENTITY, at + Vec3::Y * 0.3 * size);
    m.append(&MeshData::frustum(8, 0.42 * size, 0.42 * size, 0.02, rgb(0xff6a1a)).glowing().translated(at + Vec3::Y * 0.27 * size));
    for (k, off) in [Vec3::ZERO, Vec3::new(0.18, 0.0, 0.08), Vec3::new(-0.15, 0.0, -0.12)].into_iter().enumerate() {
        flame(m, at + Vec3::Y * 0.28 * size + off * size, size * if k == 0 { 2.4 } else { 1.5 });
    }
}

/// A fire bowl hanging on chains, its bottom at y = 0 and the chains reaching up `chain` meters.
pub fn hanging_brazier(chain: f32) -> MeshData {
    let mut m = MeshData::default();
    bowl(&mut m, Vec3::ZERO, 1.2);
    let iron = rgb(0x2e2e32);
    let top = Vec3::Y * (0.4 + chain);
    for k in 0..3 {
        let a = k as f32 / 3.0 * std::f32::consts::TAU;
        limb(&mut m, Vec3::new(a.cos() * 0.55, 0.38, a.sin() * 0.55), top - Vec3::Y * chain * 0.75, 0.018, 0.018, 4, iron, mat::METAL);
    }
    limb(&mut m, top - Vec3::Y * chain * 0.75, top, 0.03, 0.03, 4, iron, mat::METAL);
    m
}

/// A stone throne facing +z: high stepped back with gold inlay, broad armrests and a red cushion.
pub fn throne() -> MeshData {
    let mut m = MeshData::default();
    let stone = rgb(0x6e6862);
    let gold = rgb(GOLD);
    let put = |m: &mut MeshData, half: Vec3, at: Vec3, color: Vec3, material: f32| place(m, MeshData::cuboid(half, color), material, Quat::IDENTITY, at);
    put(&mut m, Vec3::new(1.1, 0.2, 0.95), Vec3::Y * 0.2, stone * 0.9, mat::STONE_WALL);
    put(&mut m, Vec3::new(0.85, 0.3, 0.75), Vec3::Y * 0.7, stone, mat::STONE_WALL);
    put(&mut m, Vec3::new(0.95, 1.7, 0.22), Vec3::new(0.0, 2.1, -0.6), stone, mat::STONE_WALL);
    place(&mut m, MeshData::cuboid(Vec3::new(0.67, 0.67, 0.22), stone), mat::STONE_WALL, Quat::from_rotation_z(std::f32::consts::FRAC_PI_4), Vec3::new(0.0, 3.8, -0.6));
    put(&mut m, Vec3::new(0.12, 1.2, 0.03), Vec3::new(0.0, 2.3, -0.37), gold, mat::METAL);
    put(&mut m, Vec3::new(0.6, 0.06, 0.03), Vec3::new(0.0, 3.0, -0.37), gold, mat::METAL);
    for s in [-1.0f32, 1.0] {
        put(&mut m, Vec3::new(0.18, 0.32, 0.7), Vec3::new(s * 0.95, 1.2, 0.0), stone * 0.95, mat::STONE_WALL);
        place(&mut m, ball(0.16, gold), mat::METAL, Quat::IDENTITY, Vec3::new(s * 0.95, 1.6, 0.6));
        put(&mut m, Vec3::new(0.08, 1.75, 0.08), Vec3::new(s * 0.98, 2.1, -0.38), gold, mat::METAL);
    }
    put(&mut m, Vec3::new(0.72, 0.08, 0.62), Vec3::new(0.0, 1.06, 0.05), rgb(0x8a2020), mat::CLOTH);
    put(&mut m, Vec3::new(0.7, 0.5, 0.08), Vec3::new(0.0, 1.6, -0.34), rgb(0x8a2020), mat::CLOTH);
    m
}

/// An armour stand: a cross on a foot, wearing a cuirass, pauldrons and a crested helmet, a round shield by it.
pub fn armor_stand(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0xA2);
    let wood = rgb(0x5e4028);
    let steel = vary(0x7a7e86, &mut rng, 0.06);
    let mut m = MeshData::default();
    place(&mut m, MeshData::cuboid(Vec3::new(0.3, 0.04, 0.3), wood), mat::WOOD, Quat::IDENTITY, Vec3::Y * 0.04);
    limb(&mut m, Vec3::Y * 0.05, Vec3::Y * 1.75, 0.04, 0.04, 4, wood, mat::WOOD);
    place(&mut m, MeshData::cuboid(Vec3::new(0.42, 0.03, 0.03), wood), mat::WOOD, Quat::IDENTITY, Vec3::Y * 1.45);
    let chest = MeshData::frustum(4, 0.38, 0.46, 0.55, steel).scaled(Vec3::new(1.0, 1.0, 0.6));
    place(&mut m, chest, mat::METAL, Quat::from_rotation_y(std::f32::consts::FRAC_PI_4), Vec3::Y * 0.95);
    for s in [-1.0f32, 1.0] {
        place(&mut m, ball(0.17, steel).scaled(Vec3::new(1.2, 0.8, 1.0)), mat::METAL, Quat::IDENTITY, Vec3::new(s * 0.36, 1.45, 0.0));
    }
    place(&mut m, MeshData::frustum(8, 0.2, 0.17, 0.22, steel), mat::METAL, Quat::IDENTITY, Vec3::Y * 1.62);
    place(&mut m, ball(0.17, steel).scaled(Vec3::new(1.0, 0.7, 1.0)), mat::METAL, Quat::IDENTITY, Vec3::Y * 1.84);
    place(&mut m, MeshData::cuboid(Vec3::new(0.03, 0.1, 0.18), rgb(0x8a2020)), mat::CLOTH, Quat::IDENTITY, Vec3::Y * 1.98);
    place(&mut m, MeshData::cuboid(Vec3::new(0.47, 0.04, 0.33), rgb(0x3a3a40)), mat::METAL, Quat::IDENTITY, Vec3::Y * 1.12);
    let shield = MeshData::frustum(12, 0.42, 0.42, 0.05, rgb(0x6a4a2a));
    place(&mut m, shield, mat::WOOD, Quat::from_rotation_x(1.35), Vec3::new(0.55, 0.42, 0.15));
    place(&mut m, ball(0.08, rgb(GOLD)), mat::METAL, Quat::IDENTITY, Vec3::new(0.55, 0.44, 0.22));
    m
}

/// A rack of axes and hammers standing against a wall (behind it, at -z).
pub fn weapon_rack() -> MeshData {
    let mut m = MeshData::default();
    let wood = rgb(0x5e4028);
    let (iron, haft) = (rgb(0x6a6e76), rgb(0x7a5634));
    for x in [-0.9f32, 0.9] {
        place(&mut m, MeshData::cuboid(Vec3::new(0.05, 0.9, 0.12), wood), mat::WOOD, Quat::IDENTITY, Vec3::new(x, 0.9, -0.1));
    }
    for y in [0.25f32, 1.5] {
        place(&mut m, MeshData::cuboid(Vec3::new(0.95, 0.04, 0.12), wood), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, y, -0.1));
    }
    for k in 0..5 {
        let x = -0.7 + k as f32 * 0.35;
        limb(&mut m, Vec3::new(x, 0.3, 0.0), Vec3::new(x, 1.65, -0.05), 0.025, 0.025, 4, haft, mat::WOOD);
        if k % 2 == 0 {
            // Axe: a wedge blade to one side.
            let blade = MeshData::frustum(4, 0.16, 0.05, 0.22, iron).scaled(Vec3::new(1.0, 1.0, 0.15));
            place(&mut m, blade, mat::METAL, Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2), Vec3::new(x, 1.5, -0.04));
        } else {
            place(&mut m, MeshData::cuboid(Vec3::new(0.12, 0.08, 0.08), iron), mat::METAL, Quat::IDENTITY, Vec3::new(x, 1.62, -0.05));
        }
    }
    m
}

/// A cluster of glowing crystals growing out of a rock, in `color`.
pub fn crystal(color: u32, seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0xC7);
    let mut m = MeshData::default();
    let mut base = lumpy(ball(0.45, rgb(0x4a4440)), 0.25, seed);
    renormal(&mut base);
    place(&mut m, base.scaled(Vec3::new(1.0, 0.5, 1.0)), mat::ROCK, Quat::IDENTITY, Vec3::Y * 0.1);
    for k in 0..7 {
        let r = rng.range(0.06, 0.13);
        let h = rng.range(0.35, 0.9) * if k == 0 { 1.4 } else { 1.0 };
        let tilt = Quat::from_rotation_y(rng.range(0.0, std::f32::consts::TAU)) * Quat::from_rotation_x(if k == 0 { 0.0 } else { rng.range(0.3, 0.8) });
        let c = rgb(color) * rng.range(0.8, 1.15);
        let mut shard = MeshData::frustum(6, r, r * 0.9, h, c);
        shard.append(&MeshData::frustum(6, r * 0.9, 0.0, r * 1.6, c).translated(Vec3::Y * h));
        m.append_transformed(&shard.glowing(), tilt, 1.0, Vec3::Y * 0.15, Vec3::ONE);
    }
    m
}

// --- elven -------------------------------------------------------------------------------------------------------

const PALE_BARK: u32 = 0xc9c3b6;
const MARBLE: u32 = 0xe8e4da;
const SILVER: u32 = 0xc0c8d0;

/// A giant tree for an elven city: flaring buttress roots, a pale trunk that leans a little as it rises, great
/// limbs reaching out and up, and a crown of golden-green clouds of leaves high above.
pub fn great_tree(height: f32, trunk: f32, seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0x6E7);
    let mut m = MeshData::default();
    let bark = vary(PALE_BARK, &mut rng, 0.04);
    // Roots.
    for k in 0..7 {
        let a = k as f32 / 7.0 * std::f32::consts::TAU + rng.range(-0.2, 0.2);
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let foot = out * trunk * rng.range(1.9, 2.4) - Vec3::Y * 0.3;
        limb(&mut m, foot, out * trunk * 0.55 + Vec3::Y * trunk * rng.range(1.4, 2.0), trunk * 0.28, trunk * 0.5, 6, bark * 0.95, mat::BARK);
    }
    // Trunk in segments with a gentle lean.
    let lean = Vec3::new(rng.range(-1.0, 1.0), 0.0, rng.range(-1.0, 1.0)) * height * 0.012;
    let top = height * 0.72;
    let segs = 6;
    let at = |t: f32| Vec3::Y * top * t + lean * t * t;
    for s in 0..segs {
        let (t0, t1) = (s as f32 / segs as f32, (s + 1) as f32 / segs as f32);
        limb(&mut m, at(t0), at(t1), trunk * (1.0 - 0.45 * t0), trunk * (1.0 - 0.45 * t1), 12, bark, mat::BARK);
    }
    // Great limbs and the crown.
    let leaf_colors = [0x7a9a3a, 0x9aa83a, 0xb8a440, 0x6a8a3a];
    let mut clouds: Vec<(Vec3, f32)> = vec![(at(1.0) + Vec3::Y * height * 0.08, height * 0.17)];
    for k in 0..7 {
        let a = k as f32 / 7.0 * std::f32::consts::TAU + rng.range(-0.3, 0.3);
        let t = rng.range(0.6, 0.95);
        let from = at(t);
        let reach = height * rng.range(0.2, 0.3);
        let to = from + Vec3::new(a.cos() * reach, height * rng.range(0.1, 0.2), a.sin() * reach);
        limb(&mut m, from, to, trunk * 0.3, trunk * 0.1, 7, bark, mat::BARK);
        clouds.push((to + Vec3::Y * height * 0.03, height * rng.range(0.1, 0.14)));
        let mid = (from + to) / 2.0 + Vec3::Y * height * 0.04;
        clouds.push((mid + Vec3::new(a.sin(), 0.0, -a.cos()) * height * 0.05, height * rng.range(0.07, 0.1)));
    }
    for (k, (c, r)) in clouds.into_iter().enumerate() {
        let color = vary(leaf_colors[k % leaf_colors.len()], &mut rng, 0.08);
        let blob = lumpy(ball(r, color), 0.18, seed + k as u64).scaled(Vec3::new(1.0, 0.62, 1.0));
        place(&mut m, blob, mat::LEAVES, Quat::from_rotation_y(rng.range(0.0, 3.0)), c);
    }
    m.without_bottoms()
}

/// A slender lamp: a silver post curling over at the top, a teardrop of light hanging from it. About 3.3 m.
pub fn elven_lamp() -> MeshData {
    let mut m = MeshData::default();
    let silver = rgb(SILVER);
    place(&mut m, MeshData::frustum(6, 0.2, 0.12, 0.15, rgb(MARBLE)), mat::MARBLE, Quat::IDENTITY, Vec3::ZERO);
    let pts = [Vec3::ZERO, Vec3::new(0.0, 1.6, 0.0), Vec3::new(0.05, 2.8, 0.0), Vec3::new(0.25, 3.3, 0.0), Vec3::new(0.55, 3.35, 0.0), Vec3::new(0.7, 3.15, 0.0)];
    for w in pts.windows(2) {
        limb(&mut m, w[0], w[1], 0.045, 0.04, 5, silver, mat::METAL);
    }
    limb(&mut m, Vec3::new(0.7, 3.15, 0.0), Vec3::new(0.7, 2.95, 0.0), 0.01, 0.01, 3, silver, mat::METAL);
    let drop = ball(0.13, rgb(0xd8f4ff)).scaled(Vec3::new(1.0, 1.5, 1.0)).glowing();
    m.append(&drop.translated(Vec3::new(0.7, 2.78, 0.0)));
    place(&mut m, MeshData::frustum(6, 0.03, 0.12, 0.08, silver), mat::METAL, Quat::IDENTITY, Vec3::new(0.7, 2.93, 0.0));
    m
}

/// One of the Seraphine in white stone: a robed figure on a plinth, great wings half spread, arms raised to a
/// star, a gold halo.
pub fn seraph_statue(height: f32) -> MeshData {
    let mut m = MeshData::default();
    let stone = rgb(MARBLE);
    let gold = rgb(0xd8b45a);
    let st = mat::MARBLE;
    place(&mut m, MeshData::frustum(8, 0.9, 0.8, 0.5, stone * 0.92), st, Quat::IDENTITY, Vec3::ZERO);
    place(&mut m, MeshData::frustum(10, 0.62, 0.32, 1.9, stone), st, Quat::IDENTITY, Vec3::Y * 0.5);
    place(&mut m, MeshData::frustum(10, 0.3, 0.26, 0.6, stone), st, Quat::IDENTITY, Vec3::Y * 2.4);
    place(&mut m, ball(0.2, stone), st, Quat::IDENTITY, Vec3::Y * 3.22);
    place(&mut m, MeshData::frustum(16, 0.34, 0.34, 0.03, gold), mat::METAL, Quat::from_rotation_x(0.25), Vec3::new(0.0, 3.3, -0.12));
    for s in [-1.0f32, 1.0] {
        limb(&mut m, Vec3::new(s * 0.26, 2.85, 0.0), Vec3::new(s * 0.32, 3.4, 0.15), 0.08, 0.06, 5, stone, st);
        limb(&mut m, Vec3::new(s * 0.32, 3.4, 0.15), Vec3::new(s * 0.12, 3.85, 0.22), 0.06, 0.05, 5, stone, st);
        // Wings: rows of long feathers fanning out and up behind the shoulders.
        for k in 0..5 {
            let len = 1.0 + k as f32 * 0.32;
            let tilt = 0.25 + k as f32 * 0.22;
            let root = Vec3::new(s * 0.2, 2.75 - k as f32 * 0.12, -0.25);
            let dir = Vec3::new(s * tilt.cos(), tilt.sin(), -0.25).normalize();
            let rot = Quat::from_rotation_arc(Vec3::X * s, dir);
            place(&mut m, MeshData::cuboid(Vec3::new(len / 2.0, 0.12, 0.04), stone * (0.96 + k as f32 * 0.01)), st, rot, root + dir * len / 2.0);
        }
    }
    let star = MeshData::icosphere(0.14, rgb(0xfff4c0)).glowing();
    m.append(&star.translated(Vec3::new(0.0, 4.05, 0.25)));
    m.scaled(Vec3::splat(height / 4.2))
}

/// Flowers and low bushes in a patch about 2.5 m across.
pub fn flowers(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0xF10);
    let mut m = MeshData::default();
    let petals = [0xf0ecf4, 0xb890e0, 0xf0c850, 0xe890b0, 0x90c8f0];
    for k in 0..3 {
        let at = Vec3::new(rng.range(-0.9, 0.9), 0.25, rng.range(-0.9, 0.9));
        let blob = lumpy(MeshData::icosphere(rng.range(0.3, 0.45), vary(0x4a7a35, &mut rng, 0.12)), 0.2, seed + k).scaled(Vec3::new(1.0, 0.7, 1.0));
        place(&mut m, blob, mat::LEAVES, Quat::IDENTITY, at);
    }
    let color = petals[(seed % petals.len() as u64) as usize];
    for k in 0..22 {
        let p = Vec3::new(rng.range(-1.2, 1.2), 0.0, rng.range(-1.2, 1.2));
        let h = rng.range(0.25, 0.55);
        limb(&mut m, p, p + Vec3::new(0.0, h, 0.0), 0.012, 0.01, 3, rgb(0x4a7a35), mat::PLAIN);
        let c = if k % 4 == 0 { petals[(k / 4) % petals.len()] } else { color };
        place(&mut m, MeshData::icosphere(0.06, rgb(c)), mat::PLAIN, Quat::IDENTITY, p + Vec3::Y * h);
    }
    m
}

/// A straw archery target with painted rings on a wooden stand, facing +z.
pub fn target() -> MeshData {
    let mut m = MeshData::default();
    let wood = rgb(0x8a6a44);
    for s in [-1.0f32, 1.0] {
        limb(&mut m, Vec3::new(s * 0.5, 0.0, -0.25), Vec3::new(s * 0.35, 1.6, 0.0), 0.04, 0.04, 4, wood, mat::WOOD);
    }
    limb(&mut m, Vec3::new(0.0, 0.0, -0.6), Vec3::new(0.0, 1.3, -0.05), 0.04, 0.04, 4, wood, mat::WOOD);
    let face = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    place(&mut m, MeshData::frustum(16, 0.62, 0.62, 0.25, rgb(0xc8b070)), mat::THATCH, face, Vec3::new(0.0, 1.0, -0.1));
    for (k, (r, c)) in [(0.55f32, 0xf0ead8u32), (0.42, 0x2a4a7a), (0.29, 0xb83a2a), (0.15, 0xf0c850)].into_iter().enumerate() {
        place(&mut m, MeshData::frustum(16, r, r, 0.01, rgb(c)), mat::CLOTH, face, Vec3::new(0.0, 1.0, 0.16 + k as f32 * 0.005));
    }
    m
}

/// The High Lord's seat: pale carved wood, a tall pointed back like a leaf with silver veins, green cushion.
pub fn elven_seat() -> MeshData {
    let mut m = MeshData::default();
    let wood = rgb(0xd2bc94);
    let silver = rgb(SILVER);
    place(&mut m, MeshData::cuboid(Vec3::new(0.6, 0.06, 0.5), wood * 0.9), mat::WOOD, Quat::IDENTITY, Vec3::Y * 0.06);
    place(&mut m, MeshData::cuboid(Vec3::new(0.48, 0.22, 0.42), wood), mat::WOOD, Quat::IDENTITY, Vec3::Y * 0.34);
    place(&mut m, MeshData::cuboid(Vec3::new(0.45, 0.06, 0.4), rgb(0x2e5a3a)), mat::CLOTH, Quat::IDENTITY, Vec3::Y * 0.6);
    // The back: a stack of widening then narrowing slats makes a leaf, a silver midrib and veins.
    for k in 0..8 {
        let t = k as f32 / 7.0;
        let w = 0.55 * (std::f32::consts::PI * (0.15 + t * 0.85)).sin().max(0.08);
        place(&mut m, MeshData::cuboid(Vec3::new(w, 0.14, 0.06), wood), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, 0.75 + k as f32 * 0.27, -0.38));
    }
    place(&mut m, MeshData::cuboid(Vec3::new(0.025, 1.05, 0.02), silver), mat::METAL, Quat::IDENTITY, Vec3::new(0.0, 1.75, -0.31));
    for k in 0..3 {
        for s in [-1.0f32, 1.0] {
            let y = 1.2 + k as f32 * 0.45;
            place(&mut m, MeshData::cuboid(Vec3::new(0.2, 0.015, 0.015), silver), mat::METAL, Quat::from_rotation_z(s * 0.5), Vec3::new(s * 0.17, y + 0.08, -0.31));
        }
    }
    for s in [-1.0f32, 1.0] {
        limb(&mut m, Vec3::new(s * 0.5, 0.56, 0.35), Vec3::new(s * 0.52, 0.8, -0.3), 0.05, 0.04, 5, wood, mat::WOOD);
        place(&mut m, ball(0.07, silver), mat::METAL, Quat::IDENTITY, Vec3::new(s * 0.5, 0.85, 0.38));
    }
    m
}

// --- orcish ------------------------------------------------------------------------------------------------------

const LOG: u32 = 0x7a6046;
const LOG_DARK: u32 = 0x5e4a36;
const HIDE: u32 = 0x9c7a56;
const HIDE_DARK: u32 = 0x6c4e36;
const BONE: u32 = 0xd6cbb0;
const WAR_RED: u32 = 0x8e2a1c;
const PAINT_BLACK: u32 = 0x1e1a18;
const ORC_IRON: u32 = 0x2e2e32;

/// A skull with its face towards `yaw`, its bottom at `at`, about 0.25 m tall times `size`.
pub(crate) fn skull(m: &mut MeshData, at: Vec3, size: f32, yaw: f32) {
    let rot = Quat::from_rotation_y(yaw);
    let bone = rgb(BONE);
    let dark = rgb(0x2a2420);
    let mut put = |part: MeshData, off: Vec3, material: f32| place(m, part, material, rot, at + rot * (off * size));
    put(ball(0.12 * size, bone).scaled(Vec3::new(0.9, 0.85, 1.05)), Vec3::new(0.0, 0.14, 0.0), mat::PLASTER);
    put(MeshData::cuboid(Vec3::new(0.075, 0.05, 0.06) * size, bone * 0.95), Vec3::new(0.0, 0.05, 0.05), mat::PLASTER);
    for x in [-0.045f32, 0.045] {
        put(MeshData::cuboid(Vec3::new(0.028, 0.024, 0.012) * size, dark), Vec3::new(x, 0.13, 0.115), mat::PLAIN);
    }
    put(MeshData::cuboid(Vec3::new(0.012, 0.018, 0.012) * size, dark), Vec3::new(0.0, 0.085, 0.118), mat::PLAIN);
    put(MeshData::cuboid(Vec3::new(0.06, 0.008, 0.01) * size, dark), Vec3::new(0.0, 0.035, 0.112), mat::PLAIN);
}

/// A horn or tusk along a curve through `pts`, tapering from `r0` to a point.
pub(crate) fn horn(m: &mut MeshData, pts: &[Vec3], r0: f32, color: Vec3) {
    let n = pts.len() - 1;
    for (k, w) in pts.windows(2).enumerate() {
        let (ra, rb) = (r0 * (1.0 - k as f32 / n as f32), r0 * (1.0 - (k + 1) as f32 / n as f32).max(0.0));
        limb(m, w[0], w[1] + (w[1] - w[0]).normalize() * ra * 0.3, ra, rb, 6, color, mat::PLASTER);
    }
}

/// Points along a quadratic curve.
pub(crate) fn curve(a: Vec3, b: Vec3, c: Vec3, n: usize) -> Vec<Vec3> {
    (0..=n)
        .map(|k| {
            let t = k as f32 / n as f32;
            a * (1.0 - t) * (1.0 - t) + b * 2.0 * t * (1.0 - t) + c * t * t
        })
        .collect()
}

fn bone(m: &mut MeshData, a: Vec3, b: Vec3, r: f32, color: Vec3) {
    limb(m, a, b, r, r * 0.8, 5, color, mat::PLASTER);
    place(m, ball(r * 1.6, color), mat::PLASTER, Quat::IDENTITY, a);
    place(m, ball(r * 1.5, color), mat::PLASTER, Quat::IDENTITY, b);
}

/// A sharpened stake `height` tall with a skull on its point, sometimes horned, a red rag tied below.
pub fn skull_pike(height: f32, seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0x5C);
    let mut m = MeshData::default();
    let wood = vary(LOG, &mut rng, 0.1);
    limb(&mut m, Vec3::Y * -0.3, Vec3::Y * height, 0.05, 0.035, 5, wood, mat::LOGS);
    limb(&mut m, Vec3::Y * height, Vec3::Y * (height + 0.16), 0.035, 0.0, 5, wood, mat::LOGS);
    let yaw = rng.range(-0.3, 0.3);
    skull(&mut m, Vec3::Y * (height - 0.12), 1.0, yaw);
    if rng.chance(0.35) {
        let bone = rgb(BONE) * 0.92;
        for s in [-1.0f32, 1.0] {
            let base = Vec3::new(s * 0.09, height + 0.05, -0.02);
            horn(&mut m, &curve(base, base + Vec3::new(s * 0.18, 0.08, 0.0), base + Vec3::new(s * 0.2, 0.28, 0.08), 4), 0.035, bone);
        }
    }
    if height > 1.5 && rng.chance(0.6) {
        place(&mut m, MeshData::cuboid(Vec3::new(0.07, 0.04, 0.07), rgb(WAR_RED)), mat::CLOTH, Quat::from_rotation_y(0.4), Vec3::Y * height * 0.72);
        place(&mut m, MeshData::cuboid(Vec3::new(0.04, 0.18, 0.01), rgb(WAR_RED)), mat::CLOTH, Quat::from_rotation_z(0.15), Vec3::new(0.06, height * 0.72 - 0.17, 0.05));
    }
    m
}

/// A carved totem pole: three grim faces with tusks one over another, painted bands, a crossbar hung with bones,
/// great horns and a skull at the top. About 5.5 m.
pub fn orc_totem(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0x707);
    let mut m = MeshData::default();
    let wood = vary(LOG, &mut rng, 0.08);
    let (red, black, ivory) = (rgb(WAR_RED), rgb(PAINT_BLACK), rgb(BONE));
    limb(&mut m, Vec3::Y * -0.3, Vec3::Y * 5.0, 0.3, 0.24, 8, wood, mat::LOGS);
    for (k, y) in [1.0f32, 2.4, 3.8].into_iter().enumerate() {
        let w = 0.42 - k as f32 * 0.04;
        place(&mut m, MeshData::cuboid(Vec3::new(w, 0.55, w * 0.9), wood * 1.05), mat::WOOD, Quat::IDENTITY, Vec3::Y * y);
        let front = w * 0.9;
        // Brow, eyes, a broad nose, a grimacing mouth and tusks.
        place(&mut m, MeshData::cuboid(Vec3::new(w + 0.03, 0.07, 0.08), wood * 0.85), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, y + 0.25, front));
        for x in [-0.15f32, 0.15] {
            place(&mut m, MeshData::cuboid(Vec3::new(0.08, 0.05, 0.02), if k == 1 { red } else { black }), mat::PLAIN, Quat::IDENTITY, Vec3::new(x, y + 0.13, front + 0.01));
        }
        place(&mut m, MeshData::frustum(4, 0.1, 0.05, 0.2, wood * 0.9), mat::WOOD, Quat::from_rotation_x(0.3), Vec3::new(0.0, y - 0.05, front));
        place(&mut m, MeshData::cuboid(Vec3::new(0.22, 0.06, 0.03), black), mat::PLAIN, Quat::IDENTITY, Vec3::new(0.0, y - 0.25, front + 0.01));
        for x in [-0.16f32, 0.16] {
            limb(&mut m, Vec3::new(x, y - 0.3, front + 0.02), Vec3::new(x * 1.25, y - 0.02, front + 0.1), 0.045, 0.0, 5, ivory, mat::PLASTER);
        }
        place(&mut m, MeshData::frustum(8, w + 0.03, w + 0.03, 0.08, if k % 2 == 0 { red } else { black }), mat::PLAIN, Quat::from_rotation_y(std::f32::consts::FRAC_PI_8), Vec3::Y * (y - 0.6));
    }
    // Crossbar with bones and feathers hanging from it.
    limb(&mut m, Vec3::new(-1.0, 4.55, 0.0), Vec3::new(1.0, 4.55, 0.0), 0.07, 0.07, 5, wood * 0.9, mat::LOGS);
    for k in 0..6 {
        let x = -0.9 + k as f32 * 0.36;
        if x.abs() < 0.3 {
            continue;
        }
        let len = rng.range(0.4, 0.8);
        limb(&mut m, Vec3::new(x, 4.5, 0.0), Vec3::new(x, 4.5 - len, 0.0), 0.006, 0.006, 3, rgb(0x2a2018), mat::PLAIN);
        if k % 2 == 0 {
            bone(&mut m, Vec3::new(x, 4.45 - len, 0.0), Vec3::new(x, 4.2 - len, 0.02), 0.02, bone_tint(&mut rng));
        } else {
            place(&mut m, MeshData::cuboid(Vec3::new(0.04, 0.14, 0.01), if k == 3 { red } else { black }), mat::CLOTH, Quat::IDENTITY, Vec3::new(x, 4.36 - len, 0.0));
        }
    }
    for s in [-1.0f32, 1.0] {
        let base = Vec3::new(s * 0.22, 5.0, 0.0);
        horn(&mut m, &curve(base, base + Vec3::new(s * 0.9, 0.2, 0.1), base + Vec3::new(s * 0.9, 1.1, 0.3), 6), 0.13, ivory * 0.95);
    }
    skull(&mut m, Vec3::new(0.0, 4.98, 0.04), 1.6, 0.0);
    m
}

fn bone_tint(rng: &mut Rng) -> Vec3 {
    vary(BONE, rng, 0.08)
}

/// The warchief's seat: a block of logs under furs, armrests ending in skulls, and a back of great tusks fanning out
/// behind a slab, a horned skull at the top. Faces +z, about 2.8 m tall.
pub fn bone_throne() -> MeshData {
    let mut m = MeshData::default();
    let (wood, dark, ivory) = (rgb(LOG), rgb(LOG_DARK), rgb(BONE));
    place(&mut m, MeshData::cuboid(Vec3::new(0.8, 0.28, 0.62), dark), mat::LOGS, Quat::IDENTITY, Vec3::Y * 0.28);
    place(&mut m, lumpy(MeshData::cuboid(Vec3::new(0.66, 0.09, 0.52), rgb(0x8a7a66)), 0.08, 3), mat::CLOTH, Quat::IDENTITY, Vec3::Y * 0.62);
    place(&mut m, lumpy(MeshData::cuboid(Vec3::new(0.5, 0.05, 0.3), rgb(0x4a3a2e)), 0.1, 4), mat::CLOTH, Quat::from_rotation_x(0.6), Vec3::new(0.0, 0.5, 0.62));
    place(&mut m, MeshData::cuboid(Vec3::new(0.72, 0.95, 0.14), wood), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, 1.5, -0.5));
    place(&mut m, lumpy(MeshData::cuboid(Vec3::new(0.62, 0.7, 0.06), rgb(0x5a4a3a)), 0.08, 5), mat::CLOTH, Quat::IDENTITY, Vec3::new(0.0, 1.35, -0.34));
    for s in [-1.0f32, 1.0] {
        limb(&mut m, Vec3::new(s * 0.72, 0.85, -0.45), Vec3::new(s * 0.72, 0.85, 0.5), 0.12, 0.11, 6, wood, mat::LOGS);
        limb(&mut m, Vec3::new(s * 0.72, 0.55, -0.4), Vec3::new(s * 0.72, 0.85, -0.4), 0.1, 0.1, 6, dark, mat::LOGS);
        skull(&mut m, Vec3::new(s * 0.72, 0.93, 0.46), 0.85, 0.0);
    }
    for (k, (x, lean)) in [(-0.55f32, -0.55f32), (-0.25, -0.2), (0.25, 0.2), (0.55, 0.55)].into_iter().enumerate() {
        let base = Vec3::new(x, 0.9, -0.66);
        let tall = if k == 1 || k == 2 { 2.0 } else { 1.6 };
        horn(&mut m, &curve(base, base + Vec3::new(lean * 0.9, tall * 0.6, -0.15), base + Vec3::new(lean * 0.4, tall, 0.25), 6), 0.1, ivory * (0.94 + k as f32 * 0.02));
    }
    skull(&mut m, Vec3::new(0.0, 2.42, -0.52), 1.9, 0.0);
    for s in [-1.0f32, 1.0] {
        let base = Vec3::new(s * 0.2, 2.75, -0.55);
        horn(&mut m, &curve(base, base + Vec3::new(s * 0.45, 0.1, 0.0), base + Vec3::new(s * 0.5, 0.5, 0.2), 5), 0.06, ivory);
    }
    m
}

/// Two A frames joined by a pole along x, two hides stretched on frames of sticks and lashed to it.
pub fn hide_rack(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0x41DE);
    let mut m = MeshData::default();
    let wood = rgb(LOG_DARK);
    for x in [-1.3f32, 1.3] {
        for z in [-0.45f32, 0.45] {
            limb(&mut m, Vec3::new(x, -0.1, z), Vec3::new(x, 2.05, 0.0), 0.04, 0.035, 5, wood, mat::LOGS);
        }
    }
    limb(&mut m, Vec3::new(-1.45, 2.0, 0.0), Vec3::new(1.45, 2.0, 0.0), 0.045, 0.045, 5, wood, mat::LOGS);
    for x in [-0.62f32, 0.62] {
        let tint = [HIDE, HIDE_DARK, 0xb09070][rng.below(3)];
        let (hw, hh) = (0.5f32, 0.75f32);
        let c = Vec3::new(x, 1.12, 0.02);
        for (a, b) in [(Vec3::new(-hw, hh, 0.0), Vec3::new(hw, hh, 0.0)), (Vec3::new(-hw, -hh, 0.0), Vec3::new(hw, -hh, 0.0)), (Vec3::new(-hw, -hh, 0.0), Vec3::new(-hw, hh, 0.0)), (Vec3::new(hw, -hh, 0.0), Vec3::new(hw, hh, 0.0))] {
            limb(&mut m, c + a * 1.08, c + b * 1.08, 0.02, 0.02, 4, wood, mat::WOOD);
        }
        let skin = lumpy(MeshData::frustum(9, 1.0, 1.0, 0.02, rgb(tint)), 0.14, seed + x.to_bits() as u64).scaled(Vec3::new(hw * 0.92, 1.0, hh * 0.92));
        place(&mut m, skin, mat::HIDE, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), c);
        limb(&mut m, c + Vec3::new(0.0, hh * 1.08, 0.0), Vec3::new(x, 2.0, 0.0), 0.008, 0.008, 3, rgb(0x2a2018), mat::PLAIN);
    }
    m
}

/// A log along x with sharpened stakes crossed through it in pairs, points out both ways.
pub fn spike_barricade() -> MeshData {
    let mut m = MeshData::default();
    let (wood, dark) = (rgb(LOG), rgb(LOG_DARK));
    limb(&mut m, Vec3::new(-1.7, 0.55, 0.0), Vec3::new(1.7, 0.55, 0.0), 0.16, 0.16, 6, dark, mat::LOGS);
    for (k, x) in [-1.35f32, -0.45, 0.45, 1.35].into_iter().enumerate() {
        for s in [-1.0f32, 1.0] {
            let d = Vec3::new(0.0, 0.78, s * 0.62).normalize();
            let c = Vec3::new(x + s * 0.08, 0.55, 0.0);
            let (a, b) = (c - d * 0.85, c + d * 0.85);
            let col = if (k % 2 == 0) == (s > 0.0) { wood } else { wood * 0.85 };
            limb(&mut m, a, b, 0.07, 0.07, 5, col, mat::LOGS);
            limb(&mut m, b, b + d * 0.25, 0.07, 0.0, 5, col, mat::LOGS);
            limb(&mut m, a, a - d * 0.12, 0.07, 0.02, 5, col, mat::LOGS);
        }
        place(&mut m, MeshData::cuboid(Vec3::new(0.05, 0.19, 0.19), rgb(0x2a2018)), mat::PLAIN, Quat::IDENTITY, Vec3::new(x, 0.55, 0.0));
    }
    m
}

/// A cage of poles lashed together on a log floor, about 2.2 m, a few bones in the straw.
pub fn cage(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0xCA6E);
    let mut m = MeshData::default();
    let (wood, dark) = (rgb(LOG), rgb(LOG_DARK));
    let h = 2.1f32;
    let r = 0.82f32;
    place(&mut m, MeshData::cuboid(Vec3::new(r + 0.08, 0.1, r + 0.08), dark), mat::LOGS, Quat::IDENTITY, Vec3::Y * 0.1);
    place(&mut m, MeshData::cuboid(Vec3::new(r - 0.05, 0.02, r - 0.05), rgb(0xb0955a)), mat::THATCH, Quat::IDENTITY, Vec3::Y * 0.21);
    for k in 0..4 {
        let a = k as f32 * std::f32::consts::FRAC_PI_2;
        let (u, v) = (Vec3::new(a.cos(), 0.0, a.sin()), Vec3::new(-a.sin(), 0.0, a.cos()));
        for i in 0..=8 {
            let t = i as f32 / 8.0 * 2.0 - 1.0;
            let p = u * r + v * r * t;
            let thick = if i == 0 { 0.07 } else { 0.035 };
            limb(&mut m, p + Vec3::Y * 0.1, p + Vec3::Y * h, thick, thick, 5, if i % 3 == 0 { dark } else { wood }, mat::LOGS);
        }
        for y in [0.25f32, h - 0.05] {
            limb(&mut m, u * r - v * r + Vec3::Y * y, u * r + v * r + Vec3::Y * y, 0.05, 0.05, 5, dark, mat::LOGS);
        }
    }
    for k in 0..5 {
        let z = -r + k as f32 * r * 0.5;
        limb(&mut m, Vec3::new(-r - 0.1, h + 0.04, z), Vec3::new(r + 0.1, h + 0.04, z), 0.045, 0.045, 5, wood, mat::LOGS);
    }
    for _ in 0..3 {
        let a = Vec3::new(rng.range(-0.5, 0.5), 0.25, rng.range(-0.5, 0.5));
        let d = Vec3::new(rng.range(-1.0, 1.0), 0.0, rng.range(-1.0, 1.0)).normalize_or(Vec3::X);
        bone(&mut m, a, a + d * rng.range(0.25, 0.4), 0.025, bone_tint(&mut rng));
    }
    skull(&mut m, Vec3::new(0.3, 0.22, -0.35), 0.9, 2.2);
    m
}

/// A great drum: a log barrel bound with red bands, a pale hide drawn over the top and laced down the sides, on a
/// stand of four legs. Two beaters lean against it.
pub fn war_drum() -> MeshData {
    let mut m = MeshData::default();
    let (wood, dark) = (rgb(LOG), rgb(LOG_DARK));
    for k in 0..4 {
        let a = k as f32 / 4.0 * std::f32::consts::TAU + std::f32::consts::FRAC_PI_4;
        let (lo, hi) = (Vec3::new(a.cos() * 0.75, -0.1, a.sin() * 0.75), Vec3::new(a.cos() * 0.5, 0.75, a.sin() * 0.5));
        limb(&mut m, lo, hi, 0.07, 0.06, 5, dark, mat::LOGS);
    }
    place(&mut m, MeshData::frustum(14, 0.6, 0.66, 0.85, wood), mat::WOOD, Quat::IDENTITY, Vec3::Y * 0.65);
    for y in [0.75f32, 1.35] {
        place(&mut m, MeshData::frustum(14, 0.64, 0.66, 0.07, rgb(WAR_RED)), mat::CLOTH, Quat::IDENTITY, Vec3::Y * y);
    }
    place(&mut m, MeshData::frustum(14, 0.7, 0.7, 0.04, rgb(0xc8b090)), mat::HIDE, Quat::IDENTITY, Vec3::Y * 1.5);
    for k in 0..14 {
        let a = k as f32 / 14.0 * std::f32::consts::TAU;
        let (p, q) = (Vec3::new(a.cos() * 0.69, 1.52, a.sin() * 0.69), Vec3::new((a + 0.22).cos() * 0.63, 0.7, (a + 0.22).sin() * 0.63));
        limb(&mut m, p, q, 0.01, 0.01, 3, rgb(0x3a2a1e), mat::PLAIN);
    }
    // A black hand painted on the skin.
    place(&mut m, MeshData::frustum(8, 0.16, 0.16, 0.005, rgb(PAINT_BLACK)), mat::PLAIN, Quat::IDENTITY, Vec3::Y * 1.54);
    for k in 0..4 {
        let a = 0.6 + k as f32 * 0.42;
        place(&mut m, MeshData::cuboid(Vec3::new(0.025, 0.003, 0.12), rgb(PAINT_BLACK)), mat::PLAIN, Quat::from_rotation_y(a), Vec3::new(a.sin() * 0.22, 1.545, a.cos() * 0.22));
    }
    for s in [-1.0f32, 1.0] {
        let foot = Vec3::new(s * 0.45, 0.0, 0.78);
        let top = Vec3::new(s * 0.42, 1.1, 0.68);
        limb(&mut m, foot, top, 0.03, 0.03, 5, wood, mat::WOOD);
        place(&mut m, ball(0.08, rgb(HIDE_DARK)), mat::HIDE, Quat::IDENTITY, top);
    }
    m
}

/// Gnawed bones in a heap: long bones, a rib cage on its side and a skull or two, about 2 m across.
pub fn bone_pile(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0xB0E);
    let mut m = MeshData::default();
    for _ in 0..12 {
        let a = Vec3::new(rng.range(-0.8, 0.8), rng.range(0.03, 0.12), rng.range(-0.8, 0.8));
        let d = Vec3::new(rng.range(-1.0, 1.0), rng.range(-0.15, 0.3), rng.range(-1.0, 1.0)).normalize_or(Vec3::X);
        bone(&mut m, a, a + d * rng.range(0.25, 0.6), rng.range(0.018, 0.032), bone_tint(&mut rng));
    }
    // The rib cage: a spine with ribs arching over it.
    let c = Vec3::new(rng.range(-0.3, 0.3), 0.05, rng.range(-0.3, 0.3));
    let spine = Vec3::new(1.0, 0.0, 0.3).normalize();
    let side = Vec3::new(-spine.z, 0.0, spine.x);
    limb(&mut m, c - spine * 0.45, c + spine * 0.45, 0.035, 0.03, 5, rgb(BONE) * 0.9, mat::PLASTER);
    for k in 0..6 {
        let p = c + spine * (k as f32 * 0.16 - 0.4);
        for s in [-1.0f32, 1.0] {
            let pts = curve(p, p + side * s * 0.3 + Vec3::Y * 0.35, p + side * s * 0.12 + Vec3::Y * 0.55, 4);
            for w in pts.windows(2) {
                limb(&mut m, w[0], w[1], 0.014, 0.012, 4, rgb(BONE) * 0.95, mat::PLASTER);
            }
        }
    }
    for k in 0..1 + rng.below(2) {
        skull(&mut m, Vec3::new(rng.range(-0.7, 0.7), 0.0, rng.range(-0.7, 0.7)), 1.0, rng.range(0.0, 6.0) + k as f32);
    }
    m
}

/// A war banner: a tall pole and crossbar, a ragged painted cloth hanging from it, bone strings at the ends of the
/// bar and a horned skull on top. About 5.8 m.
pub fn war_banner(color: u32, seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0xBA);
    let mut m = MeshData::default();
    let (wood, cloth, black) = (rgb(LOG_DARK), rgb(color), rgb(PAINT_BLACK));
    limb(&mut m, Vec3::Y * -0.3, Vec3::Y * 5.6, 0.08, 0.065, 6, wood, mat::LOGS);
    limb(&mut m, Vec3::new(-0.8, 5.05, 0.06), Vec3::new(0.8, 5.05, 0.06), 0.045, 0.045, 5, wood, mat::LOGS);
    place(&mut m, MeshData::cuboid(Vec3::new(0.7, 0.75, 0.02), cloth), mat::CLOTH, Quat::IDENTITY, Vec3::new(0.0, 4.3, 0.12));
    for k in 0..4 {
        let x = -0.525 + k as f32 * 0.35;
        let len = rng.range(0.15, 0.5);
        place(&mut m, MeshData::cuboid(Vec3::new(0.16, len / 2.0, 0.02), cloth * 0.95), mat::CLOTH, Quat::from_rotation_z(rng.range(-0.08, 0.08)), Vec3::new(x, 3.55 - len / 2.0, 0.12));
    }
    // The sign: a black circle crossed by three claw slashes.
    place(&mut m, MeshData::frustum(10, 0.38, 0.38, 0.01, black), mat::CLOTH, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), Vec3::new(0.0, 4.35, 0.14));
    for k in 0..3 {
        let x = -0.18 + k as f32 * 0.18;
        place(&mut m, MeshData::cuboid(Vec3::new(0.035, 0.42, 0.01), cloth * 1.15), mat::CLOTH, Quat::from_rotation_z(0.35), Vec3::new(x, 4.35, 0.16));
    }
    for x in [-0.78f32, 0.78] {
        limb(&mut m, Vec3::new(x, 5.0, 0.06), Vec3::new(x, 4.3, 0.06), 0.006, 0.006, 3, rgb(0x2a2018), mat::PLAIN);
        bone(&mut m, Vec3::new(x, 4.28, 0.06), Vec3::new(x, 4.02, 0.08), 0.022, bone_tint(&mut rng));
    }
    skull(&mut m, Vec3::new(0.0, 5.5, 0.0), 1.1, 0.0);
    for s in [-1.0f32, 1.0] {
        let base = Vec3::new(s * 0.1, 5.68, -0.02);
        horn(&mut m, &curve(base, base + Vec3::new(s * 0.25, 0.05, 0.0), base + Vec3::new(s * 0.28, 0.35, 0.1), 4), 0.045, rgb(BONE) * 0.92);
    }
    m
}

/// Two giant tusks rising from mounds of stones either side of a way along z, `span` apart, curving in to cross
/// overhead, bound with leather.
pub fn tusk_arch(span: f32) -> MeshData {
    let mut m = MeshData::default();
    let bone = rgb(0xe0d6bc);
    let h = span * 0.8 + 1.2;
    let r0 = span * 0.05 + 0.08;
    for s in [-1.0f32, 1.0] {
        let foot = Vec3::new(s * span / 2.0, -0.2, 0.0);
        let pts = curve(foot, Vec3::new(s * span * 0.66, h * 0.8, 0.0), Vec3::new(-s * span * 0.06, h, 0.0), 10);
        horn(&mut m, &pts, r0, bone);
        for t in [2usize, 5] {
            let d = (pts[t + 1] - pts[t]).normalize();
            let r = r0 * (1.0 - t as f32 / 10.0) + 0.03;
            place(&mut m, MeshData::frustum(8, r, r, 0.16, rgb(0x3a2a1e)), mat::HIDE, Quat::from_rotation_arc(Vec3::Y, d), pts[t]);
        }
        for k in 0..6 {
            let a = k as f32 / 6.0 * std::f32::consts::TAU;
            let p = foot + Vec3::new(a.cos() * r0 * 1.8, 0.2, a.sin() * r0 * 1.8);
            place(&mut m, lumpy(ball(r0 * 0.7, rgb(0x6a645c)), 0.25, k as u64 + s.to_bits() as u64), mat::ROCK, Quat::IDENTITY, p);
        }
    }
    m
}

/// A great fire: logs stacked in a cone, burning down, inside a ring of stones. About 3 m across.
pub fn bonfire(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0xF1E);
    let mut m = MeshData::default();
    for k in 0..14 {
        let a = k as f32 / 14.0 * std::f32::consts::TAU;
        let rock = lumpy(ball(rng.range(0.2, 0.3), vary(0x6a645c, &mut rng, 0.1)), 0.25, seed + k);
        place(&mut m, rock.scaled(Vec3::new(1.0, 0.7, 1.0)), mat::ROCK, Quat::IDENTITY, Vec3::new(a.cos() * 1.4, 0.08, a.sin() * 1.4));
    }
    let char = rgb(0x2a2018);
    for k in 0..9 {
        let a = k as f32 / 9.0 * std::f32::consts::TAU + rng.range(-0.15, 0.15);
        let foot = Vec3::new(a.cos() * 1.0, 0.0, a.sin() * 1.0);
        let top = Vec3::new(a.cos() * 0.12, 1.7, a.sin() * 0.12);
        limb(&mut m, foot, top, 0.11, 0.08, 5, if k % 3 == 0 { char } else { vary(LOG, &mut rng, 0.1) * 0.6 }, mat::LOGS);
    }
    m.append(&MeshData::frustum(10, 0.95, 0.7, 0.1, rgb(0x9a2e0a)).glowing());
    for (off, size) in [(Vec3::ZERO, 6.5f32), (Vec3::new(0.4, 0.0, 0.2), 4.0), (Vec3::new(-0.35, 0.0, 0.3), 4.5), (Vec3::new(0.1, 0.0, -0.45), 4.2), (Vec3::new(0.0, 0.6, 0.0), 4.0)] {
        flame(&mut m, Vec3::Y * 0.1 + off, size);
    }
    m
}

/// A boar roasting on a spit between two forked posts, a small fire under it, the spit along x.
pub fn roast_spit(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0x5917);
    let mut m = MeshData::default();
    let wood = rgb(LOG_DARK);
    for s in [-1.0f32, 1.0] {
        let x = s * 0.85;
        limb(&mut m, Vec3::new(x, -0.1, 0.0), Vec3::new(x, 0.85, 0.0), 0.04, 0.035, 5, wood, mat::LOGS);
        for z in [-1.0f32, 1.0] {
            limb(&mut m, Vec3::new(x, 0.82, 0.0), Vec3::new(x, 1.02, z * 0.09), 0.025, 0.02, 4, wood, mat::LOGS);
        }
    }
    limb(&mut m, Vec3::new(-1.05, 0.95, 0.0), Vec3::new(1.0, 0.95, 0.0), 0.02, 0.02, 4, rgb(0x5a4a3a), mat::WOOD);
    limb(&mut m, Vec3::new(-1.05, 0.95, 0.0), Vec3::new(-1.05, 0.75, 0.0), 0.02, 0.02, 4, rgb(0x5a4a3a), mat::WOOD);
    let roast = vary(0x7a3e1c, &mut rng, 0.08);
    place(&mut m, lumpy(ball(0.3, roast), 0.12, seed).scaled(Vec3::new(1.6, 0.85, 0.9)), mat::PLAIN, Quat::IDENTITY, Vec3::Y * 0.95);
    place(&mut m, lumpy(ball(0.17, roast * 0.9), 0.12, seed + 1).scaled(Vec3::new(1.3, 0.9, 0.8)), mat::PLAIN, Quat::IDENTITY, Vec3::new(0.58, 0.97, 0.0));
    for (x, z) in [(-0.3f32, -1.0f32), (-0.3, 1.0), (0.3, -1.0), (0.3, 1.0)] {
        limb(&mut m, Vec3::new(x, 0.85, z * 0.15), Vec3::new(x + 0.15 * x.signum(), 0.7, z * 0.2), 0.05, 0.03, 4, roast * 0.85, mat::PLAIN);
    }
    for k in 0..7 {
        let a = k as f32 / 7.0 * std::f32::consts::TAU;
        place(&mut m, lumpy(ball(0.11, rgb(0x6a645c)), 0.25, seed + 9 + k), mat::ROCK, Quat::IDENTITY, Vec3::new(a.cos() * 0.45, 0.05, a.sin() * 0.45));
    }
    m.append(&MeshData::frustum(8, 0.35, 0.3, 0.05, rgb(0x9a2e0a)).glowing());
    for off in [Vec3::ZERO, Vec3::new(0.15, 0.0, 0.1), Vec3::new(-0.15, 0.0, -0.08)] {
        flame(&mut m, off + Vec3::Y * 0.04, 1.6);
    }
    m
}

/// An iron basket of burning coals on three logs lashed together, about 1.9 m.
pub fn fire_basket() -> MeshData {
    let mut m = MeshData::default();
    let (wood, iron) = (rgb(LOG_DARK), rgb(ORC_IRON));
    for k in 0..3 {
        let a = k as f32 / 3.0 * std::f32::consts::TAU;
        limb(&mut m, Vec3::new(a.cos() * 0.5, -0.1, a.sin() * 0.5), Vec3::new(-a.cos() * 0.08, 1.45, -a.sin() * 0.08), 0.05, 0.04, 5, wood, mat::LOGS);
    }
    place(&mut m, MeshData::frustum(8, 0.12, 0.14, 0.08, rgb(0x2a2018)), mat::PLAIN, Quat::IDENTITY, Vec3::Y * 1.3);
    let y0 = 1.4;
    for (y, r) in [(y0, 0.18f32), (y0 + 0.38, 0.32)] {
        place(&mut m, MeshData::frustum(8, r, r, 0.04, iron), mat::METAL, Quat::IDENTITY, Vec3::Y * y);
    }
    for k in 0..8 {
        let a = k as f32 / 8.0 * std::f32::consts::TAU;
        limb(&mut m, Vec3::new(a.cos() * 0.18, y0, a.sin() * 0.18), Vec3::new(a.cos() * 0.33, y0 + 0.46, a.sin() * 0.33), 0.018, 0.018, 3, iron, mat::METAL);
    }
    m.append(&lumpy(ball(0.22, rgb(0xff5a14)), 0.2, 7).scaled(Vec3::new(1.0, 0.45, 1.0)).glowing().translated(Vec3::Y * (y0 + 0.2)));
    for off in [Vec3::ZERO, Vec3::new(0.1, 0.0, 0.06), Vec3::new(-0.1, 0.0, -0.05)] {
        flame(&mut m, Vec3::Y * (y0 + 0.25) + off, 2.0);
    }
    m
}

/// A long fire trench `length` along z: two rows of stones, a bed of embers, charred logs and flames along it.
pub fn fire_pit(length: f32, seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0xF17);
    let mut m = MeshData::default();
    let half = length / 2.0;
    let n = (length / 0.45) as usize;
    for k in 0..=n {
        let z = -half + k as f32 / n as f32 * length;
        for x in [-0.75f32, 0.75] {
            let rock = lumpy(ball(rng.range(0.17, 0.24), vary(0x6a645c, &mut rng, 0.12)), 0.25, seed + k as u64 * 2 + (x > 0.0) as u64);
            place(&mut m, rock.scaled(Vec3::new(1.0, 0.8, 1.0)), mat::ROCK, Quat::IDENTITY, Vec3::new(x, 0.12, z));
        }
    }
    for z in [-half - 0.1, half + 0.1] {
        for x in [-0.4f32, 0.0, 0.4] {
            place(&mut m, lumpy(ball(0.2, rgb(0x6a645c)), 0.25, seed + 99 + (x * 10.0) as u64), mat::ROCK, Quat::IDENTITY, Vec3::new(x, 0.12, z));
        }
    }
    m.append(&MeshData::cuboid(Vec3::new(0.55, 0.03, half - 0.1), rgb(0x8a2808)).glowing().translated(Vec3::Y * 0.04));
    for k in 0..(length * 2.0) as usize {
        let p = Vec3::new(rng.range(-0.4, 0.4), 0.08, rng.range(-half + 0.2, half - 0.2));
        m.append(&lumpy(ball(rng.range(0.07, 0.13), rgb(0xe0601a)), 0.3, seed + 300 + k as u64).scaled(Vec3::new(1.0, 0.5, 1.0)).glowing().translated(p));
    }
    let mut z = -half + 0.6;
    while z < half - 0.4 {
        limb(&mut m, Vec3::new(-0.35, 0.1, z - 0.3), Vec3::new(0.35, 0.12, z + 0.3), 0.08, 0.07, 5, rgb(0x2a2018), mat::LOGS);
        flame(&mut m, Vec3::new(rng.range(-0.2, 0.2), 0.08, z), rng.range(1.5, 2.3));
        z += 1.2;
    }
    m
}

/// Furs heaped on a bed of straw, a rolled fur for a pillow at -z.
pub fn fur_bed(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0xF0B);
    let mut m = MeshData::default();
    place(&mut m, MeshData::cuboid(Vec3::new(0.6, 0.06, 1.05), rgb(0xb0955a)), mat::THATCH, Quat::IDENTITY, Vec3::Y * 0.06);
    let furs = [0x8a7a66u32, 0x5a4a3a, 0xb0a08a, 0x6e5238];
    for k in 0..2 {
        let c = furs[rng.below(furs.len())];
        let fur = lumpy(MeshData::cuboid(Vec3::new(0.5 - k as f32 * 0.05, 0.05, 0.85 - k as f32 * 0.15), vary(c, &mut rng, 0.06)), 0.1, seed + k);
        place(&mut m, fur, mat::CLOTH, Quat::from_rotation_y(rng.range(-0.15, 0.15)), Vec3::new(0.0, 0.15 + k as f32 * 0.08, 0.1 + k as f32 * 0.1));
    }
    limb(&mut m, Vec3::new(-0.42, 0.22, -0.82), Vec3::new(0.42, 0.22, -0.82), 0.13, 0.13, 7, rgb(furs[rng.below(furs.len())]), mat::CLOTH);
    m
}

// --- goblin ------------------------------------------------------------------------------------------------------

const GOB_WOOD: u32 = 0x76603f;
const GOB_DARK: u32 = 0x54452f;
const TIN: u32 = 0x8a5a3a;
const COIN: u32 = 0xd8b040;

/// A cart wheel standing in the XY plane at `at`, turned by `rot`.
fn wheel(m: &mut MeshData, at: Vec3, rot: Quat, r: f32, color: Vec3) {
    let face = rot * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    place(m, MeshData::frustum(10, r, r, 0.08, color), mat::WOOD, face, at - rot * Vec3::Z * 0.04);
    place(m, MeshData::frustum(10, r * 0.82, r * 0.82, 0.1, color * 0.6), mat::PLAIN, face, at - rot * Vec3::Z * 0.05);
    for k in 0..6 {
        let a = k as f32 / 6.0 * std::f32::consts::PI;
        place(m, MeshData::cuboid(Vec3::new(r * 0.82, 0.025, 0.03), color), mat::WOOD, rot * Quat::from_rotation_z(a), at);
    }
    place(m, MeshData::frustum(8, r * 0.18, r * 0.18, 0.14, color * 0.8), mat::WOOD, face, at - rot * Vec3::Z * 0.07);
}

/// A dugout canoe along z, its waterline at y = 0, a paddle lying in it.
pub fn canoe(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0xCA0);
    let mut m = MeshData::default();
    let wood = vary(GOB_DARK, &mut rng, 0.1);
    place(&mut m, ball(1.0, wood).scaled(Vec3::new(0.42, 0.24, 1.7)), mat::WOOD, Quat::IDENTITY, Vec3::Y * 0.08);
    place(&mut m, ball(1.0, wood * 0.45).scaled(Vec3::new(0.34, 0.12, 1.5)), mat::WOOD, Quat::IDENTITY, Vec3::Y * 0.22);
    limb(&mut m, Vec3::new(-0.1, 0.25, -0.9), Vec3::new(0.12, 0.28, 0.5), 0.025, 0.025, 4, rgb(GOB_WOOD), mat::WOOD);
    place(&mut m, MeshData::cuboid(Vec3::new(0.09, 0.015, 0.22), rgb(GOB_WOOD)), mat::WOOD, Quat::from_rotation_y(0.15), Vec3::new(0.16, 0.29, 0.7));
    m
}

/// Two crossed frames and a pole, lines hung with drying fish.
pub fn fish_rack(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0xF15);
    let mut m = MeshData::default();
    let wood = rgb(GOB_DARK);
    for x in [-1.2f32, 1.2] {
        for z in [-1.0f32, 1.0] {
            limb(&mut m, Vec3::new(x, -0.1, z * 0.5), Vec3::new(x, 1.85, -z * 0.15), 0.035, 0.03, 4, wood, mat::WOOD);
        }
    }
    limb(&mut m, Vec3::new(-1.4, 1.75, 0.0), Vec3::new(1.4, 1.75, 0.0), 0.035, 0.035, 4, wood, mat::WOOD);
    for (y, n) in [(1.72f32, 8), (1.25, 6)] {
        if y < 1.5 {
            limb(&mut m, Vec3::new(-1.2, y, 0.0), Vec3::new(1.2, y, 0.0), 0.008, 0.008, 3, rgb(0x9a8458), mat::PLAIN);
        }
        for k in 0..n {
            let x = -1.05 + k as f32 * 2.1 / (n - 1) as f32 + rng.range(-0.05, 0.05);
            let len = rng.range(0.22, 0.34);
            let c = vary([0x9a9a88, 0x8a7a5a, 0xa8a090][rng.below(3)], &mut rng, 0.08);
            let body = ball(1.0, c).scaled(Vec3::new(0.035, len / 2.0, 0.07));
            place(&mut m, body, mat::METAL, Quat::from_rotation_y(rng.range(-0.3, 0.3)), Vec3::new(x, y - 0.06 - len / 2.0, 0.0));
            place(&mut m, MeshData::frustum(3, 0.0, 0.07, 0.08, c * 0.8).scaled(Vec3::new(0.4, 1.0, 1.0)), mat::PLAIN, Quat::IDENTITY, Vec3::new(x, y - 0.1, 0.0));
        }
    }
    m
}

/// A heap of junk: a wheel, pots, a broken shield, boards, sheets of rusty tin and a barrel on its side.
pub fn scrap_heap(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0x5C2A);
    let mut m = MeshData::default();
    place(&mut m, lumpy(ball(1.0, rgb(0x4a4232)), 0.25, seed).scaled(Vec3::new(1.4, 0.45, 1.2)), mat::DIRT, Quat::IDENTITY, Vec3::Y * -0.05);
    wheel(&mut m, Vec3::new(-0.6, 0.6, 0.2), Quat::from_rotation_y(0.7) * Quat::from_rotation_x(-0.5), 0.55, rgb(GOB_WOOD));
    for _ in 0..5 {
        let at = Vec3::new(rng.range(-1.1, 1.1), rng.range(0.2, 0.5), rng.range(-0.9, 0.9));
        let rot = Quat::from_rotation_y(rng.range(0.0, 6.0)) * Quat::from_rotation_x(rng.range(-0.6, 0.6));
        place(&mut m, MeshData::cuboid(Vec3::new(rng.range(0.4, 0.8), 0.03, 0.09), vary(GOB_WOOD, &mut rng, 0.2)), mat::WOOD, rot, at);
    }
    for _ in 0..4 {
        let at = Vec3::new(rng.range(-1.0, 1.0), rng.range(0.25, 0.55), rng.range(-0.8, 0.8));
        let rot = Quat::from_rotation_y(rng.range(0.0, 6.0)) * Quat::from_rotation_z(rng.range(-0.7, 0.7));
        place(&mut m, MeshData::cuboid(Vec3::new(rng.range(0.25, 0.45), 0.012, rng.range(0.2, 0.35)), rgb(TIN)), mat::RUST, rot, at);
    }
    for _ in 0..3 {
        let at = Vec3::new(rng.range(-0.9, 0.9), rng.range(0.35, 0.6), rng.range(-0.7, 0.7));
        place(&mut m, MeshData::frustum(8, 0.14, 0.2, 0.22, rgb([0x8a5a3a, 0x6a6e76, 0x9a6a4a][rng.below(3)])), mat::RUST, Quat::from_rotation_x(rng.range(-1.5, 1.5)), at);
    }
    let shield = MeshData::frustum(10, 0.38, 0.38, 0.05, rgb(0x6a4a2a));
    place(&mut m, shield, mat::WOOD, Quat::from_rotation_x(1.1) * Quat::from_rotation_z(0.3), Vec3::new(0.7, 0.55, -0.3));
    place(&mut m, MeshData::frustum(10, 0.3, 0.34, 0.75, rgb(0x6e4a2c)), mat::WOOD, Quat::from_rotation_z(std::f32::consts::FRAC_PI_2) * Quat::from_rotation_x(0.2), Vec3::new(0.9, 0.3, 0.6));
    m
}

/// A round iron pot on three stones over a small fire, full of something green and glowing, bubbles rising.
pub fn cauldron() -> MeshData {
    let mut m = MeshData::default();
    let iron = rgb(0x2e2e32);
    for k in 0..3 {
        let a = k as f32 / 3.0 * std::f32::consts::TAU;
        place(&mut m, lumpy(ball(0.16, rgb(0x6a645c)), 0.25, k as u64), mat::ROCK, Quat::IDENTITY, Vec3::new(a.cos() * 0.45, 0.1, a.sin() * 0.45));
    }
    for k in 0..4 {
        let a = k as f32 / 4.0 * std::f32::consts::TAU + 0.3;
        limb(&mut m, Vec3::new(a.cos() * 0.4, 0.03, a.sin() * 0.4), Vec3::new(-a.cos() * 0.1, 0.12, -a.sin() * 0.1), 0.05, 0.04, 5, rgb(0x2a2018), mat::WOOD);
    }
    for off in [Vec3::ZERO, Vec3::new(0.15, 0.0, 0.1), Vec3::new(-0.12, 0.0, -0.1)] {
        flame(&mut m, Vec3::Y * 0.05 + off, 1.4);
    }
    place(&mut m, ball(1.0, iron).scaled(Vec3::new(0.62, 0.48, 0.62)), mat::METAL, Quat::IDENTITY, Vec3::Y * 0.72);
    place(&mut m, MeshData::frustum(14, 0.55, 0.58, 0.1, iron), mat::METAL, Quat::IDENTITY, Vec3::Y * 1.02);
    for s in [-1.0f32, 1.0] {
        place(&mut m, MeshData::cuboid(Vec3::new(0.04, 0.1, 0.02), iron), mat::METAL, Quat::IDENTITY, Vec3::new(s * 0.6, 1.02, 0.0));
    }
    m.append(&MeshData::frustum(14, 0.52, 0.52, 0.02, rgb(0x6aff4a)).glowing().translated(Vec3::Y * 1.07));
    for (x, z, r) in [(0.1f32, 0.15f32, 0.07f32), (-0.2, -0.05, 0.05), (0.25, -0.2, 0.04), (-0.05, -0.25, 0.06)] {
        m.append(&ball(r, rgb(0xb0ff8a)).glowing().translated(Vec3::new(x, 1.12, z)));
    }
    m
}

/// Glowing mushrooms in a patch about 1.5 m across, caps of `color`.
pub fn glow_shrooms(color: u32, seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0x5A0);
    let mut m = MeshData::default();
    for k in 0..12 {
        let big = k < 3;
        let p = Vec3::new(rng.range(-0.7, 0.7), 0.0, rng.range(-0.7, 0.7)) * if big { 0.5 } else { 1.0 };
        let h = if big { rng.range(0.35, 0.6) } else { rng.range(0.08, 0.22) };
        let r = if big { rng.range(0.18, 0.3) } else { rng.range(0.05, 0.1) };
        let lean = Vec3::new(rng.range(-0.1, 0.1), 0.0, rng.range(-0.1, 0.1)) * h;
        limb(&mut m, p, p + Vec3::Y * h + lean, r * 0.25, r * 0.2, 5, rgb(0xd8d0b8), mat::PLAIN);
        let cap = ball(r, rgb(color) * rng.range(0.8, 1.1)).scaled(Vec3::new(1.0, 0.45, 1.0)).glowing();
        m.append(&cap.translated(p + Vec3::Y * h + lean));
    }
    m
}

/// A crooked tin lantern with holes punched in it and a light of `color` inside, its top (the hook) at 0.5 m.
pub fn goblin_lantern(color: u32) -> MeshData {
    let mut m = MeshData::default();
    let tin = rgb(TIN);
    place(&mut m, MeshData::frustum(6, 0.12, 0.12, 0.03, tin), mat::RUST, Quat::IDENTITY, Vec3::Y * 0.05);
    for k in 0..4 {
        let a = k as f32 / 4.0 * std::f32::consts::TAU;
        place(&mut m, MeshData::cuboid(Vec3::new(0.035, 0.13, 0.012), tin), mat::RUST, Quat::from_rotation_y(a), Vec3::new(a.sin() * 0.11, 0.21, a.cos() * 0.11));
    }
    m.append(&MeshData::frustum(6, 0.085, 0.075, 0.24, rgb(color)).glowing().translated(Vec3::Y * 0.08));
    place(&mut m, MeshData::frustum(6, 0.14, 0.03, 0.12, tin), mat::RUST, Quat::from_rotation_z(0.12), Vec3::Y * 0.34);
    limb(&mut m, Vec3::Y * 0.44, Vec3::new(0.02, 0.5, 0.0), 0.012, 0.012, 3, rgb(0x2e2e32), mat::METAL);
    m
}

/// A pole stacked with junk: a pot, a skull, a dented helmet, a wheel, rags, a bird skull on top. About 3.4 m.
pub fn junk_totem(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0x707B);
    let mut m = MeshData::default();
    limb(&mut m, Vec3::Y * -0.3, Vec3::new(0.05, 3.2, 0.02), 0.08, 0.06, 5, rgb(GOB_DARK), mat::WOOD);
    place(&mut m, MeshData::frustum(8, 0.16, 0.24, 0.28, rgb(0x9a6a4a)), mat::RUST, Quat::from_rotation_x(std::f32::consts::PI), Vec3::Y * 1.25);
    skull(&mut m, Vec3::new(0.02, 1.6, 0.0), 1.1, rng.range(-0.3, 0.3));
    place(&mut m, ball(0.17, rgb(0x6a6e76)).scaled(Vec3::new(1.0, 0.7, 1.1)), mat::RUST, Quat::IDENTITY, Vec3::new(0.02, 1.88, 0.0));
    for s in [-1.0f32, 1.0] {
        limb(&mut m, Vec3::new(s * 0.14, 1.9, 0.0), Vec3::new(s * 0.32, 2.15, 0.05), 0.03, 0.0, 4, rgb(0xd6cbb0), mat::PLASTER);
    }
    wheel(&mut m, Vec3::new(0.04, 2.4, 0.08), Quat::from_rotation_y(rng.range(-0.4, 0.4)), 0.38, rgb(GOB_WOOD));
    for k in 0..4 {
        let a = k as f32 * 1.6;
        let len = rng.range(0.4, 0.8);
        place(&mut m, MeshData::cuboid(Vec3::new(0.05, len / 2.0, 0.01), rgb([0x6a7a3a, 0x8a6a2a, 0x6a3a5a][k % 3])), mat::CLOTH, Quat::from_rotation_y(a), Vec3::new(a.sin() * 0.1, 2.85 - len / 2.0, a.cos() * 0.1));
    }
    skull(&mut m, Vec3::new(0.05, 3.15, 0.02), 0.6, 0.0);
    limb(&mut m, Vec3::new(0.05, 3.25, 0.1), Vec3::new(0.05, 3.2, 0.32), 0.025, 0.0, 4, rgb(0xd6cbb0), mat::PLASTER);
    m
}

/// A sprung iron trap: a ring base, two jaws of jagged teeth raised open, a chain to a stake.
pub fn bear_trap() -> MeshData {
    let mut m = MeshData::default();
    let iron = rgb(0x4a4a4e);
    place(&mut m, MeshData::frustum(10, 0.22, 0.22, 0.03, iron), mat::RUST, Quat::IDENTITY, Vec3::ZERO);
    place(&mut m, MeshData::frustum(8, 0.07, 0.07, 0.04, rgb(TIN)), mat::RUST, Quat::IDENTITY, Vec3::Y * 0.02);
    for s in [-1.0f32, 1.0] {
        let tilt = Quat::from_rotation_x(s * 0.5);
        for k in 0..7 {
            let a = k as f32 / 6.0 * std::f32::consts::PI;
            let p = Vec3::new(a.cos() * 0.25, 0.0, s * a.sin() * 0.25);
            let p = tilt * p + Vec3::Y * 0.04;
            place(&mut m, MeshData::cuboid(Vec3::new(0.04, 0.018, 0.018), iron), mat::METAL, Quat::from_rotation_y(-s * a), p);
            place(&mut m, MeshData::frustum(4, 0.022, 0.0, 0.07, iron * 1.2), mat::METAL, Quat::IDENTITY, p + Vec3::Y * 0.015);
        }
    }
    for k in 0..6 {
        place(&mut m, MeshData::frustum(6, 0.025, 0.025, 0.012, iron), mat::METAL, Quat::from_rotation_z(std::f32::consts::FRAC_PI_2 * (k % 2) as f32), Vec3::new(0.25 + k as f32 * 0.06, 0.01, 0.05));
    }
    limb(&mut m, Vec3::new(0.62, -0.1, 0.05), Vec3::new(0.62, 0.12, 0.05), 0.025, 0.02, 4, rgb(GOB_DARK), mat::WOOD);
    m
}

/// A leaning post with an arm out over +z, an iron cage hanging from it on a chain, bones inside.
pub fn gibbet() -> MeshData {
    let mut m = MeshData::default();
    let wood = rgb(GOB_DARK);
    let iron = rgb(0x3a3a3e);
    let top = Vec3::new(0.0, 3.7, 0.3);
    limb(&mut m, Vec3::Y * -0.4, top, 0.12, 0.1, 5, wood, mat::WOOD);
    let tip = top + Vec3::new(0.0, 0.05, 1.7);
    limb(&mut m, top - Vec3::Z * 0.1, tip, 0.08, 0.07, 5, wood, mat::WOOD);
    limb(&mut m, top - Vec3::new(0.0, 0.9, 0.05), top + Vec3::new(0.0, 0.0, 0.8), 0.05, 0.05, 4, wood, mat::WOOD);
    limb(&mut m, tip, tip - Vec3::Y * 0.6, 0.015, 0.015, 3, iron, mat::METAL);
    let cage_top = tip - Vec3::Y * 0.6;
    let (r, h) = (0.38f32, 1.25f32);
    for k in 0..10 {
        let a = k as f32 / 10.0 * std::f32::consts::TAU;
        let p = Vec3::new(a.cos() * r, 0.0, a.sin() * r);
        limb(&mut m, cage_top + p * 0.4 - Vec3::Y * 0.15, cage_top + p - Vec3::Y * 0.35, 0.015, 0.015, 3, iron, mat::RUST);
        limb(&mut m, cage_top + p - Vec3::Y * 0.35, cage_top + p - Vec3::Y * h, 0.015, 0.015, 3, iron, mat::RUST);
    }
    for y in [0.35f32, h] {
        place(&mut m, MeshData::frustum(10, r + 0.02, r + 0.02, 0.04, iron), mat::RUST, Quat::IDENTITY, cage_top - Vec3::Y * y);
    }
    skull(&mut m, cage_top - Vec3::Y * (h - 0.03), 1.0, 0.8);
    bone(&mut m, cage_top + Vec3::new(-0.2, -h + 0.06, 0.1), cage_top + Vec3::new(0.2, -h + 0.1, -0.1), 0.025, rgb(0xd6cbb0));
    m
}

/// A clump of reeds and cattails, about 2 m high.
pub fn reeds(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0x2EED);
    let mut m = MeshData::default();
    for k in 0..26 {
        let p = Vec3::new(rng.range(-0.9, 0.9), -0.2, rng.range(-0.9, 0.9));
        let h = rng.range(1.2, 2.3);
        let top = p + Vec3::new(rng.range(-0.25, 0.25), h, rng.range(-0.25, 0.25));
        let c = vary([0x6a7a3a, 0x8a8a4a, 0x5a6a2e][k % 3], &mut rng, 0.1);
        limb(&mut m, p, top, 0.016, 0.006, 3, c, mat::PLAIN);
        if k % 5 == 0 {
            let d = (top - p).normalize();
            limb(&mut m, top - d * 0.35, top - d * 0.1, 0.035, 0.035, 5, rgb(0x5a3a22), mat::CLOTH);
        }
    }
    m
}

/// Stolen goods heaped up: a mound of coins, a chest spilling more, goblets, a plate and a few gems.
pub fn loot_pile(seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0x6011);
    let mut m = MeshData::default();
    let gold = rgb(COIN);
    place(&mut m, lumpy(ball(1.0, gold), 0.2, seed).scaled(Vec3::new(0.7, 0.3, 0.55)), mat::METAL, Quat::IDENTITY, Vec3::Y * 0.02);
    for _ in 0..14 {
        let p = Vec3::new(rng.range(-0.9, 0.9), 0.01, rng.range(-0.7, 0.7));
        place(&mut m, MeshData::frustum(8, 0.04, 0.04, 0.01, gold * rng.range(0.85, 1.1)), mat::METAL, Quat::from_rotation_x(rng.range(-0.3, 0.3)), p);
    }
    let wood = rgb(0x6a4a2a);
    place(&mut m, MeshData::cuboid(Vec3::new(0.35, 0.2, 0.25), wood), mat::WOOD, Quat::from_rotation_y(0.4), Vec3::new(0.35, 0.2, -0.3));
    place(&mut m, MeshData::cuboid(Vec3::new(0.36, 0.03, 0.26), wood * 0.9), mat::WOOD, Quat::from_rotation_y(0.4) * Quat::from_rotation_x(-1.1), Vec3::new(0.45, 0.55, -0.5));
    for s in [-0.2f32, 0.2] {
        place(&mut m, MeshData::cuboid(Vec3::new(0.02, 0.21, 0.26), rgb(0x3a3a3e)), mat::METAL, Quat::from_rotation_y(0.4), Vec3::new(0.35, 0.2, -0.3) + Quat::from_rotation_y(0.4) * Vec3::new(s, 0.0, 0.0));
    }
    for (x, z) in [(-0.5f32, 0.3f32), (0.1, 0.45)] {
        place(&mut m, MeshData::frustum(8, 0.05, 0.03, 0.1, gold), mat::METAL, Quat::IDENTITY, Vec3::new(x, 0.0, z));
        place(&mut m, MeshData::frustum(8, 0.03, 0.08, 0.1, gold), mat::METAL, Quat::IDENTITY, Vec3::new(x, 0.1, z));
    }
    place(&mut m, MeshData::frustum(12, 0.22, 0.22, 0.02, rgb(0xb0b4bc)), mat::METAL, Quat::from_rotation_x(0.9), Vec3::new(-0.3, 0.25, -0.25));
    for c in [0xd03030u32, 0x3080e0, 0x40c060] {
        place(&mut m, MeshData::icosphere(0.045, rgb(c)), mat::GLASS, Quat::IDENTITY, Vec3::new(rng.range(-0.4, 0.4), 0.28, rng.range(-0.2, 0.2)));
    }
    m
}

/// The boss's seat: a barrel cut down for a seat on a crate, a cart wheel for a back, shields for arms, a rag
/// cushion, a skull and a pot for a crown on top. Faces +z.
pub fn junk_throne() -> MeshData {
    let mut m = MeshData::default();
    let wood = rgb(GOB_WOOD);
    place(&mut m, MeshData::cuboid(Vec3::new(0.6, 0.22, 0.5), rgb(GOB_DARK)), mat::WOOD, Quat::IDENTITY, Vec3::Y * 0.22);
    place(&mut m, MeshData::frustum(12, 0.42, 0.46, 0.38, rgb(0x6e4a2c)), mat::WOOD, Quat::IDENTITY, Vec3::Y * 0.44);
    place(&mut m, MeshData::frustum(12, 0.47, 0.47, 0.05, rgb(0x3a3a3e)), mat::METAL, Quat::IDENTITY, Vec3::Y * 0.6);
    place(&mut m, lumpy(MeshData::cuboid(Vec3::new(0.38, 0.06, 0.34), rgb(0x6a3a5a)), 0.12, 2), mat::CLOTH, Quat::IDENTITY, Vec3::Y * 0.86);
    wheel(&mut m, Vec3::new(0.0, 1.45, -0.45), Quat::from_rotation_x(-0.12), 0.75, wood);
    for s in [-1.0f32, 1.0] {
        place(&mut m, MeshData::frustum(10, 0.32, 0.32, 0.05, rgb([0x6a4a2a, 0x7a3a2a][(s > 0.0) as usize])), mat::WOOD, Quat::from_rotation_z(s * std::f32::consts::FRAC_PI_2), Vec3::new(s * 0.62, 0.75, 0.0));
        place(&mut m, ball(0.07, rgb(0x6a6e76)), mat::METAL, Quat::IDENTITY, Vec3::new(s * 0.68, 0.75, 0.0));
    }
    skull(&mut m, Vec3::new(0.0, 2.15, -0.42), 1.3, 0.0);
    place(&mut m, MeshData::frustum(8, 0.12, 0.17, 0.18, rgb(TIN)), mat::RUST, Quat::from_rotation_z(0.25), Vec3::new(0.02, 2.48, -0.42));
    m
}

// --- lights ---------------------------------------------------------------------------------------------------

/// A street lamp: stone foot, iron post and arm, and a glass lantern. The light itself is placed separately.
pub fn lamp_post() -> MeshData {
    let mut m = MeshData::default();
    place(&mut m, boxed(Vec3::new(0.22, 0.2, 0.22), 0x8e8a82), mat::STONE_WALL, Quat::IDENTITY, Vec3::Y * 0.2);
    place(&mut m, boxed(Vec3::new(0.06, 1.4, 0.06), 0x2e2e32), mat::METAL, Quat::IDENTITY, Vec3::Y * 1.8);
    place(&mut m, boxed(Vec3::new(0.35, 0.04, 0.04), 0x2e2e32), mat::METAL, Quat::IDENTITY, Vec3::new(0.3, 3.1, 0.0));
    m.append(&lantern().translated(Vec3::new(0.6, 2.62, 0.0)));
    m
}

/// A hanging lantern: iron cap and frame, glass sides, a glowing core. About 0.45 m tall, top at y = 0.45.
pub fn lantern() -> MeshData {
    let mut m = MeshData::default();
    let iron = 0x2e2e32;
    place(&mut m, MeshData::frustum(4, 0.2, 0.05, 0.12, rgb(iron)), mat::METAL, Quat::from_rotation_y(std::f32::consts::FRAC_PI_4), Vec3::Y * 0.33);
    place(&mut m, boxed(Vec3::new(0.15, 0.02, 0.15), iron), mat::METAL, Quat::IDENTITY, Vec3::Y * 0.02);
    for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        place(&mut m, boxed(Vec3::new(0.015, 0.15, 0.015), iron), mat::METAL, Quat::IDENTITY, Vec3::new(x * 0.13, 0.18, z * 0.13));
    }
    place(&mut m, boxed(Vec3::new(0.12, 0.14, 0.12), 0xd8c89a), mat::GLASS, Quat::IDENTITY, Vec3::Y * 0.18);
    m.append(&boxed(Vec3::new(0.05, 0.08, 0.05), 0xffd27a).glowing().translated(Vec3::Y * 0.16));
    m
}

/// A wall torch: iron bracket against the wall (at -z), wooden shaft, pitch-soaked wrap and a flame.
pub fn torch() -> MeshData {
    let mut m = MeshData::default();
    let iron = 0x2e2e32;
    place(&mut m, boxed(Vec3::new(0.06, 0.1, 0.02), iron), mat::METAL, Quat::IDENTITY, Vec3::new(0.0, 0.0, -0.18));
    place(&mut m, boxed(Vec3::new(0.02, 0.02, 0.1), iron), mat::METAL, Quat::IDENTITY, Vec3::new(0.0, 0.0, -0.08));
    let tilt = Quat::from_rotation_x(0.35);
    place(&mut m, MeshData::frustum(6, 0.025, 0.035, 0.45, rgb(0x6a4a2c)), mat::WOOD, tilt, Vec3::new(0.0, -0.22, -0.02));
    place(&mut m, MeshData::frustum(6, 0.05, 0.045, 0.1, rgb(0x2a2018)), mat::CLOTH, tilt, tilt * Vec3::new(0.0, 0.42, 0.0) + Vec3::new(0.0, -0.22, -0.02));
    flame(&mut m, tilt * Vec3::new(0.0, 0.52, 0.0) + Vec3::new(0.0, -0.22, -0.02), 1.0);
    m
}

/// A flickering-looking flame: nested glowing cones.
pub fn flame(m: &mut MeshData, at: Vec3, size: f32) {
    for (r, h, c, turn) in [(0.07, 0.26, 0xff6a1a, 0.0), (0.05, 0.2, 0xffa53a, 0.4), (0.03, 0.13, 0xfff0a0, 0.9)] {
        let cone = MeshData::frustum(5, r * size, 0.0, h * size, rgb(c)).glowing();
        m.append_transformed(&cone, Quat::from_rotation_y(turn), 1.0, at, Vec3::ONE);
    }
}

/// Where a torch's flame is, for placing its light.
pub const TORCH_FLAME: Vec3 = Vec3::new(0.0, 0.32, 0.17);

// --- furniture -------------------------------------------------------------------------------------------------

/// A plank table with legs and rails. `half` is half the top's size.
pub fn table(half_x: f32, half_z: f32, seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0x7AB);
    let wood = vary(0x8a6440, &mut rng, 0.08);
    let mut m = MeshData::default();
    let top_y = 0.76;
    let planks = 3;
    for p in 0..planks {
        let w = half_z * 2.0 / planks as f32;
        let z = -half_z + w * (p as f32 + 0.5);
        place(&mut m, MeshData::cuboid(Vec3::new(half_x, 0.025, w / 2.0 - 0.006), wood * (0.95 + 0.1 * rng.f32())), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, top_y, z));
    }
    for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        place(&mut m, MeshData::cuboid(Vec3::new(0.04, top_y / 2.0, 0.04), wood * 0.85), mat::WOOD, Quat::IDENTITY, Vec3::new(x * (half_x - 0.08), top_y / 2.0, z * (half_z - 0.08)));
    }
    for z in [-1.0, 1.0] {
        place(&mut m, MeshData::cuboid(Vec3::new(half_x - 0.1, 0.05, 0.02), wood * 0.8), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, top_y - 0.08, z * (half_z - 0.08)));
    }
    m
}

/// A wooden bed along z with the head at -z: frame, headboard, mattress, pillow and a blanket.
pub fn bed(blanket: u32, seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0xBED);
    let wood = vary(0x6e4a2c, &mut rng, 0.08);
    let (hx, hz) = (0.5, 1.05);
    let mut m = MeshData::default();
    for (x, z, h) in [(-hx, -hz, 0.95), (hx, -hz, 0.95), (-hx, hz, 0.55), (hx, hz, 0.55)] {
        place(&mut m, MeshData::cuboid(Vec3::new(0.05, h / 2.0, 0.05), wood), mat::WOOD, Quat::IDENTITY, Vec3::new(x, h / 2.0, z));
    }
    place(&mut m, MeshData::cuboid(Vec3::new(hx, 0.18, 0.03), wood), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, 0.68, -hz));
    place(&mut m, MeshData::cuboid(Vec3::new(hx, 0.1, 0.03), wood), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, 0.4, hz));
    for x in [-hx, hx] {
        place(&mut m, MeshData::cuboid(Vec3::new(0.03, 0.08, hz), wood), mat::WOOD, Quat::IDENTITY, Vec3::new(x, 0.32, 0.0));
    }
    place(&mut m, MeshData::cuboid(Vec3::new(hx - 0.04, 0.09, hz - 0.04), rgb(0xd8ccb0)), mat::CLOTH, Quat::IDENTITY, Vec3::Y * 0.47);
    place(&mut m, MeshData::cuboid(Vec3::new(0.3, 0.06, 0.16), rgb(0xf0ebe0)), mat::CLOTH, Quat::from_rotation_x(-0.15), Vec3::new(0.0, 0.62, -hz + 0.25));
    // Blanket over the lower two thirds, hanging over the sides, with a folded band at the top.
    let b = rgb(blanket);
    place(&mut m, MeshData::cuboid(Vec3::new(hx + 0.02, 0.025, hz * 0.62), b), mat::CLOTH, Quat::IDENTITY, Vec3::new(0.0, 0.575, hz * 0.36));
    for x in [-1.0f32, 1.0] {
        place(&mut m, MeshData::cuboid(Vec3::new(0.015, 0.16, hz * 0.62), b * 0.9), mat::CLOTH, Quat::IDENTITY, Vec3::new(x * (hx + 0.04), 0.44, hz * 0.36));
    }
    place(&mut m, MeshData::cuboid(Vec3::new(hx + 0.025, 0.03, 0.09), rgb(0xf0ebe0)), mat::CLOTH, Quat::IDENTITY, Vec3::new(0.0, 0.6, -hz * 0.22));
    m
}

pub use worldgen::blueprint::CarpetPrint as Print;
#[cfg(test)]
use worldgen::blueprint::CARPET_COLORS;

/// A carpet lying on y = 0, `half_x` by `half_z`, in three colors (field, border, accent) with a print and fringes.
pub fn carpet(half_x: f32, half_z: f32, colors: [u32; 3], print: Print) -> MeshData {
    let [field, border, accent] = colors.map(rgb);
    let mut m = MeshData::default();
    let mut layer = 0.0;
    let mut quad = |m: &mut MeshData, x0: f32, z0: f32, x1: f32, z1: f32, c: Vec3| {
        layer += 0.0015;
        let y = 0.012 + layer;
        m.quad(Vec3::new(x0, y, z1), Vec3::new(x1, y, z1), Vec3::new(x1, y, z0), Vec3::new(x0, y, z0), c);
    };
    // Base with a little thickness.
    m.append(&MeshData::cuboid(Vec3::new(half_x, 0.006, half_z), field * 0.8).translated(Vec3::Y * 0.006));
    quad(&mut m, -half_x, -half_z, half_x, half_z, border);
    let b = half_x.min(half_z) * 0.16;
    quad(&mut m, -half_x + b, -half_z + b, half_x - b, half_z - b, accent);
    let b2 = b + 0.04;
    let (fx, fz) = (half_x - b2, half_z - b2);
    quad(&mut m, -fx, -fz, fx, fz, field);
    let diamond = |m: &mut MeshData, cx: f32, cz: f32, rx: f32, rz: f32, c: Vec3, y: f32| {
        let p = |x: f32, z: f32| Vec3::new(cx + x, y, cz + z);
        m.quad(p(-rx, 0.0), p(0.0, rz), p(rx, 0.0), p(0.0, -rz), c);
    };
    match print {
        Print::Plain => {}
        Print::Stripes => {
            let n = 7;
            for k in 0..n {
                if k % 2 == 1 {
                    let z0 = -fz + 2.0 * fz * k as f32 / n as f32;
                    quad(&mut m, -fx, z0, fx, z0 + 2.0 * fz / n as f32, if k % 4 == 1 { border } else { accent });
                }
            }
        }
        Print::Diamonds => {
            let n = ((fz * 2.0) / (fx * 0.9)).round().max(1.0) as i32;
            for k in 0..n {
                let cz = -fz + (k as f32 + 0.5) * 2.0 * fz / n as f32;
                diamond(&mut m, 0.0, cz, fx * 0.75, fz / n as f32 * 0.85, border, 0.03);
                diamond(&mut m, 0.0, cz, fx * 0.35, fz / n as f32 * 0.42, accent, 0.032);
            }
        }
        Print::Medallion => {
            for (k, c) in [(1.0, accent), (0.7, border), (0.42, field), (0.2, accent)].into_iter().enumerate() {
                diamond(&mut m, 0.0, 0.0, fx * 0.85 * c.0, fz * 0.6 * c.0, c.1, 0.03 + k as f32 * 0.002);
            }
            for (cx, cz) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                diamond(&mut m, cx * fx * 0.75, cz * fz * 0.82, fx * 0.14, fx * 0.14, border, 0.03);
            }
        }
        Print::Checker => {
            let s = fx * 2.0 / 5.0;
            let rows = (fz * 2.0 / s).floor() as i32;
            for r in 0..rows {
                for c in 0..5 {
                    if (r + c) % 2 == 0 {
                        let (x0, z0) = (-fx + c as f32 * s, -fz + r as f32 * s);
                        quad(&mut m, x0, z0, x0 + s, z0 + s, accent);
                    }
                }
            }
        }
    }
    // Fringes along the short ends.
    let along_x = half_x > half_z;
    let (len, across) = if along_x { (half_x, half_z) } else { (half_z, half_x) };
    let count = (across * 2.0 / 0.05) as i32;
    for side in [-1.0f32, 1.0] {
        for k in 0..count {
            let t = -across + (k as f32 + 0.5) * across * 2.0 / count as f32;
            let p = if along_x { Vec3::new(side * (len + 0.05), 0.004, t) } else { Vec3::new(t, 0.004, side * (len + 0.05)) };
            let half = if along_x { Vec3::new(0.05, 0.003, 0.007) } else { Vec3::new(0.007, 0.003, 0.05) };
            m.append(&MeshData::cuboid(half, rgb(0xe8dcc0)).translated(p));
        }
    }
    m.with_material(mat::CLOTH)
}

// --- building parts -------------------------------------------------------------------------------------------

/// A window centered on the origin facing +z: frame, cross mullions, four glass panes and a sill.
pub fn window(width: f32, height: f32, frame: u32) -> MeshData {
    let mut m = MeshData::default();
    let (hw, hh) = (width / 2.0, height / 2.0);
    let t = 0.05;
    let wood = rgb(frame);
    for y in [-hh, hh] {
        place(&mut m, MeshData::cuboid(Vec3::new(hw + t, t, 0.06), wood), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, y, 0.0));
    }
    for x in [-hw, hw] {
        place(&mut m, MeshData::cuboid(Vec3::new(t, hh, 0.06), wood), mat::WOOD, Quat::IDENTITY, Vec3::new(x, 0.0, 0.0));
    }
    place(&mut m, MeshData::cuboid(Vec3::new(0.025, hh, 0.04), wood), mat::WOOD, Quat::IDENTITY, Vec3::ZERO);
    place(&mut m, MeshData::cuboid(Vec3::new(hw, 0.025, 0.04), wood), mat::WOOD, Quat::IDENTITY, Vec3::ZERO);
    place(&mut m, MeshData::cuboid(Vec3::new(hw, hh, 0.01), rgb(0x8fb4c8)), mat::GLASS, Quat::IDENTITY, Vec3::ZERO);
    place(&mut m, MeshData::cuboid(Vec3::new(hw + 0.1, 0.035, 0.12), rgb(0x9a9184)), mat::STONE_WALL, Quat::IDENTITY, Vec3::new(0.0, -hh - 0.07, 0.06));
    m
}

/// A dry stone field wall along x: a body of fitted stones with a row of capstones.
pub fn stone_wall(length: f32, seed: u64) -> MeshData {
    let mut rng = Rng::new(seed ^ 0x5A11);
    let mut m = MeshData::default();
    place(&mut m, boxed(Vec3::new(length / 2.0, 0.42, 0.28), 0x9a9488), mat::STONE_WALL, Quat::IDENTITY, Vec3::Y * 0.42);
    let mut x = -length / 2.0;
    while x < length / 2.0 {
        let w = rng.range(0.3, 0.55).min(length / 2.0 - x);
        let cap = lumpy(MeshData::cuboid(Vec3::new(w / 2.0, 0.08, 0.3), vary(0x8e887c, &mut rng, 0.1)), 0.1, seed + (x * 100.0) as u64);
        place(&mut m, cap, mat::ROCK + mat::MOSS, Quat::from_rotation_y(rng.range(-0.1, 0.1)), Vec3::new(x + w / 2.0, 0.9, 0.0));
        x += w + 0.02;
    }
    m
}

/// A free standing piece of brick wall, to show the material.
pub fn brick_wall(length: f32, height: f32) -> MeshData {
    let mut m = MeshData::default();
    place(&mut m, boxed(Vec3::new(length / 2.0, height / 2.0, 0.15), 0xa0523c), mat::BRICKS, Quat::IDENTITY, Vec3::Y * height / 2.0);
    place(&mut m, boxed(Vec3::new(length / 2.0 + 0.04, 0.05, 0.19), 0x9a9184), mat::STONE_WALL, Quat::IDENTITY, Vec3::Y * (height + 0.05));
    m
}

/// A flat square of ground in a material, for the gallery.
pub fn ground_patch(half: f32, color: u32, material: f32) -> MeshData {
    let mut m = MeshData::default();
    let p = |x: f32, z: f32| Vec3::new(x, 0.02, z);
    m.quad(p(-half, half), p(half, half), p(half, -half), p(-half, -half), rgb(color));
    m.with_material(material)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn props_are_built_and_closed() {
        for t in Tree::ALL {
            let m = tree(t, 3);
            assert!(!m.is_empty(), "{t:?}");
            assert!(m.vertices.iter().all(|v| v.pos.iter().all(|c| c.is_finite())));
        }
        for p in Print::ALL {
            assert!(!carpet(1.0, 1.6, CARPET_COLORS[0], p).is_empty());
        }
        assert!(!barrel(1).is_empty() && !bed(0x8a2a24, 1).is_empty() && !table(0.8, 0.5, 1).is_empty());
        assert!(!window(1.0, 1.2, 0x4a3020).is_empty() && !torch().is_empty() && !lamp_post().is_empty());
        assert!(!log_pile(1).is_empty() && !stone_wall(4.0, 1).is_empty() && !rock(1.5, 2).is_empty());
    }

    #[test]
    fn lumpy_keeps_shared_corners_together() {
        let m = lumpy(ball(1.0, Vec3::ONE), 0.3, 7);
        // Every position that appears should appear in at least two triangles (no cracks).
        let mut seen = std::collections::HashMap::new();
        for v in &m.vertices {
            *seen.entry(v.pos.map(|c| (c * 1e4).round() as i64)).or_insert(0) += 1;
        }
        assert!(seen.values().all(|n| *n >= 2));
    }
}

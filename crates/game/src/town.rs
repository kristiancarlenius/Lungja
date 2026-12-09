use std::collections::HashMap;

use engine::camera::Camera;
use engine::glam::{DVec3, Quat, Vec3, Vec4};
use engine::mesh::{MeshData, material as mat};
use engine::render::{MeshId, PointLight, Renderer};
use worldgen::WorldMap;
use worldgen::blueprint::{self, Blueprint, PartKind, PropShape, Shape, Surface};
use worldgen::rng::{hash3, unit};
use worldgen::settlement::{PropKind, ROAD_WIDTH, Settlement};

use crate::props;

use crate::assets::rgb;

const DRAW_DISTANCE: f64 = 1500.0;
const WALL_INSET: f32 = 0.15;

struct Placed {
    mesh: MeshId,
    pos: DVec3,
    rot: Quat,
}

/// Renderable and collidable version of the generated settlements.
pub struct Towns {
    placed: Vec<Placed>,
    lights: Vec<PointLight>,
}

fn material(s: Surface) -> f32 {
    match s {
        Surface::Plain => mat::PLAIN,
        Surface::Plaster => mat::PLASTER,
        Surface::Wood => mat::WOOD,
        Surface::Stone => mat::STONE_WALL,
        Surface::Bricks => mat::BRICKS,
        Surface::Thatch => mat::THATCH,
        Surface::Tiles => mat::SLATE,
        Surface::Metal => mat::METAL,
        Surface::Glass => mat::GLASS,
        Surface::Cobble => mat::COBBLE,
        Surface::Cloth => mat::CLOTH,
        Surface::Carved => mat::CARVED,
        Surface::Lava => mat::LAVA,
        Surface::Rock => mat::ROCK,
        Surface::Marble => mat::MARBLE,
        Surface::Leaves => mat::LEAVES,
        Surface::Hide => mat::HIDE,
        Surface::Logs => mat::LOGS,
        Surface::Dirt => mat::DIRT,
        Surface::Sand => mat::SAND,
        Surface::Rust => mat::RUST,
    }
}

/// The prop library's model for a blueprint prop, standing on y = 0.
fn prop_mesh(prop: PropShape, seed: u64) -> MeshData {
    match prop {
        PropShape::Table { hx, hz } => crate::props::table(hx, hz, seed),
        PropShape::Bed { blanket } => crate::props::bed(blanket, seed),
        PropShape::Barrel => crate::props::barrel(seed),
        PropShape::Carpet { hx, hz, colors, print } => crate::props::carpet(hx, hz, colors, print),
        PropShape::Torch => props::torch(),
        PropShape::Crate => props::crate_box(seed),
        PropShape::Anvil => props::anvil(),
        PropShape::Stall { cloth, goods } => props::stall(cloth, goods, seed),
        PropShape::Keg => props::keg(seed),
        PropShape::Sack => props::sack(seed),
        PropShape::OreCart => props::ore_cart(seed),
        PropShape::OrePile => props::ore_pile(seed),
        PropShape::Grindstone => props::grindstone(),
        PropShape::Lantern => props::lantern(),
        PropShape::Rock { size } => props::rock(size, seed),
        PropShape::LogPile => props::log_pile(seed),
        PropShape::Statue { height } => props::dwarf_statue(height, seed),
        PropShape::Brazier => props::brazier(),
        PropShape::HangingBrazier { chain } => props::hanging_brazier(chain),
        PropShape::Throne => props::throne(),
        PropShape::ArmorStand => props::armor_stand(seed),
        PropShape::WeaponRack => props::weapon_rack(),
        PropShape::Crystal { color } => props::crystal(color, seed),
        PropShape::GreatTree { height, trunk } => props::great_tree(height, trunk, seed),
        PropShape::ElvenLamp => props::elven_lamp(),
        PropShape::SeraphStatue { height } => props::seraph_statue(height),
        PropShape::Flowers => props::flowers(seed),
        PropShape::Target => props::target(),
        PropShape::ElvenSeat => props::elven_seat(),
        PropShape::OrcTotem => props::orc_totem(seed),
        PropShape::SkullPike { height } => props::skull_pike(height, seed),
        PropShape::BoneThrone => props::bone_throne(),
        PropShape::HideRack => props::hide_rack(seed),
        PropShape::SpikeBarricade => props::spike_barricade(),
        PropShape::Cage => props::cage(seed),
        PropShape::WarDrum => props::war_drum(),
        PropShape::BonePile => props::bone_pile(seed),
        PropShape::WarBanner { color } => props::war_banner(color, seed),
        PropShape::TuskArch { span } => props::tusk_arch(span),
        PropShape::Bonfire => props::bonfire(seed),
        PropShape::RoastSpit => props::roast_spit(seed),
        PropShape::FireBasket => props::fire_basket(),
        PropShape::FirePit { length } => props::fire_pit(length, seed),
        PropShape::FurBed => props::fur_bed(seed),
        PropShape::Canoe => props::canoe(seed),
        PropShape::FishRack => props::fish_rack(seed),
        PropShape::ScrapHeap => props::scrap_heap(seed),
        PropShape::Cauldron => props::cauldron(),
        PropShape::GlowShrooms { color } => props::glow_shrooms(color, seed),
        PropShape::GoblinLantern { color } => props::goblin_lantern(color),
        PropShape::JunkTotem => props::junk_totem(seed),
        PropShape::BearTrap => props::bear_trap(),
        PropShape::Gibbet => props::gibbet(),
        PropShape::Reeds => props::reeds(seed),
        PropShape::LootPile => props::loot_pile(seed),
        PropShape::JunkThrone => props::junk_throne(),
    }
}

fn gable(half_w: f32, height: f32, half_t: f32, color: Vec3) -> MeshData {
    let mut m = MeshData::default();
    let (l0, l1) = (Vec3::new(-half_w, 0.0, half_t), Vec3::new(-half_w, 0.0, -half_t));
    let (r0, r1) = (Vec3::new(half_w, 0.0, half_t), Vec3::new(half_w, 0.0, -half_t));
    let (t0, t1) = (Vec3::new(0.0, height, half_t), Vec3::new(0.0, height, -half_t));
    m.tri(l0, r0, t0, color);
    m.tri(r1, l1, t1, color);
    m.quad(l1, l0, t0, t1, color);
    m.quad(r0, r1, t1, t0, color);
    m
}

/// A closed hipped roof (see `Shape::Hip`): a flat bottom, an upright edge, then four slopes up to the ridge.
fn hip(half_len: f32, half_span: f32, rise: f32, thick: f32, color: Vec3) -> MeshData {
    let mut m = MeshData::default();
    let (l, s) = (half_len, half_span);
    let r = (l - s).max(0.0);
    let corners = [(-l, -s), (l, -s), (l, s), (-l, s)];
    let low = |i: usize| Vec3::new(corners[i % 4].0, 0.0, corners[i % 4].1);
    let edge = |i: usize| Vec3::new(corners[i % 4].0, thick, corners[i % 4].1);
    let top = thick + rise;
    let (r0, r1) = (Vec3::new(-r, top, 0.0), Vec3::new(r, top, 0.0));
    let inside = Vec3::new(0.0, thick * 0.5, 0.0);
    // Winds each face so it looks away from the inside.
    let face = |m: &mut MeshData, a: Vec3, b: Vec3, c: Vec3| {
        if (b - a).cross(c - a).dot((a + b + c) / 3.0 - inside) >= 0.0 { m.tri(a, b, c, color) } else { m.tri(a, c, b, color) }
    };
    for i in 0..4 {
        face(&mut m, low(i), low(i + 1), edge(i + 1));
        face(&mut m, low(i), edge(i + 1), edge(i));
    }
    face(&mut m, low(0), low(1), low(2));
    face(&mut m, low(0), low(2), low(3));
    // Long slopes (towards -z and +z), then the triangular ends.
    face(&mut m, edge(0), edge(1), r1);
    face(&mut m, edge(0), r1, r0);
    face(&mut m, edge(2), edge(3), r0);
    face(&mut m, edge(2), r0, r1);
    face(&mut m, edge(1), edge(2), r1);
    face(&mut m, edge(3), edge(0), r0);
    m
}

/// Turns blueprint parts into one mesh, marking interior faces so they get indoor lighting.
pub fn blueprint_mesh(bp: &Blueprint) -> MeshData {
    let inside = |p: Vec3| p.x.abs() < bp.half.x - WALL_INSET && p.z.abs() < bp.half.y - WALL_INSET;
    let mut out = MeshData::default();
    for (k, part) in bp.parts.iter().enumerate().filter(|(_, p)| p.kind != PartKind::Collider) {
        let color = rgb(part.color);
        let mut m = MeshData::default();
        match (part.prop, part.shape) {
            (Some(prop), Shape::Box(half)) => {
                let floor = part.pos - Vec3::Y * half.y;
                let seed = (part.pos.x * 31.0 + part.pos.z * 17.0).abs() as u64 + k as u64;
                m.append_transformed(&prop_mesh(prop, seed), part.rot, 1.0, floor, Vec3::ONE);
            }
            (_, shape) => {
                let base = match shape {
                    Shape::Box(half) => MeshData::cuboid(half, color),
                    Shape::Gable { half_w, height, half_t } => gable(half_w, height, half_t, color),
                    Shape::Prism { sides, radius, half_h } => MeshData::frustum(sides as u32, radius, radius, half_h * 2.0, color).translated(Vec3::Y * -half_h),
                    Shape::Cone { sides, radius, height } => MeshData::frustum(sides as u32, radius, 0.0, height, color),
                    Shape::Hip { half_len, half_span, rise, thick } => hip(half_len, half_span, rise, thick, color),
                };
                m.append_transformed(&base.with_material(material(part.surface())), part.rot, 1.0, part.pos, Vec3::ONE);
            }
        }
        for tri in m.vertices.chunks_mut(3) {
            let c = (Vec3::from(tri[0].pos) + Vec3::from(tri[1].pos) + Vec3::from(tri[2].pos)) / 3.0;
            let n = Vec3::from(tri[0].normal);
            let indoor = !bp.half.cmpeq(engine::glam::Vec2::ZERO).all()
                && match part.kind {
                    PartKind::Furniture => inside(c),
                    PartKind::Exterior => false,
                    PartKind::Structure => inside(c),
                    PartKind::Roof => n.y < 0.0 && inside(c),
                    PartKind::Glow | PartKind::Cave | PartKind::Collider => false,
                };
            let light = match part.kind {
                PartKind::Glow => 2.0,
                PartKind::Cave => -0.25,
                _ if indoor => 0.0,
                _ => 1.0,
            };
            for v in tri {
                // Flames in props keep glowing.
                if v.light < 1.5 {
                    v.light = light;
                }
            }
        }
        out.append(&m);
    }
    out
}

fn add_lights(lights: &mut Vec<PointLight>, bp: &Blueprint, origin: DVec3, yaw: f32) {
    let rot = Quat::from_rotation_y(yaw);
    for l in &bp.lights {
        lights.push(PointLight {
            pos: origin + (rot * l.pos).as_dvec3(),
            color: Vec3::from(l.color),
            radius: l.radius,
            indoor: l.indoor,
            flicker: l.flicker,
            everywhere: false,
        });
    }
}

/// Pale flagstone paths through an elven city, laid on the ground.
fn path_mesh(map: &WorldMap, city: &worldgen::grove::ElvenCity) -> MeshData {
    let mut m = MeshData::default();
    let origin = city.center;
    let local = |x: f64, z: f64| Vec3::new((x - origin.x) as f32, map.height_at(x, z) + 0.07 - origin.y as f32, (z - origin.z) as f32);
    let stone = rgb(0xcfc9ba);
    let half = 1.6;
    for (a, b) in &city.paths {
        let len = a.distance(*b);
        let d = (*b - *a) / len;
        let side = engine::glam::DVec2::new(-d.y, d.x) * half;
        let steps = (len / 2.0).ceil() as i32;
        for k in 0..steps {
            let p0 = *a + d * (len * k as f64 / steps as f64);
            let p1 = *a + d * (len * (k + 1) as f64 / steps as f64 + 0.3).min(len);
            let shade = 0.94 + 0.1 * unit(hash3(19, (p0.x * 2.0) as i64, (p0.y * 2.0) as i64));
            m.quad(local(p0.x - side.x, p0.y - side.y), local(p0.x + side.x, p0.y + side.y), local(p1.x + side.x, p1.y + side.y), local(p1.x - side.x, p1.y - side.y), stone * shade);
        }
    }
    m.with_material(mat::COBBLE)
}

/// Trampled earth in an orc stronghold: the paths, and a wide patch around the war fire.
fn camp_ground_mesh(map: &WorldMap, camp: &worldgen::warcamp::Warcamp) -> MeshData {
    let mut m = MeshData::default();
    let origin = camp.center;
    let local = |x: f64, z: f64| Vec3::new((x - origin.x) as f32, map.height_at(x, z) + 0.06 - origin.y as f32, (z - origin.z) as f32);
    let dirt = rgb(0x6e5a44);
    let half = 1.7;
    for (a, b) in &camp.paths {
        let len = a.distance(*b);
        let d = (*b - *a) / len;
        let side = engine::glam::DVec2::new(-d.y, d.x) * half;
        let steps = (len / 2.0).ceil() as i32;
        for k in 0..steps {
            let p0 = *a + d * (len * k as f64 / steps as f64);
            let p1 = *a + d * (len * (k + 1) as f64 / steps as f64 + 0.3).min(len);
            let shade = 0.9 + 0.15 * unit(hash3(23, (p0.x * 2.0) as i64, (p0.y * 2.0) as i64));
            m.quad(local(p0.x - side.x, p0.y - side.y), local(p0.x + side.x, p0.y + side.y), local(p1.x + side.x, p1.y + side.y), local(p1.x - side.x, p1.y - side.y), dirt * shade);
        }
    }
    let (rings, segs, r) = (5, 32, 9.5);
    for i in 0..rings {
        let (r0, r1) = (r * i as f64 / rings as f64, r * (i + 1) as f64 / rings as f64);
        for s in 0..segs {
            let (a0, a1) = (s as f64 / segs as f64 * std::f64::consts::TAU, (s + 1) as f64 / segs as f64 * std::f64::consts::TAU);
            let p = |r: f64, a: f64| local(origin.x + r * a.cos(), origin.z + r * a.sin());
            let shade = 0.88 + 0.16 * unit(hash3(29, i as i64, s as i64));
            m.quad(p(r0, a0), p(r0, a1), p(r1, a1), p(r1, a0), dirt * shade * 0.92);
        }
    }
    m.with_material(mat::DIRT)
}

/// Mud paths on the banks of a goblin cove.
fn cove_ground_mesh(map: &WorldMap, cove: &worldgen::cove::GoblinCove) -> MeshData {
    let mut m = MeshData::default();
    let origin = cove.center;
    let local = |x: f64, z: f64| Vec3::new((x - origin.x) as f32, map.height_at(x, z) + 0.05 - origin.y as f32, (z - origin.z) as f32);
    let mud = rgb(0x4a4232);
    for (a, b) in &cove.paths {
        let len = a.distance(*b);
        let d = (*b - *a) / len;
        let side = engine::glam::DVec2::new(-d.y, d.x) * 1.3;
        let steps = (len / 2.0).ceil() as i32;
        for k in 0..steps {
            let p0 = *a + d * (len * k as f64 / steps as f64);
            let p1 = *a + d * (len * (k + 1) as f64 / steps as f64 + 0.3).min(len);
            let shade = 0.88 + 0.18 * unit(hash3(31, (p0.x * 2.0) as i64, (p0.y * 2.0) as i64));
            m.quad(local(p0.x - side.x, p0.y - side.y), local(p0.x + side.x, p0.y + side.y), local(p1.x + side.x, p1.y + side.y), local(p1.x - side.x, p1.y - side.y), mud * shade);
        }
    }
    m.with_material(mat::SWAMP)
}

fn ground_mesh(map: &WorldMap, town: &Settlement) -> MeshData {
    let origin = DVec3::new(town.center.x, 0.0, town.center.y);
    let local = |x: f64, z: f64, lift: f32| Vec3::new((x - origin.x) as f32, map.height_at(x, z) + lift, (z - origin.z) as f32);
    let dirt = rgb(0x8a7350);
    let cobble = rgb(0x8a8276);
    let half = ROAD_WIDTH as f64 / 2.0;
    let mut paved = MeshData::default();
    let mut tracks = MeshData::default();
    for road in &town.roads {
        let len = road.a.distance(road.b);
        let dir = (road.b - road.a) / len;
        let side = engine::glam::DVec2::new(-dir.y, dir.x);
        let steps = (len / 2.0).ceil() as i32;
        // Across a dirt track: a ragged verge, two wheel ruts and a grassy hump between them.
        let strips: &[(f64, f64, f32, Vec3)] = if road.paved {
            &[(-1.0, 0.0, 0.1, Vec3::ONE), (0.0, 1.0, 0.1, Vec3::ONE)]
        } else {
            &[
                (-1.0, -0.62, 0.075, Vec3::new(0.92, 0.98, 0.82)),
                (-0.62, -0.28, 0.05, Vec3::new(0.78, 0.74, 0.7)),
                (-0.28, 0.28, 0.09, Vec3::new(0.85, 1.0, 0.72)),
                (0.28, 0.62, 0.05, Vec3::new(0.78, 0.74, 0.7)),
                (0.62, 1.0, 0.075, Vec3::new(0.92, 0.98, 0.82)),
            ]
        };
        let ragged = |k: i32, s: f64| {
            let h = hash3(17, (road.a.x * 3.0) as i64 + k as i64, (road.a.y * 3.0) as i64 + (s > 0.0) as i64);
            if road.paved { 1.0 } else { 1.0 + (unit(h) as f64 - 0.5) * 0.35 }
        };
        for k in 0..steps {
            let p0 = road.a + dir * (len * k as f64 / steps as f64);
            let p1 = road.a + dir * (len * (k + 1) as f64 / steps as f64);
            for &(s0, s1, lift, tone) in strips {
                let w = |s: f64, kk: i32| s * half * if s.abs() > 0.99 { ragged(kk, s) } else { 1.0 };
                let a = p0 + side * w(s0, k);
                let b = p0 + side * w(s1, k);
                let c = p1 + side * w(s1, k + 1);
                let d = p1 + side * w(s0, k + 1);
                let shade = 0.92 + 0.16 * unit(hash3(7, (p0.x * 2.0) as i64, (p0.y * 2.0 + s0 * 10.0) as i64));
                let (m, color) = if road.paved { (&mut paved, cobble) } else { (&mut tracks, dirt * tone) };
                m.quad(local(a.x, a.y, lift), local(b.x, b.y, lift), local(c.x, c.y, lift), local(d.x, d.y, lift), color * shade);
            }
        }
    }
    // Footpaths worn from each door to the nearest road, wandering a little.
    for bld in &town.buildings {
        let front = bld.to_world(Vec3::new(0.0, 0.0, bld.depth / 2.0 + 0.4));
        let from = engine::glam::DVec2::new(front.x, front.z);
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
        let side = engine::glam::DVec2::new(-dir.y, dir.x);
        let n = (len / 0.8).ceil() as i32;
        let wobble = |k: i32| (unit(hash3(bld.seed, k as i64, 3)) as f64 - 0.5) * 0.35 * (k > 0 && k < n) as u8 as f64;
        let width = |k: i32| 0.45 + unit(hash3(bld.seed, k as i64, 9)) as f64 * 0.2;
        for k in 0..n {
            let (t0, t1) = (k as f64 / n as f64, (k + 1) as f64 / n as f64);
            let c0 = from + dir * len * t0 + side * wobble(k);
            let c1 = from + dir * len * t1 + side * wobble(k + 1);
            let (w0, w1) = (width(k), width(k + 1));
            let shade = 0.9 + 0.2 * unit(hash3(bld.seed, k as i64, 5));
            let color = dirt * Vec3::new(0.95, 0.98, 0.85) * shade;
            let (a, b, c, d) = (c0 - side * w0, c0 + side * w0, c1 + side * w1, c1 - side * w1);
            tracks.quad(local(a.x, a.y, 0.06), local(b.x, b.y, 0.06), local(c.x, c.y, 0.06), local(d.x, d.y, 0.06), color);
        }
    }
    let mut m = paved.with_material(mat::COBBLE);
    m.append(&tracks.with_material(mat::DIRT));
    let stone = rgb(0x9a9184);
    let from = m.vertices.len();
    let rings = (town.plaza_radius / 2.0).ceil() as i32;
    let segs = 40;
    for r in 0..rings {
        let (r0, r1) = (town.plaza_radius * r as f64 / rings as f64, town.plaza_radius * (r + 1) as f64 / rings as f64);
        for s in 0..segs {
            let (a0, a1) = (s as f64 / segs as f64 * std::f64::consts::TAU, (s + 1) as f64 / segs as f64 * std::f64::consts::TAU);
            let p = |r: f64, a: f64| local(town.center.x + r * a.cos(), town.center.y + r * a.sin(), 0.12);
            let shade = 0.9 + 0.2 * unit(hash3(11, r as i64, s as i64));
            m.quad(p(r0, a0), p(r0, a1), p(r1, a1), p(r1, a0), stone * shade);
        }
    }
    m.set_material_from(from, mat::COBBLE);
    m
}

impl Towns {
    pub fn new(map: &WorldMap, renderer: &mut Renderer) -> Self {
        let mut placed = Vec::new();
        let mut lights = Vec::new();
        let mut prop_meshes: HashMap<(PropKind, u32), (MeshId, Blueprint)> = HashMap::new();

        for town in &map.settlements {
            let ground = renderer.upload_mesh(&ground_mesh(map, town));
            placed.push(Placed { mesh: ground, pos: DVec3::new(town.center.x, 0.0, town.center.y), rot: Quat::IDENTITY });

            for b in &town.buildings {
                let bp = blueprint::building(b);
                let mesh = renderer.upload_mesh(&blueprint_mesh(&bp));
                placed.push(Placed { mesh, pos: b.pos, rot: Quat::from_rotation_y(b.yaw) });
                add_lights(&mut lights, &bp, b.pos, b.yaw);
            }

            for s in &town.structures {
                let bp = blueprint::structure(s);
                let mesh = renderer.upload_mesh(&blueprint_mesh(&bp));
                placed.push(Placed { mesh, pos: s.pos, rot: Quat::from_rotation_y(s.yaw) });
                add_lights(&mut lights, &bp, s.pos, s.yaw);
            }

            for p in &town.props {
                let key = (p.kind, p.variant);
                let (mesh, bp) = prop_meshes.entry(key).or_insert_with(|| {
                    let bp = blueprint::prop(p.kind, p.variant);
                    (renderer.upload_mesh(&blueprint_mesh(&bp)), bp)
                });
                placed.push(Placed { mesh: *mesh, pos: p.pos, rot: Quat::from_rotation_y(p.yaw) });
                if p.kind == PropKind::Lamp {
                    add_lights(&mut lights, bp, p.pos, p.yaw);
                }
            }
        }
        for c in &map.cities {
            placed.push(Placed { mesh: renderer.upload_mesh(&path_mesh(map, c)), pos: c.center, rot: Quat::IDENTITY });
            for (bp, pos, yaw) in c.pieces() {
                placed.push(Placed { mesh: renderer.upload_mesh(&blueprint_mesh(&bp)), pos, rot: Quat::from_rotation_y(yaw) });
                add_lights(&mut lights, &bp, pos, yaw);
            }
        }
        for c in &map.coves {
            placed.push(Placed { mesh: renderer.upload_mesh(&cove_ground_mesh(map, c)), pos: c.center, rot: Quat::IDENTITY });
            for (bp, pos, yaw) in c.pieces() {
                placed.push(Placed { mesh: renderer.upload_mesh(&blueprint_mesh(&bp)), pos, rot: Quat::from_rotation_y(yaw) });
                add_lights(&mut lights, &bp, pos, yaw);
            }
        }
        for w in &map.warcamps {
            placed.push(Placed { mesh: renderer.upload_mesh(&camp_ground_mesh(map, w)), pos: w.center, rot: Quat::IDENTITY });
            for (bp, pos, yaw) in w.pieces() {
                placed.push(Placed { mesh: renderer.upload_mesh(&blueprint_mesh(&bp)), pos, rot: Quat::from_rotation_y(yaw) });
                add_lights(&mut lights, &bp, pos, yaw);
            }
        }
        for h in &map.strongholds {
            for bp in h.sections() {
                placed.push(Placed { mesh: renderer.upload_mesh(&blueprint_mesh(&bp)), pos: h.origin, rot: h.rot() });
                add_lights(&mut lights, &bp, h.origin, h.yaw);
            }
        }
        for d in &map.dungeons {
            let crypt = d.crypt();
            let (origin, yaw) = (d.crypt_origin(), d.crypt_yaw());
            placed.push(Placed { mesh: renderer.upload_mesh(&blueprint_mesh(&crypt)), pos: origin, rot: Quat::from_rotation_y(yaw) });
            add_lights(&mut lights, &crypt, origin, yaw);
            let under = d.underground();
            placed.push(Placed { mesh: renderer.upload_mesh(&blueprint_mesh(&under)), pos: d.origin, rot: d.rot() });
            add_lights(&mut lights, &under, d.origin, d.yaw);
        }
        log::info!("towns: {} meshes placed, {} lights", placed.len(), lights.len());
        Self { placed, lights }
    }

    pub fn draw(&self, renderer: &mut Renderer, camera: &Camera) {
        for p in &self.placed {
            if p.pos.distance(camera.pos) < DRAW_DISTANCE {
                renderer.draw(camera, p.mesh, p.pos, p.rot, Vec3::ONE, Vec4::ONE);
            }
        }
    }

    pub fn nearest_lights(&self, at: DVec3, count: usize) -> Vec<PointLight> {
        let mut lights: Vec<&PointLight> = self.lights.iter().filter(|l| l.pos.distance(at) < 80.0).collect();
        lights.sort_by(|a, b| a.pos.distance_squared(at).total_cmp(&b.pos.distance_squared(at)));
        lights.into_iter().take(count).cloned().collect()
    }
}

use std::collections::HashMap;

use engine::camera::Camera;
use engine::glam::{DVec3, Quat, Vec3, Vec4};
use engine::mesh::{MeshData, material as mat};
use engine::render::{MeshId, PointLight, Renderer};
use worldgen::WorldMap;
use worldgen::blueprint::{self, Blueprint, PartKind, PropShape, Shape, Surface};

use worldgen::settlement::PropKind;

use crate::props;

use crate::assets::rgb;

const DRAW_DISTANCE: f64 = 1500.0;
const WALL_INSET: f32 = 0.15;

struct Placed {
    mesh: MeshId,
    pos: DVec3,
    rot: Quat,
    /// Drawn within this many meters: small things (houses, props) a few hundred, walls and towers further.
    reach: f64,
}

/// How far away something this size is still worth drawing: about 60 times its size, from 250 m for a barrel to
/// the full draw distance for a stretch of wall, a bridge or a hold.
fn reach_of(m: &MeshData) -> f64 {
    let wide = m.vertices.iter().map(|v| v.pos[0].hypot(v.pos[2])).fold(0.0f32, f32::max);
    let tall = m.vertices.iter().map(|v| v.pos[1]).fold(0.0f32, f32::max);
    (wide.max(tall) as f64 * 60.0).clamp(250.0, DRAW_DISTANCE)
}

/// Uploads a blueprint's mesh and says how far it should be drawn.
fn upload(renderer: &mut Renderer, bp: &Blueprint) -> (MeshId, f64) {
    let m = blueprint_mesh(bp);
    (renderer.upload_mesh(&m), reach_of(&m))
}

/// Renderable and collidable version of the generated settlements.
pub struct Towns {
    placed: Vec<Placed>,
    lights: Vec<PointLight>,
    /// Windmill sails: the mesh, the hub in the world, the mill's yaw and where in its turn it starts.
    sails: Vec<(MeshId, DVec3, f32, f32)>,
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
        Surface::Ceramic => mat::CERAMIC,
        Surface::Bone => mat::BONE,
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
                // Each part grows by its own few millimeters, so faces of different parts never lie in exactly the
                // same plane (they would flicker where they overlap) and parts that only touch overlap a little.
                let grow = 0.0012 * (1 + k % 7) as f32;
                let base = match shape {
                    Shape::Box(half) => MeshData::cuboid(half + Vec3::splat(grow), color),
                    Shape::Gable { half_w, height, half_t } => gable(half_w, height, half_t, color),
                    Shape::Prism { sides, radius, half_h } => MeshData::frustum(sides as u32, radius + grow, radius + grow, (half_h + grow) * 2.0, color).translated(Vec3::Y * -(half_h + grow)),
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

impl Towns {
    pub fn new(map: &WorldMap, renderer: &mut Renderer) -> Self {
        let mut placed = Vec::new();
        let mut lights = Vec::new();
        let mut sails = Vec::new();
        let mut prop_meshes: HashMap<(PropKind, u32), (MeshId, Blueprint)> = HashMap::new();

        for town in &map.settlements {
            for b in &town.buildings {
                let bp = blueprint::building(b);
                let (mesh, reach) = upload(renderer, &bp);
                placed.push(Placed { mesh, pos: b.pos, rot: Quat::from_rotation_y(b.yaw), reach });
                add_lights(&mut lights, &bp, b.pos, b.yaw);
            }

            for s in &town.structures {
                let bp = blueprint::structure(s);
                let (mesh, reach) = upload(renderer, &bp);
                placed.push(Placed { mesh, pos: s.pos, rot: Quat::from_rotation_y(s.yaw), reach });
                add_lights(&mut lights, &bp, s.pos, s.yaw);
                if matches!(s.kind, worldgen::settlement::StructureKind::Windmill { .. }) {
                    let mesh = renderer.upload_mesh(&blueprint_mesh(&blueprint::windmill_sails(s.seed)));
                    let hub = s.pos + (Quat::from_rotation_y(s.yaw) * worldgen::settlement::WINDMILL_HUB).as_dvec3();
                    sails.push((mesh, hub, s.yaw, (s.seed % 628) as f32 / 100.0));
                }
            }

            for p in &town.props {
                let key = (p.kind, p.variant);
                let (mesh, bp) = prop_meshes.entry(key).or_insert_with(|| {
                    let bp = blueprint::prop(p.kind, p.variant);
                    (renderer.upload_mesh(&blueprint_mesh(&bp)), bp)
                });
                placed.push(Placed { mesh: *mesh, pos: p.pos, rot: Quat::from_rotation_y(p.yaw), reach: 250.0 });
                if p.kind == PropKind::Lamp {
                    add_lights(&mut lights, bp, p.pos, p.yaw);
                }
            }
        }
        // Bridges carrying the roads over rivers and gorges.
        for s in &map.roads.bridges {
            let bp = blueprint::structure(s);
            let (mesh, reach) = upload(renderer, &bp);
            placed.push(Placed { mesh, pos: s.pos, rot: Quat::from_rotation_y(s.yaw), reach });
        }
        for c in &map.cities {
            for (bp, pos, yaw) in c.pieces() {
                let (mesh, reach) = upload(renderer, &bp);
                placed.push(Placed { mesh, pos, rot: Quat::from_rotation_y(yaw), reach });
                add_lights(&mut lights, &bp, pos, yaw);
            }
        }
        for c in &map.coves {
            for (bp, pos, yaw) in c.pieces() {
                let (mesh, reach) = upload(renderer, &bp);
                placed.push(Placed { mesh, pos, rot: Quat::from_rotation_y(yaw), reach });
                add_lights(&mut lights, &bp, pos, yaw);
            }
        }
        for w in &map.warcamps {
            for (bp, pos, yaw) in w.pieces() {
                let (mesh, reach) = upload(renderer, &bp);
                placed.push(Placed { mesh, pos, rot: Quat::from_rotation_y(yaw), reach });
                add_lights(&mut lights, &bp, pos, yaw);
            }
        }
        for h in &map.strongholds {
            for bp in h.sections() {
                let (mesh, reach) = upload(renderer, &bp);
                placed.push(Placed { mesh, pos: h.origin, rot: h.rot(), reach });
                add_lights(&mut lights, &bp, h.origin, h.yaw);
            }
        }
        for d in &map.dungeons {
            let crypt = d.crypt();
            let (origin, yaw) = (d.crypt_origin(), d.crypt_yaw());
            let (mesh, reach) = upload(renderer, &crypt);
            placed.push(Placed { mesh, pos: origin, rot: Quat::from_rotation_y(yaw), reach });
            add_lights(&mut lights, &crypt, origin, yaw);
            let under = d.underground();
            let (mesh, reach) = upload(renderer, &under);
            placed.push(Placed { mesh, pos: d.origin, rot: d.rot(), reach });
            add_lights(&mut lights, &under, d.origin, d.yaw);
        }
        log::info!("towns: {} meshes placed, {} lights, {} windmills", placed.len(), lights.len(), sails.len());
        Self { placed, lights, sails }
    }

    /// Draws everything built near the camera; `time` (seconds) turns the windmills' sails.
    pub fn draw(&self, renderer: &mut Renderer, camera: &Camera, time: f32) {
        for p in &self.placed {
            if p.pos.distance(camera.pos) < p.reach {
                renderer.draw(camera, p.mesh, p.pos, p.rot, Vec3::ONE, Vec4::ONE);
            }
        }
        for &(mesh, hub, yaw, phase) in &self.sails {
            if hub.distance(camera.pos) < 600.0 {
                // A lazy turn, about one revolution every eight seconds.
                let rot = Quat::from_rotation_y(yaw) * Quat::from_rotation_z(-(time * 0.8 + phase));
                renderer.draw(camera, mesh, hub, rot, Vec3::ONE, Vec4::ONE);
            }
        }
    }

    pub fn nearest_lights(&self, at: DVec3, count: usize) -> Vec<PointLight> {
        let mut lights: Vec<&PointLight> = self.lights.iter().filter(|l| l.pos.distance(at) < 80.0).collect();
        lights.sort_by(|a, b| a.pos.distance_squared(at).total_cmp(&b.pos.distance_squared(at)));
        lights.into_iter().take(count).cloned().collect()
    }
}

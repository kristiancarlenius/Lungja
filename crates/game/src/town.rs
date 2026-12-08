use std::collections::HashMap;

use engine::camera::Camera;
use engine::glam::{DVec3, Quat, Vec3, Vec4};
use engine::mesh::MeshData;
use engine::render::{MeshId, PointLight, Renderer};
use worldgen::WorldMap;
use worldgen::blueprint::{self, Blueprint, PartKind, Shape};
use worldgen::rng::{hash3, unit};
use worldgen::settlement::{PropKind, ROAD_WIDTH, Settlement};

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

/// Turns blueprint parts into one mesh, marking interior faces so they get indoor lighting.
fn blueprint_mesh(bp: &Blueprint) -> MeshData {
    let inside = |p: Vec3| p.x.abs() < bp.half.x - WALL_INSET && p.z.abs() < bp.half.y - WALL_INSET;
    let mut out = MeshData::default();
    for part in &bp.parts {
        let color = rgb(part.color);
        let base = match part.shape {
            Shape::Box(half) => MeshData::cuboid(half, color),
            Shape::Gable { half_w, height, half_t } => gable(half_w, height, half_t, color),
        };
        let mut m = MeshData::default();
        m.append_transformed(&base, part.rot, 1.0, part.pos, Vec3::ONE);
        for tri in m.vertices.chunks_mut(3) {
            let c = (Vec3::from(tri[0].pos) + Vec3::from(tri[1].pos) + Vec3::from(tri[2].pos)) / 3.0;
            let n = Vec3::from(tri[0].normal);
            let indoor = !bp.half.cmpeq(engine::glam::Vec2::ZERO).all()
                && match part.kind {
                    PartKind::Furniture => inside(c),
                    PartKind::Exterior => false,
                    PartKind::Structure => inside(c),
                    PartKind::Roof => n.y < 0.0 && inside(c),
                    PartKind::Glow | PartKind::Cave => false,
                };
            let light = match part.kind {
                PartKind::Glow => 2.0,
                PartKind::Cave => -0.25,
                _ if indoor => 0.0,
                _ => 1.0,
            };
            for v in tri {
                v.light = light;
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

fn ground_mesh(map: &WorldMap, town: &Settlement) -> MeshData {
    let mut m = MeshData::default();
    let origin = DVec3::new(town.center.x, 0.0, town.center.y);
    let local = |x: f64, z: f64, lift: f32| Vec3::new((x - origin.x) as f32, map.height_at(x, z) + lift, (z - origin.z) as f32);
    let dirt = rgb(0x8a7350);
    let half = ROAD_WIDTH as f64 / 2.0;
    for road in &town.roads {
        let len = road.a.distance(road.b);
        let dir = (road.b - road.a) / len;
        let side = engine::glam::DVec2::new(-dir.y, dir.x);
        let steps = (len / 2.0).ceil() as i32;
        for k in 0..steps {
            let p0 = road.a + dir * (len * k as f64 / steps as f64);
            let p1 = road.a + dir * (len * (k + 1) as f64 / steps as f64);
            for (s0, s1) in [(-half, 0.0), (0.0, half)] {
                let a = p0 + side * s0;
                let b = p0 + side * s1;
                let c = p1 + side * s1;
                let d = p1 + side * s0;
                let shade = 0.94 + 0.12 * unit(hash3(7, (p0.x * 2.0) as i64, (p0.y * 2.0 + s0) as i64));
                m.quad(local(a.x, a.y, 0.08), local(b.x, b.y, 0.08), local(c.x, c.y, 0.08), local(d.x, d.y, 0.08), dirt * shade);
            }
        }
    }
    let stone = rgb(0x9a9184);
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
    m
}

impl Towns {
    pub fn new(map: &WorldMap, renderer: &mut Renderer) -> Self {
        let mut placed = Vec::new();
        let mut lights = Vec::new();
        let mut prop_meshes: HashMap<u8, (MeshId, Blueprint)> = HashMap::new();

        for town in &map.settlements {
            let ground = renderer.upload_mesh(&ground_mesh(map, town));
            placed.push(Placed { mesh: ground, pos: DVec3::new(town.center.x, 0.0, town.center.y), rot: Quat::IDENTITY });

            for b in &town.buildings {
                let bp = blueprint::building(b);
                let mesh = renderer.upload_mesh(&blueprint_mesh(&bp));
                placed.push(Placed { mesh, pos: b.pos, rot: Quat::from_rotation_y(b.yaw) });
                add_lights(&mut lights, &bp, b.pos, b.yaw);
            }

            for p in &town.props {
                let key = p.kind as u8;
                let (mesh, bp) = prop_meshes.entry(key).or_insert_with(|| {
                    let bp = blueprint::prop(p.kind);
                    (renderer.upload_mesh(&blueprint_mesh(&bp)), bp)
                });
                placed.push(Placed { mesh: *mesh, pos: p.pos, rot: Quat::from_rotation_y(p.yaw) });
                if p.kind == PropKind::Lamp {
                    add_lights(&mut lights, bp, p.pos, p.yaw);
                }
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

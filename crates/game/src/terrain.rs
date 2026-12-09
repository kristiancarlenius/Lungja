use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use engine::camera::Camera;
use engine::glam::{DVec3, Quat, Vec3, Vec4};
use engine::mesh::{MeshData, material as mat};
use engine::render::{MeshId, Renderer};
use worldgen::rng::{hash3, unit};
use worldgen::{Biome, WorldMap};

use crate::assets::{self, rgb};
use crate::props::{self, Tree};

const BASE_SIZE: f64 = 128.0;
const CELLS: usize = 32;
const ROOT_LEVEL: u8 = 4;
const SPLIT_FACTOR: f64 = 1.7;
const VEG_SPACING: f64 = 6.0;
const FULL_VEG_LEVEL: u8 = 1;
const LOW_VEG_LEVEL: u8 = 2;
const UPLOADS_PER_FRAME: usize = 6;
const EVICT_AFTER_FRAMES: u64 = 900;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct NodeKey {
    level: u8,
    x: i32,
    z: i32,
}

impl NodeKey {
    fn size(self) -> f64 {
        BASE_SIZE * (1u32 << self.level) as f64
    }

    fn origin(self) -> (f64, f64) {
        (self.x as f64 * self.size(), self.z as f64 * self.size())
    }

    fn children(self) -> [NodeKey; 4] {
        let (l, x, z) = (self.level - 1, self.x * 2, self.z * 2);
        [
            NodeKey { level: l, x, z },
            NodeKey { level: l, x: x + 1, z },
            NodeKey { level: l, x, z: z + 1 },
            NodeKey { level: l, x: x + 1, z: z + 1 },
        ]
    }

    fn distance(self, p: DVec3, ground: f64) -> f64 {
        let (ox, oz) = self.origin();
        let s = self.size();
        let dx = (ox - p.x).max(p.x - (ox + s)).max(0.0);
        let dz = (oz - p.z).max(p.z - (oz + s)).max(0.0);
        let dy = (p.y - ground).max(0.0);
        (dx * dx + dz * dz + dy * dy).sqrt()
    }
}

struct Node {
    terrain: MeshId,
    water: Option<MeshId>,
    last_used: u64,
}

struct Built {
    key: NodeKey,
    terrain: MeshData,
    water: MeshData,
}

/// Models scattered over the terrain, made once.
struct Protos {
    trees: HashMap<Tree, Vec<MeshData>>,
    rocks: Vec<MeshData>,
    mossy_rocks: Vec<MeshData>,
    snowy_rocks: Vec<MeshData>,
    logs: Vec<MeshData>,
    pine_low: MeshData,
    snowy_pine_low: MeshData,
    oak_low: MeshData,
}

/// How many variants of each tree and rock are made.
const VARIANTS: usize = 4;

impl Protos {
    fn new() -> Self {
        let trees = Tree::ALL.iter().map(|&t| (t, (0..VARIANTS).map(|v| props::tree(t, v as u64 * 7919 + 3)).collect())).collect();
        let rocks: Vec<MeshData> = (0..VARIANTS).map(|v| props::rock(1.0 + v as f32 * 0.35, v as u64 + 11)).collect();
        Self {
            trees,
            mossy_rocks: rocks.iter().map(|r| r.clone().with_overlay(mat::MOSS)).collect(),
            snowy_rocks: rocks.iter().map(|r| r.clone().with_overlay(mat::SNOW)).collect(),
            rocks,
            logs: (0..2).map(|v| props::log(3.2 + v as f32, v + 5).with_overlay(mat::MOSS)).collect(),
            pine_low: assets::pine_low().with_material(mat::LEAVES),
            snowy_pine_low: assets::pine_low().with_material(mat::LEAVES + mat::SNOW),
            oak_low: assets::oak_low().with_material(mat::LEAVES),
        }
    }
}

#[derive(Default, Clone, Copy)]
pub struct TerrainStats {
    pub cached: usize,
    pub drawn: usize,
    pub pending: usize,
}

/// Quadtree terrain: nodes closer to the camera split into finer children.
/// Meshes are built on worker threads and uploaded a few per frame.
pub struct Terrain {
    world: Arc<WorldMap>,
    roots: Vec<NodeKey>,
    nodes: HashMap<NodeKey, Node>,
    pending: HashSet<NodeKey>,
    jobs: Option<Sender<NodeKey>>,
    results: Receiver<Built>,
    max_in_flight: usize,
    ocean: MeshId,
    frame: u64,
    pub stats: TerrainStats,
}

impl Terrain {
    pub fn new(world: Arc<WorldMap>, renderer: &mut Renderer) -> Self {
        let protos = Arc::new(Protos::new());
        let (job_tx, job_rx) = channel::<NodeKey>();
        let (res_tx, res_rx) = channel::<Built>();
        let job_rx = Arc::new(Mutex::new(job_rx));
        let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).saturating_sub(2).clamp(1, 8);
        for i in 0..workers {
            let (rx, tx, world, protos) = (job_rx.clone(), res_tx.clone(), world.clone(), protos.clone());
            std::thread::Builder::new()
                .name(format!("terrain-{i}"))
                .spawn(move || {
                    loop {
                        let job = rx.lock().unwrap().recv();
                        let Ok(key) = job else { break };
                        let (terrain, water) = build_node(&world, &protos, key);
                        if tx.send(Built { key, terrain, water }).is_err() {
                            break;
                        }
                    }
                })
                .expect("spawn terrain worker");
        }

        let root_size = BASE_SIZE * (1u32 << ROOT_LEVEL) as f64;
        let count = (world.size() as f64 / root_size).ceil() as i32;
        let roots: Vec<NodeKey> = (0..count).flat_map(|z| (0..count).map(move |x| NodeKey { level: ROOT_LEVEL, x, z })).collect();

        let mut t = Self {
            world: world.clone(),
            roots: roots.clone(),
            nodes: HashMap::new(),
            pending: HashSet::new(),
            jobs: Some(job_tx),
            results: res_rx,
            max_in_flight: workers * 2,
            ocean: renderer.upload_mesh(&ocean_mesh()),
            frame: 0,
            stats: TerrainStats::default(),
        };
        for key in roots {
            let (terrain, water) = build_node(&world, &protos, key);
            t.install(renderer, Built { key, terrain, water });
        }
        t
    }

    fn install(&mut self, renderer: &mut Renderer, b: Built) {
        let terrain = renderer.upload_mesh(&b.terrain);
        let water = (!b.water.is_empty()).then(|| renderer.upload_mesh(&b.water));
        self.pending.remove(&b.key);
        if let Some(old) = self.nodes.insert(b.key, Node { terrain, water, last_used: self.frame }) {
            renderer.free_mesh(old.terrain);
            if let Some(w) = old.water {
                renderer.free_mesh(w);
            }
        }
    }

    pub fn update(&mut self, renderer: &mut Renderer, camera: &Camera) {
        self.frame += 1;
        for b in self.results.try_iter().take(UPLOADS_PER_FRAME).collect::<Vec<_>>() {
            self.install(renderer, b);
        }

        let ground = self.world.height_at(camera.pos.x, camera.pos.z).max(0.0) as f64;
        let mut draw = Vec::new();
        let mut want = Vec::new();
        for root in self.roots.clone() {
            self.select(root, camera.pos, ground, &mut draw, &mut want);
        }

        want.sort_by(|a, b| a.1.total_cmp(&b.1));
        if let Some(jobs) = &self.jobs {
            for (key, _) in want {
                if self.pending.len() >= self.max_in_flight {
                    break;
                }
                if self.pending.insert(key) {
                    let _ = jobs.send(key);
                }
            }
        }

        for key in &draw {
            let node = &self.nodes[key];
            let (ox, oz) = key.origin();
            let pos = DVec3::new(ox, 0.0, oz);
            if key.level <= FULL_VEG_LEVEL {
                renderer.draw(camera, node.terrain, pos, Quat::IDENTITY, Vec3::ONE, Vec4::ONE);
            } else {
                renderer.draw_no_shadow(camera, node.terrain, pos, Quat::IDENTITY, Vec3::ONE, Vec4::ONE);
            }
            if let Some(w) = node.water {
                renderer.draw_water(camera, w, pos, Vec4::ONE);
            }
        }
        let snap = DVec3::new((camera.pos.x / 1000.0).round() * 1000.0, 0.0, (camera.pos.z / 1000.0).round() * 1000.0);
        renderer.draw_water(camera, self.ocean, snap, Vec4::ONE);

        let frame = self.frame;
        let stale: Vec<NodeKey> = self
            .nodes
            .iter()
            .filter(|(k, n)| k.level < ROOT_LEVEL && frame - n.last_used > EVICT_AFTER_FRAMES)
            .map(|(k, _)| *k)
            .collect();
        for k in stale {
            if let Some(n) = self.nodes.remove(&k) {
                renderer.free_mesh(n.terrain);
                if let Some(w) = n.water {
                    renderer.free_mesh(w);
                }
            }
        }

        self.stats = TerrainStats { cached: self.nodes.len(), drawn: draw.len(), pending: self.pending.len() };
    }

    fn select(&mut self, key: NodeKey, cam: DVec3, ground: f64, draw: &mut Vec<NodeKey>, want: &mut Vec<(NodeKey, f64)>) {
        let dist = key.distance(cam, ground);
        if let Some(n) = self.nodes.get_mut(&key) {
            n.last_used = self.frame;
        }
        if key.level > 0 && dist < key.size() * SPLIT_FACTOR {
            let children = key.children();
            if children.iter().all(|c| self.nodes.contains_key(c)) {
                for c in children {
                    self.select(c, cam, ground, draw, want);
                }
                return;
            }
            for c in children {
                if !self.nodes.contains_key(&c) && !self.pending.contains(&c) {
                    want.push((c, c.distance(cam, ground)));
                }
            }
        }
        if self.nodes.contains_key(&key) {
            draw.push(key);
        } else if !self.pending.contains(&key) {
            want.push((key, dist));
        }
    }
}

impl Drop for Terrain {
    fn drop(&mut self) {
        self.jobs = None;
    }
}

fn ocean_mesh() -> MeshData {
    let mut m = MeshData::default();
    let s = 30_000.0;
    // Water vertex color: flow (red, green; 0.5 is still) and shore closeness (blue).
    let c = Vec3::new(0.5, 0.5, 0.0);
    m.quad(Vec3::new(-s, 0.0, s), Vec3::new(s, 0.0, s), Vec3::new(s, 0.0, -s), Vec3::new(-s, 0.0, -s), c);
    m
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn palette() -> [Vec3; Biome::ALL.len()] {
    Biome::ALL.map(|b| match b {
        Biome::Ocean | Biome::Lake => rgb(0xb5a77a),
        _ => rgb(b.info().color) * 1.12,
    })
}

/// Bilinear blend of the biome colors around a point, so borders are soft instead of blocky.
fn blended_color(world: &WorldMap, pal: &[Vec3], x: f64, z: f64) -> Vec3 {
    let cell = world.cfg.cell as f64;
    let max = (world.n - 1) as f64 - 0.001;
    let gx = (x / cell).clamp(0.0, max);
    let gz = (z / cell).clamp(0.0, max);
    let (i, j) = (gx as usize, gz as usize);
    let (fx, fz) = ((gx - i as f64) as f32, (gz - j as f64) as f32);
    let c = |i: usize, j: usize| pal[world.biome[world.idx(i, j)] as usize];
    let top = c(i, j).lerp(c(i + 1, j), fx);
    let bot = c(i, j + 1).lerp(c(i + 1, j + 1), fx);
    top.lerp(bot, fz)
}

/// Color and surface material of a ground triangle.
fn ground_surface(world: &WorldMap, pal: &[Vec3], x: f64, z: f64, y: f32, normal_y: f32, h: u64) -> (Vec3, f32) {
    let jx = x + (unit(h.rotate_left(11)) as f64 - 0.5) * 7.0;
    let jz = z + (unit(h.rotate_left(37)) as f64 - 0.5) * 7.0;
    let mut c = blended_color(world, pal, jx, jz);
    let biome = world.biome_at(jx, jz);
    let mut m = match biome {
        Biome::Swamp => mat::SWAMP,
        Biome::Badlands => mat::DIRT,
        Biome::Tundra => mat::MOSS_GROUND,
        Biome::Beach => mat::SAND,
        Biome::Alpine => mat::ROCK,
        Biome::Snow => mat::SNOW_GROUND,
        Biome::Ocean | Biome::Lake => mat::DIRT,
        _ => mat::GRASS,
    };
    let rock = rgb(0x7d776f);
    let steep = smoothstep(0.82, 0.62, normal_y);
    c = c.lerp(rock, steep);
    if steep > 0.5 {
        m = mat::ROCK;
    }
    // Snow on flat ground in snowy lands and on the high peaks.
    let snowline = world.cfg.max_height * 0.58;
    if (biome == Biome::Snow || y > snowline + (unit(h.rotate_left(5)) - 0.5) * 30.0) && normal_y > 0.6 {
        c = rgb(0xf2f5f8);
        m = mat::SNOW_GROUND;
    }
    if world.water_at(x, z).is_some_and(|w| y < w + 0.3) {
        c = c.lerp(rgb(0x8c7d5a), 0.7);
        m = mat::DIRT;
    }
    if y < 1.5 {
        c = c.lerp(rgb(0xd8c890), smoothstep(1.5, 0.3, y));
        if y < 0.9 {
            m = mat::SAND;
        }
    }
    (c * (0.92 + 0.16 * unit(h)), m)
}

fn build_node(world: &WorldMap, protos: &Protos, key: NodeKey) -> (MeshData, MeshData) {
    let (ox, oz) = key.origin();
    let size = key.size();
    let step = size / CELLS as f64;
    let n = CELLS + 1;
    let seed = world.cfg.seed;
    let pal = palette();

    let mut heights = vec![0.0f32; n * n];
    let mut waters = vec![None; n * n];
    for j in 0..n {
        for i in 0..n {
            let (x, z) = (ox + i as f64 * step, oz + j as f64 * step);
            heights[j * n + i] = world.height_at(x, z);
            waters[j * n + i] = world.water_at(x, z).filter(|w| *w > 0.05);
        }
    }
    let local = |i: usize, j: usize| Vec3::new((i as f64 * step) as f32, heights[j * n + i], (j as f64 * step) as f32);

    let mut m = MeshData::default();
    let mut water = MeshData::default();

    let holes = !world.dungeons.is_empty() && world.dungeons.iter().any(|d| d.plinth_distance(ox + size / 2.0, oz + size / 2.0) < size as f32);
    for j in 0..CELLS {
        for i in 0..CELLS {
            if holes {
                let corner = |ci: usize, cj: usize| world.terrain_hole(ox + ci as f64 * step, oz + cj as f64 * step);
                if corner(i, j) && corner(i + 1, j) && corner(i, j + 1) && corner(i + 1, j + 1) {
                    continue;
                }
            }
            let (a, b, c, d) = (local(i, j + 1), local(i + 1, j + 1), local(i + 1, j), local(i, j));
            let tris = if (i + j) % 2 == 0 { [[a, b, c], [a, c, d]] } else { [[d, a, b], [d, b, c]] };
            for (t, tri) in tris.iter().enumerate() {
                let centroid = (tri[0] + tri[1] + tri[2]) / 3.0;
                let normal = (tri[1] - tri[0]).cross(tri[2] - tri[0]).normalize_or_zero();
                let (wx, wz) = (ox + centroid.x as f64, oz + centroid.z as f64);
                let hsh = hash3(seed ^ 0x7E44, (wx * 4.0) as i64, (wz * 4.0) as i64 + t as i64);
                let (color, material) = ground_surface(world, &pal, wx, wz, centroid.y, normal.y, hsh);
                let from = m.vertices.len();
                m.tri(tri[0], tri[1], tri[2], color);
                m.set_material_from(from, material);
            }

            let corners = [(i, j + 1), (i + 1, j + 1), (i + 1, j), (i, j)];
            let levels: Vec<Option<f32>> = corners.iter().map(|&(ci, cj)| waters[cj * n + ci]).collect();
            if levels.iter().all(Option::is_some) {
                let w: Vec<f32> = levels.iter().map(|l| l.unwrap()).collect();
                let wet = corners.iter().zip(&w).any(|(&(ci, cj), lvl)| heights[cj * n + ci] < *lvl);
                if wet {
                    let p = |k: usize| {
                        let (ci, cj) = corners[k];
                        Vec3::new((ci as f64 * step) as f32, w[k], (cj as f64 * step) as f32)
                    };
                    // Each corner carries its flow (downhill along the water surface) and how close the bank is.
                    let level = |ci: usize, cj: usize| waters[cj.min(n - 1) * n + ci.min(n - 1)];
                    let info = |k: usize| {
                        let (ci, cj) = corners[k];
                        let here = w[k];
                        let at = |di: i32, dj: i32| level((ci as i32 + di).max(0) as usize, (cj as i32 + dj).max(0) as usize).unwrap_or(here);
                        let (gx, gz) = ((at(1, 0) - at(-1, 0)) / (2.0 * step as f32), (at(0, 1) - at(0, -1)) / (2.0 * step as f32));
                        let slope = (gx * gx + gz * gz).sqrt();
                        let speed = (slope * 25.0).min(1.0);
                        let (fx, fz) = if slope > 1e-5 { (-gx / slope * speed, -gz / slope * speed) } else { (0.0, 0.0) };
                        let depth = here - heights[cj * n + ci];
                        let shore = (1.0 - depth / 1.6).clamp(0.0, 1.0);
                        Vec3::new(0.5 + 0.5 * fx, 0.5 + 0.5 * fz, shore)
                    };
                    let from = water.vertices.len();
                    water.quad(p(0), p(1), p(2), p(3), Vec3::ZERO);
                    // quad(a, b, c, d) makes triangles a b c and a c d.
                    for (v, k) in water.vertices[from..].iter_mut().zip([0, 1, 2, 0, 2, 3]) {
                        v.color = info(k).into();
                    }
                }
            }
        }
    }

    add_skirts(&mut m, &local, step as f32);

    if key.level <= LOW_VEG_LEVEL {
        add_vegetation(world, protos, key, &mut m);
    }
    (m, water)
}

fn add_skirts(m: &mut MeshData, local: &dyn Fn(usize, usize) -> Vec3, step: f32) {
    let depth = Vec3::Y * step * 1.5;
    let color = rgb(0x6a6052);
    let mut edge = |p: Vec3, q: Vec3| {
        m.quad(p, q, q - depth, p - depth, color);
        m.quad(q, p, p - depth, q - depth, color);
    };
    for k in 0..CELLS {
        edge(local(k, 0), local(k + 1, 0));
        edge(local(k, CELLS), local(k + 1, CELLS));
        edge(local(0, k), local(0, k + 1));
        edge(local(CELLS, k), local(CELLS, k + 1));
    }
}

fn add_vegetation(world: &WorldMap, protos: &Protos, key: NodeKey, m: &mut MeshData) {
    let (ox, oz) = key.origin();
    let size = key.size();
    let seed = world.cfg.seed ^ 0x7EE5;
    let full = key.level <= FULL_VEG_LEVEL;
    let (g0x, g0z) = ((ox / VEG_SPACING).floor() as i64, (oz / VEG_SPACING).floor() as i64);
    let count = (size / VEG_SPACING).ceil() as i64;
    let [sx, _, sz] = world.spawn;
    let (sx, sz) = (sx as f64, sz as f64);

    for gz in g0z..g0z + count {
        for gx in g0x..g0x + count {
            let h = hash3(seed, gx, gz);
            let jx = unit(h.rotate_left(13)) as f64;
            let jz = unit(h.rotate_left(29)) as f64;
            let (x, z) = ((gx as f64 + jx) * VEG_SPACING, (gz as f64 + jz) * VEG_SPACING);
            if x < ox || z < oz || x >= ox + size || z >= oz + size || !world.in_bounds(x, z) {
                continue;
            }
            if (x - sx).powi(2) + (z - sz).powi(2) < 45.0 * 45.0 || world.keeps_clear(x, z) || world.dungeons.iter().any(|d| d.plinth_distance(x, z) < 8.0) {
                continue;
            }
            let biome = world.biome_at(x, z);
            let info = biome.info();
            let roll = unit(h);
            let y = world.height_at(x, z);
            if y < 0.5 || world.water_at(x, z).is_some_and(|w| w > y - 0.5) {
                continue;
            }
            let slope = ((world.height_at(x + 1.0, z) - world.height_at(x - 1.0, z)).abs()
                + (world.height_at(x, z + 1.0) - world.height_at(x, z - 1.0)).abs())
                * 0.5;

            let pick = |salt: u32| unit(h.rotate_left(salt));
            let variant = (h % VARIANTS as u64) as usize;
            let cold = matches!(biome, Biome::Snow | Biome::Tundra | Biome::Alpine) || (biome == Biome::Taiga && y > world.cfg.max_height * 0.35);
            let proto = if roll < info.tree_density {
                if slope > 0.9 {
                    continue;
                }
                let kind = match biome {
                    Biome::Swamp => if pick(41) < 0.55 { Tree::Willow } else { Tree::Dead },
                    Biome::Badlands | Biome::Steppe => if pick(41) < 0.6 { Tree::Dead } else { Tree::Bush },
                    Biome::Tundra => if pick(41) < 0.3 { Tree::Dead } else { Tree::SnowyPine },
                    _ if cold => Tree::SnowyPine,
                    _ if pick(41) < info.pine_share => Tree::Pine,
                    Biome::Forest | Biome::Grassland => if pick(43) < 0.3 { Tree::Birch } else { Tree::Oak },
                    _ => Tree::Oak,
                };
                if full {
                    &protos.trees[&kind][variant]
                } else {
                    match kind {
                        Tree::Pine => &protos.pine_low,
                        Tree::SnowyPine => &protos.snowy_pine_low,
                        Tree::Dead | Tree::Bush => continue,
                        _ => &protos.oak_low,
                    }
                }
            } else if full && roll < info.tree_density * 1.12 && matches!(biome, Biome::Forest | Biome::Taiga) {
                &protos.logs[variant % protos.logs.len()]
            } else if roll < info.tree_density + info.rock_density {
                let rocks = if cold {
                    &protos.snowy_rocks
                } else if matches!(biome, Biome::Forest | Biome::Taiga | Biome::Swamp) || pick(47) < 0.25 {
                    &protos.mossy_rocks
                } else {
                    &protos.rocks
                };
                &rocks[variant]
            } else if full && roll < info.tree_density + info.rock_density + info.bush_density {
                &protos.trees[&Tree::Bush][variant]
            } else {
                continue;
            };

            let scale = 0.7 + unit(h.rotate_left(7)) * 0.7;
            let rot = Quat::from_rotation_y(unit(h.rotate_left(53)) * std::f32::consts::TAU);
            let tint = Vec3::splat(0.85 + unit(h.rotate_left(19)) * 0.3);
            let offset = Vec3::new((x - ox) as f32, y - 0.15, (z - oz) as f32);
            m.append_transformed(proto, rot, scale, offset, tint);
        }
    }
}

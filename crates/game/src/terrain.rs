use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use engine::camera::Camera;
use engine::glam::{DVec2, DVec3, Quat, Vec3, Vec4};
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
/// The finest nodes (full trees, bushes and logs) only come in close; further out the next level's low trees do.
const FINEST_SPLIT: f64 = 0.35;
/// Nodes at this level and finer get full trees, bushes and logs; coarser ones low trees and rocks only.
const FULL_VEG_LEVEL: u8 = 0;
const LOW_VEG_LEVEL: u8 = 2;
const UPLOADS_PER_FRAME: usize = 6;
/// Full detail nodes within this many meters of the camera cast shadows.
const SHADOW_NODES: f64 = 40.0;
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
    pine_far: MeshData,
    snowy_pine_far: MeshData,
    oak_far: MeshData,
}

/// How many variants of each tree and rock are made.
const VARIANTS: usize = worldgen::flora::VARIANTS;

impl Protos {
    fn new() -> Self {
        let trees = Tree::ALL.iter().map(|&t| (t, (0..VARIANTS).map(|v| props::tree(t, v as u64 * 7919 + 3)).collect())).collect();
        let rocks: Vec<MeshData> = (0..VARIANTS).map(|v| props::rock(worldgen::flora::rock_size(v), v as u64 + 11)).collect();
        Self {
            trees,
            mossy_rocks: rocks.iter().map(|r| r.clone().with_overlay(mat::MOSS)).collect(),
            snowy_rocks: rocks.iter().map(|r| r.clone().with_overlay(mat::SNOW)).collect(),
            rocks,
            logs: (0..2).map(|v| props::log(worldgen::flora::log_length(v as usize), v + 5).with_overlay(mat::MOSS)).collect(),
            pine_low: assets::bark_trunks(assets::pine_low().with_material(mat::LEAVES)),
            snowy_pine_low: assets::bark_trunks(assets::pine_low().with_material(mat::LEAVES + mat::SNOW)),
            oak_low: assets::bark_trunks(assets::oak_low().with_material(mat::LEAVES)),
            pine_far: assets::bark_trunks(assets::pine_far().with_material(mat::LEAVES)),
            snowy_pine_far: assets::bark_trunks(assets::pine_far().with_material(mat::LEAVES + mat::SNOW)),
            oak_far: assets::bark_trunks(assets::oak_far().with_material(mat::LEAVES)),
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
    /// Grass tufts near the camera, in chunks: mesh (None where nothing grows) and the frame it was last drawn.
    grass: HashMap<(i32, i32), (Option<MeshId>, u64)>,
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
            grass: HashMap::new(),
        };
        for key in roots {
            let (terrain, water) = build_node(&world, &protos, key);
            t.install(renderer, Built { key, terrain, water });
        }
        t
    }

    /// Builds grass chunks around the camera a few at a time, draws them, and drops ones left far behind.
    fn grass(&mut self, renderer: &mut Renderer, camera: &Camera) {
        let (cx, cz) = ((camera.pos.x / GRASS_CHUNK).floor() as i32, (camera.pos.z / GRASS_CHUNK).floor() as i32);
        let reach = (GRASS_RADIUS / GRASS_CHUNK).ceil() as i32;
        let mut built = 0;
        let pal = palette();
        for dz in -reach..=reach {
            for dx in -reach..=reach {
                let key = (cx + dx, cz + dz);
                let center = DVec3::new((key.0 as f64 + 0.5) * GRASS_CHUNK, camera.pos.y, (key.1 as f64 + 0.5) * GRASS_CHUNK);
                let dist = center.with_y(0.0).distance(camera.pos.with_y(0.0));
                if dist > GRASS_RADIUS + GRASS_CHUNK * 0.7 {
                    continue;
                }
                if !self.grass.contains_key(&key) {
                    if built >= 2 {
                        continue;
                    }
                    built += 1;
                    let m = grass_chunk(&self.world, &pal, key, dist > GRASS_RADIUS * 0.6);
                    let mesh = (!m.is_empty()).then(|| renderer.upload_mesh(&m));
                    self.grass.insert(key, (mesh, self.frame));
                }
                let entry = self.grass.get_mut(&key).expect("just inserted");
                entry.1 = self.frame;
                if let Some(mesh) = entry.0 {
                    let pos = DVec3::new(key.0 as f64 * GRASS_CHUNK, 0.0, key.1 as f64 * GRASS_CHUNK);
                    renderer.draw_no_shadow(camera, mesh, pos, Quat::IDENTITY, Vec3::ONE, Vec4::ONE);
                }
            }
        }
        let frame = self.frame;
        let old: Vec<(i32, i32)> = self.grass.iter().filter(|(_, v)| frame - v.1 > 120).map(|(k, _)| *k).collect();
        for k in old {
            if let Some((Some(mesh), _)) = self.grass.remove(&k) {
                renderer.free_mesh(mesh);
            }
        }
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
            // Trees only cast shadows close by: the shadow map is too coarse for far ones to show anyway.
            if key.level <= FULL_VEG_LEVEL && key.distance(camera.pos, ground) < SHADOW_NODES {
                renderer.draw(camera, node.terrain, pos, Quat::IDENTITY, Vec3::ONE, Vec4::ONE);
            } else {
                renderer.draw_no_shadow(camera, node.terrain, pos, Quat::IDENTITY, Vec3::ONE, Vec4::ONE);
            }
            if let Some(w) = node.water {
                renderer.draw_water(camera, w, pos, Vec4::ONE);
            }
        }
        self.grass(renderer, camera);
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
        let split = if key.level == 1 { FINEST_SPLIT } else { SPLIT_FACTOR };
        if key.level > 0 && dist < key.size() * split {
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
    if let Some(w) = world.water_level(x, z) {
        // Wet ground eases in toward the waterline.
        c = c.lerp(rgb(0x8c7d5a), 0.7 * smoothstep(w + 0.45, w + 0.05, y));
        if y < w + 0.15 {
            m = mat::DIRT;
        }
    }
    if y < 1.5 {
        c = c.lerp(rgb(0xd8c890), smoothstep(1.5, 0.3, y));
        if y < 0.9 {
            m = mat::SAND;
        }
    }
    (c * (0.92 + 0.16 * unit(h)), m)
}

const GRASS_CHUNK: f64 = 16.0;
const GRASS_RADIUS: f64 = 46.0;

/// Tufts of grass over a chunk, wherever the ground is grassy and nothing is built: a few blades each, colored like
/// the ground under them, lit as if they were the ground (their normals point up). Sparser when `far`.
fn grass_chunk(world: &WorldMap, pal: &[Vec3], key: (i32, i32), far: bool) -> MeshData {
    let mut m = MeshData::default();
    let (ox, oz) = (key.0 as f64 * GRASS_CHUNK, key.1 as f64 * GRASS_CHUNK);
    let spacing = if far { 0.9 } else { 0.55 };
    let n = (GRASS_CHUNK / spacing) as i32;
    let seed = world.cfg.seed ^ 0x6A55;
    for j in 0..n {
        for i in 0..n {
            let h = hash3(seed, key.0 as i64 * 1000 + i as i64, key.1 as i64 * 1000 + j as i64);
            let x = ox + (i as f64 + unit(h.rotate_left(7)) as f64) * spacing;
            let z = oz + (j as f64 + unit(h.rotate_left(19)) as f64) * spacing;
            let density = match world.biome_at(x, z) {
                Biome::Grassland => 0.95,
                Biome::Steppe => 0.75,
                Biome::Forest => 0.6,
                Biome::Swamp => 0.55,
                Biome::Taiga => 0.4,
                Biome::Tundra => 0.35,
                Biome::Alpine => 0.2,
                Biome::Badlands | Biome::Beach => 0.08,
                _ => 0.0,
            };
            // Thicker and thinner patches.
            let patch = unit(hash3(seed ^ 0x1F, (x / 5.0) as i64, (z / 5.0) as i64)) * 0.5 + 0.5;
            if unit(h) > density * patch || world.keeps_clear(x, z) || world.water_at(x, z).is_some() || world.flat_influence(x, z) > 0.3 {
                continue;
            }
            let y = world.height_at(x, z);
            let slope = world.height_at(x + 0.5, z) - y;
            if slope.abs() > 0.35 {
                continue;
            }
            let (ground, material) = ground_surface(world, pal, x, z, y, 0.95, h);
            if material != mat::GRASS && material != mat::MOSS_GROUND && material != mat::SWAMP {
                continue;
            }
            let at = Vec3::new((x - ox) as f32, y, (z - oz) as f32);
            // Open plains grow tall grass; under trees and up high it stays short.
            let plain = match world.biome_at(x, z) {
                Biome::Grassland => 1.0,
                Biome::Steppe => 0.7,
                _ => 0.0,
            } * (0.6 + 0.4 * patch);
            let tall = (0.22 + unit(h.rotate_left(29)) * 0.3) * (1.0 + plain * 1.6);
            let blades = 3 + (h % 3) as usize + (plain * 1.8) as usize;
            let width = 0.025 + 0.02 * plain;
            let dry = unit(h.rotate_left(41)) * (1.0 + plain * 0.4);
            for b in 0..blades {
                let a = (b as f32 / blades as f32 + unit(h.rotate_left(3 + b as u32 * 5)) * 0.3) * std::f32::consts::TAU;
                let dir = Vec3::new(a.cos(), 0.0, a.sin());
                let side = Vec3::new(-dir.z, 0.0, dir.x) * width;
                let lean = dir * tall * (0.25 + 0.3 * unit(h.rotate_left(13 + b as u32)));
                let top = at + Vec3::Y * tall * (0.75 + 0.25 * unit(h.rotate_left(23 + b as u32))) + lean;
                let base = at + dir * 0.03;
                let tone = ground * (1.05 + 0.25 * dry) * Vec3::new(1.0 + 0.15 * dry, 1.0, 1.0 - 0.2 * dry);
                let from = m.vertices.len();
                m.tri(base - side, base + side, top, tone);
                m.tri(base + side, base - side, top, tone);
                for (k, v) in m.vertices[from..].iter_mut().enumerate() {
                    v.material = mat::SWAY;
                    if k % 3 == 2 {
                        v.mark[0] = tall;
                    }
                }
            }
        }
    }
    for v in &mut m.vertices {
        v.normal = [0.0, 1.0, 0.0];
    }
    m.append(&ground_cover(world, key, ox, oz));
    m
}

/// Small things lying about over a grass chunk, by biome and in patches: pebbles and stones, fallen leaves and twigs
/// and ferns and mushrooms under the trees, flowers in meadows, shells on beaches.
fn ground_cover(world: &WorldMap, key: (i32, i32), ox: f64, oz: f64) -> MeshData {
    let mut m = MeshData::default();
    let seed = world.cfg.seed ^ 0xC0EE;
    let spacing = 2.0;
    let n = (GRASS_CHUNK / spacing) as i32;
    for j in 0..n {
        for i in 0..n {
            let h = hash3(seed, key.0 as i64 * 100 + i as i64, key.1 as i64 * 100 + j as i64);
            let x = ox + (i as f64 + unit(h.rotate_left(7)) as f64) * spacing;
            let z = oz + (j as f64 + unit(h.rotate_left(19)) as f64) * spacing;
            if world.keeps_clear(x, z) || world.water_at(x, z).is_some() || world.flat_influence(x, z) > 0.3 {
                continue;
            }
            let biome = world.biome_at(x, z);
            let y = world.height_at(x, z);
            let at = Vec3::new((x - ox) as f32, y, (z - oz) as f32);
            let mut r = worldgen::rng::Rng::new(h);
            // Patches: thick in some places, none in others.
            let patch = |salt: u64, scale: f64| unit(hash3(seed ^ salt, (x / scale).floor() as i64, (z / scale).floor() as i64));
            let roll = r.f32();
            let (stones, leaves, ferns, shrooms, flowers) = match biome {
                Biome::Forest => (0.06, 0.45, 0.16, 0.05, 0.03),
                Biome::Taiga => (0.08, 0.2, 0.1, 0.04, 0.0),
                Biome::Swamp => (0.03, 0.15, 0.14, 0.07, 0.0),
                Biome::Grassland => (0.05, 0.0, 0.0, 0.01, 0.2),
                Biome::Steppe => (0.12, 0.0, 0.0, 0.0, 0.06),
                Biome::Tundra | Biome::Alpine => (0.22, 0.0, 0.0, 0.0, 0.03),
                Biome::Badlands => (0.25, 0.0, 0.0, 0.0, 0.0),
                Biome::Beach => (0.1, 0.0, 0.0, 0.0, 0.0),
                _ => (0.0, 0.0, 0.0, 0.0, 0.0),
            };
            let mut acc = 0.0;
            let mut pick = |p: f32| {
                acc += p;
                roll < acc
            };
            if pick(stones * (0.4 + patch(1, 9.0) * 1.2)) {
                pebbles(&mut m, at, &mut r, biome == Biome::Beach);
            } else if pick(leaves * patch(2, 7.0) * 1.6) {
                fallen_leaves(&mut m, at, &mut r);
            } else if pick(ferns * (patch(3, 11.0) * 1.8)) {
                fern(&mut m, at, &mut r);
            } else if pick(shrooms * patch(4, 6.0) * 2.0) {
                mushrooms(&mut m, at, &mut r);
            } else if pick(flowers * (patch(5, 14.0) * 2.0).powi(2)) {
                flower_clump(&mut m, at, &mut r);
            }
        }
    }
    m
}

fn pebbles(m: &mut MeshData, at: Vec3, r: &mut worldgen::rng::Rng, beach: bool) {
    let count = 1 + r.below(4);
    for k in 0..count {
        let size = if k == 0 { r.range(0.08, 0.28) } else { r.range(0.04, 0.12) };
        let off = Vec3::new(r.range(-0.5, 0.5), -size * 0.35, r.range(-0.5, 0.5));
        let tone = if beach { [0xd8d0c0, 0xa8a090, 0x8a8478][r.below(3)] } else { [0x7a746c, 0x8a8278, 0x6a6660, 0x948a7a][r.below(4)] };
        let stone = props::lumpy(MeshData::icosphere(1.0, rgb(tone) * r.range(0.85, 1.1)), 0.3, r.next_u64()).scaled(Vec3::new(size, size * r.range(0.5, 0.8), size * r.range(0.8, 1.2)));
        props::place(m, stone, mat::ROCK, Quat::from_rotation_y(r.range(0.0, 6.0)), at + off);
    }
}

fn fallen_leaves(m: &mut MeshData, at: Vec3, r: &mut worldgen::rng::Rng) {
    let colors = [0x8a5a2a, 0xa86a28, 0xc8a040, 0x6a4a2a, 0x7a7a3a, 0x9a3a1a];
    for _ in 0..8 + r.below(8) {
        let p = at + Vec3::new(r.range(-0.9, 0.9), 0.03, r.range(-0.9, 0.9));
        let rot = Quat::from_rotation_y(r.range(0.0, 6.3)) * Quat::from_rotation_x(r.range(-0.25, 0.25));
        let c = rgb(colors[r.below(colors.len())]) * r.range(0.8, 1.1);
        let s = r.range(0.05, 0.09);
        let (a, b, cc, d) = (rot * Vec3::new(0.0, 0.0, -s * 1.4), rot * Vec3::new(s, 0.0, 0.0), rot * Vec3::new(0.0, 0.0, s * 1.4), rot * Vec3::new(-s, 0.0, 0.0));
        m.quad(p + a, p + b, p + cc, p + d, c);
        m.quad(p + d, p + cc, p + b, p + a, c);
    }
    if r.chance(0.35) {
        // A twig.
        let a = at + Vec3::new(r.range(-0.6, 0.6), 0.03, r.range(-0.6, 0.6));
        let dir = Quat::from_rotation_y(r.range(0.0, 6.3)) * Vec3::Z;
        props::limb(m, a, a + dir * r.range(0.3, 0.7) + Vec3::Y * 0.02, 0.018, 0.01, 4, rgb(0x5a4430), mat::BARK);
    }
}

fn fern(m: &mut MeshData, at: Vec3, r: &mut worldgen::rng::Rng) {
    let green = rgb([0x3e6a2a, 0x4a7a30, 0x56802e][r.below(3)]);
    let fronds = 5 + r.below(4);
    let size = r.range(0.45, 0.85);
    for k in 0..fronds {
        let a = k as f32 / fronds as f32 * std::f32::consts::TAU + r.range(-0.3, 0.3);
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let side = Vec3::new(-out.z, 0.0, out.x);
        // An arching frond in four steps, narrowing to its tip.
        let mut prev = at;
        let mut prev_w = 0.02;
        for s in 1..=4 {
            let t = s as f32 / 4.0;
            let p = at + out * size * t + Vec3::Y * size * (0.9 * t - 0.75 * t * t);
            let w = 0.12 * size * (1.0 - t * 0.85) * (t * 3.0).min(1.0);
            let c = green * (0.85 + 0.25 * t);
            m.quad(prev - side * prev_w, prev + side * prev_w, p + side * w, p - side * w, c);
            m.quad(p - side * w, p + side * w, prev + side * prev_w, prev - side * prev_w, c);
            prev = p;
            prev_w = w;
        }
    }
    let from = m.vertices.len() - fronds * 4 * 12;
    for v in &mut m.vertices[from..] {
        v.normal = [0.0, 1.0, 0.0];
    }
}

fn mushrooms(m: &mut MeshData, at: Vec3, r: &mut worldgen::rng::Rng) {
    let caps = [0x8a5a3a, 0xb8865a, 0xa83a2a, 0xd8c8a8];
    let cap = rgb(caps[r.below(caps.len())]);
    for _ in 0..1 + r.below(4) {
        let p = at + Vec3::new(r.range(-0.3, 0.3), 0.0, r.range(-0.3, 0.3));
        let h = r.range(0.05, 0.14);
        let w = r.range(0.04, 0.09);
        props::limb(m, p, p + Vec3::Y * h, w * 0.3, w * 0.25, 5, rgb(0xe8e0d0), mat::PLAIN);
        props::place(m, MeshData::frustum(7, w, w * 0.2, w * 0.7, cap * r.range(0.85, 1.1)), mat::PLAIN, Quat::IDENTITY, p + Vec3::Y * h * 0.9);
    }
}

fn flower_clump(m: &mut MeshData, at: Vec3, r: &mut worldgen::rng::Rng) {
    let petals = [0xf0e8f0, 0xe8c840, 0xb890e0, 0xe86a7a, 0x7a9ae8];
    let main = petals[r.below(petals.len())];
    let from = m.vertices.len();
    for k in 0..6 + r.below(8) {
        let p = at + Vec3::new(r.range(-0.5, 0.5), 0.0, r.range(-0.5, 0.5));
        let h = r.range(0.2, 0.45);
        let top = p + Vec3::new(r.range(-0.05, 0.05), h, r.range(-0.05, 0.05));
        props::limb(m, p, top, 0.008, 0.006, 3, rgb(0x4a7a35), mat::LEAVES);
        let c = if k % 5 == 0 { petals[r.below(petals.len())] } else { main };
        let head = MeshData::icosphere(r.range(0.025, 0.045), rgb(c)).scaled(Vec3::new(1.0, 0.55, 1.0));
        m.append(&head.translated(top));
    }
    for v in &mut m.vertices[from..] {
        v.normal = [0.0, 1.0, 0.0];
    }
}

fn build_node(world: &WorldMap, protos: &Protos, key: NodeKey) -> (MeshData, MeshData) {
    let (ox, oz) = key.origin();
    let size = key.size();
    // The nearest level is finer, so the small rises and dips of the ground show.
    let cells = if key.level == 0 { CELLS * 2 } else { CELLS };
    let step = size / cells as f64;
    let n = cells + 1;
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

    let holes = world.hole_distance(ox + size / 2.0, oz + size / 2.0) < size as f32;
    // Color and material of the cells along the node's edge, for its skirts.
    let mut edge_style: HashMap<(usize, usize), (Vec3, f32)> = HashMap::new();
    for j in 0..cells {
        for i in 0..cells {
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
                set_marks(world, &mut m, from, ox, oz, step);
                if i == 0 || j == 0 || i == cells - 1 || j == cells - 1 {
                    edge_style.insert((i, j), (color, material));
                }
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

    add_skirts(world, &mut m, &local, step as f32, cells, ox, oz, &edge_style);

    if key.level <= LOW_VEG_LEVEL {
        add_vegetation(world, protos, key, &mut m);
    }
    (m, water)
}

/// Paints the ground marks (roads, paths, plazas) near the last triangle into its vertices: the frames of the two
/// marks nearest its middle. The shader turns them into road per pixel.
fn set_marks(world: &WorldMap, m: &mut MeshData, from: usize, ox: f64, oz: f64, step: f64) {
    let world_xz = |v: &engine::mesh::Vertex| DVec2::new(ox + v.pos[0] as f64, oz + v.pos[2] as f64);
    let c = m.vertices[from..].iter().map(world_xz).fold(DVec2::ZERO, |a, b| a + b) / (m.vertices.len() - from) as f64;
    let [a, b] = world.marks.two_nearest(c, step * 1.2 + 1.0);
    if a.is_none() {
        return;
    }
    for v in &mut m.vertices[from..] {
        let p = world_xz(v);
        v.mark = a.map_or([0.0; 4], |g| g.frame(p));
        v.mark2 = b.map_or([0.0; 4], |g| g.frame(p));
    }
}

/// Curtains hanging down from the node's edges, hiding the cracks between nodes of different detail. They take the
/// color, material and marks of the ground they hang from and are lit as if they were flat ground, so where a crack
/// shows them they pass for more of the same ground rather than a dark line.
#[allow(clippy::too_many_arguments)]
fn add_skirts(world: &WorldMap, m: &mut MeshData, local: &dyn Fn(usize, usize) -> Vec3, step: f32, cells: usize, ox: f64, oz: f64, style: &HashMap<(usize, usize), (Vec3, f32)>) {
    let depth = Vec3::Y * step * 1.5;
    let fallback = (rgb(0x6a6052), mat::DIRT);
    let mut edge = |p: Vec3, q: Vec3, cell: (usize, usize)| {
        let (color, material) = style.get(&cell).copied().unwrap_or(fallback);
        let from = m.vertices.len();
        m.quad(p, q, q - depth, p - depth, color);
        m.quad(q, p, p - depth, q - depth, color);
        m.set_material_from(from, material);
        for v in &mut m.vertices[from..] {
            v.normal = [0.0, 1.0, 0.0];
        }
        set_marks(world, m, from, ox, oz, step as f64);
    };
    let last = cells - 1;
    for k in 0..cells {
        edge(local(k, 0), local(k + 1, 0), (k, 0));
        edge(local(k, cells), local(k + 1, cells), (k, last));
        edge(local(0, k), local(0, k + 1), (0, k));
        edge(local(cells, k), local(cells, k + 1), (last, k));
    }
}

fn add_vegetation(world: &WorldMap, protos: &Protos, key: NodeKey, m: &mut MeshData) {
    use worldgen::flora::{self, Plant, RockKind, TreeKind};
    let (ox, oz) = key.origin();
    let size = key.size();
    let full = key.level <= FULL_VEG_LEVEL;
    let (g0x, g0z) = ((ox / flora::SPACING).floor() as i64, (oz / flora::SPACING).floor() as i64);
    let count = (size / flora::SPACING).ceil() as i64;
    for gz in g0z..g0z + count {
        for gx in g0x..g0x + count {
            let Some(g) = flora::at_cell(world, gx, gz) else { continue };
            if g.x < ox || g.z < oz || g.x >= ox + size || g.z >= oz + size {
                continue;
            }
            // Further out fewer trees are drawn, each a little bigger, so a forest still reads as a forest.
            let keep = match key.level {
                0 => 1.0,
                1 => 0.55,
                _ => 0.3,
            };
            let tree = matches!(g.plant, Plant::Tree(_));
            if tree && unit(hash3(world.cfg.seed ^ 0x7417, gx, gz)) > keep {
                continue;
            }
            let grow = if tree { 1.0 + (1.0 - keep) * 0.45 } else { 1.0 };
            let far = key.level >= 2;
            let tree = |k: TreeKind| match k {
                TreeKind::Oak => Tree::Oak,
                TreeKind::Pine => Tree::Pine,
                TreeKind::SnowyPine => Tree::SnowyPine,
                TreeKind::Birch => Tree::Birch,
                TreeKind::Willow => Tree::Willow,
                TreeKind::Dead => Tree::Dead,
            };
            let proto = match g.plant {
                Plant::Tree(k) if full => &protos.trees[&tree(k)][g.variant],
                Plant::Tree(TreeKind::Dead) => continue,
                Plant::Tree(TreeKind::Pine) if far => &protos.pine_far,
                Plant::Tree(TreeKind::SnowyPine) if far => &protos.snowy_pine_far,
                Plant::Tree(_) if far => &protos.oak_far,
                Plant::Tree(TreeKind::Pine) => &protos.pine_low,
                Plant::Tree(TreeKind::SnowyPine) => &protos.snowy_pine_low,
                Plant::Tree(_) => &protos.oak_low,
                Plant::Bush if full => &protos.trees[&Tree::Bush][g.variant],
                Plant::Log if full => &protos.logs[g.variant % protos.logs.len()],
                Plant::Bush | Plant::Log => continue,
                Plant::Rock(RockKind::Bare) => &protos.rocks[g.variant],
                Plant::Rock(RockKind::Mossy) => &protos.mossy_rocks[g.variant],
                Plant::Rock(RockKind::Snowy) => &protos.snowy_rocks[g.variant],
            };
            let rot = Quat::from_rotation_y(g.yaw);
            let offset = Vec3::new((g.x - ox) as f32, g.y - 0.15, (g.z - oz) as f32);
            m.append_transformed(proto, rot, g.scale * grow, offset, Vec3::splat(g.tint));
        }
    }
}

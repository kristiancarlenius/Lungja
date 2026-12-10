use std::cmp::Ordering;
use std::collections::{BinaryHeap, VecDeque};

use rayon::prelude::*;

use crate::biome::Biome;
use crate::map::{NO_WATER, WorldConfig, WorldMap};
use crate::noise::{Perlin, smoothstep};
use crate::rng::Rng;

pub type ProgressFn<'a> = &'a (dyn Fn(&str, f32) + Sync);

pub fn generate(cfg: WorldConfig, progress: ProgressFn) -> WorldMap {
    let n = cfg.grid();
    progress("Shaping land", 0.0);
    let mut height = shape_terrain(&cfg, n);

    progress("Eroding mountains", 0.08);
    erode(&mut height, n, &cfg, progress);

    progress("Simulating climate", 0.75);
    let temperature = temperature(&height, n, &cfg);
    let moisture = moisture(&height, n, &cfg);

    progress("Carving rivers and lakes", 0.82);
    let hydro = hydrology(&mut height, &moisture, n);

    progress("Assigning biomes", 0.92);
    let biome = biomes(&height, &hydro, &temperature, &moisture, n, &cfg);

    let mut map = WorldMap {
        detail: Perlin::new(cfg.seed ^ 0xDE7A),
        cfg,
        n,
        height,
        water: hydro.water,
        level: Vec::new(),
        river: hydro.river,
        temperature,
        moisture,
        biome,
        spawn: [0.0; 3],
        settlements: Vec::new(),
        dungeons: Vec::new(),
        strongholds: Vec::new(),
        cities: Vec::new(),
        warcamps: Vec::new(),
        coves: Vec::new(),
        marks: Default::default(),
        society: Default::default(),
    };
    map.spawn = find_spawn(&map);

    progress("Founding towns", 0.96);
    crate::settlement::generate(&mut map);
    progress("Digging crypts", 0.98);
    crate::dungeon::generate(&mut map);
    map.society = crate::society::generate(&map, progress);
    progress("Carving dwarven holds", 0.999);
    crate::hold::generate(&mut map);
    progress("Growing elven cities", 0.9995);
    crate::grove::generate(&mut map);
    progress("Raising orc strongholds", 0.9998);
    crate::warcamp::generate(&mut map);
    progress("Flooding goblin coves", 0.9999);
    crate::cove::generate(&mut map);
    map.marks = crate::marks::build(&map);
    flood_shallows(&mut map, &hydro.shallows);
    map.level = shore_levels(&map.water, n);
    progress("Done", 1.0);
    map
}

fn shape_terrain(cfg: &WorldConfig, n: usize) -> Vec<f32> {
    let s = cfg.seed;
    let shape = Perlin::new(s ^ 0x51);
    let warp = Perlin::new(s ^ 0x52);
    let hills = Perlin::new(s ^ 0x53);
    let mmask = Perlin::new(s ^ 0x54);
    let ridge = Perlin::new(s ^ 0x55);
    let max_h = cfg.max_height;
    let range = MountainRange::new(s);

    (0..n * n)
        .into_par_iter()
        .map(|k| {
            let u = (k % n) as f32 / n as f32;
            let v = (k / n) as f32 / n as f32;
            let pu = u + warp.fbm(u * 3.0, v * 3.0, 4) * 0.12;
            let pv = v + warp.fbm(u * 3.0 + 5.2, v * 3.0 + 1.3, 4) * 0.12;
            let (dx, dz) = (pu - 0.5, pv - 0.5);
            let d = (dx * dx + dz * dz).sqrt() * 2.0;

            let land = 0.55 + shape.fbm(pu * 2.5, pv * 2.5, 5) * 0.55 - smoothstep(0.55, 1.0, d) * 1.1;
            if land <= 0.0 {
                return land * 150.0;
            }
            let coast = smoothstep(0.0, 0.12, land);
            let low = land * 90.0 + hills.fbm(pu * 12.0, pv * 12.0, 4) * 18.0 * coast;
            let scattered = smoothstep(0.1, 0.45, mmask.fbm(pu * 2.2 + 3.1, pv * 2.2 - 7.4, 3));
            let mountains = scattered.max(range.mask(pu, pv)) * smoothstep(0.03, 0.25, land);
            let r = ridge.ridged(pu * 5.0, pv * 5.0, 6);
            low + r * r * max_h * mountains
        })
        .collect()
}

/// Every world gets at least one major range along a random segment through the island.
struct MountainRange {
    a: (f32, f32),
    b: (f32, f32),
    width: f32,
}

impl MountainRange {
    fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed ^ 0x3A7);
        let angle = rng.range(0.0, std::f32::consts::TAU);
        let (cx, cz) = (rng.range(0.35, 0.65), rng.range(0.35, 0.65));
        let len = rng.range(0.2, 0.32);
        let (dx, dz) = (angle.cos() * len, angle.sin() * len);
        Self { a: (cx - dx, cz - dz), b: (cx + dx, cz + dz), width: rng.range(0.06, 0.1) }
    }

    fn mask(&self, u: f32, v: f32) -> f32 {
        let (abx, abz) = (self.b.0 - self.a.0, self.b.1 - self.a.1);
        let t = (((u - self.a.0) * abx + (v - self.a.1) * abz) / (abx * abx + abz * abz)).clamp(0.0, 1.0);
        let (px, pz) = (self.a.0 + abx * t - u, self.a.1 + abz * t - v);
        let d = (px * px + pz * pz).sqrt();
        let taper = smoothstep(0.0, 0.25, t) * smoothstep(1.0, 0.75, t);
        (1.0 - smoothstep(self.width * 0.3, self.width, d)) * (0.4 + 0.6 * taper)
    }
}

/// Droplet based hydraulic erosion. Single threaded so the result is deterministic.
fn erode(height: &mut [f32], n: usize, cfg: &WorldConfig, progress: ProgressFn) {
    const INERTIA: f32 = 0.05;
    const CAPACITY: f32 = 6.0;
    const MIN_CAPACITY: f32 = 0.0005;
    const DEPOSIT: f32 = 0.3;
    const ERODE: f32 = 0.3;
    const EVAPORATE: f32 = 0.015;
    const GRAVITY: f32 = 4.0;
    const MAX_STEPS: usize = 80;
    const RADIUS: i32 = 3;

    let scale = cfg.max_height;
    for h in height.iter_mut() {
        *h /= scale;
    }

    let mut brush: Vec<(i32, i32, f32)> = Vec::new();
    for dz in -RADIUS..=RADIUS {
        for dx in -RADIUS..=RADIUS {
            let d = ((dx * dx + dz * dz) as f32).sqrt();
            if d <= RADIUS as f32 {
                brush.push((dx, dz, 1.0 - d / RADIUS as f32));
            }
        }
    }
    let total: f32 = brush.iter().map(|b| b.2).sum();
    for b in &mut brush {
        b.2 /= total;
    }

    let sample = |h: &[f32], x: f32, z: f32| -> (f32, f32, f32) {
        let (i, j) = (x as usize, z as usize);
        let (fx, fz) = (x - i as f32, z - j as f32);
        let k = j * n + i;
        let (a, b, c, d) = (h[k], h[k + 1], h[k + n], h[k + n + 1]);
        let gx = (b - a) * (1.0 - fz) + (d - c) * fz;
        let gz = (c - a) * (1.0 - fx) + (d - b) * fx;
        let hh = a * (1.0 - fx) * (1.0 - fz) + b * fx * (1.0 - fz) + c * (1.0 - fx) * fz + d * fx * fz;
        (hh, gx, gz)
    };

    let droplets = n * n / 2;
    let mut rng = Rng::new(cfg.seed ^ 0xE205);
    let limit = (n - 1 - RADIUS as usize) as f32;
    for drop in 0..droplets {
        if drop % (droplets / 50).max(1) == 0 {
            progress("Eroding mountains", 0.08 + 0.67 * drop as f32 / droplets as f32);
        }
        let mut x = rng.range(RADIUS as f32, limit);
        let mut z = rng.range(RADIUS as f32, limit);
        if height[z as usize * n + x as usize] <= 0.0 {
            continue;
        }
        let (mut dx, mut dz) = (0.0f32, 0.0f32);
        let (mut speed, mut water, mut sediment) = (1.0f32, 1.0f32, 0.0f32);

        for _ in 0..MAX_STEPS {
            let (i, j) = (x as usize, z as usize);
            let (fx, fz) = (x - i as f32, z - j as f32);
            let (h, gx, gz) = sample(height, x, z);
            dx = dx * INERTIA - gx * (1.0 - INERTIA);
            dz = dz * INERTIA - gz * (1.0 - INERTIA);
            let len = (dx * dx + dz * dz).sqrt();
            if len < 1e-9 {
                break;
            }
            dx /= len;
            dz /= len;
            x += dx;
            z += dz;
            if x < RADIUS as f32 || z < RADIUS as f32 || x >= limit || z >= limit {
                break;
            }
            let (nh, _, _) = sample(height, x, z);
            let dh = nh - h;
            let capacity = (-dh * speed * water * CAPACITY).max(MIN_CAPACITY);
            let k = j * n + i;

            if sediment > capacity || dh > 0.0 {
                let amount = if dh > 0.0 { dh.min(sediment) } else { (sediment - capacity) * DEPOSIT };
                sediment -= amount;
                height[k] += amount * (1.0 - fx) * (1.0 - fz);
                height[k + 1] += amount * fx * (1.0 - fz);
                height[k + n] += amount * (1.0 - fx) * fz;
                height[k + n + 1] += amount * fx * fz;
            } else {
                let amount = ((capacity - sediment) * ERODE).min(-dh);
                for &(bx, bz, w) in &brush {
                    let idx = (j as i32 + bz) as usize * n + (i as i32 + bx) as usize;
                    let delta = (amount * w).min(height[idx].max(0.0));
                    height[idx] -= delta;
                    sediment += delta;
                }
            }
            speed = (speed * speed - dh * GRAVITY).max(0.0).sqrt();
            water *= 1.0 - EVAPORATE;
        }
    }

    for h in height.iter_mut() {
        *h *= scale;
    }
}

fn temperature(height: &[f32], n: usize, cfg: &WorldConfig) -> Vec<f32> {
    let noise = Perlin::new(cfg.seed ^ 0x7E);
    (0..n * n)
        .into_par_iter()
        .map(|k| {
            let (u, v) = ((k % n) as f32 / n as f32, (k / n) as f32 / n as f32);
            let lat = -1.0 + 26.0 * v;
            lat + noise.fbm(u * 4.0, v * 4.0, 3) * 4.0 - height[k].max(0.0) * 0.024
        })
        .collect()
}

/// Wind blows from the west. Air picks up moisture over the sea and loses it over land,
/// most of all when pushed uphill, which leaves dry rain shadows east of mountains.
fn moisture(height: &[f32], n: usize, cfg: &WorldConfig) -> Vec<f32> {
    let cell = cfg.cell;
    let mut rain: Vec<f32> = (0..n)
        .into_par_iter()
        .flat_map_iter(|j| {
            let mut out = vec![0.0f32; n];
            let mut air = 1.0f32;
            let mut prev = 0.0f32;
            for i in 0..n {
                let h = height[j * n + i];
                if h <= 0.0 {
                    air = (air + 0.02).min(1.0);
                    out[i] = air * 0.003;
                } else {
                    let uphill = (h - prev).max(0.0) / cell;
                    let r = air * (0.0018 + uphill * 0.05).min(0.5);
                    air = (air - r + 0.0009).max(0.0);
                    out[i] = r;
                }
                prev = h.max(0.0);
            }
            out
        })
        .collect();

    for _ in 0..2 {
        rain = blur(&rain, n, 8);
    }
    let mut sorted: Vec<f32> = rain.iter().zip(height).filter(|(_, h)| **h > 0.0).map(|(r, _)| *r).collect();
    sorted.sort_by(f32::total_cmp);
    let p95 = sorted.get(sorted.len() * 92 / 100).copied().unwrap_or(1.0).max(1e-6);
    let noise = Perlin::new(cfg.seed ^ 0xA1);
    rain.par_iter_mut().enumerate().for_each(|(k, r)| {
        let (u, v) = ((k % n) as f32 / n as f32, (k / n) as f32 / n as f32);
        *r = (*r / p95 + noise.fbm(u * 6.0, v * 6.0, 3) * 0.15).clamp(0.0, 1.0);
    });
    rain
}

fn blur(src: &[f32], n: usize, r: usize) -> Vec<f32> {
    let w = (2 * r + 1) as f32;
    let horiz: Vec<f32> = (0..n)
        .into_par_iter()
        .flat_map_iter(|j| {
            let row = &src[j * n..(j + 1) * n];
            (0..n).map(move |i| {
                let (a, b) = (i.saturating_sub(r), (i + r).min(n - 1));
                row[a..=b].iter().sum::<f32>() / w
            })
        })
        .collect();
    let mut out = vec![0.0; n * n];
    out.par_chunks_mut(n).enumerate().for_each(|(j, row)| {
        let (a, b) = (j.saturating_sub(r), (j + r).min(n - 1));
        for (i, o) in row.iter_mut().enumerate() {
            *o = (a..=b).map(|jj| horiz[jj * n + i]).sum::<f32>() / w;
        }
    });
    out
}

pub(crate) struct Hydro {
    pub water: Vec<f32>,
    pub river: Vec<f32>,
    pub ocean: Vec<bool>,
    pub lake: Vec<bool>,
    /// Water level of the shallow cells around lakes, flooded at the end.
    pub shallows: Vec<f32>,
}

#[derive(PartialEq)]
struct Item(f32, u32);
impl Eq for Item {}
impl PartialOrd for Item {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Item {
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

const NEIGHBORS: [(i32, i32); 8] = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)];

/// Lakes: filled pits more than 0.8 m deep. Also the shallow rest of each lake's basin, with its water level: those
/// cells are flooded once the world is built (`flood_shallows`), so the water reaches the shore instead of stopping
/// where the bed gets shallow, without changing where anything was placed.
fn lakes(height: &[f32], filled: &[f32], ocean: &[bool], n: usize) -> (Vec<bool>, Vec<f32>) {
    let total = n * n;
    let wet: Vec<bool> = (0..total).map(|k| !ocean[k] && filled[k] - height[k] > 0.01).collect();
    let lake: Vec<bool> = (0..total).map(|k| !ocean[k] && filled[k] - height[k] > 0.8).collect();
    let mut shallows = vec![NO_WATER; total];
    let mut seen = vec![false; total];
    let mut basin = Vec::new();
    for start in 0..total {
        if !wet[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        basin.clear();
        basin.push(start);
        let mut deepest = 0.0f32;
        let mut next = 0;
        while next < basin.len() {
            let k = basin[next];
            next += 1;
            deepest = deepest.max(filled[k] - height[k]);
            let (i, j) = ((k % n) as i32, (k / n) as i32);
            for (di, dj) in NEIGHBORS {
                let (ni, nj) = (i + di, j + dj);
                if ni < 0 || nj < 0 || ni >= n as i32 || nj >= n as i32 {
                    continue;
                }
                let nk = nj as usize * n + ni as usize;
                if wet[nk] && !seen[nk] {
                    seen[nk] = true;
                    basin.push(nk);
                }
            }
        }
        if deepest > 0.8 {
            for &k in basin.iter().filter(|&&k| !lake[k]) {
                shallows[k] = filled[k];
            }
        }
    }
    (lake, shallows)
}

/// Floods the shallow edges of lakes, except where something was built or a road runs.
fn flood_shallows(map: &mut WorldMap, shallows: &[f32]) {
    let cell = map.cfg.cell as f64;
    for k in 0..shallows.len() {
        let w = shallows[k];
        if w <= NO_WATER || map.water[k] > NO_WATER || map.height[k] >= w {
            continue;
        }
        let (x, z) = ((k % map.n) as f64 * cell, (k / map.n) as f64 * cell);
        if map.flat_influence(x, z) > 0.0 || map.keeps_clear(x, z) {
            continue;
        }
        map.water[k] = w;
    }
}

/// Water level spread a few cells past every shore: level with the water for two cells, then sinking, so the ground
/// can ease its detail in toward the water and the shoreline follows the ground instead of the grid.
pub(crate) fn shore_levels(water: &[f32], n: usize) -> Vec<f32> {
    let mut level = water.to_vec();
    for pass in 1..=7 {
        let drop = if pass > 2 { 0.8 } else { 0.0 };
        let prev = level.clone();
        for j in 0..n {
            for i in 0..n {
                let k = j * n + i;
                if prev[k] > NO_WATER {
                    continue;
                }
                let mut low = f32::MAX;
                for (di, dj) in NEIGHBORS {
                    let (ni, nj) = (i as i32 + di, j as i32 + dj);
                    if ni < 0 || nj < 0 || ni >= n as i32 || nj >= n as i32 {
                        continue;
                    }
                    let w = prev[nj as usize * n + ni as usize];
                    if w > NO_WATER {
                        low = low.min(w);
                    }
                }
                if low < f32::MAX {
                    level[k] = low - drop;
                }
            }
        }
    }
    level
}

/// Priority flood from the map edge: fills pits into lakes, gives every cell a downstream
/// neighbor, then accumulates rainfall to find rivers and carves them.
fn hydrology(height: &mut [f32], moisture: &[f32], n: usize) -> Hydro {
    let total = n * n;
    let mut filled = height.to_vec();
    let mut visited = vec![false; total];
    let mut down = vec![u32::MAX; total];
    let mut order = Vec::with_capacity(total);
    let mut heap = BinaryHeap::new();

    for i in 0..n {
        for k in [i, (n - 1) * n + i, i * n, i * n + n - 1] {
            if !visited[k] {
                visited[k] = true;
                heap.push(Item(filled[k], k as u32));
            }
        }
    }
    while let Some(Item(h, k)) = heap.pop() {
        let k = k as usize;
        order.push(k);
        let (i, j) = ((k % n) as i32, (k / n) as i32);
        let eps = if h < 0.0 { 0.0 } else { 0.001 };
        for (di, dj) in NEIGHBORS {
            let (ni, nj) = (i + di, j + dj);
            if ni < 0 || nj < 0 || ni >= n as i32 || nj >= n as i32 {
                continue;
            }
            let nk = nj as usize * n + ni as usize;
            if visited[nk] {
                continue;
            }
            visited[nk] = true;
            filled[nk] = filled[nk].max(h + eps);
            down[nk] = k as u32;
            heap.push(Item(filled[nk], nk as u32));
        }
    }

    let ocean: Vec<bool> = (0..total).map(|k| height[k] < 0.0 && filled[k] <= 0.0).collect();
    let (lake, shallows) = lakes(height, &filled, &ocean, n);

    let mut acc: Vec<f32> = (0..total).map(|k| if ocean[k] { 0.0 } else { 0.3 + moisture[k] }).collect();
    for &k in order.iter().rev() {
        let d = down[k];
        if d != u32::MAX {
            acc[d as usize] += acc[k];
        }
    }

    let mut water = vec![NO_WATER; total];
    let mut river = vec![0.0f32; total];
    for k in 0..total {
        if ocean[k] {
            water[k] = 0.0;
        } else if lake[k] {
            water[k] = filled[k];
        }
    }

    let threshold = total as f32 * 0.0025;
    for k in 0..total {
        if ocean[k] || lake[k] || acc[k] < threshold {
            continue;
        }
        let strength = acc[k] / threshold;
        river[k] = strength;
        let depth = (0.8 + strength.sqrt() * 0.9).min(7.0);
        let surface = filled[k];
        height[k] = height[k].min(surface - depth);
        water[k] = water[k].max(surface - 0.4);
        if strength > 6.0 {
            let (i, j) = ((k % n) as i32, (k / n) as i32);
            for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (ni, nj) = (i + di, j + dj);
                if ni < 0 || nj < 0 || ni >= n as i32 || nj >= n as i32 {
                    continue;
                }
                let nk = nj as usize * n + ni as usize;
                if ocean[nk] || lake[nk] {
                    continue;
                }
                height[nk] = height[nk].min(surface - depth * 0.6);
                if height[nk] < surface - 0.4 {
                    water[nk] = water[nk].max(surface - 0.4);
                }
            }
        }
    }

    Hydro { water, river, ocean, lake, shallows }
}

fn biomes(height: &[f32], hydro: &Hydro, temp: &[f32], moist: &[f32], n: usize, cfg: &WorldConfig) -> Vec<Biome> {
    let total = n * n;
    let mut coast_dist = vec![u8::MAX; total];
    let mut queue = VecDeque::new();
    for k in 0..total {
        if hydro.ocean[k] {
            coast_dist[k] = 0;
            queue.push_back(k);
        }
    }
    while let Some(k) = queue.pop_front() {
        let d = coast_dist[k];
        if d >= 4 {
            continue;
        }
        let (i, j) = ((k % n) as i32, (k / n) as i32);
        for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (ni, nj) = (i + di, j + dj);
            if ni < 0 || nj < 0 || ni >= n as i32 || nj >= n as i32 {
                continue;
            }
            let nk = nj as usize * n + ni as usize;
            if coast_dist[nk] > d + 1 {
                coast_dist[nk] = d + 1;
                queue.push_back(nk);
            }
        }
    }

    let near_water = blur(&hydro.river.iter().zip(&hydro.lake).map(|(&r, &l)| if r > 0.0 || l { 1.0 } else { 0.0 }).collect::<Vec<_>>(), n, 3);
    let cell = cfg.cell;
    let alpine_line = cfg.max_height * 0.5;

    (0..total)
        .into_par_iter()
        .map(|k| {
            if hydro.ocean[k] {
                return Biome::Ocean;
            }
            if hydro.lake[k] {
                return Biome::Lake;
            }
            let (i, j) = (k % n, k / n);
            let h = height[k];
            let gx = height[j * n + (i + 1).min(n - 1)] - height[j * n + i.saturating_sub(1)];
            let gz = height[(j + 1).min(n - 1) * n + i] - height[j.saturating_sub(1) * n + i];
            let slope = (gx * gx + gz * gz).sqrt() / (2.0 * cell);
            let t = temp[k];
            let m = (moist[k] + near_water[k] * 0.3).min(1.0);

            if coast_dist[k] <= 3 && h < 3.0 && slope < 0.25 {
                Biome::Beach
            } else if t < -7.0 {
                Biome::Snow
            } else if h > alpine_line || (slope > 0.9 && h > 120.0) {
                if t < -3.0 { Biome::Snow } else { Biome::Alpine }
            } else if t < 2.0 {
                if m > 0.4 { Biome::Taiga } else { Biome::Tundra }
            } else if t < 8.0 {
                if m > 0.38 {
                    Biome::Taiga
                } else if m > 0.2 {
                    Biome::Grassland
                } else {
                    Biome::Steppe
                }
            } else if m > 0.62 && h < 60.0 && slope < 0.08 {
                Biome::Swamp
            } else if m > 0.45 {
                Biome::Forest
            } else if m > 0.27 {
                Biome::Grassland
            } else if t > 15.0 && m < 0.16 {
                Biome::Badlands
            } else {
                Biome::Steppe
            }
        })
        .collect()
}

fn find_spawn(map: &WorldMap) -> [f32; 3] {
    let n = map.n as i32;
    let c = n / 2;
    let good = |i: i32, j: i32| -> bool {
        if i < 2 || j < 2 || i >= n - 2 || j >= n - 2 {
            return false;
        }
        let k = map.idx(i as usize, j as usize);
        let h = map.height[k];
        if !matches!(map.biome[k], Biome::Grassland | Biome::Forest) || !(3.0..200.0).contains(&h) {
            return false;
        }
        for dj in -2..=2 {
            for di in -2..=2 {
                let nk = map.idx((i + di) as usize, (j + dj) as usize);
                if map.water[nk] > NO_WATER || (map.height[nk] - h).abs() > 3.0 {
                    return false;
                }
            }
        }
        true
    };
    for r in 0..c {
        for d in -r..=r {
            for (i, j) in [(c + d, c - r), (c + d, c + r), (c - r, c + d), (c + r, c + d)] {
                if good(i, j) {
                    let x = i as f32 * map.cfg.cell;
                    let z = j as f32 * map.cfg.cell;
                    return [x, map.height_at(x as f64, z as f64), z];
                }
            }
        }
    }
    let half = map.cfg.size / 2.0;
    [half, map.height_at(half as f64, half as f64).max(0.0), half]
}

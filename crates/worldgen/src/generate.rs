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
    one_continent(&mut height, n);

    progress("Eroding mountains", 0.08);
    erode(&mut height, n, &cfg, progress);
    one_continent(&mut height, n);

    progress("Simulating climate", 0.75);
    let temperature = temperature(&height, n, &cfg);
    let moisture = moisture(&height, n, &cfg);

    progress("Carving rivers and lakes", 0.82);
    let hydro = hydrology(&mut height, &moisture, n, &cfg);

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
        roads: Default::default(),
        society: Default::default(),
    };
    map.spawn = find_spawn(&map);

    progress("Founding towns", 0.96);
    crate::settlement::generate(&mut map);
    progress("Digging crypts", 0.98);
    crate::dungeon::generate(&mut map);
    map.society = crate::society::generate(&map, progress);
    progress("Founding cities", 0.9985);
    crate::settlement::found_cities(&mut map);
    progress("Carving dwarven holds", 0.999);
    crate::hold::generate(&mut map);
    progress("Growing elven cities", 0.9995);
    crate::grove::generate(&mut map);
    progress("Raising orc strongholds", 0.9998);
    crate::warcamp::generate(&mut map);
    progress("Flooding goblin coves", 0.9999);
    crate::cove::generate(&mut map);
    progress("Laying roads", 0.99993);
    crate::roads::generate(&mut map);
    progress("Settling the roads", 0.99996);
    crate::settlement::hamlets(&mut map);
    crate::settlement::farmland(&mut map);
    map.marks = crate::marks::build(&map);
    flood_shallows(&mut map, &hydro.shallows);
    map.level = shore_levels(&map.water, n);
    progress("Done", 1.0);
    map
}

/// One great continent with open sea all around. The coastline wanders with bays, capes and peninsulas. Inland
/// the ground is not a cone rising to the middle but lowlands and uplands, rolling hills and winding valleys, with
/// mountains in three kinds of places: ranges standing right behind parts of the coast (so they face the sea),
/// one long range inland, and scattered massifs.
fn shape_terrain(cfg: &WorldConfig, n: usize) -> Vec<f32> {
    let s = cfg.seed;
    let coast = Perlin::new(s ^ 0x51);
    let warp = Perlin::new(s ^ 0x52);
    let hills = Perlin::new(s ^ 0x53);
    let mmask = Perlin::new(s ^ 0x54);
    let ridge = Perlin::new(s ^ 0x55);
    let vale = Perlin::new(s ^ 0x56);
    let shore = Perlin::new(s ^ 0x57);
    let lowland = Perlin::new(s ^ 0x58);
    let max_h = cfg.max_height;
    let size = cfg.size;
    // Distances that shape the land grow with the world, though slower than it.
    let k = (size / 8192.0).sqrt().clamp(0.6, 1.5);
    let range = MountainRange::new(s);

    (0..n * n)
        .into_par_iter()
        .map(|i| {
            let u = (i % n) as f32 / n as f32;
            let v = (i / n) as f32 / n as f32;
            let pu = u + warp.fbm(u * 3.0, v * 3.0, 4) * 0.06 + warp.fbm(u * 9.0 + 3.0, v * 9.0, 2) * 0.015;
            let pv = v + warp.fbm(u * 3.0 + 5.2, v * 3.0 + 1.3, 4) * 0.06 + warp.fbm(u * 9.0, v * 9.0 - 6.0, 2) * 0.015;
            let (dx, dz) = (pu - 0.5, pv - 0.5);
            let d = (dx * dx + dz * dz).sqrt() * 2.0;
            let a = dz.atan2(dx);
            let (ca, sa) = (a.cos(), a.sin());

            // The coast: a distance from the middle that wanders with the direction (as noise around a circle, so
            // it closes on itself), plus smaller bays and capes.
            let rim = 0.84 + coast.fbm(ca * 1.4 + 7.0, sa * 1.4 - 3.0, 4) * 0.26 + coast.fbm(pu * 5.0, pv * 5.0, 4) * 0.11;
            // Meters inland from the coast, roughly.
            let inland = (rim - d) * size * 0.5;
            if inland <= 0.0 {
                // The seabed shelves down away from the shore.
                return (inland * 0.12).max(-160.0) - 1.0;
            }
            let shore_ramp = smoothstep(0.0, 220.0 * k, inland);

            // Lowlands and uplands, hills in some country and not in other, and winding valleys.
            let upland = 0.5 + 0.5 * lowland.fbm(pu * 2.0 + 11.0, pv * 2.0 - 4.0, 3);
            // A gentle rise inland, so rain finds its way to the sea instead of pooling in every hollow.
            let base = 4.0 + upland * 75.0 * smoothstep(0.0, 1400.0 * k, inland) + smoothstep(0.0, 2600.0 * k, inland) * 45.0;
            let hilly = smoothstep(0.35, 0.75, 0.5 + 0.5 * hills.fbm(pu * 3.5 - 9.0, pv * 3.5 + 2.0, 2));
            let bumps = hills.fbm(pu * 22.0, pv * 22.0, 4) * (7.0 + 28.0 * hilly);
            let valley = (1.0 - smoothstep(0.0, 0.14, vale.fbm(pu * 4.5, pv * 4.5, 4).abs())) * (10.0 + 24.0 * hilly);
            let low = 1.5 + ((base + bumps - valley) * shore_ramp).max(0.5);

            // Mountains: ranges behind parts of the coast, rising steeply a little way inland so they face the sea;
            // one long range inland; scattered massifs.
            let sector = smoothstep(0.02, 0.3, shore.fbm(ca * 1.6 + 2.0, sa * 1.6 + 5.0, 2));
            let band = smoothstep(30.0 * k, 280.0 * k, inland) * (1.0 - smoothstep(1100.0 * k, 2100.0 * k, inland));
            let coastal = sector * band;
            let interior = range.mask(pu, pv) * smoothstep(150.0 * k, 700.0 * k, inland);
            let scattered = smoothstep(0.18, 0.5, mmask.fbm(pu * 2.2 + 3.1, pv * 2.2 - 7.4, 3)) * smoothstep(200.0 * k, 900.0 * k, inland);
            let mountains = coastal.max(interior).max(scattered);
            let r = ridge.ridged(pu * 5.0, pv * 5.0, 6);
            low + r * r * max_h * mountains
        })
        .collect()
}

/// Keeps only the biggest piece of land: smaller islands sink under the sea, so the world is one continent.
fn one_continent(height: &mut [f32], n: usize) {
    let total = n * n;
    let mut label = vec![u32::MAX; total];
    let mut sizes: Vec<usize> = Vec::new();
    let mut queue = Vec::new();
    for start in 0..total {
        if height[start] <= 0.0 || label[start] != u32::MAX {
            continue;
        }
        let id = sizes.len() as u32;
        label[start] = id;
        queue.clear();
        queue.push(start);
        let mut count = 0;
        while let Some(k) = queue.pop() {
            count += 1;
            let (i, j) = (k % n, k / n);
            let mut visit = |nk: usize| {
                if height[nk] > 0.0 && label[nk] == u32::MAX {
                    label[nk] = id;
                    queue.push(nk);
                }
            };
            if i > 0 {
                visit(k - 1);
            }
            if i + 1 < n {
                visit(k + 1);
            }
            if j > 0 {
                visit(k - n);
            }
            if j + 1 < n {
                visit(k + n);
            }
        }
        sizes.push(count);
    }
    let Some(biggest) = (0..sizes.len()).max_by_key(|&k| sizes[k]) else { return };
    let mut sunk = 0;
    for k in 0..total {
        if label[k] != u32::MAX && label[k] != biggest as u32 {
            height[k] = -2.0 - height[k].min(3.0);
            sunk += 1;
        }
    }
    if sunk > 0 {
        log::info!("sank {} islands ({sunk} cells) to keep one continent", sizes.len() - 1);
    }
}

/// Every world gets one long range inland, off the middle, so the land does not rise to a single cone.
struct MountainRange {
    a: (f32, f32),
    b: (f32, f32),
    width: f32,
}

impl MountainRange {
    fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed ^ 0x3A7);
        let angle = rng.range(0.0, std::f32::consts::TAU);
        let off = rng.range(0.0, std::f32::consts::TAU);
        let r = rng.range(0.1, 0.24);
        let (cx, cz) = (0.5 + off.cos() * r, 0.5 + off.sin() * r);
        let len = rng.range(0.16, 0.28);
        let (dx, dz) = (angle.cos() * len, angle.sin() * len);
        Self { a: (cx - dx, cz - dz), b: (cx + dx, cz + dz), width: rng.range(0.05, 0.08) }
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
/// neighbor, then accumulates rainfall to find rivers and carves them. In the uplands some rivers cut deep gorges
/// with cliffs for sides (see `gorges`).
fn hydrology(height: &mut [f32], moisture: &[f32], n: usize, cfg: &WorldConfig) -> Hydro {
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
    let surface = gorges(height, &filled, &acc, &down, &order, &ocean, &lake, threshold, n, cfg);
    for k in 0..total {
        if ocean[k] || lake[k] || acc[k] < threshold {
            continue;
        }
        let strength = acc[k] / threshold;
        river[k] = strength;
        let depth = (0.8 + strength.sqrt() * 0.9).min(7.0);
        let surface = surface[k];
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

/// Gorges: where a noise field says so, a river in high country cuts down below the land around it, and the ground
/// a cell either side drops with it, leaving cliffs for walls. Returns each cell's water surface (the filled height,
/// lowered in the gorges). The cut fades in from the river's mouth (a river meets the sea or a lake at their level)
/// and never lets the water run uphill.
#[allow(clippy::too_many_arguments)]
fn gorges(height: &mut [f32], filled: &[f32], acc: &[f32], down: &[u32], order: &[usize], ocean: &[bool], lake: &[bool], threshold: f32, n: usize, cfg: &WorldConfig) -> Vec<f32> {
    let total = n * n;
    let cell = cfg.cell;
    let gorge = Perlin::new(cfg.seed ^ 0x6046);
    let river = |k: usize| !ocean[k] && !lake[k] && acc[k] >= threshold;
    // Meters along the water to where it reaches a lake or the sea.
    let mut mouth = vec![0.0f32; total];
    for &k in order {
        let d = down[k];
        if d != u32::MAX && !ocean[k] && !lake[k] {
            mouth[k] = mouth[d as usize] + cell;
        }
    }
    // Meters to the nearest lake or sea, any way: a gorge's cut fades in from still water both up and down the
    // river, so a lake never stands above the river leaving it.
    let mut still = vec![f32::MAX; total];
    let mut queue = std::collections::VecDeque::new();
    for k in 0..total {
        if ocean[k] || lake[k] {
            still[k] = 0.0;
            queue.push_back(k);
        }
    }
    while let Some(k) = queue.pop_front() {
        if still[k] > 600.0 {
            continue;
        }
        let (i, j) = ((k % n) as i32, (k / n) as i32);
        for (di, dj) in NEIGHBORS {
            let (ni, nj) = (i + di, j + dj);
            if ni < 0 || nj < 0 || ni >= n as i32 || nj >= n as i32 {
                continue;
            }
            let nk = nj as usize * n + ni as usize;
            let d = still[k] + cell * if di != 0 && dj != 0 { 1.414 } else { 1.0 };
            if d < still[nk] {
                still[nk] = d;
                queue.push_back(nk);
            }
        }
    }
    let cap = |k: usize| still[k] * 0.08;
    let mut surface = filled.to_vec();
    let mut cut = vec![0.0f32; total];
    for k in 0..total {
        if !river(k) {
            continue;
        }
        let (u, v) = ((k % n) as f32 / n as f32, (k / n) as f32 / n as f32);
        let m = smoothstep(-0.08, 0.08, gorge.fbm(u * 7.0 + 3.0, v * 7.0 - 1.0, 3));
        // Not across flooded hollows: water crosses those in straight lines, and a gorge there would look dug.
        if m <= 0.0 || filled[k] - height[k] > 0.3 {
            continue;
        }
        // Only among hills: where the land within 80 m already stands well above the river. Rivers across open
        // plains run straight, and a gorge along one would look dug.
        let (i, j) = ((k % n) as i32, (k / n) as i32);
        let mut relief = 0.0f32;
        for dj in (-10i32..=10).step_by(2) {
            for di in (-10i32..=10).step_by(2) {
                let (ni, nj) = ((i + di).clamp(0, n as i32 - 1), (j + dj).clamp(0, n as i32 - 1));
                relief = relief.max(height[nj as usize * n + ni as usize] - filled[k]);
            }
        }
        let hills = smoothstep(4.0, 14.0, relief);
        if hills <= 0.0 {
            continue;
        }
        let strength = acc[k] / threshold;
        let deep = (16.0 + 12.0 * m + strength.sqrt() * 2.5).min(36.0);
        let c = deep.min(filled[k] * 0.5).min(mouth[k] * 0.08).min(cap(k)) * (m * hills).sqrt() * smoothstep(1.0, 3.0, strength);
        cut[k] = c.max(0.0);
        surface[k] = filled[k] - cut[k];
    }
    // Upstream first: the water below a cell is never higher than the cell's own.
    for &k in order.iter().rev() {
        let d = down[k];
        if river(k) && d != u32::MAX && river(d as usize) {
            let d = d as usize;
            surface[d] = surface[d].min(surface[k]);
            cut[d] = filled[d] - surface[d];
        }
    }
    // Downstream first: rivers feeding a gorge ease down into it at a steady grade instead of falling off a ledge,
    // though never below what the still water nearby allows.
    for &k in order {
        let d = down[k];
        if river(k) && d != u32::MAX && river(d as usize) {
            let floor = (surface[d as usize] + cell * 0.12).max(filled[k] - cap(k));
            surface[k] = surface[k].min(floor);
            cut[k] = filled[k] - surface[k];
        }
    }
    // The gorge: the floor a cell either side just above the water, then a wall up to the land.
    let mut cells = 0;
    for k in 0..total {
        if cut[k] < 3.0 {
            continue;
        }
        cells += 1;
        let (i, j) = ((k % n) as i32, (k / n) as i32);
        // Measured from the line to the next cell downstream, so the walls follow the river smoothly instead of
        // the grid: a floor out to 1.2 cells, then a steep wall rounding over at the top.
        let to = match down[k] {
            d if d != u32::MAX && river(d as usize) => (((d as usize % n) as i32 - i) as f32, ((d as usize / n) as i32 - j) as f32),
            _ => (0.0, 0.0),
        };
        for dj in -4i32..=4 {
            for di in -4i32..=4 {
                let (ni, nj) = (i + di, j + dj);
                if ni < 0 || nj < 0 || ni >= n as i32 || nj >= n as i32 || (di == 0 && dj == 0) {
                    continue;
                }
                let nk = nj as usize * n + ni as usize;
                if ocean[nk] || lake[nk] || river(nk) {
                    continue;
                }
                let (px, pz) = (di as f32, dj as f32);
                let len2 = to.0 * to.0 + to.1 * to.1;
                let t = if len2 > 0.0 { ((px * to.0 + pz * to.1) / len2).clamp(0.0, 1.0) } else { 0.0 };
                let d = ((px - to.0 * t).powi(2) + (pz - to.1 * t).powi(2)).sqrt();
                if d > 3.4 {
                    continue;
                }
                let wall = smoothstep(1.2, 3.4, d);
                let floor = surface[k] + 0.5 + cut[k] * 1.1 * wall;
                height[nk] = height[nk].min(floor);
            }
        }
    }
    if cells > 0 {
        let deepest = cut.iter().copied().fold(0.0f32, f32::max);
        let deep = cut.iter().filter(|c| **c >= 8.0).count();
        log::info!("{cells} river cells run in gorges, {deep} cut 8 m or more, the deepest {deepest:.0} m");
    }
    surface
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

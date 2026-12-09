//! A coarse summary of the terrain that the society stages work on: dominant biome, height, slope and
//! closeness to water per 64 m cell, plus named geographic regions and faction territory.

use std::collections::{BTreeSet, VecDeque};

use glam::DVec2;
use serde::{Deserialize, Serialize};

use super::data::RaceDef;
use super::ids::{FactionId, RegionId};
use super::names;
use crate::biome::Biome;
use crate::map::WorldMap;
use crate::noise::smoothstep;
use crate::rng::Rng;

pub const ATLAS_CELL: f32 = 64.0;
const NONE: u32 = u32::MAX;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Atlas {
    pub n: usize,
    pub cell: f32,
    pub biome: Vec<Biome>,
    pub height: Vec<f32>,
    /// Mean slope, rise over run.
    pub slope: Vec<f32>,
    /// 1 next to a river, lake or coast, fading to 0 about 300 m away.
    pub water: Vec<f32>,
    pub coast: Vec<bool>,
    region: Vec<u32>,
    owner: Vec<u32>,
}

impl Atlas {
    pub fn from_map(map: &WorldMap) -> Atlas {
        let k = (ATLAS_CELL / map.cfg.cell).round().max(1.0) as usize;
        let n = map.n / k;
        let total = n * n;
        let mut biome = vec![Biome::Ocean; total];
        let mut height = vec![0.0; total];
        let mut slope = vec![0.0; total];
        let mut wet = vec![false; total];
        let mut coast = vec![false; total];

        for j in 0..n {
            for i in 0..n {
                let mut counts = [0u32; Biome::ALL.len()];
                let (mut hsum, mut ssum, mut land) = (0.0f32, 0.0f32, 0u32);
                let mut fresh = false;
                for sj in 0..k {
                    for si in 0..k {
                        let (gi, gj) = (i * k + si, j * k + sj);
                        let idx = map.idx(gi, gj);
                        let b = map.biome[idx];
                        counts[b as usize] += 1;
                        fresh |= map.river[idx] > 0.0 || b == Biome::Lake;
                        if !b.is_water() {
                            land += 1;
                            hsum += map.height[idx];
                            let (gi1, gj1) = ((gi + 1).min(map.n - 1), (gj + 1).min(map.n - 1));
                            let dx = map.height[map.idx(gi1, gj)] - map.height[idx];
                            let dz = map.height[map.idx(gi, gj1)] - map.height[idx];
                            ssum += (dx * dx + dz * dz).sqrt() / map.cfg.cell;
                        }
                    }
                }
                let c = j * n + i;
                let (best, _) = counts.iter().enumerate().max_by_key(|(b, v)| (**v, std::cmp::Reverse(*b))).unwrap();
                biome[c] = Biome::ALL[best];
                height[c] = if land > 0 { hsum / land as f32 } else { 0.0 };
                slope[c] = if land > 0 { ssum / land as f32 } else { 0.0 };
                wet[c] = fresh;
                coast[c] = counts[Biome::Ocean as usize] > 0 && land > 0;
            }
        }

        // Distance to water in cells, turned into a 0..1 closeness.
        let mut dist = vec![u8::MAX; total];
        let mut queue = VecDeque::new();
        for c in 0..total {
            if wet[c] || coast[c] {
                dist[c] = 0;
                queue.push_back(c);
            }
        }
        while let Some(c) = queue.pop_front() {
            let d = dist[c];
            if d >= 6 {
                continue;
            }
            for nb in neighbors4(n, c) {
                if dist[nb] > d + 1 {
                    dist[nb] = d + 1;
                    queue.push_back(nb);
                }
            }
        }
        let water = dist.iter().map(|d| 1.0 - (*d as f32 / 5.0).min(1.0)).collect();

        Atlas { n, cell: k as f32 * map.cfg.cell, biome, height, slope, water, coast, region: vec![NONE; total], owner: vec![NONE; total] }
    }

    pub fn len(&self) -> usize {
        self.n * self.n
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    pub fn land(&self, c: usize) -> bool {
        !self.biome[c].is_water()
    }

    pub fn center(&self, c: usize) -> DVec2 {
        DVec2::new(((c % self.n) as f64 + 0.5) * self.cell as f64, ((c / self.n) as f64 + 0.5) * self.cell as f64)
    }

    pub fn cell_at(&self, p: DVec2) -> Option<usize> {
        let (i, j) = ((p.x / self.cell as f64).floor(), (p.y / self.cell as f64).floor());
        (i >= 0.0 && j >= 0.0 && (i as usize) < self.n && (j as usize) < self.n).then(|| j as usize * self.n + i as usize)
    }

    pub fn land_km2(&self) -> f32 {
        let area = self.cell * self.cell / 1.0e6;
        (0..self.len()).filter(|c| self.land(*c)).count() as f32 * area
    }

    /// How well a race likes to live in a cell, 0 to about 1.
    pub fn habitat(&self, c: usize, race: &RaceDef) -> f32 {
        if !self.land(c) {
            return 0.0;
        }
        let h = &race.habitat;
        let b = h.biome(self.biome[c]);
        let height = self.height[c];
        if b <= 0.0 || height < h.min_height || height > h.max_height {
            return 0.0;
        }
        let steep = 1.0 - smoothstep(h.max_slope * 0.5, h.max_slope, self.slope[c]);
        b * steep * (1.0 - h.water * 0.6 + h.water * 0.6 * self.water[c])
    }

    pub fn region(&self, c: usize) -> Option<RegionId> {
        (self.region[c] != NONE).then(|| RegionId(self.region[c]))
    }

    pub fn region_at(&self, p: DVec2) -> Option<RegionId> {
        self.cell_at(p).and_then(|c| self.region(c))
    }

    pub fn owner(&self, c: usize) -> Option<FactionId> {
        (self.owner[c] != NONE).then(|| FactionId(self.owner[c]))
    }

    pub fn owner_at(&self, p: DVec2) -> Option<FactionId> {
        self.cell_at(p).and_then(|c| self.owner(c))
    }

    pub(crate) fn set_owner(&mut self, c: usize, f: Option<FactionId>) {
        self.owner[c] = f.map_or(NONE, |f| f.0);
    }

    /// Distance in meters between two cells.
    pub fn distance(&self, a: usize, b: usize) -> f64 {
        self.center(a).distance(self.center(b))
    }
}

pub(crate) fn neighbors4(n: usize, c: usize) -> impl Iterator<Item = usize> {
    let (i, j) = (c % n, c / n);
    [(i > 0).then(|| c - 1), (i + 1 < n).then(|| c + 1), (j > 0).then(|| c - n), (j + 1 < n).then(|| c + n)].into_iter().flatten()
}

pub(crate) fn neighbors8(n: usize, c: usize) -> impl Iterator<Item = (usize, f32)> {
    let (i, j) = ((c % n) as i64, (c / n) as i64);
    let n = n as i64;
    [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)].into_iter().filter_map(move |(di, dj)| {
        let (a, b) = (i + di, j + dj);
        (a >= 0 && b >= 0 && a < n && b < n).then(|| ((b * n + a) as usize, if di != 0 && dj != 0 { std::f32::consts::SQRT_2 } else { 1.0 }))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RegionKind {
    Mountains,
    Forest,
    Plains,
    Steppe,
    Marsh,
    Badlands,
    Tundra,
    Lake,
}

impl RegionKind {
    fn of(b: Biome) -> Option<RegionKind> {
        Some(match b {
            Biome::Alpine | Biome::Snow => RegionKind::Mountains,
            Biome::Forest | Biome::Taiga => RegionKind::Forest,
            Biome::Grassland => RegionKind::Plains,
            Biome::Steppe => RegionKind::Steppe,
            Biome::Swamp => RegionKind::Marsh,
            Biome::Badlands => RegionKind::Badlands,
            Biome::Tundra => RegionKind::Tundra,
            Biome::Lake => RegionKind::Lake,
            Biome::Ocean | Biome::Beach => return None,
        })
    }

    fn nouns(self) -> &'static [&'static str] {
        match self {
            RegionKind::Mountains => &["Peaks", "Mountains", "Teeth", "Spires", "Crags", "Heights"],
            RegionKind::Forest => &["Wood", "Forest", "Weald", "Thicket", "Greenwood"],
            RegionKind::Plains => &["Fields", "Downs", "Plains", "Meadows", "Vale"],
            RegionKind::Steppe => &["Steppe", "Expanse", "Barrens", "Flats"],
            RegionKind::Marsh => &["Fen", "Mire", "Marsh", "Bog", "Sinks"],
            RegionKind::Badlands => &["Wastes", "Badlands", "Scar", "Breaks"],
            RegionKind::Tundra => &["Tundra", "Frostlands", "White Reach"],
            RegionKind::Lake => &["Lake", "Mere", "Water", "Tarn"],
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            RegionKind::Mountains => "mountains",
            RegionKind::Forest => "forest",
            RegionKind::Plains => "plains",
            RegionKind::Steppe => "steppe",
            RegionKind::Marsh => "marsh",
            RegionKind::Badlands => "badlands",
            RegionKind::Tundra => "tundra",
            RegionKind::Lake => "lake",
        }
    }
}

const REGION_ADJ: &[&str] = &[
    "Grey", "Silver", "Ashen", "Whispering", "Old", "Black", "Golden", "Red", "Sorrow", "Seraph's", "Weeping", "Iron", "Thunder", "Misty",
    "Bleak", "Green", "High", "Broken", "Shining", "Crow", "Wolf", "Hollow", "Sunken", "Far", "Singing", "Starfall",
];

/// A named piece of geography: a mountain range, a forest, a marsh.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Region {
    pub id: RegionId,
    pub kind: RegionKind,
    pub name: String,
    pub area_km2: f32,
    /// A cell inside the region near its middle.
    pub center: DVec2,
}

/// Groups connected cells of similar terrain into regions and names the big ones.
pub fn regions(atlas: &mut Atlas, rng: &mut Rng) -> Vec<Region> {
    let n = atlas.n;
    let min_cells = ((0.15e6 / (atlas.cell * atlas.cell)) as usize).max(4);
    let mut seen = vec![false; atlas.len()];
    let mut out = Vec::new();
    let mut taken = BTreeSet::new();
    for start in 0..atlas.len() {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let Some(kind) = RegionKind::of(atlas.biome[start]) else { continue };
        let mut cells = vec![start];
        let mut k = 0;
        while k < cells.len() {
            for nb in neighbors4(n, cells[k]) {
                if !seen[nb] && RegionKind::of(atlas.biome[nb]) == Some(kind) {
                    seen[nb] = true;
                    cells.push(nb);
                }
            }
            k += 1;
        }
        if cells.len() < min_cells {
            continue;
        }
        let id = RegionId(out.len() as u32);
        let mean = cells.iter().map(|c| atlas.center(*c)).sum::<DVec2>() / cells.len() as f64;
        let center = cells.iter().map(|c| atlas.center(*c)).min_by(|a, b| a.distance(mean).total_cmp(&b.distance(mean))).unwrap();
        for c in &cells {
            atlas.region[*c] = id.0;
        }
        let name = names::unique(&mut taken, || format!("the {} {}", rng.pick(REGION_ADJ), rng.pick(kind.nouns())));
        let area_km2 = cells.len() as f32 * atlas.cell * atlas.cell / 1.0e6;
        out.push(Region { id, kind, name, area_km2, center });
    }
    out
}

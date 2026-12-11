use crate::biome::Biome;
use crate::dungeon::Dungeon;
use crate::settlement::Settlement;
use crate::society::Society;
use crate::noise::{Perlin, smoothstep};

pub const NO_WATER: f32 = -10_000.0;

#[derive(Debug, Clone)]
pub struct WorldConfig {
    pub seed: u64,
    /// Side length of the square world in meters.
    pub size: f32,
    /// Grid spacing in meters for the generated maps.
    pub cell: f32,
    pub max_height: f32,
}

impl Default for WorldConfig {
    fn default() -> Self {
        Self { seed: 1, size: 8192.0, cell: 8.0, max_height: 900.0 }
    }
}

impl WorldConfig {
    pub fn grid(&self) -> usize {
        (self.size / self.cell) as usize
    }
}

/// The generated world. All grids are n * n, row major, cell (i, j) sits at x = i * cell, z = j * cell.
/// North is -z.
pub struct WorldMap {
    pub cfg: WorldConfig,
    pub n: usize,
    pub height: Vec<f32>,
    pub water: Vec<f32>,
    /// `water` spread past the shores (see `generate::shore_levels`), for smooth shorelines.
    pub level: Vec<f32>,
    pub river: Vec<f32>,
    pub temperature: Vec<f32>,
    pub moisture: Vec<f32>,
    pub biome: Vec<Biome>,
    pub spawn: [f32; 3],
    pub settlements: Vec<Settlement>,
    pub dungeons: Vec<Dungeon>,
    /// Dwarven strongholds carved into mountains, one per dwarven faction's capital.
    pub strongholds: Vec<crate::hold::Stronghold>,
    /// Elven forest cities, one per elven realm's capital.
    pub cities: Vec<crate::grove::ElvenCity>,
    /// Orc strongholds, one at each orc warband's seat.
    pub warcamps: Vec<crate::warcamp::Warcamp>,
    /// Goblin swamp coves, one at each goblin gang's seat.
    /// Roads, paths, plazas and yards painted into the terrain. See `marks`.
    pub marks: crate::marks::Marks,
    pub coves: Vec<crate::cove::GoblinCove>,
    /// Roads, tracks, paths and trails between the places, and their bridges. See `roads`.
    pub roads: crate::roads::Roads,
    /// Factions, organizations, characters, camps, relations and history. See `society`.
    pub society: Society,
    pub(crate) detail: Perlin,
}

impl WorldMap {
    pub fn size(&self) -> f32 {
        self.cfg.size
    }

    pub fn idx(&self, i: usize, j: usize) -> usize {
        j * self.n + i
    }

    fn cell_coords(&self, x: f64, z: f64) -> (usize, usize, f32, f32) {
        let max = (self.n - 1) as f64;
        let gx = (x / self.cfg.cell as f64).clamp(0.0, max - 0.0001);
        let gz = (z / self.cfg.cell as f64).clamp(0.0, max - 0.0001);
        let (i, j) = (gx.floor() as usize, gz.floor() as usize);
        (i, j, (gx - i as f64) as f32, (gz - j as f64) as f32)
    }

    fn bilinear(&self, grid: &[f32], x: f64, z: f64) -> f32 {
        let (i, j, fx, fz) = self.cell_coords(x, z);
        let a = grid[self.idx(i, j)];
        let b = grid[self.idx(i + 1, j)];
        let c = grid[self.idx(i, j + 1)];
        let d = grid[self.idx(i + 1, j + 1)];
        let top = a + (b - a) * fx;
        let bot = c + (d - c) * fx;
        top + (bot - top) * fz
    }

    pub fn in_bounds(&self, x: f64, z: f64) -> bool {
        x >= 0.0 && z >= 0.0 && x < self.cfg.size as f64 && z < self.cfg.size as f64
    }

    pub fn base_height_at(&self, x: f64, z: f64) -> f32 {
        self.bilinear(&self.height, x, z)
    }

    /// Final ground height including small scale detail.
    pub fn height_at(&self, x: f64, z: f64) -> f32 {
        let base = self.base_height_at(x, z);
        let rough = self.biome_at(x, z).info().roughness;
        let water = self.water_level(x, z).unwrap_or(NO_WATER);
        let shore = smoothstep(0.5, 4.0, base - water);
        let (fx, fz) = (x as f32, z as f32);
        let d = self.detail.fbm(fx / 37.0, fz / 37.0, 3);
        // Small rises and dips a few meters across, so open ground is never a smooth sheet.
        let micro = self.detail.fbm(fx / 7.3 + 91.0, fz / 7.3 - 37.0, 2) * 0.34 + self.detail.get(fx / 2.7 + 13.0, fz / 2.7 + 7.0) * 0.06;
        let uneven = (0.35 + rough * 0.35).min(1.0);
        base + (d * rough + micro * uneven) * shore * (1.0 - self.flat_influence(x, z))
    }

    pub fn biome_at(&self, x: f64, z: f64) -> Biome {
        let (i, j, fx, fz) = self.cell_coords(x, z);
        let i = if fx > 0.5 { i + 1 } else { i };
        let j = if fz > 0.5 { j + 1 } else { j };
        self.biome[self.idx(i, j)]
    }

    /// Smooth water level near water, reaching a few cells past the shore: below it the ground is wet. Before the
    /// level grid is made during generation, falls back to `water_at`.
    pub fn water_level(&self, x: f64, z: f64) -> Option<f32> {
        if self.level.is_empty() {
            return self.water_at(x, z);
        }
        let (i, j, _, _) = self.cell_coords(x, z);
        let corners = [self.idx(i, j), self.idx(i + 1, j), self.idx(i, j + 1), self.idx(i + 1, j + 1)];
        corners.iter().all(|&k| self.level[k] > NO_WATER).then(|| self.bilinear(&self.level, x, z))
    }

    /// Water surface level near a point: the highest water among the four surrounding cells.
    pub fn water_at(&self, x: f64, z: f64) -> Option<f32> {
        let (i, j, _, _) = self.cell_coords(x, z);
        let w = [
            self.water[self.idx(i, j)],
            self.water[self.idx(i + 1, j)],
            self.water[self.idx(i, j + 1)],
            self.water[self.idx(i + 1, j + 1)],
        ];
        let m = w.iter().copied().fold(NO_WATER, f32::max);
        (m > NO_WATER).then_some(m)
    }

    /// 1 where the ground was leveled for a town or a dungeon entrance, so small scale detail is left out.
    pub fn flat_influence(&self, x: f64, z: f64) -> f32 {
        let towns = self.settlements.iter().map(|s| s.influence(x, z)).fold(0.0, f32::max);
        let dungeons = self.dungeons.iter().map(|d| d.flat_influence(x, z)).fold(towns, f32::max);
        let holds = self.strongholds.iter().map(|h| h.flat_influence(x, z)).fold(dungeons, f32::max);
        let cities = self.cities.iter().map(|c| c.flat_influence(x, z)).fold(holds, f32::max);
        let camps = self.warcamps.iter().map(|w| w.flat_influence(x, z)).fold(cities, f32::max);
        self.coves.iter().map(|c| c.flat_influence(x, z)).fold(camps, f32::max)
    }

    /// True where a dungeon entrance replaces the terrain surface.
    pub fn terrain_hole(&self, x: f64, z: f64) -> bool {
        self.dungeons.iter().any(|d| d.in_plinth(x, z)) || self.strongholds.iter().any(|h| h.in_hole(x, z))
    }

    /// Distance to the nearest place where the terrain surface is cut away.
    pub fn hole_distance(&self, x: f64, z: f64) -> f32 {
        let d = self.dungeons.iter().map(|d| d.plinth_distance(x, z)).fold(f32::MAX, f32::min);
        self.strongholds.iter().map(|h| h.hole_distance(x, z)).fold(d, f32::min)
    }

    /// True where trees and rocks should not grow because of a town, its roads or what is built around it.
    pub fn keeps_clear(&self, x: f64, z: f64) -> bool {
        self.settlements.iter().any(|s| s.keeps_clear(x, z)) || self.strongholds.iter().any(|h| h.keeps_clear(x, z)) || self.cities.iter().any(|c| c.keeps_clear(x, z))
            || self.warcamps.iter().any(|w| w.keeps_clear(x, z))
            || self.coves.iter().any(|c| c.keeps_clear(x, z))
            || self.roads.keeps_clear(x, z)
            || self.marks.covers(x, z, 1.2)
    }

    pub fn town_at(&self, x: f64, z: f64, margin: f64) -> Option<&Settlement> {
        self.settlements.iter().find(|s| s.center.distance(glam::DVec2::new(x, z)) < s.radius + margin)
    }

    pub fn is_ocean_at(&self, x: f64, z: f64) -> bool {
        !self.in_bounds(x, z) || self.biome_at(x, z) == Biome::Ocean
    }
}

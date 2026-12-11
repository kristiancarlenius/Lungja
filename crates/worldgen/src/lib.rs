pub mod biome;
pub mod blueprint;
pub mod cove;
pub mod dungeon;
pub mod flora;
pub mod grove;
pub mod hold;
pub mod warcamp;
pub mod weather;
mod generate;
pub mod map;
pub mod marks;
mod names;
pub mod noise;
mod outskirts;
pub mod preview;
pub mod rng;
pub mod roads;
pub mod settlement;
pub mod society;
pub mod tier;

pub use biome::Biome;
pub use glam;
pub use generate::{ProgressFn, generate};
pub use map::{NO_WATER, WorldConfig, WorldMap};
pub use tier::Tier;

impl WorldMap {
    pub fn stats(&self) -> String {
        let mut counts = [0usize; Biome::ALL.len()];
        for b in &self.biome {
            counts[*b as usize] += 1;
        }
        let total = self.biome.len() as f32;
        let mut parts: Vec<String> = Biome::ALL
            .iter()
            .filter(|b| counts[**b as usize] > 0)
            .map(|b| format!("{} {:.1}%", b.info().name, counts[*b as usize] as f32 / total * 100.0))
            .collect();
        let peak = self.height.iter().copied().fold(f32::MIN, f32::max);
        let rivers = self.river.iter().filter(|r| **r > 0.0).count();
        parts.push(format!("peak {peak:.0} m"));
        parts.push(format!("river cells {rivers}"));
        for s in self.settlements.iter().filter(|s| s.wall_radius > 0.0) {
            parts.push(format!("town {} ({} buildings, {} fields)", s.name, s.buildings.len(), s.fields.len()));
        }
        let hamlets: Vec<&settlement::Settlement> = self.settlements.iter().filter(|s| s.wall_radius <= 0.0).collect();
        parts.push(format!("{} hamlets ({} houses)", hamlets.len(), hamlets.iter().map(|s| s.buildings.len()).sum::<usize>()));
        let mills = self.settlements.iter().flat_map(|s| &s.structures).filter(|s| matches!(s.kind, settlement::StructureKind::Windmill { .. })).count();
        parts.push(format!("{mills} windmills"));
        for kind in [roads::RouteKind::Road, roads::RouteKind::Track, roads::RouteKind::Mire, roads::RouteKind::Elven, roads::RouteKind::Trail] {
            let rs: Vec<&roads::Route> = self.roads.routes.iter().filter(|r| r.kind == kind).collect();
            parts.push(format!("{} {kind:?} routes {:.1} km", rs.len(), rs.iter().map(|r| r.length()).sum::<f64>() / 1000.0));
        }
        parts.push(format!("{} bridges", self.roads.bridges.len()));
        for d in &self.dungeons {
            parts.push(format!("dungeon {} ({} foes)", d.name, d.foes.len()));
        }
        for c in &self.cities {
            parts.push(format!("elven city {} at ({:.0}, {:.0}) with {} great trees", c.name, c.center.x, c.center.z, c.trees.len()));
        }
        for c in &self.coves {
            parts.push(format!("goblin cove {} at ({:.0}, {:.0})", c.name, c.center.x, c.center.z));
        }
        for w in &self.warcamps {
            parts.push(format!("orc stronghold {} at ({:.0}, {:.0})", w.name, w.center.x, w.center.z));
        }
        for h in &self.strongholds {
            parts.push(format!("stronghold {} at ({:.0}, {:.0})", h.name, h.origin.x, h.origin.z));
        }
        parts.push(self.society.stats());
        parts.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small(seed: u64) -> WorldMap {
        generate(WorldConfig { seed, size: 1024.0, ..Default::default() }, &|_, _| {})
    }

    #[test]
    fn same_seed_same_world() {
        let (a, b) = (small(7), small(7));
        assert_eq!(a.height, b.height);
        assert_eq!(a.biome, b.biome);
        assert_eq!(a.spawn, b.spawn);
    }

    #[test]
    fn different_seeds_differ() {
        assert_ne!(small(1).height, small(2).height);
    }

    #[test]
    fn spawn_is_on_land() {
        let m = small(3);
        let [x, y, z] = m.spawn;
        assert!(y > 0.0);
        assert!(!m.biome_at(x as f64, z as f64).is_water());
    }
}

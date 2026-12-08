use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Biome {
    Ocean,
    Lake,
    Beach,
    Grassland,
    Steppe,
    Forest,
    Taiga,
    Swamp,
    Badlands,
    Tundra,
    Alpine,
    Snow,
}

pub struct BiomeInfo {
    pub name: &'static str,
    /// sRGB, used for terrain and maps.
    pub color: u32,
    pub tree_density: f32,
    /// Share of trees that are conifers.
    pub pine_share: f32,
    pub rock_density: f32,
    pub bush_density: f32,
    /// Detail noise amplitude in meters.
    pub roughness: f32,
}

impl Biome {
    pub const ALL: [Biome; 12] = [
        Biome::Ocean,
        Biome::Lake,
        Biome::Beach,
        Biome::Grassland,
        Biome::Steppe,
        Biome::Forest,
        Biome::Taiga,
        Biome::Swamp,
        Biome::Badlands,
        Biome::Tundra,
        Biome::Alpine,
        Biome::Snow,
    ];

    pub fn info(self) -> &'static BiomeInfo {
        &INFO[self as usize]
    }

    pub fn is_water(self) -> bool {
        matches!(self, Biome::Ocean | Biome::Lake)
    }
}

const fn b(name: &'static str, color: u32, tree_density: f32, pine_share: f32, rock_density: f32, bush_density: f32, roughness: f32) -> BiomeInfo {
    BiomeInfo { name, color, tree_density, pine_share, rock_density, bush_density, roughness }
}

static INFO: [BiomeInfo; 12] = [
    b("Ocean", 0x2a5b8c, 0.0, 0.0, 0.0, 0.0, 0.0),
    b("Lake", 0x3a74a8, 0.0, 0.0, 0.0, 0.0, 0.0),
    b("Beach", 0xd8c890, 0.0, 0.0, 0.01, 0.0, 0.3),
    b("Grassland", 0x7fa84a, 0.03, 0.15, 0.01, 0.08, 1.2),
    b("Steppe", 0xb5ae6a, 0.005, 0.0, 0.02, 0.05, 1.0),
    b("Forest", 0x4f8a3a, 0.32, 0.25, 0.015, 0.1, 1.8),
    b("Taiga", 0x4c6e4a, 0.28, 0.95, 0.03, 0.04, 2.0),
    b("Swamp", 0x5d6b3a, 0.12, 0.1, 0.0, 0.15, 0.4),
    b("Badlands", 0xb0704a, 0.0, 0.0, 0.05, 0.02, 3.0),
    b("Tundra", 0x9aa38c, 0.01, 1.0, 0.04, 0.02, 1.2),
    b("Alpine", 0x8a8580, 0.02, 1.0, 0.08, 0.0, 5.0),
    b("Snow", 0xeef2f5, 0.0, 1.0, 0.02, 0.0, 3.0),
];

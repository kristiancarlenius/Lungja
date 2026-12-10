//! Photo textures for every material, from assets/textures (see CREDITS.txt there). Each material has a few photos
//! named `<set>_<n>.jpg`; how they are laid out is described in `engine::textures::Layout`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use engine::mesh::material as mat;
use engine::render::Renderer;
use engine::textures::{Layer, Layout, Material};

use Layout::{PerObject, PerObjectByHue, Scatter, Shift};

/// Material, photo set, the size in meters of one repeat of each photo, layout, and how much of the photos' own hue
/// to keep. Materials sharing a set share its layers.
const SET: &[(f32, &str, &[f32], Layout, f32)] = &[
    (mat::PLAIN, "plain", &[1.6], Scatter, 0.0),
    (mat::GRASS, "grass", &[2.2, 2.2, 2.0, 2.4], Scatter, 0.6),
    (mat::DIRT, "dirt", &[3.15, 2.0, 2.0], Scatter, 0.6),
    (mat::SAND, "sand", &[4.0, 4.0, 1.5], Scatter, 0.6),
    (mat::SNOW_GROUND, "snow", &[2.5, 2.5, 2.5], Scatter, 0.7),
    (mat::SWAMP, "swamp", &[1.3, 2.35], Scatter, 0.6),
    (mat::ROCK, "rock", &[2.7, 2.4], Scatter, 0.55),
    (mat::BRICKS, "bricks", &[1.5, 1.5, 2.0], PerObject, 0.5),
    (mat::STONE_WALL, "stone_wall", &[2.0, 2.0, 2.0], PerObject, 0.5),
    (mat::WOOD, "wood", &[1.0, 2.0, 1.0, 1.0], PerObject, 0.45),
    (mat::THATCH, "thatch", &[0.8, 2.5], Shift, 0.55),
    (mat::SLATE, "slate", &[3.0, 3.0, 4.0, 2.5], PerObjectByHue, 0.6),
    (mat::CLOTH, "cloth", &[0.5, 0.6, 0.6], Shift, 0.15),
    (mat::METAL, "metal", &[1.0, 1.0, 1.0], PerObject, 0.35),
    (mat::BARK, "bark", &[1.0, 1.0, 2.0], Shift, 0.35),
    (mat::LEAVES, "leaves", &[2.3], Scatter, 0.45),
    (mat::MOSS_GROUND, "moss_ground", &[2.0, 2.4], Scatter, 0.6),
    (mat::PLASTER, "plaster", &[1.5, 3.2, 2.0], Scatter, 0.35),
    (mat::COBBLE, "cobble", &[2.0, 1.0, 2.0], Scatter, 0.55),
    (mat::CARVED, "carved", &[2.1, 2.3], PerObject, 0.5),
    (mat::MARBLE, "marble", &[1.5], Scatter, 0.5),
    (mat::HIDE, "hide", &[0.8, 0.8], Scatter, 0.4),
    (mat::LOGS, "bark", &[1.0, 1.0, 2.0], Shift, 0.35),
    (mat::RUST, "rust", &[1.0, 1.35], Scatter, 0.6),
    (mat::FUR, "fur", &[0.5, 0.4], Scatter, 0.0),
    (mat::BONE, "marble", &[1.5], Scatter, 0.1),
    (mat::CERAMIC, "ceramic", &[1.0], Scatter, 0.3),
    (mat::SKIN, "plain", &[1.6], Scatter, 0.0),
];

fn dir() -> Option<PathBuf> {
    let mut roots = vec![PathBuf::from(".")];
    if let Ok(exe) = std::env::current_exe() {
        roots.extend(exe.ancestors().skip(1).map(Path::to_path_buf));
    }
    roots.into_iter().map(|r| r.join("assets/textures")).find(|p| p.is_dir())
}

/// Decodes every set (in parallel) and hands them to the renderer. A material whose photos are missing stays painted.
pub fn load(r: &mut Renderer) {
    let Some(dir) = dir() else {
        log::warn!("assets/textures not found; surfaces stay painted");
        return;
    };
    let start = std::time::Instant::now();
    // Each set once, in order, so its layers are contiguous.
    let mut sets: Vec<(&str, &[f32])> = Vec::new();
    for &(_, name, tiles, _, _) in SET {
        if !sets.iter().any(|(n, _)| *n == name) {
            sets.push((name, tiles));
        }
    }
    let decoded: Vec<Option<Vec<Layer>>> = std::thread::scope(|s| {
        let jobs: Vec<_> = sets
            .iter()
            .map(|&(name, tiles)| {
                let dir = &dir;
                s.spawn(move || {
                    let mut layers = Vec::new();
                    for (k, &tile) in tiles.iter().enumerate() {
                        let path = dir.join(format!("{name}_{}.jpg", k + 1));
                        match image::open(&path) {
                            Ok(img) => layers.push(Layer { image: img.to_rgba8(), tile }),
                            Err(e) => {
                                log::warn!("{}: {e}", path.display());
                                return None;
                            }
                        }
                    }
                    Some(layers)
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().ok().flatten()).collect()
    });
    let mut layers = Vec::new();
    let mut ranges: HashMap<&str, (u32, u32)> = HashMap::new();
    for ((name, _), set) in sets.iter().zip(decoded) {
        if let Some(set) = set {
            ranges.insert(name, (layers.len() as u32, set.len() as u32));
            layers.extend(set);
        }
    }
    let materials: Vec<Material> = SET
        .iter()
        .filter_map(|&(m, name, _, layout, hue)| ranges.get(name).map(|&(first, count)| Material { material: m as u32, first, count, layout, hue }))
        .collect();
    r.set_material_textures(&layers, &materials);
    log::info!("{} photos for {} materials in {:.2}s", layers.len(), materials.len(), start.elapsed().as_secs_f32());
}

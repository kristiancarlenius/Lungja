use rayon::prelude::*;

use crate::biome::Biome;
use crate::map::WorldMap;

pub enum Layer {
    Relief,
    Height,
    Moisture,
    Temperature,
}

fn hex(c: u32) -> [f32; 3] {
    [((c >> 16) & 255) as f32, ((c >> 8) & 255) as f32, (c & 255) as f32]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Renders a square RGBA image of the given side length.
pub fn render(map: &WorldMap, layer: Layer, px: usize) -> Vec<u8> {
    let n = map.n;
    let step = n as f32 / px as f32;
    let cell = map.cfg.cell;
    let max_h = map.cfg.max_height;

    let mut out = vec![0u8; px * px * 4];
    out.par_chunks_mut(px * 4).enumerate().for_each(|(y, row)| {
        for x in 0..px {
            let i = ((x as f32 + 0.5) * step) as usize;
            let j = ((y as f32 + 0.5) * step) as usize;
            let k = map.idx(i.min(n - 1), j.min(n - 1));
            let h = map.height[k];
            let c = match layer {
                Layer::Height => {
                    let v = (h.max(0.0) / max_h).powf(0.6) * 255.0;
                    if h < 0.0 { [0.0, 0.0, 60.0] } else { [v, v, v] }
                }
                Layer::Moisture => mix(hex(0xc8a060), hex(0x2060c0), map.moisture[k]),
                Layer::Temperature => {
                    let t = ((map.temperature[k] + 20.0) / 45.0).clamp(0.0, 1.0);
                    mix(hex(0x3050ff), hex(0xff4020), t)
                }
                Layer::Relief => {
                    let biome = map.biome[k];
                    let mut c = hex(biome.info().color);
                    if biome == Biome::Ocean {
                        c = mix(hex(0x5a9ccf), hex(0x173a63), (-h / 120.0).clamp(0.0, 1.0));
                    } else if map.river[k] > 0.0 {
                        c = hex(0x3d7ec2);
                    }
                    if !biome.is_water() {
                        let (i1, j1) = ((i + 1).min(n - 1), (j + 1).min(n - 1));
                        let (i0, j0) = (i.saturating_sub(1), j.saturating_sub(1));
                        let dx = (map.height[map.idx(i1, j)] - map.height[map.idx(i0, j)]) / (2.0 * cell);
                        let dz = (map.height[map.idx(i, j1)] - map.height[map.idx(i, j0)]) / (2.0 * cell);
                        let shade = (1.0 + (-dx - dz) * 1.4).clamp(0.45, 1.5);
                        c = [c[0] * shade, c[1] * shade, c[2] * shade];
                    }
                    c
                }
            };
            let mut c = c;
            if matches!(layer, Layer::Relief) {
                let (wx, wz) = (i as f64 * cell as f64, j as f64 * cell as f64);
                if let Some(t) = map.town_at(wx, wz, 0.0) {
                    if t.buildings.iter().any(|b| b.contains(wx, wz, 1.0)) {
                        c = hex(0x7a3b2e);
                    } else if t.road_distance(wx, wz) < 4.0 || t.center.distance(glam::DVec2::new(wx, wz)) < t.plaza_radius {
                        c = hex(0x9a8060);
                    }
                }
            }
            row[x * 4..x * 4 + 4].copy_from_slice(&[c[0].min(255.0) as u8, c[1].min(255.0) as u8, c[2].min(255.0) as u8, 255]);
        }
    });
    out
}

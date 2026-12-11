use rayon::prelude::*;

use crate::biome::Biome;
use crate::map::WorldMap;

pub enum Layer {
    Relief,
    Height,
    Moisture,
    Temperature,
    /// Relief tinted by faction territory, with settlements (white, bigger is more important) and camps
    /// (red hostile, green friendly, gold Seraph ruins, orange Expert, purple Legendary).
    Political,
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
                Layer::Relief | Layer::Political => {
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
            if matches!(layer, Layer::Political) {
                let (wx, wz) = (i as f64 * cell as f64, j as f64 * cell as f64);
                let atlas = &map.society.atlas;
                if let Some(cell_k) = atlas.cell_at(glam::DVec2::new(wx, wz))
                    && let Some(f) = atlas.owner(cell_k)
                {
                    let fc = hex(map.society.factions[f.index()].color);
                    let edge = crate::society::atlas::neighbors4(atlas.n, cell_k).any(|nb| atlas.owner(nb) != Some(f));
                    c = if edge { mix(c, fc, 0.85) } else { mix(c, fc, 0.4) };
                }
            }
            row[x * 4..x * 4 + 4].copy_from_slice(&[c[0].min(255.0) as u8, c[1].min(255.0) as u8, c[2].min(255.0) as u8, 255]);
        }
    });
    if matches!(layer, Layer::Relief | Layer::Political) {
        stamp_routes(map, px, &mut out);
    }
    if matches!(layer, Layer::Political) {
        stamp_markers(map, px, &mut out);
    }
    out
}

/// Fields (gold), roads (brown), orc tracks (dark brown), goblin tracks (olive), elven paths (white), mountain
/// trails (red), bridges (black) and the built places (dark red).
fn stamp_routes(map: &WorldMap, px: usize, out: &mut [u8]) {
    use crate::roads::RouteKind;
    let scale = px as f64 / map.cfg.size as f64;
    let mut put = |p: glam::DVec2, c: u32, r: i64| {
        let (cx, cy) = ((p.x * scale) as i64, (p.y * scale) as i64);
        for dy in -r..=r {
            for dx in -r..=r {
                let (x, y) = (cx + dx, cy + dy);
                if x >= 0 && y >= 0 && x < px as i64 && y < px as i64 {
                    let k = (y as usize * px + x as usize) * 4;
                    out[k..k + 4].copy_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]);
                }
            }
        }
    };
    for t in &map.settlements {
        for f in &t.fields {
            let n = (f.length.max(f.half * 2.0) / (0.6 / scale)).ceil() as i32;
            for a in -n..=n {
                for b in -n..=n {
                    let q = f.center + f.dir * (a as f64 / n as f64 * f.length / 2.0) + f.dir.perp() * (b as f64 / n as f64 * f.half);
                    put(q, 0xd8b840, 0);
                }
            }
        }
    }
    for r in &map.roads.routes {
        let c = match r.kind {
            RouteKind::Road => 0x7a4a1e,
            RouteKind::Track => 0x4a2a10,
            RouteKind::Mire => 0x4a5a20,
            RouteKind::Elven => 0xf4f4e8,
            RouteKind::Trail => 0xd03030,
        };
        for w in r.points.windows(2) {
            let n = (w[0].distance(w[1]) * scale * 2.0).ceil().max(1.0) as usize;
            for s in 0..=n {
                put(w[0].lerp(w[1], s as f64 / n as f64), c, 0);
            }
        }
    }
    for b in &map.roads.bridges {
        put(glam::DVec2::new(b.pos.x, b.pos.z), 0x101010, 1);
    }
    for t in &map.settlements {
        put(t.center, 0x8a1a10, if t.wall_radius > 0.0 { 3 } else { 1 });
        for s in &t.structures {
            if matches!(s.kind, crate::settlement::StructureKind::Windmill { .. }) {
                put(glam::DVec2::new(s.pos.x, s.pos.z), 0xffffff, 1);
            }
        }
    }
}

fn stamp_markers(map: &WorldMap, px: usize, out: &mut [u8]) {
    let scale = px as f64 / map.cfg.size as f64;
    let mut dot = |p: glam::DVec2, r: i64, fill: u32| {
        let (cx, cy) = ((p.x * scale) as i64, (p.y * scale) as i64);
        for dy in -r - 1..=r + 1 {
            for dx in -r - 1..=r + 1 {
                let (x, y) = (cx + dx, cy + dy);
                if x < 0 || y < 0 || x >= px as i64 || y >= px as i64 {
                    continue;
                }
                let rim = dx.abs() > r || dy.abs() > r;
                let c = if rim { 0x202020 } else { fill };
                let k = (y as usize * px + x as usize) * 4;
                out[k..k + 4].copy_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]);
            }
        }
    };
    let s = &map.society;
    for c in &s.camps {
        let fill = match c.kind {
            crate::society::CampKind::SeraphRuin => 0xffd040,
            _ if c.tier >= crate::Tier::Expert => c.tier.color(),
            _ if !c.hostile => 0x40d060,
            _ => 0xe03030,
        };
        let r = if c.tier >= crate::Tier::Expert { 2 } else { 1 };
        dot(c.pos, r, fill);
    }
    for site in &s.sites {
        let r = 1 + site.kind.rank() as i64;
        let fill = if s.factions[site.faction.index()].seat == site.id { 0xffffa0 } else { 0xffffff };
        dot(site.pos, r, fill);
    }
}

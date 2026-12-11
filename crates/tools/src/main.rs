use std::path::PathBuf;
use std::time::Instant;

use worldgen::preview::{Layer, render};
use worldgen::{WorldConfig, generate};

const USAGE: &str = "usage: tools uiart [--out DIR]
       tools worldgen [--seeds 1-4 | --seed N] [--size METERS] [--px PIXELS] [--out DIR] [--all-layers] [--town] [--dungeon] [--society]";

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("worldgen") => worldgen(&args[1..]),
        Some("uiart") => uiart(&args[1..]),
        _ => eprintln!("{USAGE}"),
    }
}

/// Writes the HUD art (see the uiart crate) as PNG files.
fn uiart(args: &[String]) {
    let out = match args {
        [flag, dir] if flag == "--out" => PathBuf::from(dir),
        [] => PathBuf::from("assets/ui"),
        _ => panic!("{USAGE}"),
    };
    std::fs::create_dir_all(&out).expect("create output dir");
    let start = Instant::now();
    for (name, img) in uiart::all() {
        let path = out.join(name);
        img.save(&path).expect("write png");
        println!("{} ({}x{})", path.display(), img.width(), img.height());
    }
    println!("done in {:.1}s", start.elapsed().as_secs_f32());
}

fn worldgen(args: &[String]) {
    let mut seeds = vec![1u64];
    let mut size = WorldConfig::default().size;
    let mut px = 1024usize;
    let mut out = PathBuf::from("maps");
    let mut all_layers = false;
    let mut town = false;
    let mut dungeon = false;
    let mut society = false;

    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().cloned().unwrap_or_else(|| panic!("{a} needs a value\n{USAGE}"));
        match a.as_str() {
            "--seed" => seeds = vec![val().parse().expect("seed")],
            "--seeds" => {
                let v = val();
                let (a, b) = v.split_once('-').expect("--seeds wants A-B");
                seeds = (a.parse().unwrap()..=b.parse().unwrap()).collect();
            }
            "--size" => size = val().parse().expect("size"),
            "--px" => px = val().parse().expect("px"),
            "--out" => out = PathBuf::from(val()),
            "--all-layers" => all_layers = true,
            "--town" => town = true,
            "--dungeon" => dungeon = true,
            "--society" => society = true,
            _ => panic!("unknown argument {a}\n{USAGE}"),
        }
    }
    std::fs::create_dir_all(&out).expect("create output dir");

    for seed in seeds {
        let cfg = WorldConfig { seed, size, ..Default::default() };
        let start = Instant::now();
        let map = generate(cfg, &|_, _| {});
        println!("seed {seed}: {:.1}s  {}", start.elapsed().as_secs_f32(), map.stats());

        let mut layers = vec![("relief", Layer::Relief)];
        if society {
            layers.push(("political", Layer::Political));
            let path = out.join(format!("seed{seed}_society.md"));
            std::fs::write(&path, worldgen::society::report::report(&map.society)).expect("write society report");
        }
        if all_layers {
            layers.extend([("height", Layer::Height), ("moisture", Layer::Moisture), ("temperature", Layer::Temperature)]);
        }
        if town
            && let Some(t) = map.settlements.first() {
                let pixels = town_plan(&map, t, px);
                let path = out.join(format!("seed{seed}_town.png"));
                image::save_buffer(&path, &pixels, px as u32, px as u32, image::ExtendedColorType::Rgba8).expect("write png");
            }
        if dungeon && let Some(d) = map.dungeons.first() {
            let (w, h, pixels) = dungeon_plan(d);
            let path = out.join(format!("seed{seed}_dungeon.png"));
            image::save_buffer(&path, &pixels, w, h, image::ExtendedColorType::Rgba8).expect("write png");
        }
        for (name, layer) in layers {
            let pixels = render(&map, layer, px);
            let path = out.join(format!("seed{seed}_{name}.png"));
            image::save_buffer(&path, &pixels, px as u32, px as u32, image::ExtendedColorType::Rgba8).expect("write png");
        }
    }
}

fn town_plan(map: &worldgen::WorldMap, t: &worldgen::settlement::Settlement, px: usize) -> Vec<u8> {
    use rayon::prelude::*;
    let extent = t.radius + 30.0;
    let mut out = vec![0u8; px * px * 4];
    out.par_chunks_mut(px * 4).enumerate().for_each(|(y, row)| {
        for x in 0..px {
            let wx = t.center.x - extent + (x as f64 + 0.5) / px as f64 * extent * 2.0;
            let wz = t.center.y - extent + (y as f64 + 0.5) / px as f64 * extent * 2.0;
            let mut c = map.biome_at(wx, wz).info().color;
            if map.water_at(wx, wz).is_some() {
                c = 0x3d7ec2;
            }
            if t.road_distance(wx, wz) < worldgen::settlement::ROAD_WIDTH as f64 / 2.0 || t.center.distance(worldgen::glam::DVec2::new(wx, wz)) < t.plaza_radius {
                c = 0x9a8060;
            }
            for b in &t.buildings {
                if b.contains(wx, wz, 0.0) {
                    c = match b.kind {
                        worldgen::settlement::BuildingKind::House => 0x7a3b2e,
                        worldgen::settlement::BuildingKind::Tavern => 0xd08020,
                        worldgen::settlement::BuildingKind::Hall => 0xc03030,
                        worldgen::settlement::BuildingKind::Temple => 0xe0e0f0,
                        worldgen::settlement::BuildingKind::Shop => 0x30a060,
                        worldgen::settlement::BuildingKind::Smithy => 0x404040,
                    };
                }
            }
            for p in &t.props {
                if (p.pos.x - wx).hypot(p.pos.z - wz) < 0.8 {
                    c = 0xffff40;
                }
            }
            let rgb = [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255];
            row[x * 4..x * 4 + 4].copy_from_slice(&rgb);
        }
    });
    out
}

/// Top down plan of a dungeon: brighter is higher, stairs are striped, red dots are foes, gold is the chest.
fn dungeon_plan(d: &worldgen::dungeon::Dungeon) -> (u32, u32, Vec<u8>) {
    use worldgen::dungeon::{Foe, H, TILE, W};
    let s = 16usize;
    let (w, h) = (W * s, H * s);
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let (i, j) = (x / s, y / s);
            let c = d.cell(i, j);
            let mut v = if c.open() { (90.0 + (c.floor + 8.0) * 6.0).clamp(40.0, 230.0) as u8 } else { 20 };
            if c.stair.is_some() && (x + y) % 6 < 2 {
                v = v.saturating_sub(50);
            }
            if c.shaft {
                v = 255;
            }
            let mut rgb = [v, v, (v as f32 * 0.9) as u8];
            let (lx, lz) = ((x as f32 + 0.5) / s as f32 * TILE, (y as f32 + 0.5) / s as f32 * TILE);
            for f in &d.foes {
                if (f.pos.x - lx).hypot(f.pos.z - lz) < 0.9 {
                    rgb = match f.foe {
                        Foe::Lord => [255, 0, 255],
                        Foe::Archer => [60, 200, 60],
                        Foe::Guard => [60, 120, 255],
                        Foe::Skeleton => [230, 40, 40],
                    };
                }
            }
            if (d.chest.0.x - lx).hypot(d.chest.0.z - lz) < 0.9 {
                rgb = [255, 200, 0];
            }
            let k = (y * w + x) * 4;
            out[k..k + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
    }
    (w as u32, h as u32, out)
}

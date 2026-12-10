//! Weather: fronts of cloud and rain drifting across the land, worked out from the seed, the place and the host's
//! clock, so every player sees the same sky without anything being sent. Where the ground is white (snowfields
//! and the high peaks) it falls as snow.

use crate::biome::Biome;
use crate::map::WorldMap;
use crate::noise::value2;

/// Seconds for the weather to turn over: a front builds and clears in about this time.
const TURNOVER: f64 = 900.0;
/// How far apart fronts are, in meters.
const FRONTS: f64 = 2600.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Weather {
    /// 0 clear sky to 1 overcast.
    pub cloud: f32,
    /// 0 dry to 1 a downpour (or a blizzard).
    pub fall: f32,
    /// It falls as snow here.
    pub snow: bool,
    /// Which way it blows, meters per second (x, z).
    pub wind: [f32; 2],
}

/// Where the ground is white: snowfields, and flat ground above the snowline.
pub fn white_ground(map: &WorldMap, x: f64, z: f64) -> bool {
    map.biome_at(x, z) == Biome::Snow || map.height_at(x, z) > map.cfg.max_height * 0.58
}

/// The weather at a place, `secs` seconds into the world's clock.
pub fn at(map: &WorldMap, x: f64, z: f64, secs: f64) -> Weather {
    let seed = map.cfg.seed ^ 0x3EA7;
    // The fronts drift with a wind that slowly veers.
    let veer = value2(seed ^ 1, secs / 3600.0, 0.0, 1.0) as f64 * std::f64::consts::TAU;
    let (wx, wz) = (veer.cos() * 5.0, veer.sin() * 5.0);
    let (px, pz) = (x - wx * secs, z - wz * secs);
    // Two snapshots of the fronts, blended through time so they build up and break apart as they go.
    let k = (secs / TURNOVER).floor();
    let f = secs / TURNOVER - k;
    let f = f * f * (3.0 - 2.0 * f);
    let slice = |k: f64| {
        let s = seed ^ (k as i64 as u64).wrapping_mul(0x9E37_79B9);
        value2(s, px, pz, FRONTS) * 0.7 + value2(s ^ 7, px, pz, FRONTS * 0.35) * 0.3
    };
    let mut n = slice(k) as f64 * (1.0 - f) + slice(k + 1.0) as f64 * f;
    n += match map.biome_at(x, z) {
        Biome::Badlands | Biome::Steppe | Biome::Beach => -0.14,
        Biome::Swamp | Biome::Forest | Biome::Taiga => 0.07,
        Biome::Snow | Biome::Alpine | Biome::Tundra => 0.05,
        _ => 0.0,
    };
    let s = |e0: f64, e1: f64| ((n - e0) / (e1 - e0)).clamp(0.0, 1.0) as f32;
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    Weather { cloud: smooth(s(0.4, 0.66)), fall: smooth(s(0.56, 0.8)), snow: white_ground(map, x, z), wind: [wx as f32 * 0.6, wz as f32 * 0.6] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{WorldConfig, generate};

    #[test]
    fn weather_comes_and_goes() {
        let map = generate(WorldConfig { seed: 7, size: 4096.0, ..Default::default() }, &|_, _| {});
        let mut wet = 0;
        let mut total = 0;
        let mut changes = 0;
        for k in 0..40 {
            let (x, z) = (300.0 + k as f64 * 90.0, 3800.0 - k as f64 * 85.0);
            let mut last = None;
            for step in 0..48 {
                let w = at(&map, x, z, step as f64 * 300.0);
                assert!((0.0..=1.0).contains(&w.fall) && (0.0..=1.0).contains(&w.cloud));
                assert!(w.fall <= w.cloud + 1e-6, "rain from a clear sky");
                let raining = w.fall > 0.2;
                wet += raining as usize;
                total += 1;
                if last.is_some_and(|l| l != raining) {
                    changes += 1;
                }
                last = Some(raining);
            }
        }
        let share = wet as f32 / total as f32;
        eprintln!("raining {:.0}% of the time, {changes} changes", share * 100.0);
        assert!((0.05..0.45).contains(&share), "it rains {:.0}% of the time", share * 100.0);
        assert!(changes > 20, "the weather hardly changes");
    }
}

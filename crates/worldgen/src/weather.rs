//! Weather: fronts of cloud and rain drifting across the land, over a slower, wider pattern of clear, sunny and
//! overcast skies, worked out from the seed, the place and the host's clock, so every player sees the same sky
//! without anything being sent. Where the ground is white (snowfields and the high peaks) it falls as snow.

use crate::biome::Biome;
use crate::map::WorldMap;
use crate::noise::value2;

/// Seconds for the weather to turn over: a front builds and clears in about this time.
const TURNOVER: f64 = 900.0;
/// How far apart fronts are, in meters.
const FRONTS: f64 = 2600.0;
/// Clear, sunny and overcast spells last longer and spread wider than the rain.
const SPELL_TURNOVER: f64 = 2100.0;
const SPELLS: f64 = 5200.0;

/// The kinds of sky, as people would name them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sky {
    /// Not a cloud: deep blue by day, every star at night.
    Clear,
    /// Sun with fair weather clouds drifting by: the usual sky.
    Sunny,
    /// One grey sheet of cloud: no sun, flat light, no stars.
    Overcast,
    Rain,
    Snow,
}

impl Sky {
    pub fn name(self) -> &'static str {
        match self {
            Sky::Clear => "clear",
            Sky::Sunny => "sunny",
            Sky::Overcast => "overcast",
            Sky::Rain => "rain",
            Sky::Snow => "snow",
        }
    }

    /// Cloud cover and fall that make this sky (for forcing it).
    pub fn looks(self) -> (f32, f32) {
        match self {
            Sky::Clear => (0.0, 0.0),
            Sky::Sunny => (SUNNY, 0.0),
            Sky::Overcast => (1.0, 0.0),
            Sky::Rain | Sky::Snow => (1.0, 0.8),
        }
    }

    pub fn parse(s: &str) -> Option<Sky> {
        [Sky::Clear, Sky::Sunny, Sky::Overcast, Sky::Rain, Sky::Snow].into_iter().find(|k| k.name() == s.to_lowercase())
    }
}

/// Cloud cover of a sunny sky.
pub const SUNNY: f32 = 0.3;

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

impl Weather {
    /// What kind of sky this is.
    pub fn sky(&self) -> Sky {
        if self.fall > 0.2 {
            if self.snow { Sky::Snow } else { Sky::Rain }
        } else if self.cloud > 0.7 {
            Sky::Overcast
        } else if self.cloud < 0.12 {
            Sky::Clear
        } else {
            Sky::Sunny
        }
    }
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
    // The spell: clear, sunny or overcast, from a slower and wider pattern that drifts with the same wind.
    let k2 = (secs / SPELL_TURNOVER).floor();
    let f2 = secs / SPELL_TURNOVER - k2;
    let f2 = f2 * f2 * (3.0 - 2.0 * f2);
    let spell = |k: f64| {
        let s = seed ^ 0x5E11 ^ (k as i64 as u64).wrapping_mul(0x9E37_79B9);
        value2(s, px, pz, SPELLS) * 0.75 + value2(s ^ 3, px, pz, SPELLS * 0.4) * 0.25
    };
    let mut b = spell(k2) * (1.0 - f2 as f32) + spell(k2 + 1.0) * f2 as f32;
    b += match map.biome_at(x, z) {
        Biome::Badlands | Biome::Steppe | Biome::Beach => -0.1,
        Biome::Swamp | Biome::Taiga => 0.05,
        _ => 0.0,
    };
    let ramp = |e0: f32, e1: f32| smooth(((b - e0) / (e1 - e0)).clamp(0.0, 1.0));
    let cover = SUNNY * ramp(0.37, 0.43) + (1.0 - SUNNY) * ramp(0.58, 0.66);
    Weather { cloud: smooth(s(0.4, 0.66)).max(cover), fall: smooth(s(0.56, 0.8)), snow: white_ground(map, x, z), wind: [wx as f32 * 0.6, wz as f32 * 0.6] }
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
        // Every kind of sky turns up, sunny most.
        let mut kinds = std::collections::HashMap::new();
        for k in 0..60 {
            let (x, z) = (200.0 + k as f64 * 61.0, 3900.0 - k as f64 * 59.0);
            for step in 0..60 {
                *kinds.entry(at(&map, x, z, step as f64 * 400.0).sky()).or_insert(0usize) += 1;
            }
        }
        let n = 3600.0;
        let part = |s: Sky| kinds.get(&s).copied().unwrap_or(0) as f32 / n;
        eprintln!("clear {:.0}% sunny {:.0}% overcast {:.0}% rain or snow {:.0}%", part(Sky::Clear) * 100.0, part(Sky::Sunny) * 100.0, part(Sky::Overcast) * 100.0, (part(Sky::Rain) + part(Sky::Snow)) * 100.0);
        assert!(part(Sky::Clear) > 0.1 && part(Sky::Overcast) > 0.1, "{kinds:?}");
        assert!(part(Sky::Sunny) > part(Sky::Clear) && part(Sky::Sunny) > part(Sky::Overcast), "{kinds:?}");
        assert!((0.05..0.45).contains(&share), "it rains {:.0}% of the time", share * 100.0);
        assert!(changes > 20, "the weather hardly changes");
    }
}

use engine::glam::Vec3;
use engine::render::Lighting;

use crate::assets::rgb;

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where the sun is on its circle (radians: 0 rising in the east, PI/2 at noon, PI setting, 3PI/2 at midnight) at a
/// time of day (0 midnight, 0.5 noon). The sun is up for three quarters of the day, rising at 03:00 and setting at 21:00:
/// it crawls through the day and hurries under the ground at night, changing speed smoothly.
pub fn sun_angle(time_of_day: f32) -> f32 {
    use std::f32::consts::TAU;
    let u = (time_of_day - 0.5 + 0.5).rem_euclid(1.0) - 0.5;
    // f(u) = u + a sin(2 pi u) + c sin(4 pi u): odd, f(0.5) = 0.5, f(0.375) = 0.25 (sunset), rising all the way.
    let (a, c) = (-0.1425, 0.0242);
    let f = u + a * (TAU * u).sin() + c * (2.0 * TAU * u).sin();
    f * TAU + std::f32::consts::FRAC_PI_2
}

/// time_of_day: 0 is midnight, 0.5 noon; the sun rises at 0.125 and sets at 0.875. `moon_phase`: 0 new, 0.5 full.
pub fn lighting(time_of_day: f32, fog_density: f32, moon_phase: f32) -> Lighting {
    let angle = sun_angle(time_of_day);
    let sun = Vec3::new(angle.cos(), angle.sin(), 0.35).normalize();
    // The moon rides opposite the sun, a little off its path: up all night.
    let moon = Vec3::new(-angle.cos(), -angle.sin(), -0.15).normalize();
    let elevation = sun.y;
    let day = smoothstep(-0.2, 0.25, elevation);
    let golden = (1.0 - smoothstep(0.0, 0.35, elevation.abs())) * smoothstep(-0.18, 0.0, elevation);

    let night_zenith = rgb(0x050816);
    let night_horizon = rgb(0x111a2e);
    let zenith = night_zenith.lerp(rgb(0x4d86c9), day);
    let horizon = night_horizon.lerp(rgb(0xc3d6e8), day).lerp(rgb(0xe89a68), golden * 0.7);

    // How much of the moon is lit: 0 new, 1 full.
    let lit = 0.5 - 0.5 * (moon_phase * std::f32::consts::TAU).cos();
    let (light_dir, light_color) = if elevation > -0.05 {
        let warm = rgb(0xffb070).lerp(rgb(0xfff1dc), smoothstep(0.0, 0.4, elevation));
        (sun, warm * day * 1.1)
    } else {
        let up = smoothstep(-0.05, 0.2, moon.y);
        (moon, rgb(0x5a6a90) * (0.16 + 0.32 * lit) * up)
    };

    Lighting {
        sun_dir: light_dir,
        sun_color: light_color,
        zenith,
        horizon,
        ground: rgb(0x4a4236).lerp(rgb(0x0c0d10), 1.0 - day),
        ambient: 0.29 + 0.46 * day + 0.06 * lit * (1.0 - day),
        fog_density,
        outdoor_lights: 1.0 - smoothstep(-0.05, 0.15, elevation),
        moon_dir: moon,
        moon_phase,
        stars: 1.0 - smoothstep(-0.2, 0.0, elevation),
        star_turn: time_of_day * std::f32::consts::TAU,
        cloud: 0.0,
        cloud_drift: [0.0; 2],
    }
}

/// Clouds: fair weather heaps (cloud about 0.3) leave the sun alone; as they thicken to overcast they grey the sky,
/// hide the sun and moon and flatten the light. Rain and snow thicken the air. `snowy` 0 rain to 1 snow.
pub fn weather(mut l: Lighting, cloud: f32, fall: f32, snowy: f32, drift: [f32; 2]) -> Lighting {
    l.cloud = cloud;
    l.cloud_drift = drift;
    let overcast = smoothstep(0.3, 1.0, cloud);
    if overcast <= 0.0 && fall <= 0.0 {
        return l;
    }
    let lum = |c: Vec3| c.dot(Vec3::new(0.3, 0.55, 0.15));
    let grey = |c: Vec3, k: f32| Vec3::splat(lum(c) * k) * Vec3::new(0.97, 1.0, 1.04);
    let veil = overcast.max(fall) * 0.85;
    l.zenith = l.zenith.lerp(grey(l.horizon, 0.78 + 0.25 * snowy), veil);
    l.horizon = l.horizon.lerp(grey(l.horizon, 0.88 + 0.2 * snowy), veil);
    l.sun_color *= 1.0 - 0.78 * overcast.max(fall);
    // Under a grey sky the light comes from everywhere: a little more ambient by day.
    let day = smoothstep(0.0, 0.3, l.sun_dir.y) * (1.0 - l.stars);
    l.ambient *= 1.0 + overcast * 0.14 * day;
    l.stars *= 1.0 - overcast;
    l.fog_density *= 1.0 + overcast * 0.6 + fall * (2.5 + 3.0 * snowy);
    l
}

/// Blends toward the closed in, torch lit look of a crypt. `amount` is 0 outside, 1 underground.
pub fn underground(mut l: Lighting, amount: f32) -> Lighting {
    if amount <= 0.0 {
        return l;
    }
    let dark = rgb(0x2a241e);
    l.zenith = l.zenith.lerp(dark, amount);
    l.horizon = l.horizon.lerp(dark, amount);
    l.ground = l.ground.lerp(dark * 0.7, amount);
    l.ambient += (0.5 - l.ambient) * amount;
    l.fog_density += (0.03 - l.fog_density) * amount;
    l.stars *= 1.0 - amount;
    l.cloud *= 1.0 - amount;
    l
}

/// The moon's phase (0 new, 0.5 full), `secs` into the world's clock: full at the start, waning to a thin crescent,
/// then waxing back over eight days of 48 minutes; never quite new, so nights always have a moon.
pub fn moon_phase(secs: f64) -> f32 {
    let cycle = 8.0 * 48.0 * 60.0;
    0.5 + 0.36 * ((secs / cycle) as f32 * std::f32::consts::TAU).sin()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAYLIGHT: f32 = 0.75;

    #[test]
    fn the_sun_is_up_three_quarters_of_the_day() {
        let n = 2400;
        let up = (0..n).filter(|k| sun_angle(*k as f32 / n as f32).sin() > 0.0).count();
        let share = up as f32 / n as f32;
        assert!((share - DAYLIGHT).abs() < 0.01, "sun up {share}");
        // Noon high, midnight low, rising and setting on time, moving forward all the while.
        assert!((sun_angle(0.5) - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        assert!(sun_angle(0.125).sin().abs() < 0.01 && sun_angle(0.875).sin().abs() < 0.01);
        let mut last = sun_angle(0.0);
        for k in 1..n {
            let a = sun_angle(k as f32 / n as f32);
            let step = (a - last).rem_euclid(std::f32::consts::TAU);
            assert!(step > 0.0 && step < 0.05, "the sun jumps at {k}: {step}");
            last = a;
        }
    }
}

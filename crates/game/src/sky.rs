use engine::glam::Vec3;
use engine::render::Lighting;

use crate::assets::rgb;

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// time_of_day: 0 is midnight, 0.25 sunrise, 0.5 noon, 0.75 sunset.
pub fn lighting(time_of_day: f32, fog_density: f32) -> Lighting {
    let angle = (time_of_day - 0.25) * std::f32::consts::TAU;
    let sun = Vec3::new(angle.cos(), angle.sin(), 0.35).normalize();
    let elevation = sun.y;
    let day = smoothstep(-0.12, 0.25, elevation);
    let golden = (1.0 - smoothstep(0.0, 0.35, elevation.abs())) * smoothstep(-0.15, 0.0, elevation);

    let night_zenith = rgb(0x070b1a);
    let night_horizon = rgb(0x121a2e);
    let zenith = night_zenith.lerp(rgb(0x4d86c9), day);
    let horizon = night_horizon.lerp(rgb(0xc3d6e8), day).lerp(rgb(0xe89a68), golden * 0.7);

    let (light_dir, light_color) = if elevation > -0.05 {
        let warm = rgb(0xffb070).lerp(rgb(0xfff1dc), smoothstep(0.0, 0.4, elevation));
        (sun, warm * day * 1.1)
    } else {
        (-sun, rgb(0x5a6a90) * 0.35)
    };

    Lighting {
        sun_dir: light_dir,
        sun_color: light_color,
        zenith,
        horizon,
        ground: rgb(0x4a4236).lerp(rgb(0x0c0d10), 1.0 - day),
        ambient: 0.3 + 0.45 * day,
        fog_density,
        outdoor_lights: 1.0 - smoothstep(-0.05, 0.15, elevation),
    }
}

/// Clouds grey the sky and dim the sun; rain and snow thicken the air. `snowy` 0 rain to 1 snow.
pub fn weather(mut l: Lighting, cloud: f32, fall: f32, snowy: f32) -> Lighting {
    if cloud <= 0.0 && fall <= 0.0 {
        return l;
    }
    let lum = |c: Vec3| c.dot(Vec3::new(0.3, 0.55, 0.15));
    let grey = |c: Vec3, k: f32| Vec3::splat(lum(c) * k) * Vec3::new(0.97, 1.0, 1.04);
    let overcast = cloud * 0.85;
    l.zenith = l.zenith.lerp(grey(l.horizon, 0.78 + 0.25 * snowy), overcast);
    l.horizon = l.horizon.lerp(grey(l.horizon, 0.88 + 0.2 * snowy), overcast);
    l.sun_color *= 1.0 - 0.7 * cloud;
    l.ambient *= 1.0 + 0.12 * cloud;
    l.fog_density *= 1.0 + fall * (2.5 + 3.0 * snowy);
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
    l
}

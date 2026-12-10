use crate::rng::Rng;

/// 2D Perlin noise. Uses only +, *, floor so results match across platforms.
#[derive(Clone)]
pub struct Perlin {
    perm: [u8; 512],
}

fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn grad(h: u8, x: f32, y: f32) -> f32 {
    match h & 7 {
        0 => x + y,
        1 => -x + y,
        2 => x - y,
        3 => -x - y,
        4 => x,
        5 => -x,
        6 => y,
        _ => -y,
    }
}

impl Perlin {
    pub fn new(seed: u64) -> Self {
        let mut p: [u8; 256] = std::array::from_fn(|i| i as u8);
        let mut rng = Rng::new(seed);
        for i in (1..256).rev() {
            let j = (rng.next_u64() % (i as u64 + 1)) as usize;
            p.swap(i, j);
        }
        let perm = std::array::from_fn(|i| p[i & 255]);
        Self { perm }
    }

    /// Roughly in [-1, 1].
    pub fn get(&self, x: f32, y: f32) -> f32 {
        let xf = x.floor();
        let yf = y.floor();
        let xi = (xf as i32 & 255) as usize;
        let yi = (yf as i32 & 255) as usize;
        let fx = x - xf;
        let fy = y - yf;
        let u = fade(fx);
        let v = fade(fy);
        let p = &self.perm;
        let aa = p[p[xi] as usize + yi];
        let ab = p[p[xi] as usize + yi + 1];
        let ba = p[p[xi + 1] as usize + yi];
        let bb = p[p[xi + 1] as usize + yi + 1];
        let x1 = grad(aa, fx, fy) + u * (grad(ba, fx - 1.0, fy) - grad(aa, fx, fy));
        let x2 = grad(ab, fx, fy - 1.0) + u * (grad(bb, fx - 1.0, fy - 1.0) - grad(ab, fx, fy - 1.0));
        (x1 + v * (x2 - x1)) * 1.4
    }

    pub fn fbm(&self, x: f32, y: f32, octaves: u32) -> f32 {
        let (mut sum, mut amp, mut freq, mut norm) = (0.0, 1.0, 1.0, 0.0);
        for o in 0..octaves {
            let off = o as f32 * 17.31;
            sum += self.get(x * freq + off, y * freq - off) * amp;
            norm += amp;
            amp *= 0.5;
            freq *= 2.0;
        }
        sum / norm
    }

    /// Sharp ridges in [0, 1], used for mountain ranges.
    pub fn ridged(&self, x: f32, y: f32, octaves: u32) -> f32 {
        let (mut sum, mut amp, mut freq, mut norm, mut weight) = (0.0, 1.0, 1.0, 0.0, 1.0f32);
        for o in 0..octaves {
            let off = o as f32 * 31.7;
            let mut n = 1.0 - self.get(x * freq + off, y * freq + off).abs();
            n *= n;
            n *= weight;
            weight = (n * 2.0).clamp(0.0, 1.0);
            sum += n * amp;
            norm += amp;
            amp *= 0.5;
            freq *= 2.0;
        }
        sum / norm
    }
}

pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Smooth value noise in 0..1 with features about `scale` units across. Cheap, needs no tables.
pub fn value2(seed: u64, x: f64, z: f64, scale: f64) -> f32 {
    let smooth = |t: f64| t * t * (3.0 - 2.0 * t);
    let (fx, fz) = (x / scale, z / scale);
    let (ix, iz) = (fx.floor() as i64, fz.floor() as i64);
    let (tx, tz) = (smooth(fx - ix as f64), smooth(fz - iz as f64));
    let c = |dx: i64, dz: i64| crate::rng::unit(crate::rng::hash3(seed, ix + dx, iz + dz)) as f64;
    let a = c(0, 0) + (c(1, 0) - c(0, 0)) * tx;
    let b = c(0, 1) + (c(1, 1) - c(0, 1)) * tx;
    (a + (b - a) * tz) as f32
}

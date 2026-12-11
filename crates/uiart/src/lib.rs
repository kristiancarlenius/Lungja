//! Procedural UI art in a steampunk style: polished brass and copper riveted over dark walnut, ivory dials,
//! parchment, glass vials for health, magic and stamina, and a brass compass.
//!
//! Everything is painted from signed distance shapes and a height map that is lit like metal, so it stays
//! sharp at any scale and is easy to tweak. `tools uiart` writes the images to `assets/ui/`; the game loads
//! those files and draws what moves (fluids, the compass ring, the map) and the words on top using the layout
//! below.

use image::RgbaImage;
use rayon::prelude::*;

/// Pixels per UI point in the generated images.
pub const SCALE: f32 = 3.0;

/// Where things sit, in UI points. The game uses the same numbers to place what it draws over the art.
pub mod layout {
    /// Bottom left panel with the three vials.
    pub const VITALS: (f32, f32) = (204.0, 256.0);
    /// One vial image.
    pub const TUBE: (f32, f32) = (36.0, 150.0);
    /// Left edge of each vial inside the vitals panel.
    pub const TUBE_X: [f32; 3] = [22.0, 84.0, 146.0];
    pub const TUBE_Y: f32 = 34.0;
    /// The inside of the glass, relative to a vial's top left: x0, y0, x1, y1.
    pub const TUBE_INNER: (f32, f32, f32, f32) = (8.0, 16.0, 28.0, 134.0);
    /// Small ivory dials above the vials for the numbers, centered on each vial.
    pub const LCD: (f32, f32) = (44.0, 18.0);
    pub const LCD_Y: f32 = 10.0;
    /// Brass name plates under the vials (their top).
    pub const LABEL_Y: f32 = 189.0;
    /// Ivory strip for level and armor, and the glass channel for experience under it.
    pub const INFO_Y: f32 = 205.0;
    pub const XP_BAR: (f32, f32, f32, f32) = (22.0, 224.0, 182.0, 230.0);

    /// Bottom right panel with the weapon card file.
    pub const ROLODEX: (f32, f32) = (308.0, 180.0);
    /// The parchment window the cards turn in: x0, y0, x1, y1.
    pub const SCREEN: (f32, f32, f32, f32) = (44.0, 18.0, 294.0, 166.0);

    /// Menu panel (main menu, character creation, settings) and the parchment inside it.
    pub const MENU: (f32, f32) = (320.0, 400.0);
    pub const MENU_SCREEN: (f32, f32, f32, f32) = (28.0, 28.0, 292.0, 372.0);

    /// Compass housing image (square).
    pub const COMPASS: f32 = 212.0;
    /// The map disc inside the housing.
    pub const RADAR_R: f32 = 66.0;
    /// The ivory band where the turning ring with ticks and letters is drawn.
    pub const BEZEL: (f32, f32) = (72.0, 92.0);

    /// Window frame, drawn as nine slices: corners of `FRAME_BORDER` kept, edges stretched, middle empty.
    pub const FRAME: f32 = 96.0;
    pub const FRAME_BORDER: f32 = 30.0;
    /// How far the parchment reaches under the frame from its outer edge.
    pub const FRAME_INSET: f32 = 22.0;

    /// A brass name plate, drawn in three slices: the end caps kept, the middle stretched.
    pub const PLAQUE: (f32, f32) = (120.0, 34.0);
    pub const PLAQUE_CAP: f32 = 18.0;

    /// The parchment tile, in pixels (it repeats).
    pub const PARCHMENT_PX: u32 = 256;
}

use layout::*;

type Rgb = [f32; 3];

const BRASS: Rgb = [0.80, 0.60, 0.28];
const BRASS_DARK: Rgb = [0.36, 0.23, 0.09];
const COPPER: Rgb = [0.68, 0.36, 0.19];
const WALNUT: Rgb = [0.30, 0.17, 0.09];
const WALNUT_DARK: Rgb = [0.10, 0.055, 0.03];
const IVORY: Rgb = [0.92, 0.87, 0.74];
const PARCH: Rgb = [0.90, 0.81, 0.62];
const PARCH_DARK: Rgb = [0.70, 0.56, 0.36];
const VERDIGRIS: Rgb = [0.30, 0.52, 0.44];
const INK: Rgb = [0.16, 0.10, 0.05];

// --- small math -----------------------------------------------------------------------------------------

fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp01((x - e0) / (e1 - e0));
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn scale(c: Rgb, k: f32) -> Rgb {
    [c[0] * k, c[1] * k, c[2] * k]
}

fn add(a: Rgb, b: Rgb) -> Rgb {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0xff_ffff) as f32 / 0xff_ffff as f32
}

/// Value noise; with `period` > 0 it repeats every `period` cells.
fn noise_p(x: f32, y: f32, seed: u32, period: i32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let w = |v: i32| if period > 0 { v.rem_euclid(period) } else { v };
    let a = hash(w(xi), w(yi), seed);
    let b = hash(w(xi + 1), w(yi), seed);
    let c = hash(w(xi), w(yi + 1), seed);
    let d = hash(w(xi + 1), w(yi + 1), seed);
    let top = a + (b - a) * sx;
    let bot = c + (d - c) * sx;
    top + (bot - top) * sy
}

fn noise(x: f32, y: f32, seed: u32) -> f32 {
    noise_p(x, y, seed, 0)
}

fn fbm(x: f32, y: f32, seed: u32, octaves: u32) -> f32 {
    let (mut sum, mut amp, mut f, mut norm) = (0.0, 1.0, 1.0, 0.0);
    for o in 0..octaves {
        sum += noise(x * f, y * f, seed + o * 17) * amp;
        norm += amp;
        amp *= 0.5;
        f *= 2.0;
    }
    sum / norm
}

fn sd_round_rect(p: (f32, f32), r: (f32, f32, f32, f32), radius: f32) -> f32 {
    let (cx, cy) = ((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0);
    let (hx, hy) = ((r.2 - r.0) / 2.0 - radius, (r.3 - r.1) / 2.0 - radius);
    let (qx, qy) = ((p.0 - cx).abs() - hx, (p.1 - cy).abs() - hy);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - radius
}

fn sd_circle(p: (f32, f32), c: (f32, f32), r: f32) -> f32 {
    ((p.0 - c.0).powi(2) + (p.1 - c.1).powi(2)).sqrt() - r
}

/// Antialiased coverage of a shape from its distance, in points.
fn cover(d: f32) -> f32 {
    clamp01(0.5 - d * SCALE)
}

// --- surfaces -------------------------------------------------------------------------------------------

/// What one pixel is made of, before lighting.
#[derive(Clone, Copy)]
struct Surface {
    height: f32,
    albedo: Rgb,
    /// 0 rough, 1 polished.
    shine: f32,
    emit: Rgb,
    alpha: f32,
}

const EMPTY: Surface = Surface { height: 0.0, albedo: [0.0; 3], shine: 0.0, emit: [0.0; 3], alpha: 0.0 };

/// Lights a height field under a warm light from the top left, like gaslight on metal.
fn light(s: &[Surface], w: usize, h: usize, bump: f32) -> RgbaImage {
    let l = normalize([-0.45, -0.65, 0.62]);
    let half = normalize([l[0], l[1], l[2] + 1.0]);
    let at = |x: isize, y: isize| s[(y.clamp(0, h as isize - 1) as usize) * w + x.clamp(0, w as isize - 1) as usize].height;
    let px: Vec<[u8; 4]> = (0..w * h)
        .into_par_iter()
        .map(|k| {
            let (x, y) = ((k % w) as isize, (k / w) as isize);
            let p = s[k];
            if p.alpha <= 0.0 {
                return [0, 0, 0, 0];
            }
            let dx = (at(x + 1, y) - at(x - 1, y)) * 0.5 * bump;
            let dy = (at(x, y + 1) - at(x, y - 1)) * 0.5 * bump;
            let n = normalize([-dx, -dy, 1.0]);
            let diffuse = dot(n, l).max(0.0);
            let spec = dot(n, half).max(0.0).powf(14.0 + 60.0 * p.shine) * (0.15 + 1.0 * p.shine);
            let lit = add(scale(p.albedo, 0.3 + 0.95 * diffuse), scale([1.0, 0.88, 0.66], spec));
            let c = add(lit, p.emit);
            let to8 = |v: f32| (clamp01(v).powf(1.0 / 1.05) * 255.0).round() as u8;
            [to8(c[0]), to8(c[1]), to8(c[2]), (clamp01(p.alpha) * 255.0).round() as u8]
        })
        .collect();
    let mut img = RgbaImage::new(w as u32, h as u32);
    for (k, c) in px.into_iter().enumerate() {
        img.put_pixel((k % w) as u32, (k / w) as u32, image::Rgba(c));
    }
    img
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
    [v[0] / l, v[1] / l, v[2] / l]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn render(w_pt: f32, h_pt: f32, f: impl Fn((f32, f32)) -> Surface + Sync, bump: f32) -> RgbaImage {
    let (w, h) = ((w_pt * SCALE).round() as usize, (h_pt * SCALE).round() as usize);
    let surf: Vec<Surface> = (0..w * h)
        .into_par_iter()
        .map(|k| {
            let p = (((k % w) as f32 + 0.5) / SCALE, ((k / w) as f32 + 0.5) / SCALE);
            f(p)
        })
        .collect();
    light(&surf, w, h, bump)
}

// --- materials ------------------------------------------------------------------------------------------

/// Polished brass with fine brushing, darker tarnish and a touch of verdigris in the low spots.
fn brass(p: (f32, f32), seed: u32) -> Rgb {
    let brush = noise(p.0 * 0.06, p.1 * 2.5, seed) * 0.5 + noise(p.0 * 0.25, p.1 * 7.0, seed + 3) * 0.25;
    let tarnish = fbm(p.0 * 0.05, p.1 * 0.05, seed + 9, 4);
    let base = mix(BRASS_DARK, BRASS, 0.62 + 0.38 * tarnish);
    let base = scale(base, 0.9 + 0.22 * brush);
    let green = smooth(0.74, 0.88, fbm(p.0 * 0.04 + 7.0, p.1 * 0.04, seed + 21, 4));
    mix(base, VERDIGRIS, green * 0.22)
}

/// Copper, a little redder and more worn than the brass.
fn copper(p: (f32, f32), seed: u32) -> Rgb {
    let wear = fbm(p.0 * 0.06, p.1 * 0.06, seed + 3, 4);
    scale(mix(scale(COPPER, 0.55), COPPER, 0.5 + 0.5 * wear), 0.92 + 0.15 * noise(p.0 * 0.2, p.1 * 3.0, seed))
}

/// Dark walnut. The grain runs along y when `vertical`, else along x.
fn wood(p: (f32, f32), seed: u32, vertical: bool) -> Rgb {
    let (u, v) = if vertical { (p.0, p.1) } else { (p.1, p.0) };
    let warp = fbm(u * 0.06, v * 0.01, seed, 4) * 7.0;
    let rings = ((u * 0.8 + warp) * 1.3).sin() * 0.5 + 0.5;
    let fine = noise(u * 3.0, v * 0.06, seed + 5);
    let t = 0.3 + 0.45 * rings.powf(1.6) + 0.25 * fine;
    let pores = if hash((u * 3.0) as i32, (v * 0.5) as i32, seed + 9) > 0.94 { 0.72 } else { 1.0 };
    scale(mix(WALNUT_DARK, WALNUT, t), pores)
}

/// Parchment: blotchy cream with fibers and specks.
fn parchment(p: (f32, f32), seed: u32) -> Rgb {
    let blot = fbm(p.0 * 0.025, p.1 * 0.025, seed, 5);
    let fiber = noise(p.0 * 0.7, p.1 * 0.07, seed + 4) * 0.5 + noise(p.0 * 0.07, p.1 * 0.7, seed + 6) * 0.5;
    let speck = if hash((p.0 * 2.0) as i32, (p.1 * 2.0) as i32, seed + 8) > 0.992 { 0.75 } else { 1.0 };
    scale(mix(PARCH_DARK, PARCH, 0.5 + 0.5 * blot), (0.94 + 0.08 * fiber) * speck)
}

/// A domed rivet: (height, coverage).
fn rivet(p: (f32, f32), c: (f32, f32), r: f32) -> Option<(f32, f32)> {
    let d = ((p.0 - c.0).powi(2) + (p.1 - c.1).powi(2)).sqrt();
    if d > r + 1.0 {
        return None;
    }
    let dome = (1.0 - (d / r).powi(2)).max(0.0).sqrt() * 1.8;
    // A dark ring where it sits in the plate.
    let ring = 1.0 - smooth(0.0, 0.6, (d - r).abs());
    Some((dome - ring * 0.5, cover(d - r)))
}

/// Adds rivets to a surface.
fn rivets(s: &mut Surface, p: (f32, f32), at: &[(f32, f32)], r: f32, seed: u32) {
    for &c in at {
        if let Some((h, k)) = rivet(p, c, r) {
            s.height = s.height * (1.0 - k) + (s.height + h) * k;
            s.albedo = mix(s.albedo, scale(brass(p, seed + 40), 1.05), k);
            s.shine = s.shine.max(0.85 * k);
        }
    }
}

/// A cut line: lowers and darkens the metal where `d` (distance to the line) is under `width`.
fn engrave(s: &mut Surface, d: f32, width: f32) {
    let k = 1.0 - smooth(width * 0.4, width, d.abs());
    s.height -= k * 0.5;
    s.albedo = mix(s.albedo, scale(s.albedo, 0.35), k);
}

/// Distance to a gear's outline (negative inside): `teeth` teeth around radius `r`, five spoke holes and an axle.
fn gear(p: (f32, f32), c: (f32, f32), r: f32, teeth: u32, phase: f32) -> f32 {
    let (dx, dy) = (p.0 - c.0, p.1 - c.1);
    let d = (dx * dx + dy * dy).sqrt();
    let a = dy.atan2(dx);
    let t = (a / std::f32::consts::TAU * teeth as f32 + phase).rem_euclid(1.0);
    let tooth = smooth(0.12, 0.28, t) * (1.0 - smooth(0.62, 0.78, t));
    let mut sd = d - (r * 0.8 + r * 0.2 * tooth);
    let ring = r * 0.5;
    for k in 0..5 {
        let ha = k as f32 * std::f32::consts::TAU / 5.0 + phase;
        sd = sd.max(-sd_circle(p, (c.0 + ha.cos() * ring, c.1 + ha.sin() * ring), r * 0.17));
    }
    sd.max(-(d - r * 0.12))
}

/// A raised brass part: bevel from its edge `d` (negative inside).
fn brass_part(p: (f32, f32), d: f32, seed: u32, bevel: f32) -> Surface {
    Surface { height: smooth(0.0, bevel, -d) * 2.5, albedo: brass(p, seed), shine: 0.75, emit: [0.0; 3], alpha: cover(d) }
}

/// A walnut panel with a brass rim of `rim` points around it. `edge` is the distance to the outline.
fn framed(p: (f32, f32), edge: f32, rim: f32, seed: u32, vertical: bool) -> Surface {
    let inside = -edge;
    if inside < rim {
        // The rim: a rounded brass bead with an engraved line along it.
        let t = inside / rim;
        let dome = (1.0 - (2.0 * t - 1.0).powi(2)).max(0.0).sqrt();
        let mut s = Surface { height: 1.0 + dome * 2.4, albedo: brass(p, seed), shine: 0.8, emit: [0.0; 3], alpha: cover(edge) };
        engrave(&mut s, inside - rim * 0.5, 0.5);
        s
    } else {
        // Wood sits lower, with a dark shadow line where it meets the rim.
        let shadow = 1.0 - smooth(0.0, 3.0, inside - rim);
        Surface { height: -shadow * 0.8, albedo: scale(wood(p, seed + 1, vertical), 1.0 - 0.5 * shadow), shine: 0.35, emit: [0.0; 3], alpha: 1.0 }
    }
}

/// A sunken window with a raised brass bezel `bezel` points wide; the floor is `floor`.
fn window(s: &mut Surface, p: (f32, f32), d: f32, bezel: f32, floor: Rgb, floor_shine: f32, seed: u32) {
    if d < bezel && d > -0.5 {
        let t = (d / bezel).clamp(0.0, 1.0);
        let dome = (1.0 - (2.0 * t - 1.0).powi(2)).max(0.0).sqrt();
        s.height = 1.2 + dome * 1.8;
        s.albedo = brass(p, seed + 60);
        s.shine = 0.8;
    }
    let inside = 1.0 - smooth(-0.6, 0.6, d);
    if inside > 0.0 {
        let shadow = smooth(-4.0, 0.0, d);
        s.height = s.height * (1.0 - inside) + (-1.5) * inside;
        s.albedo = mix(s.albedo, scale(floor, 1.0 - 0.45 * shadow), inside);
        s.shine = s.shine * (1.0 - inside) + floor_shine * inside;
    }
}

// --- the images -------------------------------------------------------------------------------------------

/// Bottom left panel: a walnut board in a brass rim, three vial bays with ivory dials above and brass name
/// plates below, an ivory strip and a glass channel for experience, and a steam pipe with a valve along the
/// bottom.
pub fn vitals_panel() -> RgbaImage {
    let (w, h) = VITALS;
    // The left and bottom edges run off screen, so the outline continues past them.
    let outline = (-40.0, 0.0, w, h + 40.0);
    let bays: Vec<(f32, f32, f32, f32)> = TUBE_X.iter().map(|x| (x - 4.0, TUBE_Y - 3.0, x + TUBE.0 + 4.0, TUBE_Y + TUBE.1 + 3.0)).collect();
    let dials: Vec<(f32, f32, f32, f32)> = TUBE_X.iter().map(|x| (x + TUBE.0 / 2.0 - LCD.0 / 2.0, LCD_Y, x + TUBE.0 / 2.0 + LCD.0 / 2.0, LCD_Y + LCD.1)).collect();
    let plates: Vec<(f32, f32, f32, f32)> = TUBE_X.iter().map(|x| (x + TUBE.0 / 2.0 - 26.0, LABEL_Y - 2.0, x + TUBE.0 / 2.0 + 26.0, LABEL_Y + 11.0)).collect();
    let info = (XP_BAR.0 - 2.0, INFO_Y - 3.0, XP_BAR.2 + 2.0, INFO_Y + 13.0);
    let pipe_y = 246.0;
    let mut studs = vec![(w - 5.0, 40.0), (w - 5.0, 120.0), (w - 5.0, 200.0)];
    studs.extend((0..6).map(|k| (14.0 + k as f32 * 34.0, 4.5)));
    render(
        w,
        h,
        |p| {
            let edge = sd_round_rect(p, outline, 24.0);
            if edge > 1.0 {
                return EMPTY;
            }
            let mut s = framed(p, edge, 9.0, 7, true);
            rivets(&mut s, p, &studs, 2.2, 7);
            for b in &bays {
                // Dark velvet lined bays.
                window(&mut s, p, sd_round_rect(p, *b, 6.0), 0.0, [0.12, 0.05, 0.05], 0.1, 7);
            }
            for d in &dials {
                window(&mut s, p, sd_round_rect(p, *d, 4.0) + 2.5, 2.5, IVORY, 0.2, 8);
            }
            for pl in &plates {
                let d = sd_round_rect(p, *pl, 2.5);
                if d < 0.5 {
                    let mut t = brass_part(p, d, 9, 1.5);
                    engrave(&mut t, d + 1.6, 0.35);
                    rivets(&mut t, p, &[(pl.0 + 3.5, (pl.1 + pl.3) / 2.0), (pl.2 - 3.5, (pl.1 + pl.3) / 2.0)], 1.3, 9);
                    let k = t.alpha;
                    s.height = s.height * (1.0 - k) + (t.height + 0.8) * k;
                    s.albedo = mix(s.albedo, t.albedo, k);
                    s.shine = s.shine * (1.0 - k) + t.shine * k;
                }
            }
            window(&mut s, p, sd_round_rect(p, info, 3.0) + 2.0, 2.0, IVORY, 0.2, 10);
            let xp = sd_round_rect(p, (XP_BAR.0 - 2.0, XP_BAR.1 - 2.0, XP_BAR.2 + 2.0, XP_BAR.3 + 2.0), 4.0);
            window(&mut s, p, xp + 2.0, 2.0, [0.08, 0.05, 0.03], 0.9, 11);
            // The steam pipe: a copper cylinder along the bottom, a flange at each joint and a valve wheel.
            let across = (p.1 - pipe_y) / 6.0;
            if across.abs() < 1.0 && p.0 < w - 9.0 {
                let round = (1.0 - across * across).max(0.0).sqrt();
                s.height = 2.0 + round * 4.0;
                s.albedo = copper(p, 12);
                s.shine = 0.7;
                for fx in [40.0, 110.0] {
                    if (p.0 - fx).abs() < 3.0 && across.abs() < 1.0 {
                        s.height += 1.5;
                        s.albedo = brass(p, 13);
                    }
                }
            }
            let wheel = (150.0, pipe_y);
            let g = gear(p, wheel, 9.0, 8, 0.1);
            if g < 0.5 {
                let k = cover(g);
                s.height = s.height * (1.0 - k) + (7.0 + smooth(0.0, 1.5, -g)) * k;
                s.albedo = mix(s.albedo, brass(p, 14), k);
                s.shine = s.shine * (1.0 - k) + 0.8 * k;
            }
            s
        },
        1.3,
    )
}

/// Bottom right panel: a walnut card file in a brass rim; the cards turn behind a parchment window, with a
/// crank gear on the left.
pub fn rolodex_panel() -> RgbaImage {
    let (w, h) = ROLODEX;
    let outline = (0.0, 0.0, w + 40.0, h + 40.0);
    let sc = SCREEN;
    let studs = [(14.0, 4.5), (100.0, 4.5), (190.0, 4.5), (280.0, 4.5), (4.5, 60.0), (4.5, 140.0)];
    render(
        w,
        h,
        |p| {
            let edge = sd_round_rect(p, outline, 24.0);
            if edge > 1.0 {
                return EMPTY;
            }
            let mut s = framed(p, edge, 9.0, 31, false);
            rivets(&mut s, p, &studs, 2.2, 31);
            let d = sd_round_rect(p, sc, 5.0);
            window(&mut s, p, d + 3.0, 3.0, parchment(p, 33), 0.1, 32);
            // The edges of the cards behind the window, top and bottom.
            if d < 0.0 {
                for (y0, dir) in [(sc.1, 1.0), (sc.3, -1.0)] {
                    for k in 1..4 {
                        let y = y0 + dir * (k as f32 * 2.6);
                        let line = 1.0 - smooth(0.2, 0.7, (p.1 - y).abs());
                        s.albedo = mix(s.albedo, scale(s.albedo, 0.72), line * (1.0 - k as f32 * 0.22));
                    }
                }
            }
            // The crank: a gear on the left with a handle.
            let c = (22.0, h * 0.55);
            let g = gear(p, c, 15.0, 10, 0.0);
            if g < 0.5 {
                let k = cover(g);
                s.height = s.height * (1.0 - k) + (3.0 + smooth(0.0, 1.5, -g) * 1.5) * k;
                s.albedo = mix(s.albedo, brass(p, 35), k);
                s.shine = s.shine * (1.0 - k) + 0.8 * k;
            }
            rivets(&mut s, p, &[c], 2.6, 36);
            s
        },
        1.3,
    )
}

/// A glass vial with brass caps. The inside of the glass is almost clear so the fluid drawn behind it shows.
pub fn tube() -> RgbaImage {
    let (w, h) = TUBE;
    let (ix0, iy0, ix1, iy1) = TUBE_INNER;
    let cx = w / 2.0;
    let (w_px, h_px) = ((w * SCALE).round() as usize, (h * SCALE).round() as usize);
    let caps = render(
        w,
        h,
        |p| {
            let in_cap = p.1 < iy0 || p.1 > iy1;
            if !in_cap {
                return EMPTY;
            }
            let top = p.1 < iy0;
            let (y0, y1) = if top { (0.0, iy0) } else { (iy1, h) };
            let edge = sd_round_rect(p, (0.5, y0 + 0.5, w - 0.5, y1 - 0.5), 3.0);
            // A cylinder: the height bulges across x; turned rings run around it.
            let nx = (p.0 - cx) / (w / 2.0);
            let cyl = (1.0 - nx * nx).max(0.0).sqrt() * 4.0;
            let ridge = ((p.1 - y0) * 1.2).sin() * 0.3;
            let mut s = Surface { height: cyl + ridge + smooth(0.0, 1.5, -edge), albedo: brass(p, 51), shine: 0.8, emit: [0.0; 3], alpha: cover(edge) };
            // A copper collar where the cap meets the glass.
            let seam_y = if top { iy0 - 2.0 } else { iy1 + 2.0 };
            let collar = 1.0 - smooth(1.2, 1.9, (p.1 - seam_y).abs());
            s.albedo = mix(s.albedo, copper(p, 52), collar);
            let bolt_y = if top { iy0 / 2.0 - 1.0 } else { (iy1 + h) / 2.0 + 1.0 };
            rivets(&mut s, p, &[(cx, bolt_y)], 2.6, 53);
            s
        },
        1.6,
    );
    let mut img = RgbaImage::new(w_px as u32, h_px as u32);
    for y in 0..h_px {
        for x in 0..w_px {
            let p = ((x as f32 + 0.5) / SCALE, (y as f32 + 0.5) / SCALE);
            let cap = caps.get_pixel(x as u32, y as u32).0;
            if cap[3] > 0 {
                img.put_pixel(x as u32, y as u32, image::Rgba(cap));
                continue;
            }
            // Glass: clear inside, darker rims, two vertical highlights, measuring marks etched on it.
            let (gx0, gx1) = (ix0 - 2.0, ix1 + 2.0);
            let glass = clamp01((p.0 - gx0) * SCALE) * clamp01((gx1 - p.0) * SCALE);
            if glass <= 0.0 {
                continue;
            }
            let t = (p.0 - gx0) / (gx1 - gx0);
            let rim = (1.0 - smooth(0.0, 0.14, t)) + smooth(0.86, 1.0, t);
            let hi1 = (-((t - 0.22) / 0.05).powi(2)).exp();
            let hi2 = (-((t - 0.8) / 0.025).powi(2)).exp() * 0.5;
            let along = 0.75 + 0.25 * (p.1 / h * std::f32::consts::PI).sin();
            let mark_y = (p.1 - iy0) / (iy1 - iy0) * 10.0;
            let long = (mark_y.round() as i32) % 5 == 0;
            let mark_w = if long { 7.0 } else { 4.0 };
            let mark = p.0 > ix1 - mark_w && p.0 < ix1 - 1.0 && (mark_y - mark_y.round()).abs() * (iy1 - iy0) / 10.0 < 0.35 && mark_y > 0.5 && mark_y < 9.5;
            let white = (hi1 * 0.6 + hi2) * along;
            let a = (0.07 + rim * 0.45 + white + if mark { 0.6 } else { 0.0 }).min(0.95) * glass;
            let tint = if mark { [0.25, 0.16, 0.08] } else { mix([0.75, 0.68, 0.5], [1.0, 0.98, 0.92], clamp01(white / a.max(1e-3))) };
            let c = scale(tint, if rim > 0.5 && !mark { 0.55 } else { 1.0 });
            img.put_pixel(
                x as u32,
                y as u32,
                image::Rgba([(clamp01(c[0]) * 255.0) as u8, (clamp01(c[1]) * 255.0) as u8, (clamp01(c[2]) * 255.0) as u8, (a * 255.0) as u8]),
            );
        }
    }
    img
}

/// The compass: a knurled brass case on four scrolled brackets, an ivory ring the turning scale is drawn on,
/// and a brass lip around the map. The middle is open.
pub fn compass_housing() -> RgbaImage {
    let size = COMPASS;
    let c = size / 2.0;
    let (b0, b1) = BEZEL;
    render(
        size,
        size,
        |p| {
            let (dx, dy) = (p.0 - c, p.1 - c);
            let r = (dx * dx + dy * dy).sqrt();
            let ang = dy.atan2(dx);
            // Four brackets on the diagonals: a tapering arm ending in a round boss with a rivet.
            let mut arm = f32::MAX;
            let mut bosses = Vec::new();
            for k in 0..4 {
                let a = std::f32::consts::FRAC_PI_4 + k as f32 * std::f32::consts::FRAC_PI_2;
                let (ux, uy) = (a.cos(), a.sin());
                let along = dx * ux + dy * uy;
                let across = (-dx * uy + dy * ux).abs();
                let half = 9.0 - (along - 96.0).max(0.0) * 0.12;
                let body = (across - half).max(along - 126.0).max(90.0 - along);
                let boss = (c + ux * 128.0, c + uy * 128.0);
                arm = arm.min(body).min(sd_circle(p, boss, 11.0));
                bosses.push(boss);
            }
            let outer = r - 100.0;
            let shape = outer.min(arm);
            if shape > 1.0 {
                return EMPTY;
            }
            let hole = RADAR_R - r;
            let mut s = brass_part(p, shape.max(hole), 71, 4.0);
            s.alpha = cover(shape) * cover(hole);
            if outer > 0.0 {
                // On the brackets: an engraved line along the middle.
                for k in 0..4 {
                    let a = std::f32::consts::FRAC_PI_4 + k as f32 * std::f32::consts::FRAC_PI_2;
                    let across = -dx * a.sin() + dy * a.cos();
                    if (dx * a.cos() + dy * a.sin()) > 100.0 {
                        engrave(&mut s, across, 0.6);
                    }
                }
            }
            // Knurling on the outer ring.
            if r > b1 + 2.0 && r < 100.0 {
                s.height += (ang * 96.0).sin() * 0.4 * smooth(b1 + 2.0, b1 + 4.0, r) * (1.0 - smooth(98.0, 100.0, r));
            }
            // The ivory ring the scale is drawn on, sunk a little.
            let band = (r - (b0 + b1) / 2.0).abs() - (b1 - b0) / 2.0;
            let inside = 1.0 - smooth(-0.6, 0.6, band);
            if inside > 0.0 {
                s.height = s.height * (1.0 - inside) - 1.0 * inside;
                s.albedo = mix(s.albedo, scale(IVORY, 0.95 + 0.05 * noise(p.0, p.1, 72)), inside);
                s.shine = s.shine * (1.0 - inside) + 0.15 * inside;
            }
            // Engraved circles on the brass.
            engrave(&mut s, r - (b1 + 3.5), 0.4);
            engrave(&mut s, r - (RADAR_R + 3.0), 0.4);
            rivets(&mut s, p, &bosses, 3.6, 73);
            s
        },
        1.3,
    )
}

/// Glass over the map: a warm highlight, darkening towards the rim, and two engraved range circles.
pub fn compass_glass() -> RgbaImage {
    let size = COMPASS;
    let c = size / 2.0;
    let n = (size * SCALE).round() as u32;
    let mut img = RgbaImage::new(n, n);
    for y in 0..n {
        for x in 0..n {
            let p = ((x as f32 + 0.5) / SCALE, (y as f32 + 0.5) / SCALE);
            let (dx, dy) = (p.0 - c, p.1 - c);
            let r = (dx * dx + dy * dy).sqrt();
            let inside = cover(r - RADAR_R);
            if inside <= 0.0 {
                continue;
            }
            let t = r / RADAR_R;
            let vignette = smooth(0.55, 1.0, t) * 0.6;
            let hl = {
                let (hx, hy) = (dx + RADAR_R * 0.25, dy + RADAR_R * 0.3);
                let d = (hx * hx + hy * hy).sqrt();
                (1.0 - smooth(RADAR_R * 0.55, RADAR_R * 0.85, d)) * smooth(RADAR_R * 0.35, RADAR_R * 0.7, d) * smooth(0.0, -RADAR_R * 0.6, dx + dy) * 0.3
            };
            let ring = [RADAR_R / 3.0, RADAR_R * 2.0 / 3.0].iter().map(|rr| 1.0 - smooth(0.15, 0.55, (r - rr).abs())).fold(0.0, f32::max) * 0.3;
            let a = (vignette + hl + ring).min(1.0) * inside;
            if a <= 0.0 {
                continue;
            }
            let col = mix([0.12, 0.07, 0.03], [1.0, 0.96, 0.86], clamp01(hl / (vignette + hl + ring + 1e-3)));
            let col = mix(col, INK, clamp01(ring / (a / inside + 1e-3)));
            img.put_pixel(x, y, image::Rgba([(clamp01(col[0]) * 255.0) as u8, (clamp01(col[1]) * 255.0) as u8, (clamp01(col[2]) * 255.0) as u8, (a * 255.0) as u8]));
        }
    }
    img
}

/// A free standing panel for menus: parchment in a broad walnut frame, brass beads inside and out and brass
/// corner caps with rivets.
pub fn menu_panel() -> RgbaImage {
    let (w, h) = MENU;
    let sc = MENU_SCREEN;
    render(
        w,
        h,
        |p| {
            let edge = sd_round_rect(p, (0.0, 0.0, w, h), 10.0);
            if edge > 1.0 {
                return EMPTY;
            }
            let vertical = (p.0.min(w - p.0)) < (p.1.min(h - p.1));
            let mut s = framed(p, edge, 5.0, 91, vertical);
            let d = sd_round_rect(p, sc, 4.0);
            window(&mut s, p, d + 3.0, 3.0, parchment(p, 93), 0.1, 92);
            corner_caps(&mut s, p, (w, h), 26.0, 94);
            s
        },
        1.3,
    )
}

/// Brass caps over the four corners of a `size` panel: an L shaped plate `reach` long with a quarter round and a
/// rivet.
fn corner_caps(s: &mut Surface, p: (f32, f32), size: (f32, f32), reach: f32, seed: u32) {
    let (w, h) = size;
    for (cx, cy) in [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)] {
        // Folded into the top left corner's frame.
        let q = ((p.0 - cx).abs(), (p.1 - cy).abs());
        let arm = 7.0;
        let l = sd_round_rect(q, (-5.0, -5.0, reach, arm), 2.0).min(sd_round_rect(q, (-5.0, -5.0, arm, reach), 2.0));
        let round = sd_circle(q, (arm + 1.0, arm + 1.0), 7.5);
        let d = l.min(round);
        if d < 0.5 {
            let mut t = brass_part(p, d, seed, 1.8);
            engrave(&mut t, sd_circle(q, (arm + 1.0, arm + 1.0), 4.8), 0.4);
            let k = t.alpha;
            s.height = s.height * (1.0 - k) + (t.height + 3.0) * k;
            s.albedo = mix(s.albedo, t.albedo, k);
            s.shine = s.shine * (1.0 - k) + t.shine * k;
            s.alpha = s.alpha.max(k * cover(sd_round_rect(p, (0.0, 0.0, w, h), 10.0)));
        }
        let rv = (if cx > 0.0 { w - 8.0 } else { 8.0 }, if cy > 0.0 { h - 8.0 } else { 8.0 });
        rivets(s, p, &[rv], 2.2, seed + 1);
    }
}

/// The window frame, for nine slice drawing: a brass bead, a band of walnut and an inner brass bead with an
/// engraved line, and brass corner caps. The middle is empty (the parchment is drawn under it).
pub fn frame() -> RgbaImage {
    let size = FRAME;
    let inner = FRAME_INSET;
    render(
        size,
        size,
        |p| {
            let edge = sd_round_rect(p, (0.0, 0.0, size, size), 8.0);
            let inside = -edge;
            if edge > 1.0 || inside > inner + 3.0 {
                return EMPTY;
            }
            // Grain runs along the nearest edge.
            let vertical = p.0.min(size - p.0) < p.1.min(size - p.1);
            let mut s = framed(p, edge, 4.0, 101, vertical);
            // The inner bead, where the parchment starts.
            let b = inside - (inner - 2.0);
            if b > -2.0 {
                let t = ((b + 2.0) / 5.0).clamp(0.0, 1.0);
                let dome = (1.0 - (2.0 * t - 1.0).powi(2)).max(0.0).sqrt();
                s.height = 1.0 + dome * 2.0;
                s.albedo = brass(p, 102);
                s.shine = 0.8;
                s.alpha = cover(inside - (inner + 3.0) - 0.0).max(0.0) * cover(edge);
                engrave(&mut s, b - 0.5, 0.35);
            }
            corner_caps(&mut s, p, (size, size), FRAME_BORDER - 2.0, 103);
            s
        },
        1.3,
    )
}

/// A brass name plate for titles: beveled, an engraved border and a rivet in each end cap.
pub fn plaque() -> RgbaImage {
    let (w, h) = PLAQUE;
    render(
        w,
        h,
        |p| {
            let d = sd_round_rect(p, (0.5, 0.5, w - 0.5, h - 0.5), 6.0);
            if d > 1.0 {
                return EMPTY;
            }
            let mut s = brass_part(p, d, 111, 3.0);
            engrave(&mut s, sd_round_rect(p, (5.0, 5.0, w - 5.0, h - 5.0), 3.5), 0.45);
            rivets(&mut s, p, &[(PLAQUE_CAP / 2.0 + 1.0, h / 2.0), (w - PLAQUE_CAP / 2.0 - 1.0, h / 2.0)], 2.3, 112);
            s
        },
        1.3,
    )
}

/// A tile of parchment that repeats seamlessly, `PARCHMENT_PX` square.
pub fn parchment_tile() -> RgbaImage {
    let n = PARCHMENT_PX;
    let mut img = RgbaImage::new(n, n);
    let f = n as f32;
    for y in 0..n {
        for x in 0..n {
            let (u, v) = (x as f32, y as f32);
            // Every layer repeats across the tile: its period divides the tile.
            let layer = |cells: i32, seed: u32| noise_p(u / f * cells as f32, v / f * cells as f32, seed, cells);
            let blot = layer(3, 1) * 0.5 + layer(6, 2) * 0.3 + layer(12, 3) * 0.2;
            let fiber = noise_p(u / f * 64.0, v / f * 6.0, 4, 64).max(0.0) * 0.5 + noise_p(u / f * 6.0, v / f * 64.0, 5, 6) * 0.5;
            let grain = layer(64, 6) * 0.6 + layer(128, 7) * 0.4;
            let speck = if hash(x as i32, y as i32, 8) > 0.997 { 0.78 } else { 1.0 };
            let c = mix(PARCH_DARK, PARCH, 0.35 + 0.65 * blot);
            let c = scale(c, (0.93 + 0.06 * fiber + 0.04 * grain) * speck);
            img.put_pixel(x, y, image::Rgba([(clamp01(c[0]) * 255.0) as u8, (clamp01(c[1]) * 255.0) as u8, (clamp01(c[2]) * 255.0) as u8, 255]));
        }
    }
    img
}

/// Every image with its file name.
pub fn all() -> Vec<(&'static str, RgbaImage)> {
    vec![
        ("vitals_panel.png", vitals_panel()),
        ("rolodex_panel.png", rolodex_panel()),
        ("menu_panel.png", menu_panel()),
        ("tube.png", tube()),
        ("compass_housing.png", compass_housing()),
        ("compass_glass.png", compass_glass()),
        ("frame.png", frame()),
        ("plaque.png", plaque()),
        ("parchment.png", parchment_tile()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_have_the_layout_size() {
        let px = |v: f32| (v * SCALE).round() as u32;
        assert_eq!(tube().dimensions(), (px(TUBE.0), px(TUBE.1)));
        assert_eq!(compass_glass().dimensions(), (px(COMPASS), px(COMPASS)));
        assert_eq!(frame().dimensions(), (px(FRAME), px(FRAME)));
        assert_eq!(plaque().dimensions(), (px(PLAQUE.0), px(PLAQUE.1)));
    }

    #[test]
    fn tube_is_see_through_inside() {
        let t = tube();
        let (x, y) = (((TUBE_INNER.0 + TUBE_INNER.2) / 2.0 * SCALE) as u32, ((TUBE_INNER.1 + TUBE_INNER.3) / 2.0 * SCALE) as u32);
        assert!(t.get_pixel(x, y).0[3] < 120, "the middle of the glass should show the fluid");
        assert_eq!(t.get_pixel(t.width() / 2, 6).0[3], 255, "the caps are solid");
    }

    #[test]
    fn frame_is_open_in_the_middle_and_parchment_repeats() {
        let f = frame();
        let mid = f.width() / 2;
        assert_eq!(f.get_pixel(mid, mid).0[3], 0, "the parchment shows through the middle");
        assert_eq!(f.get_pixel(mid, 4).0[3], 255, "the edge is solid");
        let t = parchment_tile();
        let n = t.width() - 1;
        for k in (0..t.width()).step_by(17) {
            let (a, b) = (t.get_pixel(0, k).0, t.get_pixel(n, k).0);
            let diff: i32 = (0..3).map(|i| (a[i] as i32 - b[i] as i32).abs()).sum();
            assert!(diff < 40, "the parchment's left and right edges should meet at row {k}: {a:?} {b:?}");
        }
    }
}

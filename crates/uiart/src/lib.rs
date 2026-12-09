//! Procedural HUD art: bronze plates with cyberpunk detailing, glass tubes for health, magic and stamina,
//! and the compass housing around the radar.
//!
//! Everything is painted from signed distance shapes and a height map that is lit like metal, so it stays
//! sharp at any scale and is easy to tweak. `tools uiart` writes the images to `assets/ui/`; the game loads
//! those files and draws what moves (fluids, the compass ring, the radar) on top using the layout below.

use image::RgbaImage;
use rayon::prelude::*;

/// Pixels per UI point in the generated images.
pub const SCALE: f32 = 3.0;

/// Where things sit, in UI points. The game uses the same numbers to place what it draws over the art.
pub mod layout {
    /// Bottom left panel with the three tubes.
    pub const VITALS: (f32, f32) = (204.0, 256.0);
    pub const VITALS_CHAMFER: f32 = 30.0;
    /// One tube image.
    pub const TUBE: (f32, f32) = (36.0, 150.0);
    /// Left edge of each tube inside the vitals panel.
    pub const TUBE_X: [f32; 3] = [22.0, 84.0, 146.0];
    pub const TUBE_Y: f32 = 34.0;
    /// The inside of the glass, relative to a tube's top left: x0, y0, x1, y1.
    pub const TUBE_INNER: (f32, f32, f32, f32) = (8.0, 16.0, 28.0, 134.0);
    /// Small displays above the tubes for the numbers, centered on each tube.
    pub const LCD: (f32, f32) = (44.0, 18.0);
    pub const LCD_Y: f32 = 10.0;
    /// Labels under the tubes.
    pub const LABEL_Y: f32 = 189.0;
    /// Text line for level and armor, and the experience channel under it.
    pub const INFO_Y: f32 = 205.0;
    pub const XP_BAR: (f32, f32, f32, f32) = (22.0, 224.0, 182.0, 230.0);

    /// Bottom right panel with the weapon rolodex.
    pub const ROLODEX: (f32, f32) = (308.0, 180.0);
    pub const ROLODEX_CHAMFER: f32 = 30.0;
    /// The dark screen the cards slide over: x0, y0, x1, y1.
    pub const SCREEN: (f32, f32, f32, f32) = (40.0, 18.0, 294.0, 168.0);

    /// Menu panel (main menu, character creation, settings) and the screen inside it.
    pub const MENU: (f32, f32) = (320.0, 400.0);
    pub const MENU_CHAMFER: f32 = 34.0;
    pub const MENU_SCREEN: (f32, f32, f32, f32) = (24.0, 30.0, 296.0, 370.0);

    /// Compass housing image (square).
    pub const COMPASS: f32 = 212.0;
    /// The radar disc inside the housing.
    pub const RADAR_R: f32 = 66.0;
    /// The dark band where the turning ring with ticks and letters is drawn.
    pub const BEZEL: (f32, f32) = (72.0, 92.0);
}

use layout::*;

type Rgb = [f32; 3];

const BRONZE: Rgb = [0.62, 0.40, 0.20];
const BRONZE_DARK: Rgb = [0.30, 0.19, 0.10];
const PATINA: Rgb = [0.24, 0.46, 0.40];
const TEAL: Rgb = [0.15, 0.95, 0.90];
const AMBER: Rgb = [1.0, 0.62, 0.12];
const MAGENTA: Rgb = [1.0, 0.22, 0.62];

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

fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let a = hash(xi, yi, seed);
    let b = hash(xi + 1, yi, seed);
    let c = hash(xi, yi + 1, seed);
    let d = hash(xi + 1, yi + 1, seed);
    let top = a + (b - a) * sx;
    let bot = c + (d - c) * sx;
    top + (bot - top) * sy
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

/// Signed distance to a convex polygon (negative inside).
fn sd_poly(p: (f32, f32), pts: &[(f32, f32)]) -> f32 {
    let mut d = f32::MIN;
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        let (ex, ey) = (b.0 - a.0, b.1 - a.1);
        let len = (ex * ex + ey * ey).sqrt();
        // Outward normal for clockwise points in y-down screen space.
        let (nx, ny) = (ey / len, -ex / len);
        d = d.max((p.0 - a.0) * nx + (p.1 - a.1) * ny);
    }
    d
}

fn sd_round_rect(p: (f32, f32), r: (f32, f32, f32, f32), radius: f32) -> f32 {
    let (cx, cy) = ((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0);
    let (hx, hy) = ((r.2 - r.0) / 2.0 - radius, (r.3 - r.1) / 2.0 - radius);
    let (qx, qy) = ((p.0 - cx).abs() - hx, (p.1 - cy).abs() - hy);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - radius
}

fn sd_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (px, py, bx, by) = (p.0 - a.0, p.1 - a.1, b.0 - a.0, b.1 - a.1);
    let t = clamp01((px * bx + py * by) / (bx * bx + by * by).max(1e-6));
    ((px - bx * t).powi(2) + (py - by * t).powi(2)).sqrt()
}

/// Antialiased coverage of a shape from its distance, in points.
fn cover(d: f32) -> f32 {
    clamp01(0.5 - d * SCALE)
}

// --- surfaces -------------------------------------------------------------------------------------------

/// What one pixel of a plate is made of, before lighting.
#[derive(Clone, Copy)]
struct Surface {
    height: f32,
    albedo: Rgb,
    /// 0 rough, 1 polished.
    shine: f32,
    emit: Rgb,
    alpha: f32,
}

/// Lights a height field like brushed metal under a light from the top left.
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
            let spec = dot(n, half).max(0.0).powf(18.0 + 60.0 * p.shine) * (0.25 + 0.9 * p.shine);
            let lit = add(scale(p.albedo, 0.28 + 0.95 * diffuse), scale([1.0, 0.86, 0.62], spec));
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

/// Bronze with brushing, wear and a little green patina in the low spots.
fn bronze(p: (f32, f32), seed: u32) -> Rgb {
    let brush = noise(p.0 * 0.08, p.1 * 3.0, seed) * 0.5 + noise(p.0 * 0.3, p.1 * 9.0, seed + 3) * 0.25;
    let wear = fbm(p.0 * 0.05, p.1 * 0.05, seed + 9, 4);
    let base = mix(BRONZE_DARK, BRONZE, 0.55 + 0.45 * wear);
    let base = scale(base, 0.85 + 0.3 * brush);
    let patina = smooth(0.68, 0.82, fbm(p.0 * 0.04 + 7.0, p.1 * 0.04, seed + 21, 4));
    mix(base, PATINA, patina * 0.3)
}

/// A wire of a circuit: straight runs with 45 degree bends, from a seeded walk.
fn circuit(seed: u32, start: (f32, f32), bounds: (f32, f32, f32, f32), steps: usize) -> Vec<((f32, f32), (f32, f32))> {
    let mut out = Vec::new();
    let mut p = start;
    let mut dir = (hash(seed as i32, 1, 7) * 8.0) as i32;
    for k in 0..steps {
        let turn = hash(seed as i32, k as i32, 11);
        if turn < 0.3 {
            dir += 1;
        } else if turn < 0.6 {
            dir -= 1;
        }
        let a = dir.rem_euclid(8) as f32 * std::f32::consts::FRAC_PI_4;
        let len = 6.0 + hash(seed as i32, k as i32, 13) * 18.0;
        let q = ((p.0 + a.cos() * len).clamp(bounds.0, bounds.2), (p.1 + a.sin() * len).clamp(bounds.1, bounds.3));
        if (q.0 - p.0).abs() + (q.1 - p.1).abs() < 1.0 {
            dir += 2;
            continue;
        }
        out.push((p, q));
        p = q;
    }
    out
}

fn dist_wires(p: (f32, f32), wires: &[((f32, f32), (f32, f32))]) -> f32 {
    wires.iter().map(|(a, b)| sd_segment(p, *a, *b)).fold(f32::MAX, f32::min)
}

/// Distance to the nearest hole of a perforated grille (holes on a hex lattice).
fn grille(p: (f32, f32), spacing: f32) -> f32 {
    let row_h = spacing * 0.866;
    let row = (p.1 / row_h).round();
    let mut best = f32::MAX;
    for r in [row - 1.0, row, row + 1.0] {
        let off = if (r as i32).rem_euclid(2) == 1 { spacing / 2.0 } else { 0.0 };
        let col = ((p.0 - off) / spacing).round();
        for c in [col - 1.0, col, col + 1.0] {
            let (cx, cy) = (c * spacing + off, r * row_h);
            best = best.min(((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt());
        }
    }
    best
}

/// A domed screw head with a cross slot.
fn screw(p: (f32, f32), c: (f32, f32), r: f32) -> Option<(f32, f32)> {
    let (dx, dy) = (p.0 - c.0, p.1 - c.1);
    let d = (dx * dx + dy * dy).sqrt();
    if d > r + 0.8 {
        return None;
    }
    let dome = (1.0 - (d / r).powi(2)).max(0.0).sqrt() * 1.6;
    let slot = if (dx.abs() < r * 0.16 || dy.abs() < r * 0.16) && d < r * 0.75 { -0.9 } else { 0.0 };
    let ring = smooth(r - 0.6, r + 0.6, d);
    Some((dome + slot - ring * 0.8, 1.0 - ring))
}

/// Cyberpunk detail shared by both panels: plate seams, a perforated grille, circuit wires with glowing
/// traces, screws, a strip of LEDs, a hazard stripe and a barcode.
struct Detail {
    seams: Vec<((f32, f32), (f32, f32))>,
    wires: Vec<((f32, f32), (f32, f32))>,
    glowing: Vec<((f32, f32), (f32, f32))>,
    screws: Vec<(f32, f32)>,
    grille: (f32, f32, f32, f32),
    leds: Vec<((f32, f32), Rgb)>,
    hazard: (f32, f32, f32, f32),
    barcode: (f32, f32, f32, f32),
}

impl Detail {
    /// Adds the detail to a surface at point `p`.
    fn apply(&self, p: (f32, f32), s: &mut Surface, seed: u32) {
        let seam = dist_wires(p, &self.seams);
        s.height -= 0.9 * (1.0 - smooth(0.3, 0.9, seam));
        let wire = dist_wires(p, &self.wires);
        if wire < 1.6 {
            s.height += 0.5 * (1.0 - smooth(0.4, 1.2, wire));
            s.albedo = mix(s.albedo, [0.75, 0.55, 0.3], 1.0 - smooth(0.4, 1.0, wire));
            s.shine = s.shine.max(0.7);
        }
        let glow = dist_wires(p, &self.glowing);
        let core = 1.0 - smooth(0.2, 0.75, glow);
        s.height -= core * 0.4;
        s.emit = add(s.emit, scale(TEAL, core * 0.9 + (-glow / 2.2).exp() * 0.28));
        let g = self.grille;
        if p.0 > g.0 && p.0 < g.2 && p.1 > g.1 && p.1 < g.3 {
            let frame = sd_round_rect(p, g, 2.0);
            let hole = grille(p, 5.0) - 1.7;
            let inside = clamp01(-frame - 1.5);
            if hole < 0.6 {
                let t = (1.0 - smooth(-0.5, 0.6, hole)) * inside;
                s.height -= t * 1.6;
                s.albedo = mix(s.albedo, [0.02, 0.025, 0.03], t);
                s.emit = add(s.emit, scale(TEAL, t * 0.05 * (0.5 + noise(p.0 * 0.2, p.1 * 0.2, seed))));
            }
            s.height += (1.0 - smooth(0.0, 1.2, -frame)) * 0.6;
        }
        for &c in &self.screws {
            if let Some((h, k)) = screw(p, c, 2.6) {
                s.height = s.height * (1.0 - k) + (s.height + h) * k;
                s.albedo = mix(s.albedo, [0.55, 0.52, 0.48], k * 0.7);
                s.shine = s.shine.max(0.8 * k);
            }
        }
        for &(c, col) in &self.leds {
            let d = ((p.0 - c.0).powi(2) + (p.1 - c.1).powi(2)).sqrt();
            let core = 1.0 - smooth(0.9, 1.5, d);
            s.albedo = mix(s.albedo, scale(col, 0.4), core);
            s.emit = add(s.emit, scale(col, core * 0.9 + (-d / 2.0).exp() * 0.35));
        }
        let hz = self.hazard;
        if p.0 > hz.0 && p.0 < hz.2 && p.1 > hz.1 && p.1 < hz.3 {
            let stripe = ((p.0 + p.1) / 4.0).floor() as i32 % 2 == 0;
            s.albedo = if stripe { [0.85, 0.6, 0.1] } else { [0.06, 0.05, 0.04] };
            s.shine = 0.2;
            s.height -= 0.3;
        }
        let bc = self.barcode;
        if p.0 > bc.0 && p.0 < bc.2 && p.1 > bc.1 && p.1 < bc.3 {
            let bar = hash((p.0 * 1.3) as i32, 0, seed + 5) > 0.45;
            if bar {
                s.height -= 0.45;
                s.albedo = scale(s.albedo, 0.35);
            }
        }
    }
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

/// The plate everything sits on: bronze with a beveled outline. `edge` is the distance to the plate's edge
/// (negative inside).
fn plate(p: (f32, f32), edge: f32, seed: u32) -> Surface {
    let bevel = smooth(0.0, 5.0, -edge);
    let lip = 1.0 - smooth(1.2, 2.6, (-edge - 6.0).abs());
    Surface { height: bevel * 3.0 - lip * 0.6, albedo: bronze(p, seed), shine: 0.55, emit: [0.0; 3], alpha: cover(edge) }
}

/// A sunken window (for tubes, displays and screens). Darkens and lowers the floor, with a beveled rim.
fn recess(s: &mut Surface, d: f32, depth: f32, floor: Rgb) {
    let inside = 1.0 - smooth(-0.6, 0.6, d);
    let rim = 1.0 - smooth(0.0, 2.0, d.abs());
    s.height -= inside * depth;
    s.height += rim * 0.4;
    s.albedo = mix(s.albedo, floor, inside);
    s.shine = s.shine * (1.0 - inside) + 0.85 * inside;
}

// --- the images -------------------------------------------------------------------------------------------

/// Bottom left panel: three tube bays with displays above, a grille, wires and screws.
pub fn vitals_panel() -> RgbaImage {
    let (w, h) = VITALS;
    // Left and bottom run off screen, so the outline continues past them.
    let shape = [(-40.0, 0.0), (w - VITALS_CHAMFER, 0.0), (w, VITALS_CHAMFER), (w, h + 40.0), (-40.0, h + 40.0)];
    let bays: Vec<(f32, f32, f32, f32)> = TUBE_X.iter().map(|x| (x - 4.0, TUBE_Y - 3.0, x + TUBE.0 + 4.0, TUBE_Y + TUBE.1 + 3.0)).collect();
    let lcds: Vec<(f32, f32, f32, f32)> = TUBE_X.iter().map(|x| (x + TUBE.0 / 2.0 - LCD.0 / 2.0, LCD_Y, x + TUBE.0 / 2.0 + LCD.0 / 2.0, LCD_Y + LCD.1)).collect();
    // Below the experience bar runs a strip of hardware: hazard stripe, barcode, grille and lights.
    let strip = 237.0;
    let detail = Detail {
        seams: vec![((0.0, strip), (w, strip)), ((80.0, strip), (80.0, h)), ((w - 6.0, 70.0), (w - 6.0, 190.0))],
        wires: [circuit(3, (196.0, 60.0), (186.0, 36.0, 200.0, 190.0), 8), circuit(4, (8.0, 40.0), (4.0, 34.0, 16.0, 190.0), 9)].concat(),
        glowing: [vec![((4.0, 200.0), (14.0, 200.0)), ((14.0, 200.0), (14.0, 216.0))], circuit(5, (200.0, 120.0), (188.0, 90.0, 201.0, 192.0), 6)].concat(),
        screws: vec![(8.0, 8.0), (w - VITALS_CHAMFER - 6.0, 8.0), (w - 8.0, VITALS_CHAMFER + 8.0), (w - 8.0, h - 7.0), (8.0, h - 7.0)],
        grille: (124.0, strip + 4.0, 190.0, h - 3.0),
        leds: vec![((18.0, strip + 9.0), TEAL), ((26.0, strip + 9.0), AMBER), ((w - 10.0, 46.0), MAGENTA)],
        hazard: (34.0, strip + 6.0, 74.0, strip + 12.0),
        barcode: (88.0, strip + 4.0, 118.0, h - 3.0),
    };
    render(
        w,
        h,
        |p| {
            let mut s = plate(p, sd_poly(p, &shape), 7);
            detail.apply(p, &mut s, 7);
            for b in &bays {
                recess(&mut s, sd_round_rect(p, *b, 5.0), 2.2, [0.05, 0.05, 0.06]);
            }
            for l in &lcds {
                let d = sd_round_rect(p, *l, 2.5);
                recess(&mut s, d, 1.4, [0.02, 0.06, 0.06]);
                let inside = 1.0 - smooth(-0.6, 0.6, d);
                // Scanlines and a faint teal glow on the displays.
                let scan = if ((p.1 * SCALE) as i32) % 3 == 0 { 0.7 } else { 1.0 };
                s.emit = add(s.emit, scale(TEAL, inside * 0.05 * scan));
            }
            let xp = XP_BAR;
            let d = sd_round_rect(p, (xp.0 - 2.0, xp.1 - 2.0, xp.2 + 2.0, xp.3 + 2.0), 3.0);
            recess(&mut s, d, 1.6, [0.02, 0.02, 0.02]);
            s
        },
        1.4,
    )
}

/// Bottom right panel: a dark screen for the weapon rolodex, framed in bronze.
pub fn rolodex_panel() -> RgbaImage {
    let (w, h) = ROLODEX;
    let shape = [(ROLODEX_CHAMFER, 0.0), (w + 40.0, 0.0), (w + 40.0, h + 40.0), (0.0, h + 40.0), (0.0, ROLODEX_CHAMFER)];
    let sc = SCREEN;
    let detail = Detail {
        seams: vec![((0.0, 174.0), (sc.0, 174.0)), ((sc.0 - 8.0, 40.0), (sc.0 - 8.0, h))],
        wires: [circuit(14, (10.0, 60.0), (4.0, 40.0, 30.0, 170.0), 8), circuit(15, (120.0, 9.0), (60.0, 4.0, 290.0, 12.0), 10)].concat(),
        glowing: [vec![((sc.0, 172.0), (220.0, 172.0)), ((220.0, 172.0), (226.0, 178.0))], circuit(16, (12.0, 120.0), (4.0, 90.0, 28.0, 176.0), 5)].concat(),
        screws: vec![(ROLODEX_CHAMFER + 6.0, 8.0), (w - 8.0, 8.0), (8.0, ROLODEX_CHAMFER + 6.0), (8.0, h - 8.0), (w - 8.0, h - 8.0)],
        grille: (250.0, 3.0, 300.0, 14.0),
        leds: vec![((20.0, 46.0), TEAL), ((20.0, 54.0), TEAL), ((20.0, 62.0), AMBER)],
        hazard: (sc.0, 3.0, sc.0 + 40.0, 8.0),
        barcode: (232.0, 172.0, 290.0, 178.0),
    };
    render(
        w,
        h,
        |p| {
            let mut s = plate(p, sd_poly(p, &shape), 31);
            detail.apply(p, &mut s, 31);
            let d = sd_round_rect(p, sc, 6.0);
            recess(&mut s, d, 2.4, [0.015, 0.03, 0.035]);
            let inside = 1.0 - smooth(-0.6, 0.6, d);
            let scan = if ((p.1 * SCALE) as i32) % 3 == 0 { 0.6 } else { 1.0 };
            let edge_glow = (-(-d).max(0.0) / 3.0).exp();
            s.emit = add(s.emit, scale(TEAL, inside * (0.03 * scan + 0.12 * edge_glow)));
            s
        },
        1.4,
    )
}

/// A glass tube with bronze caps. The inside of the glass is almost clear so the fluid drawn behind it shows.
pub fn tube() -> RgbaImage {
    let (w, h) = TUBE;
    let (ix0, iy0, ix1, iy1) = TUBE_INNER;
    let cx = w / 2.0;
    let (w_px, h_px) = ((w * SCALE).round() as usize, (h * SCALE).round() as usize);
    // Caps are lit metal; render them as a surface first.
    let caps = render(
        w,
        h,
        |p| {
            let in_cap = p.1 < iy0 || p.1 > iy1;
            if !in_cap {
                return Surface { height: 0.0, albedo: [0.0; 3], shine: 0.0, emit: [0.0; 3], alpha: 0.0 };
            }
            let top = p.1 < iy0;
            let (y0, y1) = if top { (0.0, iy0) } else { (iy1, h) };
            let edge = sd_round_rect(p, (0.5, y0 + 0.5, w - 0.5, y1 - 0.5), 3.0);
            // Cylinder: height bulges in the middle across x; ridges run around it.
            let nx = (p.0 - cx) / (w / 2.0);
            let cyl = (1.0 - nx * nx).max(0.0).sqrt() * 4.0;
            let ridge = ((p.1 - y0) * 1.4).sin() * 0.25;
            let mut s = Surface { height: cyl + ridge + smooth(0.0, 1.5, -edge), albedo: bronze(p, 51), shine: 0.65, emit: [0.0; 3], alpha: cover(edge) };
            // Teal ring where the cap meets the glass.
            let seam_y = if top { iy0 - 1.5 } else { iy1 + 1.5 };
            let ring = 1.0 - smooth(0.3, 0.9, (p.1 - seam_y).abs());
            s.emit = add(s.emit, scale(TEAL, ring * 0.9));
            s.albedo = mix(s.albedo, [0.1, 0.3, 0.3], ring);
            // A hex bolt on the front of each cap.
            let bolt_y = if top { iy0 / 2.0 - 1.0 } else { (iy1 + h) / 2.0 + 1.0 };
            if let Some((hh, k)) = screw(p, (cx, bolt_y), 2.8) {
                s.height += hh * k;
                s.albedo = mix(s.albedo, [0.5, 0.48, 0.45], k * 0.6);
            }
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
            // Glass: clear inside, darker rims, two vertical highlights, measuring marks.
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
            let mark = if p.0 > ix1 - 5.0 && p.0 < ix1 - 1.0 && (mark_y - mark_y.round()).abs() * (iy1 - iy0) / 10.0 < 0.35 && mark_y > 0.5 && mark_y < 9.5 {
                0.55
            } else {
                0.0
            };
            let white = (hi1 * 0.65 + hi2) * along + mark;
            let a = (0.08 + rim * 0.45 + white).min(0.95) * glass;
            let tint = mix([0.55, 0.75, 0.8], [1.0, 1.0, 1.0], clamp01(white / a.max(1e-3)));
            let c = scale(tint, if rim > 0.5 { 0.6 } else { 1.0 });
            img.put_pixel(
                x as u32,
                y as u32,
                image::Rgba([(clamp01(c[0]) * 255.0) as u8, (clamp01(c[1]) * 255.0) as u8, (clamp01(c[2]) * 255.0) as u8, (a * 255.0) as u8]),
            );
        }
    }
    img
}

/// The compass housing: knurled outer ring with mounting tabs, the dark band the turning ring sits in, and a
/// lip with a glowing line around the radar. The middle is open.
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
            // Four mounting tabs on the diagonals, reaching into the corners of the image, with a screw each.
            let (tab0, tab1, tab_w) = (88.0, 128.0, 10.0);
            let mut tab = f32::MAX;
            let mut screws = Vec::new();
            for k in 0..4 {
                let a = std::f32::consts::FRAC_PI_4 + k as f32 * std::f32::consts::FRAC_PI_2;
                let (ux, uy) = (a.cos(), a.sin());
                let along = dx * ux + dy * uy;
                let across = (-dx * uy + dy * ux).abs();
                let (qx, qy) = ((along - (tab0 + tab1) / 2.0).abs() - (tab1 - tab0) / 2.0 + 4.0, across - tab_w + 4.0);
                tab = tab.min((qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - 4.0);
                screws.push((c + ux * (tab1 - 9.0), c + uy * (tab1 - 9.0)));
            }
            let outer = r - 100.0;
            let body = outer.min(tab);
            if body > 1.0 {
                return Surface { height: 0.0, albedo: [0.0; 3], shine: 0.0, emit: [0.0; 3], alpha: 0.0 };
            }
            let hole = RADAR_R - r;
            let mut s = plate(p, body.max(hole), 71);
            s.alpha = cover(body) * cover(hole);
            // Knurling on the outer ring.
            if r > b1 + 1.0 && r < 100.0 {
                let knurl = (ang * 90.0).sin();
                s.height += knurl * 0.35 * smooth(b1 + 1.0, b1 + 3.0, r);
            }
            // The band the ring turns in: dark gunmetal, recessed.
            let band = (r - (b0 + b1) / 2.0).abs() - (b1 - b0) / 2.0;
            recess(&mut s, band, 2.0, [0.07, 0.07, 0.08]);
            // Glowing line on the lip around the radar.
            let line = 1.0 - smooth(0.3, 0.8, (r - (RADAR_R + 3.0)).abs());
            s.emit = add(s.emit, scale(TEAL, line * 0.95 + (-(r - RADAR_R - 3.0).abs() / 2.0).exp() * 0.2));
            s.height -= line * 0.3;
            // Small notches in the outer ring every 30 degrees, glowing amber at north east south west.
            let notch_a = (ang / (std::f32::consts::PI / 6.0)).round() * (std::f32::consts::PI / 6.0);
            let notch = ((ang - notch_a) * r).abs();
            if r > b1 + 2.0 && r < 98.0 && notch < 0.9 {
                s.height -= 0.6;
                s.albedo = scale(s.albedo, 0.4);
            }
            for sc in &screws {
                if let Some((h, k)) = screw(p, *sc, 3.0) {
                    s.height += h * k;
                    s.albedo = mix(s.albedo, [0.55, 0.52, 0.48], k * 0.6);
                }
            }
            s
        },
        1.4,
    )
}

/// Glass over the radar: a highlight, darkening towards the rim, range rings and a faint crosshair.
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
            let vignette = smooth(0.6, 1.0, t) * 0.55;
            // Crescent highlight in the top left.
            let hl = {
                let (hx, hy) = (dx + RADAR_R * 0.25, dy + RADAR_R * 0.3);
                let d = (hx * hx + hy * hy).sqrt();
                (1.0 - smooth(RADAR_R * 0.55, RADAR_R * 0.85, d)) * smooth(RADAR_R * 0.35, RADAR_R * 0.7, d) * smooth(0.0, -RADAR_R * 0.6, dx + dy) * 0.35
            };
            let ring = [RADAR_R / 3.0, RADAR_R * 2.0 / 3.0].iter().map(|rr| 1.0 - smooth(0.15, 0.55, (r - rr).abs())).fold(0.0, f32::max) * 0.28;
            let cross = (1.0 - smooth(0.1, 0.45, dx.abs().min(dy.abs()))) * 0.16 * smooth(5.0, 9.0, r);
            let teal = ring + cross;
            let a = (vignette + hl + teal).min(1.0) * inside;
            if a <= 0.0 {
                continue;
            }
            let col = mix([0.0, 0.02, 0.03], [1.0, 1.0, 1.0], clamp01(hl / (vignette + hl + 1e-3)));
            let col = mix(col, TEAL, clamp01(teal / (a / inside + 1e-3)));
            img.put_pixel(x, y, image::Rgba([(clamp01(col[0]) * 255.0) as u8, (clamp01(col[1]) * 255.0) as u8, (clamp01(col[2]) * 255.0) as u8, (a * 255.0) as u8]));
        }
    }
    img
}

/// A free standing panel for menus: chamfered top right and bottom left corners, a dark screen inside.
pub fn menu_panel() -> RgbaImage {
    let (w, h) = MENU;
    let ch = MENU_CHAMFER;
    let shape = [(0.0, 0.0), (w - ch, 0.0), (w, ch), (w, h), (ch, h), (0.0, h - ch)];
    let sc = MENU_SCREEN;
    let detail = Detail {
        seams: vec![((0.0, 18.0), (w - ch - 18.0, 18.0)), ((ch + 18.0, h - 16.0), (w, h - 16.0))],
        wires: [circuit(41, (8.0, 60.0), (4.0, 40.0, 18.0, 300.0), 10), circuit(42, (310.0, 80.0), (300.0, 40.0, 316.0, 300.0), 10)].concat(),
        glowing: [vec![((sc.0 + 10.0, 22.0), (180.0, 22.0)), ((180.0, 22.0), (186.0, 16.0))], circuit(43, (308.0, 200.0), (300.0, 150.0, 316.0, 320.0), 6)].concat(),
        screws: vec![(8.0, 8.0), (w - ch - 6.0, 8.0), (w - 8.0, ch + 6.0), (w - 8.0, h - 8.0), (ch + 6.0, h - 8.0), (8.0, h - ch - 6.0)],
        grille: (200.0, h - 13.0, 290.0, h - 3.0),
        leds: vec![((12.0, 30.0), TEAL), ((12.0, 38.0), TEAL), ((12.0, 46.0), AMBER)],
        hazard: (ch + 22.0, h - 12.0, ch + 70.0, h - 6.0),
        barcode: (ch + 80.0, h - 13.0, ch + 130.0, h - 3.0),
    };
    render(
        w,
        h,
        |p| {
            let mut s = plate(p, sd_poly(p, &shape), 91);
            detail.apply(p, &mut s, 91);
            let d = sd_round_rect(p, sc, 6.0);
            recess(&mut s, d, 2.4, [0.015, 0.03, 0.035]);
            let inside = 1.0 - smooth(-0.6, 0.6, d);
            let scan = if ((p.1 * SCALE) as i32) % 3 == 0 { 0.6 } else { 1.0 };
            let edge_glow = (-(-d).max(0.0) / 3.0).exp();
            s.emit = add(s.emit, scale(TEAL, inside * (0.03 * scan + 0.12 * edge_glow)));
            s
        },
        1.4,
    )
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
    }

    #[test]
    fn tube_is_see_through_inside() {
        let t = tube();
        let (x, y) = (((TUBE_INNER.0 + TUBE_INNER.2) / 2.0 * SCALE) as u32, ((TUBE_INNER.1 + TUBE_INNER.3) / 2.0 * SCALE) as u32);
        assert!(t.get_pixel(x, y).0[3] < 120, "the middle of the glass should show the fluid");
        assert_eq!(t.get_pixel(t.width() / 2, 6).0[3], 255, "the caps are solid");
    }
}

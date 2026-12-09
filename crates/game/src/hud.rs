use engine::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, Vec2};
use net::PlayerStatus;
use sim::items::{self, ArmorSlot, Hands, ItemDef, ItemKind, LEFT, RIGHT, Requirement, SLOTS, Skill, Spell, Tier};

use crate::viewmodel::slot_label;

const MARKER_TIME: f32 = 0.28;

/// HUD layer: above the 3D view, below windows like the inventory and the map.
fn painter(ctx: &egui::Context, name: &str) -> egui::Painter {
    ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique(name)))
}

pub fn tier_color(t: Tier) -> Color32 {
    let c = t.color();
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// What is missing to use an item, or None if you can use it.
pub fn missing(d: &ItemDef, s: &PlayerStatus) -> Option<String> {
    match d.requirement() {
        Requirement::Skill(skill, need) if s.skills[skill.index()] < need => Some(format!("needs {} {need}", skill.name())),
        Requirement::Level(need) if s.level < need => Some(format!("needs level {need}")),
        _ => None,
    }
}

/// Color of an enemy's level relative to yours: grey is trivial, red is dangerous.
pub fn level_color(enemy: u8, me: u32) -> Color32 {
    match enemy as i32 - me as i32 {
        ..=-3 => Color32::from_gray(150),
        -2..=-1 => Color32::from_rgb(120, 210, 110),
        0 => Color32::from_gray(235),
        1..=2 => Color32::from_rgb(240, 200, 80),
        _ => Color32::from_rgb(240, 80, 60),
    }
}

/// The HUD art made by the uiart crate (see `tools uiart`), uploaded once.
#[derive(Clone)]
pub struct Art {
    pub(crate) vitals: egui::TextureHandle,
    pub(crate) rolodex: egui::TextureHandle,
    pub(crate) tube: egui::TextureHandle,
    pub(crate) compass: egui::TextureHandle,
    pub(crate) glass: egui::TextureHandle,
    pub(crate) menu: egui::TextureHandle,
}

impl Art {
    pub fn load(ctx: &egui::Context) -> Art {
        let tex = |name: &str, bytes: &[u8]| {
            let img = image::load_from_memory(bytes).unwrap_or_else(|e| panic!("assets/ui/{name} is not a valid image: {e}")).to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            let options = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
            ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), options)
        };
        Art {
            vitals: tex("vitals_panel.png", include_bytes!("../../../assets/ui/vitals_panel.png")),
            rolodex: tex("rolodex_panel.png", include_bytes!("../../../assets/ui/rolodex_panel.png")),
            tube: tex("tube.png", include_bytes!("../../../assets/ui/tube.png")),
            compass: tex("compass_housing.png", include_bytes!("../../../assets/ui/compass_housing.png")),
            glass: tex("compass_glass.png", include_bytes!("../../../assets/ui/compass_glass.png")),
            menu: tex("menu_panel.png", include_bytes!("../../../assets/ui/menu_panel.png")),
        }
    }
}

/// HUD size relative to the art's layout, so it takes the same share of the screen at any resolution.
fn hud_scale(ctx: &egui::Context) -> f32 {
    (ctx.content_rect().height() / 700.0).clamp(0.6, 1.3)
}

const FULL_UV: Rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
const SCREEN_TEXT: Color32 = Color32::from_rgb(120, 240, 230);

fn image(p: &egui::Painter, tex: &egui::TextureHandle, rect: Rect) {
    p.image(tex.id(), rect, FULL_UV, Color32::WHITE);
}

/// Fluid in a glass tube: shaded like a cylinder, a wavy surface with a bright meniscus, rising bubbles.
fn fluid(p: &egui::Painter, inner: Rect, level: f32, color: Color32, time: f32, seed: u32) {
    let level = level.clamp(0.0, 1.0);
    if level <= 0.0 {
        return;
    }
    let top = inner.bottom() - inner.height() * level;
    let wave = |x: f32| if level < 1.0 { ((x - inner.left()) * 0.45 + time * 3.1 + seed as f32).sin() * 0.7 + (time * 1.7 + x * 0.2).sin() * 0.35 } else { 0.0 };
    let shade = |t: f32, k: f32| {
        // Brighter in the middle, darker towards the glass, plus a highlight left of center.
        let round = (1.0 - (2.0 * t - 1.0).powi(2)).max(0.0).sqrt();
        let light = 0.35 + 0.75 * round + 0.35 * (-((t - 0.3) / 0.08).powi(2)).exp();
        let c = |v: u8| ((v as f32 * light * k).min(255.0)) as u8;
        Color32::from_rgb(c(color.r()), c(color.g()), c(color.b()))
    };
    let cols = 14;
    let mut mesh = egui::Mesh::default();
    for i in 0..=cols {
        let t = i as f32 / cols as f32;
        let x = inner.left() + inner.width() * t;
        let y = (top + wave(x)).clamp(inner.top(), inner.bottom());
        mesh.colored_vertex(Pos2::new(x, y), shade(t, 1.15));
        mesh.colored_vertex(Pos2::new(x, inner.bottom()), shade(t, 0.55));
    }
    for i in 0..cols {
        let k = (i * 2) as u32;
        mesh.add_triangle(k, k + 1, k + 2);
        mesh.add_triangle(k + 1, k + 3, k + 2);
    }
    p.add(mesh);
    // Meniscus: a thin bright band following the surface.
    if level < 1.0 {
        let band = (level * inner.height()).min(2.2);
        let mut m = egui::Mesh::default();
        for i in 0..=cols {
            let t = i as f32 / cols as f32;
            let x = inner.left() + inner.width() * t;
            let y = top + wave(x);
            let c = shade(t, 1.6).gamma_multiply(0.9);
            m.colored_vertex(Pos2::new(x, y), c);
            m.colored_vertex(Pos2::new(x, y + band), c.gamma_multiply(0.0));
        }
        for i in 0..cols {
            let k = (i * 2) as u32;
            m.add_triangle(k, k + 1, k + 2);
            m.add_triangle(k + 1, k + 3, k + 2);
        }
        p.add(m);
    }
    // Bubbles rising through the fluid.
    for j in 0..7u32 {
        let h = |k: u32| ((seed.wrapping_mul(2654435761) ^ j.wrapping_mul(40503) ^ k.wrapping_mul(97)) % 1000) as f32 / 1000.0;
        let speed = 0.18 + h(1) * 0.3;
        let rise = (time * speed + h(2)).fract();
        let y = inner.bottom() - rise * (inner.bottom() - top);
        if y < top + 3.0 {
            continue;
        }
        let x = inner.left() + inner.width() * (0.2 + 0.6 * h(3)) + (time * 2.5 + j as f32).sin() * 1.2;
        let r = 0.8 + h(4) * 1.3;
        p.circle_filled(Pos2::new(x, y), r, Color32::from_white_alpha(28));
        p.circle_stroke(Pos2::new(x, y), r, Stroke::new(0.7, Color32::from_white_alpha(90)));
    }
}

/// Health, magic and stamina as fluids in glass tubes on a bronze panel in the bottom left corner.
pub fn vitals(ctx: &egui::Context, s: &PlayerStatus, art: &Art, time: f32) {
    use uiart::layout::*;
    let p = painter(ctx, "vitals");
    let k = hud_scale(ctx);
    let r = ctx.content_rect();
    let origin = Pos2::new(r.left(), r.bottom() - VITALS.1 * k);
    let at = |x: f32, y: f32| origin + Vec2::new(x, y) * k;
    image(&p, &art.vitals, Rect::from_min_size(origin, Vec2::new(VITALS.0, VITALS.1) * k));
    let low_health = s.health / s.max_health.max(1.0) < 0.25;
    for (i, (label, v, max, color)) in [
        ("HEALTH", s.health, s.max_health, Color32::from_rgb(225, 24, 30)),
        ("MAGIC", s.mana, s.max_mana, Color32::from_rgb(40, 95, 255)),
        ("STAMINA", s.stamina, s.max_stamina, Color32::from_rgb(40, 215, 80)),
    ]
    .into_iter()
    .enumerate()
    {
        let x = TUBE_X[i];
        let tube = Rect::from_min_size(at(x, TUBE_Y), Vec2::new(TUBE.0, TUBE.1) * k);
        let inner = Rect::from_min_max(at(x + TUBE_INNER.0, TUBE_Y + TUBE_INNER.1), at(x + TUBE_INNER.2, TUBE_Y + TUBE_INNER.3));
        let color = if i == 0 && low_health { color.gamma_multiply(0.75 + 0.25 * (time * 8.0).sin()) } else { color };
        fluid(&p, inner, v / max.max(1.0), color, time, i as u32 + 1);
        image(&p, &art.tube, tube);
        let lcd = Pos2::new(tube.center().x, at(0.0, LCD_Y + LCD.1 / 2.0).y);
        p.text(lcd, Align2::CENTER_CENTER, format!("{:.0}", v.max(0.0)), FontId::monospace(13.0 * k), SCREEN_TEXT);
        p.text(Pos2::new(tube.center().x, at(0.0, LABEL_Y).y), Align2::CENTER_TOP, label, FontId::proportional(9.5 * k), Color32::from_rgb(235, 205, 150));
    }
    p.text(at(XP_BAR.0, INFO_Y), Align2::LEFT_TOP, format!("LV {}    ARMOR {:.0}", s.level, s.armor), FontId::monospace(11.5 * k), SCREEN_TEXT);
    let xp = Rect::from_min_max(at(XP_BAR.0, XP_BAR.1), at(XP_BAR.2, XP_BAR.3));
    let f = (s.xp as f32 / s.xp_next.max(1) as f32).clamp(0.0, 1.0);
    if f > 0.0 {
        let fill = Rect::from_min_size(xp.min, Vec2::new(xp.width() * f, xp.height()));
        p.rect_filled(fill.expand(1.5), CornerRadius::same(3), Color32::from_rgba_unmultiplied(255, 170, 40, 40));
        p.rect_filled(fill, CornerRadius::same(2), Color32::from_rgb(255, 180, 60));
    }
}

pub struct EnemyBar {
    pub id: u64,
    pub name: &'static str,
    pub level: u8,
    pub hp: f32,
    pub chip: f32,
    pub since_hit: f32,
    pub dead_for: Option<f32>,
}

/// The last enemies you damaged, newest on top.
pub fn enemies(ctx: &egui::Context, list: &[EnemyBar], my_level: u32) {
    let p = painter(ctx, "enemies");
    let r = ctx.content_rect();
    let w = 260.0;
    let x = r.right() - 24.0 - w;
    let mut y = r.top() + 24.0;
    for e in list {
        let fade = e.dead_for.map_or(1.0, |t| (1.0 - t / 2.5).clamp(0.0, 1.0));
        let alpha = |c: Color32| c.gamma_multiply(fade);
        let name = if e.dead_for.is_some() { format!("{} (dead)", e.name) } else { e.name.to_string() };
        p.text(Pos2::new(x, y), Align2::LEFT_TOP, name, FontId::proportional(15.0), alpha(Color32::from_rgb(240, 230, 210)));
        p.text(Pos2::new(x + w, y), Align2::RIGHT_TOP, format!("Lv {}", e.level), FontId::proportional(15.0), alpha(level_color(e.level, my_level)));
        let rect = Rect::from_min_size(Pos2::new(x, y + 20.0), Vec2::new(w, 10.0));
        p.rect_filled(rect.expand(2.0), CornerRadius::same(2), alpha(Color32::from_black_alpha(170)));
        let chip = Rect::from_min_size(rect.min, Vec2::new(w * e.chip.clamp(0.0, 1.0), rect.height()));
        p.rect_filled(chip, CornerRadius::same(2), alpha(Color32::from_rgb(235, 225, 200)));
        let fill = Rect::from_min_size(rect.min, Vec2::new(w * e.hp.clamp(0.0, 1.0), rect.height()));
        p.rect_filled(fill, CornerRadius::same(2), alpha(Color32::from_rgb(190, 40, 35)));
        y += 44.0;
    }
}

/// The weapon sets as a rolodex on a screen in the bottom right corner: the equipped set in the middle with an
/// arrow, the previous one above and the next one below dimmed. `roll` (-1 to 1) slides the cards while switching.
pub fn rolodex(ctx: &egui::Context, s: &PlayerStatus, roll: f32, art: &Art) {
    use uiart::layout::*;
    let p = painter(ctx, "rolodex");
    let k = hud_scale(ctx);
    let r = ctx.content_rect();
    let origin = Pos2::new(r.right() - ROLODEX.0 * k, r.bottom() - ROLODEX.1 * k);
    let at = |x: f32, y: f32| origin + Vec2::new(x, y) * k;
    image(&p, &art.rolodex, Rect::from_min_size(origin, Vec2::new(ROLODEX.0, ROLODEX.1) * k));
    let screen = Rect::from_min_max(at(SCREEN.0, SCREEN.1), at(SCREEN.2, SCREEN.3));
    let clip = p.with_clip_rect(screen.shrink(2.0 * k));
    let mid = screen.center().y;
    let row = 46.0 * k;
    let x = screen.left() + 30.0 * k;
    let n = SLOTS as i32;
    for step in -2..=2 {
        let set = (s.active as i32 + step).rem_euclid(n) as usize;
        let pos = step as f32 + roll;
        let fade = (1.0 - pos.abs() * 0.5).clamp(0.0, 1.0);
        if fade <= 0.0 {
            continue;
        }
        let y = mid + pos * row;
        let active = step == 0;
        let dim = |c: Color32| if active { c } else { Color32::from_rgb(90, 150, 150) };
        let alpha = |c: Color32| c.gamma_multiply(fade);
        let size = if active { 17.0 } else { 13.5 } * k;
        let slot = s.loadouts[set];
        let (main, off) = match (slot[RIGHT].and_then(items::get), slot[LEFT].and_then(items::get)) {
            (Some(r), l) => (Some(r), l),
            (None, l) => (l, None),
        };
        clip.text(Pos2::new(x - 10.0 * k, y), Align2::RIGHT_CENTER, format!("{}", set + 1), FontId::monospace(size - 3.0 * k), alpha(SCREEN_TEXT));
        let name = main.map_or_else(|| "Empty hands".to_string(), |d| d.name.clone());
        let color = main.map_or(Color32::from_gray(150), |d| tier_color(d.tier));
        let line = if off.is_some() { y - 8.0 * k } else { y };
        clip.text(Pos2::new(x, line), Align2::LEFT_CENTER, name, FontId::proportional(size), alpha(dim(color)));
        if let Some(o) = off {
            clip.text(Pos2::new(x, y + 10.0 * k), Align2::LEFT_CENTER, format!("+ {}", o.name), FontId::proportional(size - 4.0 * k), alpha(dim(tier_color(o.tier))));
        }
    }
    // The arrow stays put and points at whatever is equipped, glowing like the circuit traces.
    let tip = Pos2::new(screen.left() - 6.0 * k, mid);
    let arrow = vec![tip + Vec2::new(-13.0, -10.0) * k, tip, tip + Vec2::new(-13.0, 10.0) * k];
    p.add(egui::Shape::convex_polygon(arrow.iter().map(|v| *v + Vec2::new(-1.0, 0.0)).collect(), Color32::from_rgba_unmultiplied(40, 240, 230, 50), Stroke::new(4.0 * k, Color32::from_rgba_unmultiplied(40, 240, 230, 40))));
    p.add(egui::Shape::convex_polygon(arrow, SCREEN_TEXT, Stroke::new(1.0, Color32::from_rgb(20, 60, 60))));
}

/// A radar in a compass in the top left. The map turns with you (you are the arrow in the middle, looking up);
/// the compass ring turns too, so its N always points north.
pub struct Radar<'a> {
    pub texture: egui::TextureId,
    pub world_size: f64,
    pub pos: engine::glam::DVec3,
    /// Horizontal facing as (x, z).
    pub forward: (f64, f64),
    /// World positions and colors of dots (enemies, other players).
    pub dots: &'a [(engine::glam::DVec3, Color32)],
    /// Named places to mark.
    pub places: &'a [(engine::glam::DVec2, &'a str)],
}

/// Meters from the center to the edge of the radar.
const RADAR_RANGE: f64 = 220.0;

pub fn radar(ctx: &egui::Context, r: &Radar, art: &Art) {
    use uiart::layout::*;
    let p = painter(ctx, "radar");
    let k = hud_scale(ctx) * 0.82;
    let screen = ctx.content_rect();
    let rect = Rect::from_min_size(screen.min + Vec2::splat(4.0), Vec2::splat(COMPASS * k));
    let c = rect.center();
    let radius = RADAR_R * k;
    let (fx, fz) = r.forward;
    let len = (fx * fx + fz * fz).sqrt().max(1e-6);
    let (fx, fz) = (fx / len, fz / len);
    // Screen right is the player's right, screen up is where they look.
    let (rx, rz) = (-fz, fx);
    // Points within `reach` (0 to 1) of the disc's radius.
    let to_screen = |x: f64, z: f64, reach: f64| -> Option<Pos2> {
        let (dx, dz) = (x - r.pos.x, z - r.pos.z);
        let (lx, ly) = ((dx * rx + dz * rz) / RADAR_RANGE, -(dx * fx + dz * fz) / RADAR_RANGE);
        (lx * lx + ly * ly <= reach * reach).then(|| c + Vec2::new(lx as f32, ly as f32) * radius)
    };

    // The map, cut as a disc around you.
    let segs = 48;
    let mut mesh = egui::Mesh::with_texture(r.texture);
    let uv = |sx: f64, sy: f64| {
        let (wx, wz) = (r.pos.x + (rx * sx - fx * sy) * RADAR_RANGE, r.pos.z + (rz * sx - fz * sy) * RADAR_RANGE);
        Pos2::new((wx / r.world_size) as f32, (wz / r.world_size) as f32)
    };
    let tint = Color32::from_rgb(170, 200, 190);
    mesh.vertices.push(egui::epaint::Vertex { pos: c, uv: uv(0.0, 0.0), color: tint });
    for i in 0..=segs {
        let a = i as f64 / segs as f64 * std::f64::consts::TAU;
        let (sx, sy) = (a.cos(), a.sin());
        mesh.vertices.push(egui::epaint::Vertex { pos: c + Vec2::new(sx as f32, sy as f32) * radius, uv: uv(sx, sy), color: tint });
        if i > 0 {
            mesh.add_triangle(0, i as u32, i as u32 + 1);
        }
    }
    p.add(mesh);
    for (pos, name) in r.places {
        // Names need room, so only places well inside the disc get one.
        if let Some(at) = to_screen(pos.x, pos.y, 0.7) {
            p.rect_filled(Rect::from_center_size(at, Vec2::splat(4.5)), CornerRadius::same(1), Color32::WHITE);
            p.text(at + Vec2::new(0.0, -4.0), Align2::CENTER_BOTTOM, *name, FontId::proportional(10.0), Color32::from_rgb(235, 245, 240));
        }
    }
    for (pos, color) in r.dots {
        if let Some(at) = to_screen(pos.x, pos.z, 0.95) {
            p.circle_filled(at, 4.5, color.gamma_multiply(0.25));
            p.circle_filled(at, 2.6, *color);
        }
    }
    p.add(egui::Shape::convex_polygon(
        vec![c + Vec2::new(0.0, -8.0), c + Vec2::new(5.5, 6.0), c + Vec2::new(0.0, 3.0), c + Vec2::new(-5.5, 6.0)],
        Color32::from_rgb(255, 210, 90),
        Stroke::new(1.0, Color32::BLACK),
    ));
    image(&p, &art.compass, rect);

    // The turning ring: north on screen, then ticks and letters clockwise from there.
    let (nx, ny) = (-rz, fz);
    compass_ring(&p, c, k, (ny as f32).atan2(nx as f32));
    image(&p, &art.glass, rect);
}

/// The ticks and N E S W letters of a compass ring centered on `c`, with north at screen angle `north`.
pub fn compass_ring(p: &egui::Painter, c: Pos2, k: f32, north: f32) {
    use uiart::layout::BEZEL;
    let (b0, b1) = (BEZEL.0 * k, BEZEL.1 * k);
    for deg in (0..360).step_by(10) {
        let a = north + (deg as f32).to_radians();
        let dir = Vec2::new(a.cos(), a.sin());
        let cardinal = deg % 90 == 0;
        if cardinal {
            let (letter, color) = match deg {
                0 => ("N", Color32::from_rgb(255, 70, 120)),
                90 => ("E", Color32::from_rgb(240, 215, 160)),
                180 => ("S", Color32::from_rgb(240, 215, 160)),
                _ => ("W", Color32::from_rgb(240, 215, 160)),
            };
            let at = c + dir * (b0 + b1) / 2.0;
            let galley = p.layout_no_wrap(letter.to_string(), FontId::proportional(14.0 * k), color);
            let shape = egui::epaint::TextShape::new(at, galley, color).with_angle_and_anchor(a + std::f32::consts::FRAC_PI_2, Align2::CENTER_CENTER);
            if deg == 0 {
                p.circle_filled(at, 9.0 * k, Color32::from_rgba_unmultiplied(255, 40, 110, 40));
            }
            p.add(shape);
        } else {
            let major = deg % 30 == 0;
            let (from, to) = (b1 - if major { 7.0 } else { 4.0 } * k, b1 - 1.5 * k);
            let color = if major { Color32::from_rgb(120, 240, 230) } else { Color32::from_rgb(150, 130, 100) };
            p.line_segment([c + dir * from, c + dir * to], Stroke::new(if major { 1.6 } else { 1.0 }, color));
        }
    }
}

#[derive(Default)]
pub struct Marker {
    pub t: f32,
    pub head: bool,
    pub kill: bool,
    pub blocked: bool,
    pub parry: f32,
}

impl Marker {
    pub fn hit(&mut self, head: bool, kill: bool, blocked: bool) {
        self.t = MARKER_TIME;
        self.head = head;
        self.kill = kill;
        self.blocked = blocked;
    }

    pub fn update(&mut self, dt: f32) {
        self.t = (self.t - dt).max(0.0);
        self.parry = (self.parry - dt).max(0.0);
    }
}

pub fn crosshair(ctx: &egui::Context, draw: f32, m: &Marker) {
    let p = painter(ctx, "crosshair");
    let c = ctx.content_rect().center();
    p.circle_filled(c, 2.5, Color32::from_white_alpha(200));
    if draw > 0.0 {
        let r = 22.0 - 14.0 * draw;
        p.circle_stroke(c, r, Stroke::new(1.5, Color32::from_white_alpha((80.0 + 150.0 * draw) as u8)));
    }
    if m.t > 0.0 {
        let f = m.t / MARKER_TIME;
        let color = if m.blocked {
            Color32::from_gray(150)
        } else if m.kill {
            Color32::from_rgb(235, 60, 50)
        } else if m.head {
            Color32::from_rgb(255, 205, 70)
        } else {
            Color32::WHITE
        };
        let color = color.gamma_multiply(f.min(1.0));
        let (inner, outer) = if m.kill { (7.0, 17.0) } else { (6.0, 12.0) };
        let grow = (1.0 - f) * 3.0;
        for (dx, dy) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
            let d = Vec2::new(dx, dy) * std::f32::consts::FRAC_1_SQRT_2;
            p.line_segment([c + d * (inner + grow), c + d * (outer + grow)], Stroke::new(if m.head || m.kill { 2.5 } else { 2.0 }, color));
        }
    }
    if m.parry > 0.0 {
        let f = m.parry / 0.5;
        p.circle_stroke(c, 18.0 + (1.0 - f) * 40.0, Stroke::new(3.0, Color32::from_rgb(255, 240, 200).gamma_multiply(f)));
        p.text(c + Vec2::new(0.0, 46.0), Align2::CENTER_CENTER, "PARRY", FontId::proportional(20.0), Color32::from_rgb(255, 235, 190).gamma_multiply(f));
    }
}

pub struct Toast {
    pub text: String,
    pub color: Color32,
    pub t: f32,
}

/// Short messages for experience, level ups and loot, fading out above the hotbar.
pub fn toasts(ctx: &egui::Context, list: &[Toast]) {
    let p = painter(ctx, "toasts");
    let r = ctx.content_rect();
    let mut y = r.bottom() - 110.0;
    for t in list.iter().rev() {
        let a = (t.t / 0.6).clamp(0.0, 1.0);
        p.text(Pos2::new(r.center().x, y), Align2::CENTER_BOTTOM, &t.text, FontId::proportional(18.0), t.color.gamma_multiply(a));
        y -= 26.0;
    }
}

pub fn banner(ctx: &egui::Context, text: &str, t: f32) {
    let p = painter(ctx, "banner");
    let r = ctx.content_rect();
    let a = (t / 0.8).clamp(0.0, 1.0);
    p.text(r.center() - Vec2::new(0.0, 140.0), Align2::CENTER_CENTER, text, FontId::proportional(40.0), Color32::from_rgb(240, 210, 120).gamma_multiply(a));
}

pub fn hurt(ctx: &egui::Context, amount: f32) {
    if amount <= 0.0 {
        return;
    }
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("hurt")));
    let r = ctx.content_rect();
    let a = (amount / 0.4 * 110.0) as u8;
    let w = 60.0;
    let c = Color32::from_rgba_unmultiplied(170, 0, 0, a);
    for rect in [
        Rect::from_min_max(r.min, Pos2::new(r.max.x, r.min.y + w)),
        Rect::from_min_max(Pos2::new(r.min.x, r.max.y - w), r.max),
        Rect::from_min_max(r.min, Pos2::new(r.min.x + w, r.max.y)),
        Rect::from_min_max(Pos2::new(r.max.x - w, r.min.y), r.max),
    ] {
        p.rect_filled(rect, CornerRadius::ZERO, c);
    }
}

pub fn death(ctx: &egui::Context) {
    let p = painter(ctx, "death");
    let r = ctx.content_rect();
    p.rect_filled(r, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(60, 0, 0, 110));
    p.text(r.center(), Align2::CENTER_CENTER, "You died", FontId::proportional(48.0), Color32::from_rgb(230, 210, 200));
}

fn describe(d: &ItemDef) -> String {
    match d.kind {
        ItemKind::Melee { reach, swing, .. } => format!("{:.0} dmg  {:.1} m  {:.2} s", d.damage(), reach, swing),
        ItemKind::Bow { .. } => format!("{:.0} dmg at full draw", d.damage()),
        ItemKind::Shooter { reload, .. } => format!("{:.0} dmg  reload {:.1} s", d.damage(), reload),
        ItemKind::Spell { spell: Spell::Heal, .. } => format!("{:.0} health/s", d.damage()),
        ItemKind::Spell { spell: Spell::Fear, .. } => format!("flee {:.0} s", d.damage()),
        ItemKind::Spell { .. } => format!("{:.0} dmg", d.damage()),
        ItemKind::Shield { .. } => format!("blocks {:.0}%", d.block().unwrap_or(0.0) * 100.0),
        ItemKind::Armor { .. } => format!("armor {:.0}", d.armor().map_or(0.0, |a| a.1)),
    }
}

fn item_label(ui: &mut egui::Ui, d: &ItemDef) {
    let skill = d.skill.map_or(String::new(), |s| format!("{}, ", s.name()));
    ui.label(egui::RichText::new(&d.name).color(tier_color(d.tier))).on_hover_text(format!("{} {skill}{}", d.tier.name(), describe(d)));
}

/// Shown instead of the equip buttons when you lack the skill or level.
fn locked(ui: &mut egui::Ui, why: &str) {
    ui.label(egui::RichText::new(why).small().color(Color32::from_rgb(220, 120, 100)));
}

/// Attributes and skills.
fn character(ui: &mut egui::Ui, s: &PlayerStatus) {
    ui.heading("Character");
    egui::Grid::new("attributes").show(ui, |ui| {
        for (name, max, regen) in [("Health", s.max_health, s.health_regen), ("Magic", s.max_mana, s.mana_regen), ("Stamina", s.max_stamina, s.stamina_regen)] {
            ui.label(egui::RichText::new(name).strong());
            ui.label(format!("{max:.0}"));
            ui.label(egui::RichText::new(format!("+{regen:.1}/s")).small().color(Color32::from_gray(170)));
            ui.end_row();
        }
    });
    ui.separator();
    ui.label(egui::RichText::new("Skills").strong());
    egui::Grid::new("skills").striped(true).show(ui, |ui| {
        for skill in Skill::ALL {
            let (level, progress) = (s.skills[skill.index()], s.skill_progress[skill.index()]);
            ui.label(skill.name());
            ui.label(egui::RichText::new(format!("{level}")).strong());
            ui.add(egui::ProgressBar::new(progress).desired_width(70.0).desired_height(6.0));
            let next = Tier::ALL.iter().find(|t| t.skill_needed() > level);
            ui.label(egui::RichText::new(next.map_or(String::new(), |t| format!("{} at {}", t.name(), t.skill_needed()))).small().color(Color32::from_gray(150)));
            ui.end_row();
        }
    });
}

pub enum InventoryAction {
    Equip { slot: u8, hand: u8, item: Option<u16> },
    Wear { slot: u8, item: Option<u16> },
}

/// Weapon sets on the left, worn armor on the right. Only items you own are listed.
pub const INVENTORY_TABS: [&str; 3] = ["Weapons", "Armor", "Character"];

/// The inventory window, with one tab each for weapon sets, armor, and attributes and skills.
pub fn inventory(ctx: &egui::Context, s: &PlayerStatus, slot: &mut usize, tab: &mut usize, open: &mut bool) -> Option<InventoryAction> {
    let mut request = None;
    let max_h = (ctx.content_rect().height() - 190.0).max(200.0);
    egui::Window::new("Inventory").open(open).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.horizontal(|ui| {
            for (k, name) in INVENTORY_TABS.iter().enumerate() {
                ui.selectable_value(tab, k, egui::RichText::new(*name).size(16.0));
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
            if *tab == 0 {
            ui.vertical(|ui| {
                ui.heading("Weapon sets");
                ui.horizontal(|ui| {
                    ui.label("Set:");
                    for i in 0..SLOTS {
                        ui.selectable_value(slot, i, format!("{}", i + 1));
                    }
                });
                let current = s.loadouts[*slot];
                for (hand, name) in [(LEFT, "Left"), (RIGHT, "Right")] {
                    ui.horizontal(|ui| {
                        ui.label(format!("{name}: {}", slot_label(current[hand])));
                        if ui.small_button("x").clicked() {
                            request = Some(InventoryAction::Equip { slot: *slot as u8, hand: hand as u8, item: None });
                        }
                    });
                }
                ui.separator();
                egui::Grid::new("weapons").striped(true).show(ui, |ui| {
                    for &id in &s.inventory {
                        let Some(def) = items::get(id) else { continue };
                        if def.hands == Hands::Worn {
                            continue;
                        }
                        item_label(ui, def);
                        ui.label(egui::RichText::new(describe(def)).small().color(Color32::from_gray(170)));
                        if let Some(why) = missing(def, s) {
                            locked(ui, &why);
                            ui.label("");
                            ui.end_row();
                            continue;
                        }
                        let id = Some(id);
                        let equip = |hand: usize| Some(InventoryAction::Equip { slot: *slot as u8, hand: hand as u8, item: id });
                        match def.hands {
                            Hands::Two => {
                                if ui.button("Both").clicked() {
                                    request = equip(RIGHT);
                                }
                                ui.label("");
                            }
                            Hands::Off => {
                                if ui.button("Left").clicked() {
                                    request = equip(LEFT);
                                }
                                ui.label("");
                            }
                            _ => {
                                if ui.button("Left").clicked() {
                                    request = equip(LEFT);
                                }
                                if ui.button("Right").clicked() {
                                    request = equip(RIGHT);
                                }
                            }
                        }
                        ui.end_row();
                    }
                });
            });
            }
            if *tab == 1 {
            ui.vertical(|ui| {
                ui.heading("Armor");
                ui.label(format!("Total armor {:.0}, damage taken x{:.2}", s.armor, sim::armor_factor(s.armor)));
                ui.separator();
                for (k, part) in ArmorSlot::ALL.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(part.name()).strong());
                        match s.worn[k].and_then(items::get) {
                            Some(d) => {
                                item_label(ui, d);
                                if ui.small_button("x").clicked() {
                                    request = Some(InventoryAction::Wear { slot: k as u8, item: None });
                                }
                            }
                            None => {
                                ui.label("-");
                            }
                        }
                    });
                    for &id in &s.inventory {
                        let Some(d) = items::get(id) else { continue };
                        if d.armor().is_some_and(|(sl, _)| sl == *part) && s.worn[k] != Some(id) {
                            ui.horizontal(|ui| {
                                ui.add_space(16.0);
                                item_label(ui, d);
                                ui.label(egui::RichText::new(describe(d)).small().color(Color32::from_gray(170)));
                                match missing(d, s) {
                                    Some(why) => locked(ui, &why),
                                    None => {
                                        if ui.small_button("Wear").clicked() {
                                            request = Some(InventoryAction::Wear { slot: k as u8, item: Some(id) });
                                        }
                                    }
                                }
                            });
                        }
                    }
                }
            });
            }
            if *tab == 2 {
                character(ui, s);
            }
        });
        ui.separator();
        ui.label("Using a weapon or spell trains its skill. Higher skill hits harder and unlocks better tiers.");
        ui.label("Left mouse uses the left hand, right mouse the right hand. Two handed: right attacks, left blocks.");
        ui.label("Block just before a hit lands to parry. Press again late in a swing to chain a combo.");
    });
    request
}

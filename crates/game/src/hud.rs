use engine::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, Vec2};
use net::PlayerStatus;
use sim::items::{self, ItemDef, ItemKind, LEFT, RIGHT, Requirement, SLOTS, Skill, Spell, Tier};

use crate::theme::{self, BRASS, BRASS_DARK, INK, INK_FADED, LIGHT, OXBLOOD};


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

/// Letters cut into brass: dark, with a bright lower edge.
fn engraved(p: &egui::Painter, at: Pos2, anchor: Align2, text: &str, font: FontId) {
    p.text(at + Vec2::new(0.5, 0.8), anchor, text, font.clone(), Color32::from_rgba_unmultiplied(255, 232, 170, 130));
    p.text(at, anchor, text, font, Color32::from_rgb(52, 32, 12));
}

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

/// Health, magic and stamina as fluids in glass vials on a walnut and brass panel in the bottom left corner.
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
        ("Health", s.health, s.max_health, Color32::from_rgb(200, 22, 26)),
        ("Magic", s.mana, s.max_mana, Color32::from_rgb(50, 110, 235)),
        ("Stamina", s.stamina, s.max_stamina, Color32::from_rgb(70, 190, 70)),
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
        p.text(lcd + Vec2::new(0.0, 0.5 * k), Align2::CENTER_CENTER, format!("{:.0}", v.max(0.0)), FontId::monospace(13.5 * k), INK);
        engraved(&p, Pos2::new(tube.center().x, at(0.0, LABEL_Y + 4.5).y), Align2::CENTER_CENTER, label, theme::heading_font(11.0 * k));
    }
    let info = at(0.0, INFO_Y + 5.0).y;
    let mut above = origin.y - 4.0;
    if s.ward > 0.0 {
        // A ward's armor and how long it holds, just above the panel.
        theme::shadowed(&p, Pos2::new(at(XP_BAR.0, 0.0).x, above), Align2::LEFT_BOTTOM, format!("Ward +{:.0}  {:.0} s", s.ward, s.ward_left.ceil()), theme::heading_font(15.0 * k), Color32::from_rgb(250, 220, 140));
        above -= 20.0 * k;
    }
    if s.load > s.capacity {
        theme::shadowed(&p, Pos2::new(at(XP_BAR.0, 0.0).x, above), Align2::LEFT_BOTTOM, format!("Over-encumbered  {:.0} / {:.0} kg", s.load, s.capacity), theme::heading_font(15.0 * k), Color32::from_rgb(240, 120, 100));
    }
    p.text(Pos2::new(at(XP_BAR.0 + 6.0, 0.0).x, info), Align2::LEFT_CENTER, format!("Level {}", s.level), FontId::monospace(11.5 * k), INK);
    p.text(Pos2::new(at(XP_BAR.2 - 6.0, 0.0).x, info), Align2::RIGHT_CENTER, format!("Armor {:.0}", s.armor), FontId::monospace(11.5 * k), INK);
    let xp = Rect::from_min_max(at(XP_BAR.0, XP_BAR.1), at(XP_BAR.2, XP_BAR.3));
    let f = (s.xp as f32 / s.xp_next.max(1) as f32).clamp(0.0, 1.0);
    if f > 0.0 {
        let fill = Rect::from_min_size(xp.min, Vec2::new(xp.width() * f, xp.height()));
        // Glowing amber in the glass channel.
        p.rect_filled(fill.expand(1.5), CornerRadius::same(3), Color32::from_rgba_unmultiplied(255, 170, 40, 45));
        p.rect_filled(fill, CornerRadius::same(2), Color32::from_rgb(240, 160, 50));
        p.rect_filled(Rect::from_min_size(fill.min + Vec2::new(0.0, 1.0), Vec2::new(fill.width(), fill.height() * 0.3)), CornerRadius::same(1), Color32::from_rgba_unmultiplied(255, 236, 180, 140));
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
        theme::shadowed(&p, Pos2::new(x, y), Align2::LEFT_TOP, name, theme::heading_font(17.0), alpha(LIGHT));
        theme::shadowed(&p, Pos2::new(x + w, y), Align2::RIGHT_TOP, format!("Lv {}", e.level), FontId::monospace(14.0), alpha(level_color(e.level, my_level)));
        // A brass framed gauge: walnut behind, ivory where health was just lost, red for what is left.
        let rect = Rect::from_min_size(Pos2::new(x, y + 22.0), Vec2::new(w, 9.0));
        p.rect_filled(rect.expand(3.0), CornerRadius::same(4), alpha(BRASS_DARK));
        p.rect_stroke(rect.expand(3.0), CornerRadius::same(4), Stroke::new(1.5, alpha(BRASS)), egui::StrokeKind::Inside);
        p.rect_filled(rect, CornerRadius::same(2), alpha(Color32::from_rgb(30, 18, 10)));
        let chip = Rect::from_min_size(rect.min, Vec2::new(w * e.chip.clamp(0.0, 1.0), rect.height()));
        p.rect_filled(chip, CornerRadius::same(2), alpha(Color32::from_rgb(236, 222, 190)));
        let fill = Rect::from_min_size(rect.min, Vec2::new(w * e.hp.clamp(0.0, 1.0), rect.height()));
        p.rect_filled(fill, CornerRadius::same(2), alpha(Color32::from_rgb(176, 30, 24)));
        p.rect_filled(Rect::from_min_size(fill.min, Vec2::new(fill.width(), 2.5)), CornerRadius::same(1), alpha(Color32::from_rgba_unmultiplied(255, 190, 170, 90)));
        y += 44.0;
    }
}

/// The weapon sets as a card file in the bottom right corner: the equipped set's card in the middle of the
/// parchment window with a brass pointer, the previous one above and the next one below faded. `roll` (-1 to 1)
/// turns the cards while switching.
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
        let fade = (1.0 - pos.abs() * 0.35).clamp(0.0, 1.0);
        if fade <= 0.0 {
            continue;
        }
        let y = mid + pos * row;
        let active = step == 0;
        let dim = |c: Color32| if active { c } else { INK_FADED };
        let alpha = |c: Color32| c.gamma_multiply(fade);
        let size = if active { 17.0 } else { 13.5 } * k;
        let slot = s.loadouts[set];
        let (main, off) = match (slot[RIGHT].and_then(items::get), slot[LEFT].and_then(items::get)) {
            (Some(r), l) => (Some(r), l),
            (None, l) => (l, None),
        };
        clip.text(Pos2::new(x - 10.0 * k, y), Align2::RIGHT_CENTER, format!("{}", set + 1), FontId::monospace(size - 3.0 * k), alpha(if active { OXBLOOD } else { INK_FADED }));
        let name = main.map_or_else(|| "Empty hands".to_string(), |d| d.name.clone());
        let color = main.map_or(INK_FADED, |d| theme::tier_ink(d.tier));
        let line = if off.is_some() { y - 8.0 * k } else { y };
        let font = if active { theme::heading_font(size + 1.0 * k) } else { FontId::proportional(size) };
        clip.text(Pos2::new(x, line), Align2::LEFT_CENTER, name, font, alpha(dim(color)));
        if let Some(o) = off {
            clip.text(Pos2::new(x, y + 10.0 * k), Align2::LEFT_CENTER, format!("and {}", o.name), FontId::proportional(size - 3.0 * k).clone(), alpha(dim(theme::tier_ink(o.tier))));
        }
        if active {
            // A ruled line under the card in use.
            let rule = y + 21.0 * k;
            clip.line_segment([Pos2::new(x, rule), Pos2::new(screen.right() - 16.0 * k, rule)], Stroke::new(1.0, Color32::from_rgba_unmultiplied(132, 32, 24, 90)));
        }
    }
    // A brass pointer stays put and points at whatever is in use.
    let tip = Pos2::new(screen.left() + 4.0 * k, mid);
    let arrow = vec![tip + Vec2::new(-14.0, -7.0) * k, tip, tip + Vec2::new(-14.0, 7.0) * k];
    p.add(egui::Shape::convex_polygon(arrow.iter().map(|v| *v + Vec2::new(1.0, 1.5) * k).collect(), Color32::from_black_alpha(90), Stroke::NONE));
    p.add(egui::Shape::convex_polygon(arrow, BRASS, Stroke::new(1.0, Color32::from_rgb(70, 44, 14))));
}

/// A map in a brass compass in the top left. The map turns with you (you are the needle in the middle, looking
/// up); the compass ring turns too, so its N always points north.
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
    /// Where the followed quest leads, on the ground.
    pub quest: Option<engine::glam::DVec2>,
}

/// The bottom of the compass, for what goes under it.
pub fn radar_bottom(ctx: &egui::Context) -> f32 {
    use uiart::layout::*;
    4.0 + COMPASS * hud_scale(ctx) * 0.82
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
    // Sepia, like an old chart.
    let tint = Color32::from_rgb(222, 200, 156);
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
            p.rect_filled(Rect::from_center_size(at, Vec2::splat(4.5)), CornerRadius::same(1), INK);
            for d in [Vec2::new(-0.8, 0.0), Vec2::new(0.8, 0.0), Vec2::new(0.0, -0.8), Vec2::new(0.0, 0.8)] {
                p.text(at + Vec2::new(0.0, -4.0) + d, Align2::CENTER_BOTTOM, *name, theme::heading_font(11.0), Color32::from_rgba_unmultiplied(244, 232, 200, 170));
            }
            p.text(at + Vec2::new(0.0, -4.0), Align2::CENTER_BOTTOM, *name, theme::heading_font(11.0), INK);
        }
    }
    for (pos, color) in r.dots {
        if let Some(at) = to_screen(pos.x, pos.z, 0.95) {
            p.circle_filled(at, 4.5, color.gamma_multiply(0.25));
            p.circle_filled(at, 2.6, *color);
        }
    }
    if let Some(q) = r.quest {
        let (dx, dz) = (q.x - r.pos.x, q.y - r.pos.z);
        let (lx, ly) = ((dx * rx + dz * rz) / RADAR_RANGE, -(dx * fx + dz * fz) / RADAR_RANGE);
        let d = (lx * lx + ly * ly).sqrt();
        if d <= 0.9 {
            crate::journal::pin(&p, c + Vec2::new(lx as f32, ly as f32) * radius - Vec2::new(0.0, 7.0), 4.5);
        } else {
            // On the rim, pointing the way.
            let dir = Vec2::new((lx / d) as f32, (ly / d) as f32);
            let at = c + dir * radius * 0.9;
            let side = Vec2::new(-dir.y, dir.x);
            p.add(egui::Shape::convex_polygon(vec![at + dir * 8.0, at - dir * 4.0 + side * 6.0, at - dir * 4.0 - side * 6.0], crate::journal::GOLD, Stroke::new(1.2, Color32::from_rgb(60, 40, 10))));
        }
    }
    // You: a brass needle with a red tip, on a pivot.
    p.add(egui::Shape::convex_polygon(vec![c + Vec2::new(0.0, -10.0), c + Vec2::new(4.0, 0.0), c + Vec2::new(-4.0, 0.0)], OXBLOOD, Stroke::new(1.0, Color32::from_rgb(40, 20, 8))));
    p.add(egui::Shape::convex_polygon(vec![c + Vec2::new(4.0, 0.0), c + Vec2::new(0.0, 8.0), c + Vec2::new(-4.0, 0.0)], BRASS, Stroke::new(1.0, Color32::from_rgb(40, 20, 8))));
    p.circle_filled(c, 2.2, BRASS_DARK);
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
                0 => ("N", OXBLOOD),
                90 => ("E", INK),
                180 => ("S", INK),
                _ => ("W", INK),
            };
            let at = c + dir * (b0 + b1) / 2.0;
            let galley = p.layout_no_wrap(letter.to_string(), theme::title_font(15.0 * k), color);
            let shape = egui::epaint::TextShape::new(at, galley, color).with_angle_and_anchor(a + std::f32::consts::FRAC_PI_2, Align2::CENTER_CENTER);
            p.add(shape);
        } else {
            // Engraved ticks on the ivory: long every 30 degrees, a diamond at the half winds.
            let major = deg % 30 == 0;
            let (from, to) = (b1 - if major { 7.5 } else { 4.0 } * k, b1 - 1.0 * k);
            let color = if major { INK } else { INK_FADED };
            p.line_segment([c + dir * from, c + dir * to], Stroke::new(if major { 1.5 } else { 0.9 } * k.max(0.7), color));
            if deg % 45 == 0 {
                let m = c + dir * ((b0 + b1) / 2.0);
                let side = Vec2::new(-dir.y, dir.x) * 2.2 * k;
                p.add(egui::Shape::convex_polygon(vec![m + dir * 4.0 * k, m + side, m - dir * 4.0 * k, m - side], OXBLOOD.gamma_multiply(0.8), Stroke::NONE));
            }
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
        p.circle_stroke(c, 18.0 + (1.0 - f) * 40.0, Stroke::new(3.0, Color32::from_rgb(255, 220, 150).gamma_multiply(f)));
        theme::shadowed(&p, c + Vec2::new(0.0, 46.0), Align2::CENTER_CENTER, "Parry", theme::heading_font(24.0), Color32::from_rgb(255, 225, 160).gamma_multiply(f));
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
        theme::shadowed(&p, Pos2::new(r.center().x, y), Align2::CENTER_BOTTOM, &t.text, FontId::proportional(19.0), t.color.gamma_multiply(a));
        y -= 26.0;
    }
}

pub fn banner(ctx: &egui::Context, text: &str, t: f32) {
    let p = painter(ctx, "banner");
    let r = ctx.content_rect();
    let a = (t / 0.8).clamp(0.0, 1.0);
    theme::shadowed(&p, r.center() - Vec2::new(0.0, 140.0), Align2::CENTER_CENTER, text, theme::title_font(42.0), BRASS.gamma_multiply(a));
}

/// While crouched: an eye under the place name, shut and brass while nothing has noticed you, open and red once
/// something has.
pub fn sneak_eye(ctx: &egui::Context, seen: bool) {
    let p = painter(ctx, "sneak eye");
    let c = Pos2::new(ctx.content_rect().center().x, 82.0);
    let (w, h) = (30.0, if seen { 13.0 } else { 3.0 });
    let lid = |sign: f32| -> Vec<Pos2> { (0..=16).map(|k| { let t = k as f32 / 16.0 * 2.0 - 1.0; c + Vec2::new(t * w, sign * h * (1.0 - t * t)) }).collect() };
    let ink = if seen { OXBLOOD } else { BRASS };
    let mut outline = lid(-1.0);
    outline.extend(lid(1.0).into_iter().rev());
    p.add(egui::Shape::convex_polygon(outline.clone(), Color32::from_rgba_unmultiplied(20, 12, 6, 150), Stroke::NONE));
    if seen {
        p.circle_filled(c, 9.0, OXBLOOD);
        p.circle_filled(c, 4.0, Color32::from_rgb(20, 8, 4));
    }
    p.add(egui::Shape::line(lid(-1.0), Stroke::new(2.5, ink)));
    p.add(egui::Shape::line(lid(1.0), Stroke::new(2.5, ink)));
    if !seen {
        for k in [-0.6f32, -0.2, 0.2, 0.6] {
            let x = c.x + k * w;
            p.line_segment([Pos2::new(x, c.y + 2.0), Pos2::new(x + k * 3.0, c.y + 7.0)], Stroke::new(1.5, ink));
        }
    }
    theme::shadowed(&p, c + Vec2::new(0.0, 18.0), Align2::CENTER_TOP, if seen { "Seen" } else { "Hidden" }, theme::heading_font(15.0), if seen { Color32::from_rgb(240, 120, 100) } else { LIGHT });
}

/// What you ride, its pace and the controls, under the compass.
pub fn riding(ctx: &egui::Context, kind: net::CreatureKind, speed: f32) {
    let p = painter(ctx, "riding");
    let r = ctx.content_rect();
    let k = hud_scale(ctx);
    let g = sim::steeds::gaits(kind);
    let pace = if speed < -0.2 {
        "backing"
    } else if speed < 0.3 {
        "standing"
    } else if speed < g.walk + 0.4 {
        "walking"
    } else if speed < g.canter * 0.7 {
        "trotting"
    } else if speed <= g.canter + 0.3 {
        "cantering"
    } else {
        "galloping"
    };
    let what = match kind {
        net::CreatureKind::Carriage => "Coach",
        _ => kind.name(),
    };
    let top = Pos2::new(r.center().x, 112.0);
    theme::shadowed(&p, top, Align2::CENTER_TOP, format!("{what}, {pace}"), theme::heading_font(20.0 * k), LIGHT);
    let hint = if g.jump > 0.0 { "W: on   Shift: gallop   S: stop   A/D: turn   Space: jump   E: get off" } else { "W: on   Shift: hurry   S: stop   A/D: turn   E: get down" };
    theme::shadowed(&p, top + Vec2::new(0.0, 24.0 * k), Align2::CENTER_TOP, hint, theme::heading_font(13.0 * k), theme::PARCHMENT);
}

/// The flight instruments of Bird Form.
pub struct Instruments {
    pub gauges: sim::flight::Gauges,
    pub throttle: f32,
    /// Meters above the ground or water.
    pub height: f32,
    /// Out of stamina: the wings can only glide.
    pub tired: bool,
}

/// Which animal you are and how to change back; in the air, brass flight gauges along the bottom: airspeed, height,
/// climb and the wing beat, and a stall warning.
pub fn form(ctx: &egui::Context, form: net::Form, air: Option<&Instruments>) {
    let p = painter(ctx, "form");
    let r = ctx.content_rect();
    let k = hud_scale(ctx);
    let top = Pos2::new(r.center().x, 112.0);
    theme::shadowed(&p, top, Align2::CENTER_TOP, format!("{} Form", form.name()), theme::heading_font(20.0 * k), LIGHT);
    let hint = if air.is_some() { "Mouse: pitch and roll   A/D: rudder   W/S: wing beat   R: own shape" } else if form == net::Form::Bird { "Space: take off   R: own shape" } else { "Mouse: claws and teeth   R: own shape" };
    theme::shadowed(&p, top + Vec2::new(0.0, 24.0 * k), Align2::CENTER_TOP, hint, theme::heading_font(13.0 * k), theme::PARCHMENT);
    let Some(a) = air else { return };
    let g = &a.gauges;
    let radius = 46.0 * k;
    let base = Pos2::new(r.center().x, r.bottom() - radius - 22.0 * k);
    // A dial: brass rim, parchment face, ticks over 270 degrees, a needle at `t` (0 to 1), a label and a reading.
    let dial = |c: Pos2, t: f32, label: &str, reading: String, warn: bool| {
        p.circle_filled(c + Vec2::new(2.0, 3.0) * k, radius + 5.0 * k, Color32::from_rgba_unmultiplied(0, 0, 0, 90));
        p.circle_filled(c, radius + 5.0 * k, BRASS_DARK);
        p.circle_filled(c, radius + 2.0 * k, BRASS);
        p.circle_filled(c, radius - 2.0 * k, theme::PARCHMENT);
        let angle = |t: f32| (135.0f32 + 270.0 * t.clamp(0.0, 1.0)).to_radians();
        let at = |a: f32, d: f32| c + Vec2::new(a.cos(), a.sin()) * d;
        for i in 0..=10 {
            let a = angle(i as f32 / 10.0);
            let long = i % 5 == 0;
            p.line_segment([at(a, radius - 4.0 * k), at(a, radius - if long { 13.0 } else { 8.0 } * k)], Stroke::new(if long { 2.0 } else { 1.2 } * k, INK));
        }
        theme::shadowed(&p, c + Vec2::new(0.0, -radius * 0.38), Align2::CENTER_CENTER, label, theme::heading_font(11.0 * k), INK_FADED);
        p.text(c + Vec2::new(0.0, radius * 0.45), Align2::CENTER_CENTER, reading, theme::heading_font(14.0 * k), if warn { OXBLOOD } else { INK });
        let a = angle(t);
        p.line_segment([at(a + std::f32::consts::PI, 8.0 * k), at(a, radius - 9.0 * k)], Stroke::new(3.0 * k, OXBLOOD));
        p.circle_filled(c, 5.0 * k, BRASS_DARK);
    };
    let gap = radius * 2.0 + 26.0 * k;
    dial(base - Vec2::new(gap * 1.5, 0.0), g.speed / sim::flight::MAX_SPEED, "Airspeed", format!("{:.0} km/h", g.speed * 3.6), g.stalled);
    dial(base - Vec2::new(gap * 0.5, 0.0), (a.height / 300.0).sqrt(), "Height", format!("{:.0} m", a.height), a.height < 8.0 && g.climb < -4.0);
    dial(base + Vec2::new(gap * 0.5, 0.0), 0.5 + g.climb / 30.0, "Climb", format!("{:+.1} m/s", g.climb), false);
    // The wing beat as a brass lever in a slot.
    let slot = Rect::from_center_size(base + Vec2::new(gap * 1.25, 0.0), Vec2::new(18.0, radius * 2.0) * Vec2::new(k, 1.0));
    p.rect_filled(slot.expand(4.0 * k), CornerRadius::same(4), BRASS_DARK);
    p.rect_filled(slot, CornerRadius::same(3), Color32::from_rgb(30, 20, 12));
    let fill = Rect::from_min_max(Pos2::new(slot.left(), slot.bottom() - slot.height() * a.throttle), slot.max);
    p.rect_filled(fill, CornerRadius::same(3), if a.tired { INK_FADED } else { Color32::from_rgb(70, 190, 70) });
    p.rect_filled(Rect::from_center_size(Pos2::new(slot.center().x, fill.top()), Vec2::new(30.0, 7.0) * k), CornerRadius::same(2), BRASS);
    theme::shadowed(&p, Pos2::new(slot.center().x, slot.bottom() + 8.0 * k), Align2::CENTER_TOP, if a.tired { "Tired" } else { "Wings" }, theme::heading_font(12.0 * k), LIGHT);
    if g.stalled {
        theme::plaque(&p, base + Vec2::new(0.0, -radius - 34.0 * k), "STALL", theme::heading_font(18.0 * k));
    }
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
    theme::shadowed(&p, r.center(), Align2::CENTER_CENTER, "You died", theme::title_font(52.0), Color32::from_rgb(232, 206, 190));
}

pub fn describe(d: &ItemDef) -> String {
    match d.kind {
        ItemKind::Melee { reach, swing, .. } => format!("{:.0} dmg  {:.1} m  {:.2} s", d.damage(), reach, swing),
        ItemKind::Bow { .. } => format!("{:.0} dmg at full draw", d.damage()),
        ItemKind::Shooter { reload, .. } => format!("{:.0} dmg  reload {:.1} s", d.damage(), reload),
        ItemKind::Spell { spell: Spell::Heal, .. } => format!("{:.0} health/s", d.damage()),
        ItemKind::Spell { spell: spell @ (Spell::BearForm | Spell::WolfForm | Spell::BirdForm), .. } => {
            let form = spell.form().unwrap();
            let s = sim::forms::shape(form);
            match form {
                sim::forms::Form::Bird => "fly; R: change back".to_string(),
                _ => format!("health x{:.1}, +{:.0} armor; R: change back", s.health, s.armor),
            }
        }
        ItemKind::Spell { spell: Spell::Fear, .. } => format!("flee {:.0} s", d.damage()),
        ItemKind::Spell { spell: Spell::FireCast, .. } => format!("{:.0} dmg/s  {:.0} m", d.damage(), items::FIRE_CAST_REACH),
        ItemKind::Spell { spell: Spell::Stones, .. } => format!("{} x {:.0} dmg", items::STONES, d.damage() / items::STONES as f32),
        ItemKind::Spell { spell: spell @ (Spell::Fireball | Spell::Meteor), .. } => format!("{:.0} dmg  {:.0} m burst", d.damage(), spell.burst()),
        ItemKind::Spell { spell: Spell::IceCone, .. } => format!("{:.0} dmg, slows", d.damage()),
        ItemKind::Spell { spell: Spell::Wind, .. } => format!("{:.0} dmg, throws back", d.damage()),
        ItemKind::Spell { spell: Spell::HealOther, .. } => format!("{:.0} health/s to another", d.damage()),
        ItemKind::Spell { spell: Spell::HealCircle, .. } => format!("{:.0} health, all within {:.0} m", d.damage(), items::GRACE_CIRCLE),
        ItemKind::Spell { spell: Spell::Ward, .. } => format!("+{:.0} armor for {:.0} s", d.damage(), items::WARD_SECS),
        ItemKind::Spell { spell: Spell::WardOther, .. } => format!("+{:.0} armor to another, {:.0} s", d.damage(), items::WARD_SECS),
        ItemKind::Spell { spell: Spell::WardCircle, .. } => format!("+{:.0} armor within {:.0} m, {:.0} s", d.damage(), items::GRACE_CIRCLE, items::WARD_SECS),
        ItemKind::Shield { .. } => format!("blocks {:.0}%", d.block().unwrap_or(0.0) * 100.0),
        ItemKind::Armor { .. } => format!("armor {:.0}", d.armor().map_or(0.0, |a| a.1)),
    }
}

/// Attributes and skills.
fn character(ui: &mut egui::Ui, s: &PlayerStatus) {
    theme::section(ui, "Character");
    egui::Grid::new("attributes").show(ui, |ui| {
        for (name, max, regen) in [("Health", s.max_health, s.health_regen), ("Magic", s.max_mana, s.mana_regen), ("Stamina", s.max_stamina, s.stamina_regen)] {
            ui.label(egui::RichText::new(name).strong().color(INK));
            ui.label(egui::RichText::new(format!("{max:.0}")).font(FontId::monospace(16.0)).color(INK));
            ui.label(egui::RichText::new(format!("+{regen:.1}/s")).small().color(INK_FADED));
            ui.end_row();
        }
        ui.label(egui::RichText::new("Carry").strong().color(INK));
        ui.label(egui::RichText::new(format!("{:.0}", s.capacity)).font(FontId::monospace(16.0)).color(INK));
        ui.label(egui::RichText::new(format!("kg, carrying {:.1}", s.load)).small().color(if s.load > s.capacity { OXBLOOD } else { INK_FADED }));
        ui.end_row();
    });
    ui.separator();
    theme::section(ui, "Skills");
    egui::Grid::new("skills").striped(true).show(ui, |ui| {
        for skill in Skill::ALL {
            let (level, progress) = (s.skills[skill.index()], s.skill_progress[skill.index()]);
            ui.label(egui::RichText::new(skill.name()).color(INK));
            ui.label(egui::RichText::new(format!("{level}")).font(FontId::monospace(16.0)).color(INK));
            ui.add(egui::ProgressBar::new(progress).desired_width(70.0).desired_height(6.0).fill(Color32::from_rgb(150, 100, 30)));
            let next = Tier::ALL.iter().find(|t| t.skill_needed() > level);
            ui.label(egui::RichText::new(next.map_or(String::new(), |t| format!("{} at {}", t.name(), t.skill_needed()))).small().color(INK_FADED));
            ui.end_row();
        }
    });
}

pub enum InventoryAction {
    /// An item dragged from one place to another, or off the grid.
    Move { from: net::Place, to: Option<net::Place> },
    /// Make a weapon set the one in use.
    Select(u8),
}

pub const INVENTORY_TABS: [&str; 2] = ["Equipment", "Character"];

/// The inventory window: the equipment screen (paper doll, pack and weapon sets), and attributes and skills.
pub fn inventory(ctx: &egui::Context, s: &PlayerStatus, tab: &mut usize, open: &mut bool) -> Option<InventoryAction> {
    let mut request = None;
    let max_h = (ctx.content_rect().height() - 140.0).max(200.0);
    theme::window(ctx, "Inventory", open, |ui| {
        ui.horizontal(|ui| {
            for (k, name) in INVENTORY_TABS.iter().enumerate() {
                ui.selectable_value(tab, k, egui::RichText::new(*name).font(theme::heading_font(19.0)));
            }
        });
        ui.separator();
        if *tab == 0 {
            request = crate::pack_ui::equipment(ui, s);
        } else {
            egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| character(ui, s));
        }
    });
    request
}

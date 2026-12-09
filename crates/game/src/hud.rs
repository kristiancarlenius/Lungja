use engine::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2};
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

/// Dark panel filling a screen corner, rounded on the side facing the middle of the screen.
fn corner_panel(p: &egui::Painter, rect: Rect, round: CornerRadius) {
    p.rect_filled(rect, round, Color32::from_black_alpha(165));
    p.rect_stroke(rect, round, Stroke::new(1.0, Color32::from_rgba_unmultiplied(230, 200, 120, 60)), StrokeKind::Inside);
}

const VITALS_W: f32 = 196.0;
const VITALS_H: f32 = 222.0;
const VITAL_BAR_W: f32 = 30.0;
const VITAL_BAR_H: f32 = 124.0;

/// Health, magic and stamina as vertical bars in the bottom left corner. They shrink downwards as they drain.
/// Level, experience and armor underneath.
pub fn vitals(ctx: &egui::Context, s: &PlayerStatus) {
    let p = painter(ctx, "vitals");
    let r = ctx.content_rect();
    let panel = Rect::from_min_max(Pos2::new(r.left(), r.bottom() - VITALS_H), Pos2::new(r.left() + VITALS_W, r.bottom()));
    corner_panel(&p, panel, CornerRadius { ne: 22, ..Default::default() });
    let top = panel.top() + 30.0;
    let gap = (VITALS_W - 3.0 * VITAL_BAR_W) / 4.0;
    for (k, (label, v, max, color)) in [
        ("Health", s.health, s.max_health, Color32::from_rgb(200, 44, 38)),
        ("Magic", s.mana, s.max_mana, Color32::from_rgb(60, 105, 225)),
        ("Stamina", s.stamina, s.max_stamina, Color32::from_rgb(60, 170, 70)),
    ]
    .into_iter()
    .enumerate()
    {
        let x = panel.left() + gap + k as f32 * (VITAL_BAR_W + gap);
        let bar = Rect::from_min_size(Pos2::new(x, top), Vec2::new(VITAL_BAR_W, VITAL_BAR_H));
        let f = (v / max.max(1.0)).clamp(0.0, 1.0);
        p.rect_filled(bar.expand(2.0), CornerRadius::same(4), Color32::from_black_alpha(200));
        let fill = Rect::from_min_max(Pos2::new(bar.left(), bar.bottom() - bar.height() * f), bar.max);
        p.rect_filled(fill, CornerRadius::same(3), color);
        p.text(Pos2::new(bar.center().x, top - 6.0), Align2::CENTER_BOTTOM, format!("{:.0}", v.max(0.0)), FontId::proportional(14.0), Color32::from_rgb(245, 240, 230));
        p.text(Pos2::new(bar.center().x, bar.bottom() + 6.0), Align2::CENTER_TOP, label, FontId::proportional(11.0), Color32::from_gray(190));
    }
    let y = top + VITAL_BAR_H + 28.0;
    p.text(
        Pos2::new(panel.left() + gap, y),
        Align2::LEFT_TOP,
        format!("Level {}    Armor {:.0}", s.level, s.armor),
        FontId::proportional(13.0),
        Color32::from_rgb(230, 215, 170),
    );
    let xp = Rect::from_min_size(Pos2::new(panel.left() + gap, y + 22.0), Vec2::new(VITALS_W - 2.0 * gap, 5.0));
    p.rect_filled(xp, CornerRadius::same(2), Color32::from_black_alpha(200));
    let f = s.xp as f32 / s.xp_next.max(1) as f32;
    p.rect_filled(Rect::from_min_size(xp.min, Vec2::new(xp.width() * f.clamp(0.0, 1.0), xp.height())), CornerRadius::same(2), Color32::from_rgb(210, 180, 90));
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

const ROLODEX_W: f32 = 300.0;
const ROLODEX_H: f32 = 170.0;
const ROLODEX_ROW: f32 = 44.0;

/// The weapon sets as a rolodex in the bottom right corner: the equipped set in the middle with an arrow,
/// the previous one above and the next one below in grey. `roll` (-1 to 1) slides the cards while switching.
pub fn rolodex(ctx: &egui::Context, s: &PlayerStatus, roll: f32) {
    let p = painter(ctx, "rolodex");
    let r = ctx.content_rect();
    let panel = Rect::from_min_max(Pos2::new(r.right() - ROLODEX_W, r.bottom() - ROLODEX_H), r.max);
    corner_panel(&p, panel, CornerRadius { nw: 22, ..Default::default() });
    let clip = p.with_clip_rect(panel.shrink(4.0));
    let mid = panel.center().y;
    let x = panel.left() + 44.0;
    let n = SLOTS as i32;
    for k in -2..=2 {
        let set = (s.active as i32 + k).rem_euclid(n) as usize;
        let pos = k as f32 + roll;
        let fade = (1.0 - pos.abs() * 0.55).clamp(0.0, 1.0);
        if fade <= 0.0 {
            continue;
        }
        let y = mid + pos * ROLODEX_ROW;
        let active = k == 0;
        let grey = |c: Color32| if active { c } else { Color32::from_gray(150) };
        let alpha = |c: Color32| c.gamma_multiply(fade);
        let size = if active { 17.0 } else { 14.0 };
        let slot = s.loadouts[set];
        let (main, off) = match (slot[RIGHT].and_then(items::get), slot[LEFT].and_then(items::get)) {
            (Some(r), l) => (Some(r), l),
            (None, l) => (l, None),
        };
        clip.text(Pos2::new(x - 4.0, y), Align2::RIGHT_CENTER, format!("{}", set + 1), FontId::proportional(size - 2.0), alpha(Color32::from_rgb(230, 200, 120)));
        let name = main.map_or_else(|| "Empty hands".to_string(), |d| d.name.clone());
        let color = main.map_or(Color32::from_gray(150), |d| tier_color(d.tier));
        let line = if off.is_some() { y - 8.0 } else { y };
        clip.text(Pos2::new(x + 8.0, line), Align2::LEFT_CENTER, name, FontId::proportional(size), alpha(grey(color)));
        if let Some(o) = off {
            clip.text(Pos2::new(x + 8.0, y + 10.0), Align2::LEFT_CENTER, format!("+ {}", o.name), FontId::proportional(size - 4.0), alpha(grey(tier_color(o.tier))));
        }
    }
    // The arrow stays put and points at whatever is equipped.
    let tip = Pos2::new(panel.left() + 22.0, mid);
    p.add(egui::Shape::convex_polygon(
        vec![tip + Vec2::new(-9.0, -8.0), tip + Vec2::new(3.0, 0.0), tip + Vec2::new(-9.0, 8.0)],
        Color32::from_rgb(240, 205, 110),
        Stroke::NONE,
    ));
}

/// A counter-strike style radar in the top left: the map turns with you, you are the arrow in the middle.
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

pub const RADAR_SIZE: f32 = 176.0;
/// Meters from the center to the edge.
const RADAR_RANGE: f64 = 220.0;

pub fn radar(ctx: &egui::Context, r: &Radar) {
    let p = painter(ctx, "radar");
    let screen = ctx.content_rect();
    let rect = Rect::from_min_size(screen.min + Vec2::splat(14.0), Vec2::splat(RADAR_SIZE));
    let half = RADAR_SIZE / 2.0;
    let c = rect.center();
    let (fx, fz) = r.forward;
    let len = (fx * fx + fz * fz).sqrt().max(1e-6);
    let (fx, fz) = (fx / len, fz / len);
    // Screen right is the player's right, screen up is where they look.
    let (rx, rz) = (-fz, fx);
    let to_world = |sx: f64, sy: f64| (r.pos.x + (rx * sx - fx * sy) * RADAR_RANGE, r.pos.z + (rz * sx - fz * sy) * RADAR_RANGE);
    let to_screen = |x: f64, z: f64| -> Option<Pos2> {
        let (dx, dz) = (x - r.pos.x, z - r.pos.z);
        let (lx, ly) = ((dx * rx + dz * rz) / RADAR_RANGE, -(dx * fx + dz * fz) / RADAR_RANGE);
        (lx.abs() <= 1.0 && ly.abs() <= 1.0).then(|| c + Vec2::new(lx as f32, ly as f32) * half)
    };

    p.rect_filled(rect.expand(4.0), CornerRadius::same(6), Color32::from_black_alpha(170));
    let mut mesh = egui::Mesh::with_texture(r.texture);
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let (wx, wz) = to_world(sx, sy);
        let uv = Pos2::new((wx / r.world_size) as f32, (wz / r.world_size) as f32);
        mesh.vertices.push(egui::epaint::Vertex { pos: c + Vec2::new(sx as f32, sy as f32) * half, uv, color: Color32::WHITE });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(mesh);

    let clip = p.with_clip_rect(rect);
    for (pos, name) in r.places {
        if let Some(at) = to_screen(pos.x, pos.y) {
            clip.rect_filled(Rect::from_center_size(at, Vec2::splat(5.0)), CornerRadius::same(1), Color32::WHITE);
            clip.text(at + Vec2::new(0.0, -5.0), Align2::CENTER_BOTTOM, *name, FontId::proportional(11.0), Color32::from_rgb(245, 240, 225));
        }
    }
    for (pos, color) in r.dots {
        if let Some(at) = to_screen(pos.x, pos.z) {
            clip.circle_filled(at, 3.0, *color);
        }
    }
    // North marker on the rim.
    let (nx, ny) = (-rz, fz);
    let k = 1.0 / nx.abs().max(ny.abs()).max(1e-6);
    let n = c + Vec2::new((nx * k) as f32, (ny * k) as f32) * (half - 8.0);
    p.circle_filled(n, 8.0, Color32::from_black_alpha(200));
    p.text(n, Align2::CENTER_CENTER, "N", FontId::proportional(11.0), Color32::from_rgb(240, 205, 110));
    // You.
    p.add(egui::Shape::convex_polygon(
        vec![c + Vec2::new(0.0, -8.0), c + Vec2::new(5.5, 6.0), c + Vec2::new(0.0, 3.0), c + Vec2::new(-5.5, 6.0)],
        Color32::from_rgb(240, 70, 60),
        Stroke::new(1.0, Color32::BLACK),
    ));
    p.rect_stroke(rect.expand(4.0), CornerRadius::same(6), Stroke::new(1.0, Color32::from_rgba_unmultiplied(230, 200, 120, 80)), StrokeKind::Inside);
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

use engine::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2};
use net::PlayerStatus;
use sim::items::{self, ArmorSlot, Hands, ItemDef, ItemKind, LEFT, RIGHT, Requirement, SLOTS, Skill, Spell, Tier};

use crate::viewmodel::slot_label;

const BAR_W: f32 = 250.0;
const BAR_H: f32 = 18.0;
const MARKER_TIME: f32 = 0.28;

fn painter(ctx: &egui::Context, name: &str) -> egui::Painter {
    ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique(name)))
}

fn bar(p: &egui::Painter, rect: Rect, f: f32, color: Color32, text: &str) {
    p.rect_filled(rect.expand(2.0), CornerRadius::same(3), Color32::from_black_alpha(170));
    let fill = Rect::from_min_size(rect.min, Vec2::new(rect.width() * f.clamp(0.0, 1.0), rect.height()));
    p.rect_filled(fill, CornerRadius::same(2), color);
    if !text.is_empty() {
        p.text(rect.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, text, FontId::proportional(13.0), Color32::from_rgb(245, 240, 230));
    }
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

/// Health, magicka and stamina stacked down the left side, with level and experience under them.
pub fn status_bars(ctx: &egui::Context, s: &PlayerStatus) {
    let p = painter(ctx, "bars");
    let r = ctx.content_rect();
    let x = r.left() + 24.0;
    let mut y = r.top() + 24.0;
    for (label, v, max, color) in [
        ("Health", s.health, s.max_health, Color32::from_rgb(190, 40, 36)),
        ("Magic", s.mana, s.max_mana, Color32::from_rgb(55, 100, 215)),
        ("Stamina", s.stamina, s.max_stamina, Color32::from_rgb(55, 160, 65)),
    ] {
        let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(BAR_W, BAR_H));
        bar(&p, rect, v / max.max(1.0), color, &format!("{label}  {:.0} / {:.0}", v.max(0.0), max));
        y += BAR_H + 8.0;
    }
    let rect = Rect::from_min_size(Pos2::new(x, y + 2.0), Vec2::new(BAR_W, 6.0));
    bar(&p, rect, s.xp as f32 / s.xp_next.max(1) as f32, Color32::from_rgb(210, 180, 90), "");
    p.text(
        Pos2::new(x, y + 14.0),
        Align2::LEFT_TOP,
        format!("Level {}    {} / {} xp    Armor {:.0}", s.level, s.xp, s.xp_next, s.armor),
        FontId::proportional(13.0),
        Color32::from_rgb(230, 215, 170),
    );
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

pub fn hotbar(ctx: &egui::Context, s: &PlayerStatus) {
    let p = painter(ctx, "hotbar");
    let r = ctx.content_rect();
    let (w, h, gap) = (150.0, 50.0, 8.0);
    let total = SLOTS as f32 * w + (SLOTS - 1) as f32 * gap;
    let x0 = r.center().x - total / 2.0;
    let y = r.bottom() - 62.0;
    for (i, slot) in s.loadouts.iter().enumerate() {
        let rect = Rect::from_min_size(Pos2::new(x0 + i as f32 * (w + gap), y), Vec2::new(w, h));
        let active = i == s.active as usize;
        p.rect_filled(rect, CornerRadius::same(4), Color32::from_black_alpha(if active { 200 } else { 120 }));
        if active {
            p.rect_stroke(rect, CornerRadius::same(4), Stroke::new(2.0, Color32::from_rgb(230, 200, 120)), StrokeKind::Inside);
        }
        let text = if active { Color32::WHITE } else { Color32::from_gray(170) };
        p.text(rect.left_top() + Vec2::new(6.0, 3.0), Align2::LEFT_TOP, format!("{}", i + 1), FontId::proportional(12.0), Color32::from_rgb(230, 200, 120));
        let two = slot[RIGHT].and_then(items::get).is_some_and(|d| d.hands == Hands::Two);
        if two {
            p.text(rect.center() + Vec2::new(6.0, 0.0), Align2::CENTER_CENTER, slot_label(slot[RIGHT]), FontId::proportional(13.0), text);
        } else {
            p.text(rect.left_top() + Vec2::new(20.0, 8.0), Align2::LEFT_TOP, format!("L  {}", slot_label(slot[LEFT])), FontId::proportional(12.0), text);
            p.text(rect.left_top() + Vec2::new(20.0, 27.0), Align2::LEFT_TOP, format!("R  {}", slot_label(slot[RIGHT])), FontId::proportional(12.0), text);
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
pub fn inventory(ctx: &egui::Context, s: &PlayerStatus, slot: &mut usize, open: &mut bool) -> Option<InventoryAction> {
    let mut request = None;
    egui::Window::new("Inventory").open(open).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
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
            ui.separator();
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
            ui.separator();
            ui.vertical(|ui| character(ui, s));
        });
        ui.separator();
        ui.label("Using a weapon or spell trains its skill. Higher skill hits harder and unlocks better tiers.");
        ui.label("Left mouse uses the left hand, right mouse the right hand. Two handed: right attacks, left blocks.");
        ui.label("Block just before a hit lands to parry. Press again late in a swing to chain a combo.");
    });
    request
}

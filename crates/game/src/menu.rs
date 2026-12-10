//! Main menu, character creation, load and settings screens, and the loading screen.

use std::path::{Path, PathBuf};

use engine::Engine;
use engine::egui::{self, Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, Vec2};
use uiart::layout::{MENU, MENU_SCREEN};
use worldgen::society::data::{self, RaceDef};

use sim::save::SaveMeta;

use crate::config::Config;
use crate::hud::{self, Art};
use crate::theme::{self, BRONZE, BRONZE_DARK, TEAL, TEAL_DIM, TEXT};

pub enum Screen {
    Main,
    Character(Draft),
    /// The saves on disk, newest first.
    Load(Vec<(PathBuf, SaveMeta)>),
    Settings,
}

/// A character being made: a playable race (index into the race data) and a height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Draft {
    pub race: usize,
    pub height: f32,
}

impl Draft {
    pub fn new(race: usize) -> Self {
        let r = &data::races()[race];
        Draft { race, height: ((r.height.0 + r.height.1) / 2.0 * 100.0).round() / 100.0 }
    }

    pub fn race(&self) -> &'static RaceDef {
        &data::races()[self.race]
    }

    pub fn character(&self) -> net::Character {
        net::Character { race: self.race().id.clone(), height: self.height }
    }

    /// Picks a race by id (for automated runs), keeping the height inside its range.
    pub fn with_race(self, id: &str) -> Self {
        match data::races().iter().position(|r| r.id == id && r.playable) {
            Some(k) => Draft::new(k),
            None => self,
        }
    }
}

impl Default for Draft {
    fn default() -> Self {
        Draft::new(playable().first().copied().unwrap_or(0))
    }
}

/// Races a player may choose.
pub fn playable() -> Vec<usize> {
    data::races().iter().enumerate().filter(|(_, r)| r.playable).map(|(k, _)| k).collect()
}

pub enum Action {
    None,
    Begin(net::Character),
    /// Continue a saved world.
    Load(PathBuf, SaveMeta),
    Quit,
}

pub const SAVES: &str = "saves";

/// "5 minutes ago", "3 days ago".
fn ago(secs: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let d = now.saturating_sub(secs);
    let (n, unit) = match d {
        0..60 => return "just now".into(),
        60..3600 => (d / 60, "minute"),
        3600..86400 => (d / 3600, "hour"),
        _ => (d / 86400, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

fn played(secs: f64) -> String {
    let m = (secs / 60.0) as u64;
    if m >= 60 { format!("{}h {:02}m played", m / 60, m % 60) } else { format!("{m}m played") }
}

fn scale(ctx: &egui::Context) -> f32 {
    (ctx.content_rect().height() / 700.0).clamp(0.7, 1.4)
}

/// Dark gradient with a faint teal grid, behind every menu screen.
fn backdrop(ctx: &egui::Context) {
    let p = ctx.layer_painter(egui::LayerId::background());
    let r = ctx.content_rect();
    let mut mesh = egui::Mesh::default();
    let (top, bottom) = (Color32::from_rgb(8, 12, 14), Color32::from_rgb(28, 20, 12));
    for (pos, c) in [(r.left_top(), top), (r.right_top(), top), (r.right_bottom(), bottom), (r.left_bottom(), bottom)] {
        mesh.colored_vertex(pos, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(mesh);
    let grid = Color32::from_rgba_unmultiplied(120, 240, 230, 9);
    let step = 48.0;
    let mut x = r.left();
    while x < r.right() {
        p.line_segment([Pos2::new(x, r.top()), Pos2::new(x, r.bottom())], Stroke::new(1.0, grid));
        x += step;
    }
    let mut y = r.top();
    while y < r.bottom() {
        p.line_segment([Pos2::new(r.left(), y), Pos2::new(r.right(), y)], Stroke::new(1.0, grid));
        y += step;
    }
}

/// The compass from the HUD, big, with a radar sweep and a ring that swings like a settling needle.
fn compass(ctx: &egui::Context, art: &Art, center: Pos2, size: f32, time: f32) {
    use uiart::layout::{COMPASS, RADAR_R};
    let p = ctx.layer_painter(egui::LayerId::background());
    let k = size / COMPASS;
    let radius = RADAR_R * k;
    p.circle_filled(center, radius, Color32::from_rgb(6, 16, 18));
    // Sweep: a bright line with a fading trail.
    let sweep = time * 1.1;
    let mut fan = egui::Mesh::default();
    fan.colored_vertex(center, Color32::from_rgba_unmultiplied(40, 240, 230, 60));
    let trail = 1.4;
    let n = 24;
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let a = sweep - trail * (1.0 - t);
        fan.colored_vertex(center + Vec2::angled(a) * radius, Color32::from_rgba_unmultiplied(40, 240, 230, (t * t * 70.0) as u8));
        if i > 0 {
            fan.add_triangle(0, i as u32, i as u32 + 1);
        }
    }
    p.add(fan);
    p.line_segment([center, center + Vec2::angled(sweep) * radius], Stroke::new(1.5, TEAL));
    // Blips that light up as the sweep passes them.
    for j in 0..9u32 {
        let h = |s: u32| ((j.wrapping_mul(2654435761) ^ s.wrapping_mul(40503)) % 1000) as f32 / 1000.0;
        let a = h(1) * std::f32::consts::TAU;
        let d = (0.25 + 0.65 * h(2)) * radius;
        let since = (sweep - a).rem_euclid(std::f32::consts::TAU);
        let glow = (-since * 1.5).exp();
        let at = center + Vec2::angled(a) * d;
        p.circle_filled(at, 2.5 * k.max(0.6), Color32::from_rgba_unmultiplied(255, 70, 120, (40.0 + 215.0 * glow) as u8));
    }
    let rect = Rect::from_center_size(center, Vec2::splat(size));
    p.image(art.compass.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    let north = -std::f32::consts::FRAC_PI_2 + (time * 0.7).sin() * 0.35 * (-time * 0.05).exp().max(0.3);
    hud::compass_ring(&p, center, k, north);
    p.image(art.glass.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
}

fn title(ctx: &egui::Context, at: Pos2, k: f32) {
    let p = ctx.layer_painter(egui::LayerId::background());
    let glow = Color32::from_rgba_unmultiplied(255, 170, 80, 30);
    for d in [Vec2::new(2.0, 2.0), Vec2::new(-2.0, 2.0)] {
        p.text(at + d, Align2::LEFT_TOP, "LUNGJA", theme::title_font(76.0 * k), glow);
    }
    p.text(at, Align2::LEFT_TOP, "LUNGJA", theme::title_font(76.0 * k), BRONZE);
    p.text(at + Vec2::new(4.0, 92.0) * k, Align2::LEFT_TOP, "A WORLD SHAPED BY THE SERAPHINE", theme::heading_font(17.0 * k), TEAL_DIM);
}

/// The bronze panel, and an area on its screen to put the screen's contents in.
fn panel<R>(ctx: &egui::Context, art: &Art, origin: Pos2, k: f32, id: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let p = ctx.layer_painter(egui::LayerId::background());
    p.image(art.menu.id(), Rect::from_min_size(origin, Vec2::new(MENU.0, MENU.1) * k), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    let screen = Rect::from_min_max(origin + Vec2::new(MENU_SCREEN.0, MENU_SCREEN.1) * k, origin + Vec2::new(MENU_SCREEN.2, MENU_SCREEN.3) * k).shrink(14.0 * k);
    egui::Area::new(egui::Id::unique(id))
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.set_width(screen.width());
            ui.set_max_height(screen.height());
            add(ui)
        })
        .inner
}

/// Keyboard choice among a screen's big entries: arrows or W and S move, Enter or Space picks.
struct Nav {
    id: egui::Id,
    at: usize,
    pick: bool,
    open: Vec<bool>,
}

impl Nav {
    fn new(ctx: &egui::Context, name: &str) -> Self {
        let id = egui::Id::unique(("nav", name));
        let at = ctx.data(|d| d.get_temp(id)).unwrap_or(0);
        let pick = ctx.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space));
        Nav { id, at, pick, open: Vec::new() }
    }

    fn reset(ctx: &egui::Context, name: &str) {
        ctx.data_mut(|d| d.remove::<usize>(egui::Id::unique(("nav", name))));
    }

    /// A big menu entry: grows a teal arrow and glow when hovered or chosen with the keys.
    fn entry(&mut self, ui: &mut egui::Ui, text: &str, enabled: bool, k: f32) -> bool {
        let n = self.open.len();
        self.open.push(enabled);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 46.0 * k), if enabled { Sense::click() } else { Sense::hover() });
        if enabled && resp.hovered() && ui.input(|i| i.pointer.is_moving()) {
            self.at = n;
        }
        let hot = enabled && self.at == n;
        draw_entry(ui, rect, text, enabled, hot, k);
        resp.clicked() || (hot && self.pick)
    }

    /// Moves the choice for the next frame, stepping over entries that cannot be picked.
    fn finish(self, ctx: &egui::Context) {
        let n = self.open.len();
        if n == 0 {
            return;
        }
        let (down, up) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::S),
                i.key_pressed(egui::Key::ArrowUp) || i.key_pressed(egui::Key::W),
            )
        });
        let dir = if up && !down { n - 1 } else { 1 };
        let mut at = self.at.min(n - 1);
        if up != down {
            at = (at + dir) % n;
        }
        for _ in 0..n {
            if self.open[at] {
                break;
            }
            at = (at + dir) % n;
        }
        ctx.data_mut(|d| d.insert_temp(self.id, at));
    }
}

fn draw_entry(ui: &egui::Ui, rect: Rect, text: &str, enabled: bool, hot: bool, k: f32) {
    let p = ui.painter();
    if hot {
        p.rect_filled(rect.shrink2(Vec2::new(0.0, 5.0 * k)), CornerRadius::same(3), Color32::from_rgba_unmultiplied(40, 240, 230, 16));
        let tip = Pos2::new(rect.left() + 16.0 * k, rect.center().y);
        p.add(egui::Shape::convex_polygon(vec![tip + Vec2::new(-10.0, -8.0) * k, tip, tip + Vec2::new(-10.0, 8.0) * k], TEAL, Stroke::NONE));
    }
    let color = if !enabled {
        Color32::from_gray(95)
    } else if hot {
        TEAL
    } else {
        TEXT
    };
    p.text(Pos2::new(rect.left() + 28.0 * k, rect.center().y), Align2::LEFT_CENTER, text, theme::heading_font(25.0 * k), color);
}

fn small_button(ui: &mut egui::Ui, text: &str, k: f32) -> bool {
    ui.add(egui::Button::new(egui::RichText::new(text).font(theme::heading_font(19.0 * k))).min_size(Vec2::new(96.0 * k, 32.0 * k))).clicked()
}

pub fn ui(ctx: &egui::Context, screen: &mut Screen, art: &Art, cfg: &mut Config, eng: &mut Engine, time: f32) -> Action {
    backdrop(ctx);
    let r = ctx.content_rect();
    let k = scale(ctx);
    let left = r.left() + r.width() * 0.07;
    title(ctx, Pos2::new(left, r.top() + r.height() * 0.07), k);
    let origin = Pos2::new(left, r.top() + r.height() * 0.07 + 135.0 * k);
    if !matches!(screen, Screen::Character(_)) {
        let size = (r.height() * 0.82).min(r.width() * 0.48);
        compass(ctx, art, Pos2::new(r.right() - r.width() * 0.08 - size / 2.0, r.center().y), size, time);
    }
    let mut action = Action::None;
    let mut next: Option<Screen> = None;
    let back = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    match screen {
        Screen::Main => {
            let mut nav = Nav::new(ctx, "main");
            panel(ctx, art, origin, k, "menu-main", |ui| {
                ui.add_space(10.0 * k);
                let saves = sim::save::list(Path::new(SAVES));
                if let Some((path, meta)) = saves.first()
                    && nav.entry(ui, "Continue", true, k)
                {
                    action = Action::Load(path.clone(), meta.clone());
                }
                if nav.entry(ui, "New game", true, k) {
                    next = Some(Screen::Character(Draft::default()));
                }
                if nav.entry(ui, "Load", !saves.is_empty(), k) {
                    next = Some(Screen::Load(saves));
                }
                if nav.entry(ui, "Settings", true, k) {
                    next = Some(Screen::Settings);
                }
                ui.add_space(20.0 * k);
                if nav.entry(ui, "Quit", true, k) {
                    action = Action::Quit;
                }
            });
            nav.finish(ctx);
        }
        Screen::Load(saves) => panel(ctx, art, origin, k, "menu-load", |ui| {
            ui.label(egui::RichText::new("LOAD").font(theme::heading_font(24.0 * k)).color(BRONZE));
            ui.add_space(8.0 * k);
            if saves.is_empty() {
                ui.label("No saved worlds yet.");
            }
            let mut gone = None;
            egui::ScrollArea::vertical().max_height(330.0 * k).show(ui, |ui| {
                for (i, (path, m)) in saves.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(&m.world).font(theme::heading_font(18.0 * k)).color(TEXT));
                            ui.label(egui::RichText::new(format!("{}, level {} {}", m.player, m.level, m.race)).color(TEAL));
                            ui.label(egui::RichText::new(format!("{}, {}", ago(m.saved_at), played(m.play_secs))).small().color(TEAL_DIM));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Delete").on_hover_text("Delete this save for good").clicked() {
                                gone = Some(i);
                            }
                            if small_button(ui, "Load", k) {
                                action = Action::Load(path.clone(), m.clone());
                            }
                        });
                    });
                    ui.separator();
                }
            });
            if let Some(i) = gone {
                sim::save::delete(&saves[i].0);
                saves.remove(i);
            }
            ui.add_space(10.0 * k);
            if small_button(ui, "Back", k) || back {
                next = Some(Screen::Main);
            }
        }),
        Screen::Settings => panel(ctx, art, origin, k, "menu-settings", |ui| {
            if settings(ui, cfg, eng, k, true) {
                next = Some(Screen::Main);
            }
        }),
        Screen::Character(draft) => {
            let mut begin = false;
            panel(ctx, art, origin, k, "menu-character", |ui| {
                ui.label(egui::RichText::new("YOUR PEOPLE").font(theme::heading_font(22.0 * k)).color(BRONZE));
                for race in playable() {
                    let def = &data::races()[race];
                    let chosen = draft.race == race;
                    let text = egui::RichText::new(&def.plural).font(theme::heading_font(18.0 * k)).color(if chosen { TEAL } else { TEXT });
                    let resp = ui.add(egui::Button::selectable(chosen, text).min_size(Vec2::new(ui.available_width(), 23.0 * k)));
                    if resp.clicked() && !chosen {
                        *draft = Draft::new(race);
                    }
                    resp.on_hover_text(format!("{:.2} to {:.2} m tall, live about {} years", def.height.0, def.height.1, def.lifespan));
                }
                ui.add_space(8.0 * k);
                let def = draft.race();
                ui.label(egui::RichText::new("HEIGHT").font(theme::heading_font(18.0 * k)).color(BRONZE));
                ui.spacing_mut().slider_width = ui.available_width() - 70.0 * k;
                ui.add(egui::Slider::new(&mut draft.height, def.height.0..=def.height.1).suffix(" m").fixed_decimals(2).step_by(0.01));
                ui.add_space(10.0 * k);
                ui.horizontal(|ui| {
                    if small_button(ui, "Back", k) || back {
                        next = Some(Screen::Main);
                    }
                    ui.add_space(ui.available_width() - 100.0 * k);
                    if small_button(ui, "Begin", k) {
                        begin = true;
                    }
                });
            });
            preview(ctx, *draft, Rect::from_min_max(Pos2::new(origin.x + (MENU.0 + 40.0) * k, r.top() + r.height() * 0.12), Pos2::new(r.right() - r.width() * 0.06, r.bottom() - r.height() * 0.08)), k);
            if begin {
                action = Action::Begin(draft.character());
            }
        }
    }
    if let Some(s) = next {
        *screen = s;
    }
    action
}

/// The chosen body to scale, beside a door and an average human for comparison.
fn preview(ctx: &egui::Context, draft: Draft, area: Rect, k: f32) {
    let p = ctx.layer_painter(egui::LayerId::background());
    let ground = area.bottom() - 30.0 * k;
    let per_m = (area.height() - 60.0 * k) / 2.4;
    let base_x = area.left() + area.width() * 0.2;
    // Ground and a scale every half meter.
    p.line_segment([Pos2::new(area.left(), ground), Pos2::new(area.right(), ground)], Stroke::new(1.5, BRONZE_DARK));
    for i in 1..=4 {
        let y = ground - i as f32 * 0.5 * per_m;
        p.line_segment([Pos2::new(area.left(), y), Pos2::new(area.left() + 10.0 * k, y)], Stroke::new(1.0, TEAL_DIM));
        p.text(Pos2::new(area.left() + 14.0 * k, y), Align2::LEFT_CENTER, format!("{:.1} m", i as f32 * 0.5), egui::FontId::monospace(12.0 * k), TEAL_DIM);
    }
    // A town door for scale.
    let door_h = worldgen::blueprint::DOOR_HEIGHT * per_m;
    let door_w = worldgen::blueprint::DOOR_WIDTH * per_m;
    let door_x = base_x + 300.0 * k;
    let door = Rect::from_min_max(Pos2::new(door_x, ground - door_h), Pos2::new(door_x + door_w, ground));
    p.rect_stroke(door, CornerRadius::ZERO, Stroke::new(2.0, BRONZE_DARK), egui::StrokeKind::Inside);
    p.text(door.center_bottom() + Vec2::new(0.0, 6.0 * k), Align2::CENTER_TOP, "door", egui::FontId::proportional(13.0 * k), BRONZE_DARK);
    // An average human, as a faint outline.
    figure(&p, Pos2::new(base_x + 70.0 * k, ground), 1.75 * per_m, "human", None);
    p.text(Pos2::new(base_x + 70.0 * k, ground + 6.0 * k), Align2::CENTER_TOP, "1.75 m human", egui::FontId::proportional(13.0 * k), Color32::from_gray(110));
    // You.
    let me = Pos2::new(base_x + 190.0 * k, ground);
    let race = draft.race();
    figure(&p, me, draft.height * per_m, &race.id, Some(TEAL));
    let eye = ground - draft.height * sim::physics::EYE_RATIO as f32 * per_m;
    let dash = 6.0 * k;
    let mut x = area.left();
    while x < area.right() {
        p.line_segment([Pos2::new(x, eye), Pos2::new((x + dash).min(area.right()), eye)], Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 70, 120, 150)));
        x += dash * 2.0;
    }
    p.text(Pos2::new(area.right(), eye - 4.0 * k), Align2::RIGHT_BOTTOM, format!("eye {:.2} m", draft.height * sim::physics::EYE_RATIO as f32), egui::FontId::monospace(14.0 * k), Color32::from_rgb(255, 110, 150));
    p.text(me + Vec2::new(0.0, 6.0 * k), Align2::CENTER_TOP, format!("{} {:.2} m", race.name, draft.height), theme::heading_font(18.0 * k), TEAL);
}

/// A simple silhouette with race proportions: dwarves and orcs broad, elves slim, goblins big headed.
fn figure(p: &egui::Painter, feet: Pos2, height: f32, race: &str, fill: Option<Color32>) {
    let (width, head) = match race {
        "dwarf" => (1.45, 1.05),
        "orc" => (1.3, 0.95),
        "elf" => (0.85, 0.95),
        "goblin" => (1.0, 1.45),
        _ => (1.0, 1.0),
    };
    let h = height;
    let head_r = h * 0.07 * head;
    let shoulder = h * 0.13 * width;
    let hip = h * 0.09 * width;
    let neck = feet.y - h + head_r * 2.0;
    let waist = feet.y - h * 0.48;
    let body = vec![
        Pos2::new(feet.x - shoulder, neck + h * 0.03),
        Pos2::new(feet.x + shoulder, neck + h * 0.03),
        Pos2::new(feet.x + hip, waist),
        Pos2::new(feet.x - hip, waist),
    ];
    let legs = [(-1.0, Pos2::new(feet.x - hip * 0.55, feet.y)), (1.0, Pos2::new(feet.x + hip * 0.55, feet.y))];
    let (color, stroke) = match fill {
        Some(c) => (c.gamma_multiply(0.55), Stroke::new(1.5, c)),
        None => (Color32::TRANSPARENT, Stroke::new(1.0, Color32::from_gray(90))),
    };
    let glow = fill.map(|c| c.gamma_multiply(0.08));
    if let Some(g) = glow {
        p.circle_filled(Pos2::new(feet.x, feet.y - h / 2.0), h * 0.4, g);
    }
    p.add(egui::Shape::convex_polygon(body, color, stroke));
    for (side, foot) in legs {
        let top = Pos2::new(feet.x + side * hip * 0.5, waist);
        p.line_segment([top, foot], Stroke::new(hip * 0.75, color));
        p.line_segment([top, foot], Stroke::new(1.0, stroke.color));
        let hand = Pos2::new(feet.x + side * (shoulder + h * 0.02), feet.y - h * 0.47);
        let arm_top = Pos2::new(feet.x + side * shoulder, neck + h * 0.05);
        p.line_segment([arm_top, hand], Stroke::new(h * 0.045 * width, color));
        p.line_segment([arm_top, hand], Stroke::new(1.0, stroke.color));
    }
    let head_c = Pos2::new(feet.x, feet.y - h + head_r);
    if matches!(race, "elf" | "goblin") {
        for side in [-1.0, 1.0] {
            let ear = vec![
                Pos2::new(head_c.x + side * head_r * 0.8, head_c.y - head_r * 0.1),
                Pos2::new(head_c.x + side * head_r * 1.9, head_c.y - head_r * 0.9),
                Pos2::new(head_c.x + side * head_r * 0.85, head_c.y + head_r * 0.35),
            ];
            p.add(egui::Shape::convex_polygon(ear, color, stroke));
        }
    }
    p.circle(head_c, head_r, color, stroke);
}

/// While the world is being made.
pub fn loading(ctx: &egui::Context, art: &Art, time: f32, stage: &str, progress: f32, seed: u64) {
    backdrop(ctx);
    let r = ctx.content_rect();
    let k = scale(ctx);
    let size = r.height() * 0.55;
    compass(ctx, art, Pos2::new(r.center().x, r.center().y - 40.0 * k), size, time);
    let p = ctx.layer_painter(egui::LayerId::background());
    let y = r.center().y + size / 2.0 - 10.0 * k;
    p.text(Pos2::new(r.center().x, y), Align2::CENTER_TOP, format!("SHAPING WORLD {seed}"), theme::title_font(26.0 * k), BRONZE);
    p.text(Pos2::new(r.center().x, y + 40.0 * k), Align2::CENTER_TOP, stage, theme::heading_font(18.0 * k), TEAL_DIM);
    let bar = Rect::from_center_size(Pos2::new(r.center().x, y + 76.0 * k), Vec2::new(360.0 * k, 8.0 * k));
    p.rect_filled(bar.expand(2.0), CornerRadius::same(3), Color32::from_rgb(6, 10, 12));
    p.rect_stroke(bar.expand(2.0), CornerRadius::same(3), Stroke::new(1.0, BRONZE_DARK), egui::StrokeKind::Outside);
    p.rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar.width() * progress.clamp(0.0, 1.0), bar.height())), CornerRadius::same(2), TEAL);
}

/// The settings grid and its Back button: true when Back is pressed, after saving. World seed and size only
/// matter before a world is made.
fn settings(ui: &mut egui::Ui, cfg: &mut Config, eng: &mut Engine, k: f32, world: bool) -> bool {
    ui.label(egui::RichText::new("SETTINGS").font(theme::heading_font(24.0 * k)).color(BRONZE));
    ui.add_space(4.0 * k);
    egui::Grid::new("settings").num_columns(2).spacing(Vec2::new(10.0, 8.0) * k).show(ui, |ui| {
        if world {
            ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut cfg.player_name).desired_width(140.0 * k));
            ui.end_row();
        }
        ui.label("Field of view");
        if ui.add(egui::Slider::new(&mut eng.settings.fov_degrees, 60.0..=110.0).suffix("°")).changed() {
            eng.camera.fov_y = eng.settings.fov_degrees.to_radians();
        }
        ui.end_row();
        ui.label("Mouse");
        ui.add(egui::Slider::new(&mut eng.settings.mouse_sensitivity, 0.02..=0.5));
        ui.end_row();
        ui.label("View distance");
        ui.add(egui::Slider::new(&mut eng.settings.view_distance, 1000.0..=8000.0).suffix(" m"));
        ui.end_row();
        ui.label("Vsync");
        if ui.checkbox(&mut eng.settings.vsync, "").changed() {
            eng.renderer.set_vsync(eng.settings.vsync);
        }
        ui.end_row();
        ui.label("Surfaces");
        let names = ["Painted", "Photo textures", "Pixel art"];
        let before = eng.settings.textures.min(2);
        egui::ComboBox::from_id_salt("surfaces").selected_text(names[before as usize]).show_ui(ui, |ui| {
            for (k, name) in names.iter().enumerate() {
                ui.selectable_value(&mut eng.settings.textures, k as u32, *name);
            }
        });
        if eng.settings.textures != before {
            eng.renderer.texture_style = eng.settings.textures;
        }
        ui.end_row();
        ui.label("Fullscreen");
        let mut full = eng.settings.fullscreen;
        if ui.checkbox(&mut full, "").changed() {
            eng.toggle_fullscreen();
        }
        ui.end_row();
        if world {
            ui.label("World seed");
            ui.add(egui::DragValue::new(&mut cfg.seed));
            ui.end_row();
            ui.label("World size");
            egui::ComboBox::from_id_salt("world-size").selected_text(format!("{:.0} km", cfg.world_size / 1000.0)).show_ui(ui, |ui| {
                for (size, name) in [(4096.0, "Small, 4 km"), (8192.0, "Medium, 8 km"), (16384.0, "Large, 16 km")] {
                    ui.selectable_value(&mut cfg.world_size, size, name);
                }
            });
            ui.end_row();
        }
    });
    ui.add_space(10.0 * k);
    let back = small_button(ui, "Back", k) || ui.input(|i| i.key_pressed(egui::Key::Escape));
    if back {
        cfg.graphics = eng.settings.clone();
        cfg.save(Path::new("settings.ron"));
    }
    back
}

/// The menu over a world in play, opened with Escape.
pub enum Pause {
    Main,
    Settings,
}

pub enum PauseAction {
    None,
    Resume,
    Save,
    MainMenu,
    Quit,
}

impl Pause {
    /// Opens the menu with Resume chosen.
    pub fn open(ctx: &egui::Context) -> Self {
        Nav::reset(ctx, "pause");
        Pause::Main
    }
}

/// The pause menu: the bronze panel in the middle of a dimmed screen.
pub fn pause(ctx: &egui::Context, screen: &mut Pause, art: &Art, cfg: &mut Config, eng: &mut Engine) -> PauseAction {
    let r = ctx.content_rect();
    let k = scale(ctx);
    ctx.layer_painter(egui::LayerId::background()).rect_filled(r, CornerRadius::ZERO, Color32::from_black_alpha(150));
    let origin = r.center() - Vec2::new(MENU.0, MENU.1) * k / 2.0;
    let mut action = PauseAction::None;
    match screen {
        Pause::Main => {
            let mut nav = Nav::new(ctx, "pause");
            panel(ctx, art, origin, k, "pause-main", |ui| {
                ui.add_space(10.0 * k);
                if nav.entry(ui, "Resume", true, k) {
                    action = PauseAction::Resume;
                }
                if nav.entry(ui, "Save", true, k) {
                    action = PauseAction::Save;
                }
                if nav.entry(ui, "Settings", true, k) {
                    *screen = Pause::Settings;
                }
                if nav.entry(ui, "Main menu", true, k) {
                    action = PauseAction::MainMenu;
                }
                ui.add_space(20.0 * k);
                if nav.entry(ui, "Quit", true, k) {
                    action = PauseAction::Quit;
                }
            });
            nav.finish(ctx);
        }
        Pause::Settings => {
            if panel(ctx, art, origin, k, "pause-settings", |ui| settings(ui, cfg, eng, k, false)) {
                *screen = Pause::Main;
            }
        }
    }
    action
}

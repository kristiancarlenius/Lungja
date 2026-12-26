//! The equipment screen and the loot window.
//!
//! Equipment: a paper doll with the armor worn on the body, beside a scrolling list of everything carried (with
//! tabs for weapons, armor and magic), and the six weapon sets under it. Click an item to use it: a weapon or spell
//! goes into the right hand of the set in use (an off hand item into the left), armor goes on; right click puts a
//! weapon in the left hand; clicking what is already in that hand, or worn, puts it away. Click a worn piece on the
//! doll to take it off. The host checks every change (see `sim::pack`).
//!
//! Loot: what is in a chest, barrel or corpse beside the pack; click to take or to leave something there.

use engine::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use net::{ContainerView, Place, PlayerStatus, SETS};
use sim::items::{self, ArmorSlot, Hands, ItemDef, ItemKind, LEFT, RIGHT};

use crate::hud::{InventoryAction, describe, missing, tier_color};
use crate::icons;
use crate::theme::{self, INK, INK_FADED, OXBLOOD, VERDIGRIS};

const TILE: f32 = 50.0;
const DOLL: Vec2 = Vec2::new(236.0, 398.0);
const ROW: f32 = 44.0;
const LIST_WIDTH: f32 = 420.0;
const BRONZE: Color32 = Color32::from_rgb(176, 122, 58);
/// Tiles are dark leather lined pockets, so the icons stand out.
const TILE_BG: Color32 = Color32::from_rgb(52, 34, 22);

fn worn_index(slot: ArmorSlot) -> u8 {
    ArmorSlot::ALL.iter().position(|s| *s == slot).unwrap_or(0) as u8
}

/// The list's tabs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    All,
    Weapons,
    Armor,
    Magic,
}

impl Tab {
    const ALL: [Tab; 4] = [Tab::All, Tab::Weapons, Tab::Armor, Tab::Magic];

    fn name(self) -> &'static str {
        match self {
            Tab::All => "All",
            Tab::Weapons => "Weapons",
            Tab::Armor => "Armor",
            Tab::Magic => "Magic",
        }
    }

    fn shows(self, d: &ItemDef) -> bool {
        let tab = match d.kind {
            ItemKind::Armor { .. } => Tab::Armor,
            ItemKind::Spell { .. } => Tab::Magic,
            _ => Tab::Weapons,
        };
        self == Tab::All || self == tab
    }

    /// For sorting: weapons, then shields, magic, armor.
    fn order(d: &ItemDef) -> u8 {
        match d.kind {
            ItemKind::Melee { .. } | ItemKind::Bow { .. } | ItemKind::Shooter { .. } => 0,
            ItemKind::Shield { .. } => 1,
            ItemKind::Spell { .. } => 2,
            ItemKind::Armor { .. } => 3,
        }
    }
}

fn tooltip(ui: &mut Ui, d: &ItemDef, id: u16, s: &PlayerStatus) {
    ui.label(egui::RichText::new(&d.name).font(theme::heading_font(19.0)).color(theme::tier_ink(d.tier)));
    let kind = match (d.armor(), d.skill) {
        (Some((slot, _)), _) => slot.name().to_string(),
        (_, Some(skill)) => format!("{}, {}", skill.name(), if d.hands == Hands::Two { "two handed" } else if d.hands == Hands::Off { "off hand" } else { "one handed" }),
        _ => String::new(),
    };
    ui.label(egui::RichText::new(format!("{} {kind}", d.tier.name())).color(INK_FADED));
    ui.label(egui::RichText::new(describe(d)).font(FontId::monospace(15.0)).color(INK));
    if let Some(why) = missing(d, s) {
        ui.label(egui::RichText::new(why).color(OXBLOOD));
    }
    let sets: Vec<String> = s.loadouts.iter().enumerate().filter(|(_, l)| l.contains(&Some(id))).map(|(k, _)| (k + 1).to_string()).collect();
    if !sets.is_empty() {
        ui.label(egui::RichText::new(format!("In weapon set {}", sets.join(", "))).color(VERDIGRIS));
    }
}

/// A square tile with an item's icon (or empty), for the doll and the weapon sets.
fn tile(ui: &Ui, rect: Rect, item: Option<&ItemDef>, hovered: bool, upright: bool, ghost: Option<ArmorSlot>) {
    let p = ui.painter_at(rect.expand(2.0));
    p.rect_filled(rect, CornerRadius::same(5), TILE_BG.gamma_multiply(0.92));
    if let Some(d) = item {
        icons::draw_in(&p, rect.shrink(rect.width() * 0.1), d, 1.0, upright);
        p.rect_filled(Rect::from_min_size(rect.left_bottom() - Vec2::new(0.0, 3.0), Vec2::new(rect.width(), 3.0)), CornerRadius::ZERO, tier_color(d.tier));
    } else if let Some(slot) = ghost {
        icons::slot_ghost(&p, rect.shrink(rect.width() * 0.18), slot);
    }
    p.rect_stroke(rect, CornerRadius::same(5), Stroke::new(if hovered { 1.8 } else { 1.0 }, if hovered { BRONZE } else { BRONZE.gamma_multiply(0.7) }), StrokeKind::Inside);
}

/// The paper doll: a figure with a slot on the head, torso, hands, legs and feet. Click a worn piece to take it off.
fn doll(ui: &mut Ui, s: &PlayerStatus, out: &mut Option<InventoryAction>) {
    let (rect, _) = ui.allocate_exact_size(DOLL, Sense::hover());
    let p = ui.painter_at(rect);
    // An anatomical plate: an ink drawing on the page inside a ruled border.
    p.rect_filled(rect, CornerRadius::same(4), Color32::from_rgba_unmultiplied(120, 80, 30, 26));
    p.rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.2, INK_FADED), StrokeKind::Inside);
    p.rect_stroke(rect.shrink(4.0), CornerRadius::same(3), Stroke::new(0.6, INK_FADED), StrokeKind::Inside);
    let cx = rect.center().x;
    let at = |x: f32, y: f32| Pos2::new(cx + x, rect.top() + y);
    // Each body part is tinted by what is worn on it.
    let part_color = |slot: ArmorSlot| {
        s.worn[worn_index(slot) as usize].and_then(items::get).map_or(Color32::from_rgba_unmultiplied(150, 110, 60, 50), |d| icons::metal(d).gamma_multiply(0.7))
    };
    let edge = Stroke::new(1.4, INK);
    let shape = |pts: Vec<Pos2>, fill: Color32| {
        p.add(egui::Shape::convex_polygon(pts, fill, edge));
    };
    let limb = |a: Pos2, b: Pos2, w: f32, fill: Color32| {
        let d = (b - a).normalized();
        let n = Vec2::new(-d.y, d.x) * w;
        shape(vec![a + n, b + n, b - n, a - n], fill);
    };
    let (legs, feet, body, hands, head) = (part_color(ArmorSlot::Pants), part_color(ArmorSlot::Boots), part_color(ArmorSlot::UpperBody), part_color(ArmorSlot::Gloves), part_color(ArmorSlot::Head));
    for side in [-1.0f32, 1.0] {
        limb(at(side * 18.0, 196.0), at(side * 22.0, 262.0), 13.0, legs);
        limb(at(side * 22.0, 262.0), at(side * 24.0, 318.0), 11.0, legs);
        shape(vec![at(side * 14.0, 316.0), at(side * 36.0, 316.0), at(side * 42.0, 336.0), at(side * 12.0, 336.0)], feet);
        limb(at(side * 50.0, 104.0), at(side * 66.0, 160.0), 10.0, body);
        limb(at(side * 66.0, 160.0), at(side * 76.0, 204.0), 9.0, body);
        p.circle_filled(at(side * 78.0, 214.0), 12.0, hands);
        p.circle_stroke(at(side * 78.0, 214.0), 12.0, edge);
    }
    shape(vec![at(-52.0, 96.0), at(52.0, 96.0), at(36.0, 200.0), at(-36.0, 200.0)], body);
    shape(vec![at(-8.0, 76.0), at(8.0, 76.0), at(9.0, 98.0), at(-9.0, 98.0)], Color32::from_rgba_unmultiplied(150, 110, 60, 50));
    p.circle_filled(at(0.0, 52.0), 25.0, head);
    p.circle_stroke(at(0.0, 52.0), 25.0, edge);
    p.line_segment([at(0.0, 104.0), at(0.0, 190.0)], Stroke::new(0.8, INK_FADED.gamma_multiply(0.6)));

    let slots = [
        (ArmorSlot::Head, at(0.0, 52.0)),
        (ArmorSlot::UpperBody, at(0.0, 146.0)),
        (ArmorSlot::Gloves, at(-78.0, 214.0)),
        (ArmorSlot::Pants, at(0.0, 252.0)),
        (ArmorSlot::Boots, at(0.0, 326.0)),
    ];
    for (slot, c) in slots {
        let k = worn_index(slot);
        let r = Rect::from_center_size(c, Vec2::splat(TILE));
        let id = s.worn[k as usize];
        let resp = ui.interact(r, egui::Id::NULL.with(("doll", k)), Sense::click());
        tile(ui, r, id.and_then(items::get), resp.hovered(), false, Some(slot));
        if let Some(i) = id
            && let Some(d) = items::get(i)
        {
            if resp.clicked() {
                *out = Some(InventoryAction::Move { from: Place::Worn(k), to: None });
            }
            resp.on_hover_ui(|ui| {
                tooltip(ui, d, i, s);
                ui.label(egui::RichText::new("Click to take it off").small().italics().color(INK_FADED));
            });
        }
        ui.painter().text(r.center_bottom() + Vec2::new(0.0, 1.0), Align2::CENTER_TOP, slot.name(), theme::heading_font(12.0), INK);
    }
    p.text(rect.center_bottom() + Vec2::new(0.0, -8.0), Align2::CENTER_BOTTOM, format!("Armor {:.0}   damage taken x{:.2}", s.armor, sim::armor_factor(s.armor)), FontId::monospace(13.0), INK);
}

/// One line of a list: icon, name in its tier's color with a count, its numbers below, tags on the right (the
/// hands and sets it is in, "worn") above its weight. Returns the line's response.
fn row(ui: &mut Ui, _key: impl std::hash::Hash, d: &ItemDef, count: usize, tags: &str, usable: bool, width: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, ROW), Sense::click());
    let p = ui.painter_at(rect);
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(4), Color32::from_rgba_unmultiplied(176, 122, 58, 46));
        p.rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.0, BRONZE), StrokeKind::Inside);
    }
    let icon = Rect::from_min_size(rect.min + Vec2::new(4.0, 4.0), Vec2::splat(ROW - 8.0));
    p.rect_filled(icon, CornerRadius::same(4), TILE_BG.gamma_multiply(0.9));
    icons::draw(&p, icon.shrink(3.0), d, if usable { 1.0 } else { 0.45 });
    let name = if count > 1 { format!("{} ({count})", d.name) } else { d.name.clone() };
    let x = icon.right() + 8.0;
    p.text(Pos2::new(x, rect.top() + 4.0), Align2::LEFT_TOP, name, theme::heading_font(16.0), if usable { theme::tier_ink(d.tier) } else { OXBLOOD });
    p.text(Pos2::new(x, rect.bottom() - 4.0), Align2::LEFT_BOTTOM, describe(d), FontId::monospace(12.0), INK_FADED);
    if !tags.is_empty() {
        p.text(Pos2::new(rect.right() - 6.0, rect.top() + 4.0), Align2::RIGHT_TOP, tags, theme::heading_font(14.0), VERDIGRIS);
    }
    if d.weight > 0.0 {
        p.text(Pos2::new(rect.right() - 6.0, rect.bottom() - 4.0), Align2::RIGHT_BOTTOM, format!("{:.1} kg", d.weight * count as f32), FontId::monospace(12.0), INK_FADED);
    }
    resp
}

/// How much is carried against how much can be: a line and a thin bar, red when over.
fn burden(ui: &mut Ui, s: &PlayerStatus, width: f32) {
    let over = s.load > s.capacity;
    let color = if over { OXBLOOD } else { INK };
    ui.label(egui::RichText::new(format!("Carrying {:.1} / {:.0} kg{}", s.load, s.capacity, if over { "   over-encumbered: walking slowly, no sprinting" } else { "" })).font(theme::heading_font(14.0)).color(color));
    let (r, _) = ui.allocate_exact_size(Vec2::new(width, 5.0), Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, CornerRadius::same(2), Color32::from_rgba_unmultiplied(60, 40, 20, 60));
    let full = (s.load / s.capacity.max(1.0)).clamp(0.0, 1.0);
    p.rect_filled(Rect::from_min_size(r.min, Vec2::new(r.width() * full, r.height())), CornerRadius::same(2), if over { OXBLOOD } else { BRONZE });
}

/// The hands and sets an item is in ("R1 L3"), and the active set first.
fn set_tags(id: u16, s: &PlayerStatus) -> String {
    let mut tags = Vec::new();
    for (k, l) in s.loadouts.iter().enumerate() {
        let two = l[RIGHT] == Some(id) && items::get(id).is_some_and(|d| d.hands == Hands::Two);
        if two {
            tags.push(format!("LR{}", k + 1));
        } else {
            if l[LEFT] == Some(id) {
                tags.push(format!("L{}", k + 1));
            }
            if l[RIGHT] == Some(id) {
                tags.push(format!("R{}", k + 1));
            }
        }
    }
    tags.join(" ")
}

/// The list of everything carried, with tabs. Worn armor shows at the top of its tab.
fn pack_list(ui: &mut Ui, s: &PlayerStatus, out: &mut Option<InventoryAction>) {
    let tab_id = egui::Id::NULL.with("pack tab");
    let mut tab = ui.data(|d| d.get_temp::<usize>(tab_id)).unwrap_or(0);
    ui.horizontal(|ui| {
        for (k, t) in Tab::ALL.iter().enumerate() {
            ui.selectable_value(&mut tab, k, egui::RichText::new(t.name()).font(theme::heading_font(17.0)));
        }
    });
    ui.data_mut(|d| d.insert_temp(tab_id, tab));
    let tab = Tab::ALL[tab];
    burden(ui, s, LIST_WIDTH);
    // One line per kind of item: (first place in the pack, id, how many), sorted by kind then name.
    let mut lines: Vec<(u16, u16, usize)> = Vec::new();
    for (k, id) in s.bag.iter().enumerate() {
        let Some(id) = *id else { continue };
        match lines.iter_mut().find(|l| l.1 == id) {
            Some(l) => l.2 += 1,
            None => lines.push((k as u16, id, 1)),
        }
    }
    lines.retain(|l| items::get(l.1).is_some_and(|d| tab.shows(d)));
    lines.sort_by_key(|l| items::get(l.1).map(|d| (Tab::order(d), d.name.clone())).unwrap_or_default());
    let worn: Vec<(u8, u16)> = s.worn.iter().enumerate().filter_map(|(k, w)| w.map(|i| (k as u8, i))).filter(|(_, i)| items::get(*i).is_some_and(|d| tab.shows(d))).collect();
    let active = s.active;
    egui::ScrollArea::vertical().id_salt("pack list").max_height(DOLL.y - 60.0).min_scrolled_height(DOLL.y - 60.0).show(ui, |ui| {
        ui.set_width(LIST_WIDTH);
        for (slot, id) in worn {
            let Some(d) = items::get(id) else { continue };
            let resp = row(ui, ("worn", slot), d, 1, "worn", true, LIST_WIDTH);
            if resp.clicked() {
                *out = Some(InventoryAction::Move { from: Place::Worn(slot), to: None });
            }
            resp.on_hover_ui(|ui| {
                tooltip(ui, d, id, s);
                ui.label(egui::RichText::new("Click to take it off").small().italics().color(INK_FADED));
            });
        }
        for (index, id, count) in lines {
            let Some(d) = items::get(id) else { continue };
            let usable = missing(d, s).is_none();
            let resp = row(ui, ("bag", id), d, count, &set_tags(id, s), usable, LIST_WIDTH);
            let set = s.loadouts[active as usize];
            let toggle = |hand: usize| -> InventoryAction {
                let held = set[hand] == Some(id) || (d.hands == Hands::Two && set[RIGHT] == Some(id));
                if held {
                    InventoryAction::Move { from: Place::Hand { set: active, hand: hand as u8 }, to: None }
                } else {
                    InventoryAction::Move { from: Place::Bag(index), to: Some(Place::Hand { set: active, hand: hand as u8 }) }
                }
            };
            if resp.clicked() {
                *out = Some(match d.armor() {
                    Some((slot, _)) => InventoryAction::Move { from: Place::Bag(index), to: Some(Place::Worn(worn_index(slot))) },
                    None => toggle(if d.hands == Hands::Off { LEFT } else { RIGHT }),
                });
            }
            if resp.secondary_clicked() && d.armor().is_none() {
                *out = Some(toggle(if d.hands == Hands::Two { RIGHT } else { LEFT }));
            }
            resp.on_hover_ui(|ui| {
                tooltip(ui, d, id, s);
                let how = if d.armor().is_some() { "Click to wear it" } else { "Click: right hand of this set   Right click: left hand" };
                ui.label(egui::RichText::new(how).small().italics().color(INK_FADED));
            });
        }
    });
}

/// The six weapon sets: click one to use it, right click a hand to empty it.
fn sets(ui: &mut Ui, s: &PlayerStatus, out: &mut Option<InventoryAction>) {
    ui.horizontal(|ui| {
        theme::section(ui, "Weapon sets");
        ui.label(egui::RichText::new("click to use, right click a hand to empty it").small().color(INK_FADED));
    });
    let gap = 8.0;
    let w = ((LIST_WIDTH + DOLL.x + 14.0) - gap * (SETS - 1) as f32) / SETS as f32;
    let (area, _) = ui.allocate_exact_size(Vec2::new(LIST_WIDTH + DOLL.x + 14.0, TILE + 16.0), Sense::hover());
    for set in 0..SETS {
        let r = Rect::from_min_size(area.min + Vec2::new(set as f32 * (w + gap), 14.0), Vec2::new(w, TILE));
        let active = s.active as usize == set;
        let loadout = s.loadouts[set];
        ui.painter().text(Pos2::new(r.center().x, area.top()), Align2::CENTER_TOP, format!("{}", set + 1), FontId::proportional(12.0), if active { OXBLOOD } else { INK_FADED });
        let two = loadout[RIGHT].and_then(items::get).filter(|d| d.hands == Hands::Two);
        for (hand, hr) in [(LEFT, Rect::from_min_max(r.min, Pos2::new(r.center().x - 1.0, r.max.y))), (RIGHT, Rect::from_min_max(Pos2::new(r.center().x + 1.0, r.min.y), r.max))] {
            let resp = ui.interact(hr, egui::Id::NULL.with(("set", set, hand)), Sense::click());
            let shown = if two.is_some() { None } else { loadout[hand].and_then(items::get) };
            tile(ui, hr, shown, resp.hovered(), true, None);
            ui.painter().text(hr.left_top() + Vec2::new(3.0, 2.0), Align2::LEFT_TOP, if hand == LEFT { "L" } else { "R" }, FontId::proportional(10.0), Color32::from_rgb(190, 160, 110));
            if resp.clicked() && !active {
                *out = Some(InventoryAction::Select(set as u8));
            }
            if resp.secondary_clicked() && (loadout[hand].is_some() || two.is_some()) {
                *out = Some(InventoryAction::Move { from: Place::Hand { set: set as u8, hand: if two.is_some() { RIGHT as u8 } else { hand as u8 } }, to: None });
            }
            if let Some(d) = two.or(shown) {
                resp.on_hover_text(d.name.clone());
            }
        }
        if let Some(d) = two {
            icons::draw(&ui.painter_at(r), r.shrink(r.height() * 0.08), d, 1.0);
        }
        if active {
            ui.painter().rect_stroke(r.expand(2.0), CornerRadius::same(6), Stroke::new(2.5, OXBLOOD), StrokeKind::Outside);
        }
    }
}

/// The equipment tab: the doll beside the pack list, the weapon sets under them.
pub fn equipment(ui: &mut Ui, s: &PlayerStatus) -> Option<InventoryAction> {
    let mut out = None;
    ui.horizontal_top(|ui| {
        doll(ui, s, &mut out);
        ui.add_space(14.0);
        ui.vertical(|ui| pack_list(ui, s, &mut out));
    });
    ui.add_space(6.0);
    sets(ui, s, &mut out);
    out
}

/// What the player did in the loot window.
pub enum LootAction {
    Take(u16),
    TakeAll,
    Leave(u16),
    Close,
}

/// The loot window: what is in the chest, barrel or corpse on the left (click to take, or take all), the pack on
/// the right (click to leave it there).
pub fn container(ctx: &egui::Context, view: &ContainerView, s: &PlayerStatus) -> Option<LootAction> {
    let mut out = None;
    let mut open = true;
    let width = 360.0;
    let height = (ctx.content_rect().height() - 260.0).clamp(220.0, 520.0);
    theme::window(ctx, &view.name, &mut open, |ui| {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    theme::section(ui, &view.name);
                    if !view.items.is_empty() && ui.button(egui::RichText::new("Take all (R)").font(theme::heading_font(15.0))).clicked() {
                        out = Some(LootAction::TakeAll);
                    }
                });
                egui::ScrollArea::vertical().id_salt("loot").max_height(height).min_scrolled_height(height).show(ui, |ui| {
                    ui.set_width(width);
                    if view.items.is_empty() {
                        ui.label(egui::RichText::new("Nothing here.").italics().color(INK_FADED));
                    }
                    for (k, &id) in view.items.iter().enumerate() {
                        let Some(d) = items::get(id) else { continue };
                        let resp = row(ui, ("loot", k), d, 1, "", missing(d, s).is_none(), width);
                        if resp.clicked() {
                            out = Some(LootAction::Take(k as u16));
                        }
                        resp.on_hover_ui(|ui| {
                            tooltip(ui, d, id, s);
                            ui.label(egui::RichText::new("Click to take it").small().italics().color(INK_FADED));
                        });
                    }
                });
            });
            ui.add_space(16.0);
            ui.vertical(|ui| {
                theme::section(ui, "Your pack");
                burden(ui, s, width);
                egui::ScrollArea::vertical().id_salt("loot pack").max_height(height - 30.0).min_scrolled_height(height - 30.0).show(ui, |ui| {
                    ui.set_width(width);
                    for (k, id) in s.bag.iter().enumerate() {
                        let Some(id) = *id else { continue };
                        let Some(d) = items::get(id) else { continue };
                        let resp = row(ui, ("leave", k), d, 1, &set_tags(id, s), missing(d, s).is_none(), width);
                        if resp.clicked() {
                            out = Some(LootAction::Leave(k as u16));
                        }
                        resp.on_hover_ui(|ui| {
                            tooltip(ui, d, id, s);
                            ui.label(egui::RichText::new("Click to leave it here").small().italics().color(INK_FADED));
                        });
                    }
                });
            });
        });
        ui.label(egui::RichText::new("Click an item to take it or leave it.   R: take all   E or Esc: close").small().italics().color(INK_FADED));
    });
    if !open {
        out = Some(LootAction::Close);
    }
    out
}

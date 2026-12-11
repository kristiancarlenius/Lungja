//! The equipment screen: a paper doll with the armor slots on the body, and the pack grid whose bottom row holds the
//! weapon sets as split tiles (left hand, right hand). Everything moves by drag and drop; the host checks each move
//! (see `sim::pack`). Double click is a shortcut: armor goes on or comes off, a weapon goes into the active set.

use engine::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use net::{PACK, Place, PlayerStatus, SETS};
use sim::items::{self, ArmorSlot, Hands, ItemDef, LEFT, RIGHT};

use crate::hud::{InventoryAction, describe, missing, tier_color};
use crate::icons;
use crate::theme::{self, AMBER, INK, INK_FADED, OXBLOOD, VERDIGRIS};

const TILE: f32 = 58.0;
const GAP: f32 = 6.0;
const DOLL: Vec2 = Vec2::new(236.0, 398.0);
const BRONZE: Color32 = Color32::from_rgb(176, 122, 58);
/// Where a dragged item may go glows like gaslight.
const CYAN: Color32 = AMBER;
/// Tiles are dark leather lined pockets, so the icons stand out.
const TILE_BG: Color32 = Color32::from_rgb(52, 34, 22);

/// What is being dragged.
#[derive(Clone, Copy)]
struct Dragged {
    from: Place,
    item: u16,
}

fn worn_index(slot: ArmorSlot) -> u8 {
    ArmorSlot::ALL.iter().position(|s| *s == slot).unwrap_or(0) as u8
}

/// True if the dragged item could go to this place (for highlighting where it can be dropped).
fn accepts(place: Place, def: &ItemDef, s: &PlayerStatus) -> bool {
    let usable = missing(def, s).is_none();
    match place {
        Place::Bag(_) => true,
        Place::Worn(k) => usable && def.armor().is_some_and(|(slot, _)| worn_index(slot) == k),
        Place::Hand { hand, .. } => usable && def.hands != Hands::Worn && !(def.hands == Hands::Off && hand as usize == RIGHT),
    }
}

/// One tile: background, frame, the item's icon and its tier stripe, drop highlighting, tooltip and dragging.
/// Returns the tile's response.
/// `drag_from` is where a drag starts (a two handed weapon is dragged from its right hand), `icon` whether to draw
/// the item here (a two handed weapon is drawn once across both halves of its set).
#[allow(clippy::too_many_arguments)]
fn tile(ui: &mut Ui, rect: Rect, place: Place, item: Option<u16>, s: &PlayerStatus, out: &mut Option<InventoryAction>, ghost: Option<ArmorSlot>, drag_from: Place, icon: bool) -> egui::Response {
    let id = egui::Id::NULL.with(("tile", place));
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    let p = ui.painter_at(rect.expand(2.0));
    let dragging = egui::DragAndDrop::payload::<Dragged>(ui.ctx());
    let being_dragged = dragging.as_ref().is_some_and(|d| d.from == drag_from);
    let def = item.and_then(items::get);

    p.rect_filled(rect, CornerRadius::same(5), TILE_BG.gamma_multiply(0.92));
    let mut frame = Stroke::new(1.0, BRONZE.gamma_multiply(0.7));
    if let Some(d) = &dragging
        && let Some(dd) = items::get(d.item)
        && d.from != drag_from
    {
        if accepts(place, dd, s) {
            frame = Stroke::new(1.5, CYAN.gamma_multiply(0.6));
            if resp.contains_pointer() {
                frame = Stroke::new(2.5, CYAN);
                p.rect_filled(rect, CornerRadius::same(5), CYAN.gamma_multiply(0.12));
            }
        } else if resp.contains_pointer() {
            frame = Stroke::new(2.0, OXBLOOD);
        }
    } else if resp.hovered() {
        frame = Stroke::new(1.5, BRONZE);
    }
    match def {
        Some(d) if !icon => {
            let _ = d;
        }
        Some(d) => {
            let upright = matches!(place, Place::Hand { .. });
            icons::draw_in(&p, rect.shrink(rect.width() * 0.1), d, if being_dragged { 0.3 } else { 1.0 }, upright);
            let stripe = Rect::from_min_max(Pos2::new(rect.left() + 4.0, rect.bottom() - 4.0), Pos2::new(rect.right() - 4.0, rect.bottom() - 2.0));
            p.rect_filled(stripe, CornerRadius::same(1), tier_color(d.tier));
            if missing(d, s).is_some() {
                p.rect_filled(rect, CornerRadius::same(5), Color32::from_rgba_unmultiplied(120, 20, 10, 70));
                p.text(rect.right_top() + Vec2::new(-4.0, 3.0), Align2::RIGHT_TOP, "!", FontId::proportional(13.0), Color32::from_rgb(255, 140, 110));
            }
        }
        None => {
            if let Some(slot) = ghost {
                icons::slot_ghost(&p, rect, slot);
            }
        }
    }
    p.rect_stroke(rect, CornerRadius::same(5), frame, StrokeKind::Inside);

    if let Some(d) = def {
        resp.dnd_set_drag_payload(Dragged { from: drag_from, item: item.unwrap_or(0) });
        if dragging.is_none() {
            let resp = resp.clone();
            resp.on_hover_ui(|ui| tooltip(ui, d, item.unwrap_or(0), s));
        }
    }
    if let Some(dropped) = resp.dnd_release_payload::<Dragged>() {
        *out = Some(InventoryAction::Move { from: dropped.from, to: Some(place) });
    }
    resp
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

/// The paper doll: a figure with a slot on the head, torso, hands, legs and feet.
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
    // A faint center line, as on an anatomical plate.
    p.line_segment([at(0.0, 104.0), at(0.0, 190.0)], Stroke::new(0.8, INK_FADED.gamma_multiply(0.6)));

    let t = 50.0;
    let slots = [
        (ArmorSlot::Head, at(0.0, 52.0)),
        (ArmorSlot::UpperBody, at(0.0, 146.0)),
        (ArmorSlot::Gloves, at(-78.0, 214.0)),
        (ArmorSlot::Pants, at(0.0, 252.0)),
        (ArmorSlot::Boots, at(0.0, 326.0)),
    ];
    for (slot, c) in slots {
        let k = worn_index(slot);
        let r = Rect::from_center_size(c, Vec2::splat(t));
        let resp = tile(ui, r, Place::Worn(k), s.worn[k as usize], s, out, Some(slot), Place::Worn(k), true);
        if resp.double_clicked() && s.worn[k as usize].is_some() {
            *out = Some(InventoryAction::Move { from: Place::Worn(k), to: None });
        }
        ui.painter().text(r.center_bottom() + Vec2::new(0.0, 1.0), Align2::CENTER_TOP, slot.name(), theme::heading_font(12.0), INK);
    }
    // The other hand shows a mirror of the gloves.
    if let Some(d) = s.worn[worn_index(ArmorSlot::Gloves) as usize].and_then(items::get) {
        icons::draw(&p, Rect::from_center_size(at(78.0, 214.0), Vec2::splat(26.0)), d, 0.6);
    }
    p.text(rect.center_bottom() + Vec2::new(0.0, -8.0), Align2::CENTER_BOTTOM, format!("Armor {:.0}   damage taken x{:.2}", s.armor, sim::armor_factor(s.armor)), FontId::monospace(13.0), INK);
}

/// The pack grid and the weapon set row under it.
fn grid(ui: &mut Ui, s: &PlayerStatus, out: &mut Option<InventoryAction>) {
    let cols = SETS;
    let width = cols as f32 * TILE + (cols - 1) as f32 * GAP;
    theme::section(ui, "Pack");
    let rows = s.bag.len().div_ceil(cols).max(PACK / cols);
    let height = rows as f32 * (TILE + GAP) - GAP;
    let view = (3.0 * (TILE + GAP) - GAP).min(height);
    egui::ScrollArea::vertical().id_salt("pack").max_height(view).min_scrolled_height(view).show(ui, |ui| {
        let (area, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        for row in 0..rows {
            for col in 0..cols {
                let k = row * cols + col;
                let r = Rect::from_min_size(area.min + Vec2::new(col as f32 * (TILE + GAP), row as f32 * (TILE + GAP)), Vec2::splat(TILE));
                let item = s.bag.get(k).copied().flatten();
                let resp = tile(ui, r, Place::Bag(k as u8), item, s, out, None, Place::Bag(k as u8), true);
                if resp.double_clicked()
                    && let Some(d) = item.and_then(items::get)
                {
                    // Shortcut: armor goes on, a weapon goes into the active set.
                    *out = Some(InventoryAction::Move {
                        from: Place::Bag(k as u8),
                        to: Some(match d.armor() {
                            Some((slot, _)) => Place::Worn(worn_index(slot)),
                            None => Place::Hand { set: s.active, hand: if d.hands == Hands::Off { LEFT as u8 } else { RIGHT as u8 } },
                        }),
                    });
                }
            }
        }
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        theme::section(ui, "Weapon sets");
        ui.label(egui::RichText::new("left hand | right hand, click to use").small().color(INK_FADED));
    });
    let (area, _) = ui.allocate_exact_size(Vec2::new(width, TILE + 14.0), Sense::hover());
    for set in 0..SETS {
        let r = Rect::from_min_size(area.min + Vec2::new(set as f32 * (TILE + GAP), 14.0), Vec2::splat(TILE));
        let active = s.active as usize == set;
        let loadout = s.loadouts[set];
        ui.painter().text(
            Pos2::new(r.center().x, area.top()),
            Align2::CENTER_TOP,
            format!("{}", set + 1),
            FontId::proportional(12.0),
            if active { OXBLOOD } else { INK_FADED },
        );
        let wide = loadout[RIGHT].and_then(items::get).filter(|d| icons::wide(d));
        let halves = [(LEFT, Rect::from_min_max(r.min, Pos2::new(r.center().x - 1.0, r.max.y))), (RIGHT, Rect::from_min_max(Pos2::new(r.center().x + 1.0, r.min.y), r.max))];
        for (hand, hr) in halves {
            let place = Place::Hand { set: set as u8, hand: hand as u8 };
            let (shown, from) = match wide {
                Some(_) => (loadout[RIGHT], Place::Hand { set: set as u8, hand: RIGHT as u8 }),
                None => (loadout[hand], place),
            };
            let resp = tile(ui, hr, place, shown, s, out, None, from, wide.is_none());
            if resp.clicked() && !active {
                *out = Some(InventoryAction::Select(set as u8));
            }
            ui.painter().text(hr.left_top() + Vec2::new(3.0, 2.0), Align2::LEFT_TOP, if hand == LEFT { "L" } else { "R" }, FontId::proportional(10.0), Color32::from_rgb(190, 160, 110));
        }
        // A two handed weapon is drawn across both halves, and can be dragged from either.
        if let Some(d) = wide {
            let p = ui.painter_at(r);
            let being_dragged = egui::DragAndDrop::payload::<Dragged>(ui.ctx()).is_some_and(|dd| matches!(dd.from, Place::Hand { set: st, .. } if st as usize == set));
            icons::draw(&p, r.shrink(r.width() * 0.1), d, if being_dragged { 0.3 } else { 1.0 });
        }
        if active {
            ui.painter().rect_stroke(r.expand(2.0), CornerRadius::same(6), Stroke::new(2.5, OXBLOOD), StrokeKind::Outside);
        }
    }
}

/// The equipment tab: the doll beside the pack. Returns what the player did, if anything.
pub fn equipment(ui: &mut Ui, s: &PlayerStatus) -> Option<InventoryAction> {
    let mut out = None;
    ui.horizontal_top(|ui| {
        doll(ui, s, &mut out);
        ui.add_space(14.0);
        ui.vertical(|ui| grid(ui, s, &mut out));
    });
    ui.add_space(4.0);
    ui.label(egui::RichText::new("Drag items onto the body to wear them, or into a weapon set's hands. One weapon can be in several sets. Drag a weapon out of a set to empty that hand. Double click for a quick equip.").small().italics().color(INK_FADED));

    // Something dragged out of a set and let go anywhere else empties that hand.
    let ctx = ui.ctx().clone();
    if out.is_none() && ctx.input(|i| i.pointer.any_released()) {
        if let Some(d) = egui::DragAndDrop::take_payload::<Dragged>(&ctx) {
            if matches!(d.from, Place::Hand { .. }) {
                out = Some(InventoryAction::Move { from: d.from, to: None });
            }
        }
    }
    // The dragged item follows the pointer.
    if let (Some(d), Some(pos)) = (egui::DragAndDrop::payload::<Dragged>(&ctx), ctx.pointer_interact_pos())
        && let Some(def) = items::get(d.item)
    {
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("dragged item")));
        let r = Rect::from_center_size(pos, Vec2::splat(TILE * 0.9));
        p.rect_filled(r, CornerRadius::same(5), TILE_BG.gamma_multiply(0.85));
        icons::draw(&p, r.shrink(6.0), def, 1.0);
        p.rect_stroke(r, CornerRadius::same(5), Stroke::new(1.5, tier_color(def.tier)), StrokeKind::Inside);
    }
    out
}

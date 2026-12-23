//! Item icons, drawn with vector shapes: every weapon type, school of magic and armor piece, tinted by what it is
//! made of. They scale to any tile size and need no image files.

use engine::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2};
use sim::items::{self, ArmorSlot, ItemDef, MaterialClass, Model};

fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

fn shade(c: Color32, k: f32) -> Color32 {
    let f = |v: u8| ((v as f32 * k).clamp(0.0, 255.0)) as u8;
    Color32::from_rgba_unmultiplied(f(c.r()), f(c.g()), f(c.b()), c.a())
}

fn fade(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (c.a() as f32 * a) as u8)
}

/// The color of what an item is made of: its material, its own tint, or plain iron.
pub fn metal(def: &ItemDef) -> Color32 {
    def.material.as_deref().and_then(items::material).map(|m| rgb(m.color)).or(def.color.map(rgb)).unwrap_or(rgb(0x9aa0a8))
}

fn material_class(def: &ItemDef) -> Option<MaterialClass> {
    def.material.as_deref().and_then(items::material).map(|m| m.class)
}

const WOOD: Color32 = Color32::from_rgb(122, 86, 52);
const GRIP: Color32 = Color32::from_rgb(92, 62, 40);
const GOLD: Color32 = Color32::from_rgb(214, 170, 72);
const OUTLINE: Color32 = Color32::from_rgb(16, 16, 18);

/// Draws an item's icon filling `rect`. `alpha` dims it (for an item being dragged, or a ghost of a slot).
pub fn draw(p: &Painter, rect: Rect, def: &ItemDef, alpha: f32) {
    draw_in(p, rect, def, alpha, false);
}

/// Like `draw`, but `upright` stands weapons on end to fill a tall narrow rect (a hand of a weapon set).
pub fn draw_in(p: &Painter, rect: Rect, def: &ItemDef, alpha: f32, upright: bool) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.5;
    let at = |x: f32, y: f32| c + Vec2::new(x, y) * s;
    // Weapons lie on the diagonal, handle at the bottom left (or stand upright, handle down): `a` runs along the
    // weapon, `b` across it.
    let (len, across) = if upright { (rect.height() * 0.5 * 0.92, s * 1.25) } else { (s, s) };
    let diag = |a: f32, b: f32| {
        if upright {
            c + Vec2::new(b * across, -a * len)
        } else {
            at(a * 0.7071 + b * 0.7071, -a * 0.7071 + b * 0.7071)
        }
    };
    // A faint light rim, so dark metals still stand out on the dark tiles.
    let line = Stroke::new((s * 0.035).max(1.0), Color32::from_rgba_unmultiplied(255, 255, 255, (60.0 * alpha) as u8));
    let poly = |pts: Vec<Pos2>, fill: Color32| p.add(Shape::convex_polygon(pts, fade(fill, alpha), line));
    let bar = |a0: f32, a1: f32, w: f32, fill: Color32| poly(vec![diag(a0, -w), diag(a1, -w), diag(a1, w), diag(a0, w)], fill);
    let dot = |pt: Pos2, r: f32, fill: Color32| {
        p.circle_filled(pt, r * s, fade(fill, alpha));
        p.circle_stroke(pt, r * s, line);
    };
    let m = metal(def);
    let blade = |from: f32, to: f32, w: f32| {
        poly(vec![diag(from, -w), diag(to - w * 1.8, -w), diag(to, 0.0), diag(to - w * 1.8, w), diag(from, w)], m);
        p.line_segment([diag(from + 0.04, 0.0), diag(to - w * 2.2, 0.0)], Stroke::new(s * 0.045, fade(shade(m, 1.45), alpha)));
    };
    match def.model {
        Model::Sword | Model::ShortSword | Model::Dagger | Model::Greatsword => {
            let (tip, w, grip) = match def.model {
                Model::Dagger => (0.5, 0.12, 0.3),
                Model::ShortSword => (0.68, 0.13, 0.32),
                Model::Greatsword => (0.95, 0.16, 0.46),
                _ => (0.85, 0.14, 0.36),
            };
            blade(-0.2, tip, w);
            bar(-0.28, -0.18, if def.model == Model::Dagger { 0.26 } else { 0.38 }, GOLD);
            bar(-0.28 - grip, -0.28, 0.07, GRIP);
            dot(diag(-0.32 - grip, 0.0), 0.1, GOLD);
        }
        Model::Axe | Model::BattleAxe => {
            bar(-0.85, 0.72, 0.065, WOOD);
            let head = |side: f32| poly(vec![diag(0.62, 0.04 * side), diag(0.82, 0.36 * side), diag(0.62, 0.5 * side), diag(0.36, 0.4 * side), diag(0.42, 0.04 * side)], m);
            head(1.0);
            if def.model == Model::BattleAxe {
                head(-1.0);
            }
            bar(0.36, 0.66, 0.06, shade(m, 0.7));
        }
        Model::Warhammer | Model::Mace => {
            bar(-0.85, 0.5, 0.07, WOOD);
            if def.model == Model::Warhammer {
                poly(vec![diag(0.42, -0.34), diag(0.76, -0.34), diag(0.76, 0.34), diag(0.42, 0.34)], m);
                poly(vec![diag(0.76, -0.12), diag(0.95, 0.0), diag(0.76, 0.12)], shade(m, 0.85));
            } else {
                for k in 0..4 {
                    let a = k as f32 * std::f32::consts::FRAC_PI_2 + std::f32::consts::FRAC_PI_4;
                    let (ca, sa) = (a.cos(), a.sin());
                    poly(vec![diag(0.62 + ca * 0.12 - sa * 0.08, sa * 0.12 + ca * 0.08), diag(0.62 + ca * 0.34, sa * 0.34), diag(0.62 + ca * 0.12 + sa * 0.08, sa * 0.12 - ca * 0.08)], shade(m, 0.85));
                }
                dot(diag(0.62, 0.0), 0.2, m);
            }
            dot(diag(-0.88, 0.0), 0.06, shade(m, 0.8));
        }
        Model::Spear => {
            bar(-0.95, 0.55, 0.06, WOOD);
            poly(vec![diag(0.48, 0.0), diag(0.66, -0.17), diag(0.98, 0.0), diag(0.66, 0.17)], m);
            bar(0.46, 0.53, 0.06, shade(m, 0.7));
        }
        Model::Shield => {
            let wood = if def.color.is_some() || def.material.is_some() { shade(m, 0.75) } else { WOOD };
            p.circle_filled(c, s * 0.82, fade(wood, alpha));
            for k in 0..3 {
                let x = (k as f32 - 1.0) * 0.36;
                p.line_segment([at(x, -0.75), at(x, 0.75)], Stroke::new(s * 0.03, fade(shade(wood, 0.7), alpha)));
            }
            p.circle_stroke(c, s * 0.8, Stroke::new(s * 0.12, fade(m, alpha)));
            p.circle_stroke(c, s * 0.87, line);
            dot(c, 0.22, m);
        }
        Model::Bow => {
            let pts: Vec<Pos2> = (0..=16).map(|k| {
                let t = k as f32 / 16.0 * 2.0 - 1.0;
                at(-0.15 + 0.35 * (1.0 - t * t), t * 0.85)
            }).collect();
            p.line_segment([at(-0.15, -0.85), at(-0.15, 0.85)], Stroke::new(s * 0.025, fade(Color32::from_gray(225), alpha)));
            p.add(Shape::line(pts.clone(), Stroke::new(s * 0.16, fade(OUTLINE, alpha * 0.8))));
            p.add(Shape::line(pts, Stroke::new(s * 0.1, fade(WOOD, alpha))));
            bar(-0.1, 0.1, 0.06, GRIP);
        }
        Model::Crossbow => {
            bar(-0.85, 0.55, 0.07, WOOD);
            let arm: Vec<Pos2> = (0..=12).map(|k| {
                let t = k as f32 / 12.0 * 2.0 - 1.0;
                diag(0.38 + 0.14 * (1.0 - t * t), t * 0.62)
            }).collect();
            p.line_segment([diag(0.38, -0.62), diag(0.0, 0.0)], Stroke::new(s * 0.02, fade(Color32::from_gray(225), alpha)));
            p.line_segment([diag(0.38, 0.62), diag(0.0, 0.0)], Stroke::new(s * 0.02, fade(Color32::from_gray(225), alpha)));
            p.add(Shape::line(arm, Stroke::new(s * 0.1, fade(m, alpha))));
            bar(-0.35, -0.2, 0.12, GRIP);
        }
        Model::Blowpipe => {
            bar(-0.95, 0.95, 0.05, Color32::from_rgb(150, 132, 84));
            for a in [-0.6f32, 0.0, 0.6] {
                bar(a - 0.04, a + 0.04, 0.065, Color32::from_rgb(96, 70, 44));
            }
        }
        Model::Wind => {
            // Three curling gusts.
            for (k, y) in [-0.4f32, 0.0, 0.4].into_iter().enumerate() {
                let pts: Vec<Pos2> = (0..=12).map(|i| {
                    let t = i as f32 / 12.0;
                    let x = -0.8 + t * 1.5 - k as f32 * 0.1;
                    let curl = if t > 0.75 { (t - 0.75) * 4.0 } else { 0.0 };
                    at(x - curl * 0.15, y - curl * 0.25 + (t * 6.0).sin() * 0.04)
                }).collect();
                p.add(engine::egui::Shape::line(pts, Stroke::new(s * 0.07, fade(Color32::from_rgb(200, 222, 236), alpha))));
            }
        }
        Model::Ward => {
            // A heater shield of light, with a mark for whom it is for.
            let shield = vec![at(-0.55, -0.6), at(0.55, -0.6), at(0.5, 0.15), at(0.0, 0.75), at(-0.5, 0.15)];
            p.add(engine::egui::Shape::convex_polygon(shield, fade(Color32::from_rgb(120, 160, 230), alpha), Stroke::new(s * 0.06, fade(Color32::from_rgb(240, 205, 120), alpha))));
            grace_mark(p, def, &at, s, alpha, Color32::from_rgb(255, 235, 170));
        }
        Model::Stone => {
            // A spray of stones flying out to the right.
            for (k, (x, y, r)) in [(-0.45f32, 0.1f32, 0.2f32), (-0.05, -0.25, 0.16), (0.05, 0.3, 0.15), (0.4, -0.05, 0.13), (0.65, 0.3, 0.1), (0.7, -0.35, 0.09)].into_iter().enumerate() {
                let col = shade(Color32::from_rgb(130, 120, 106), 0.85 + 0.05 * k as f32);
                p.circle_filled(at(x, y), s * r, fade(col, alpha));
                p.circle_filled(at(x - r * 0.3, y - r * 0.3), s * r * 0.35, fade(shade(col, 1.35), alpha * 0.8));
            }
        }
        Model::Shape => {
            let fur = fade(Color32::from_rgb(196, 150, 92), alpha);
            let ink = Stroke::new(s * 0.05, fade(Color32::from_rgb(60, 40, 22), alpha));
            match def.kind {
                sim::items::ItemKind::Spell { spell: sim::items::Spell::BearForm, .. } => {
                    // A bear's paw print: a broad pad and five toes.
                    p.add(Shape::ellipse_filled(at(0.0, 0.25), Vec2::new(s * 0.5, s * 0.36), fur));
                    for (x, y) in [(-0.56f32, -0.22f32), (-0.3, -0.48), (0.0, -0.56), (0.3, -0.48), (0.56, -0.22)] {
                        p.circle_filled(at(x, y), s * 0.15, fur);
                        p.circle_stroke(at(x, y), s * 0.15, ink);
                    }
                }
                sim::items::ItemKind::Spell { spell: sim::items::Spell::WolfForm, .. } => {
                    // A wolf's head from the front: ears, a long muzzle, eyes.
                    let grey = fade(Color32::from_rgb(170, 166, 158), alpha);
                    p.add(Shape::convex_polygon(vec![at(-0.62, -0.25), at(-0.45, -0.85), at(-0.15, -0.4)], grey, ink));
                    p.add(Shape::convex_polygon(vec![at(0.62, -0.25), at(0.45, -0.85), at(0.15, -0.4)], grey, ink));
                    p.add(Shape::convex_polygon(vec![at(-0.62, -0.3), at(0.0, -0.5), at(0.62, -0.3), at(0.4, 0.3), at(0.0, 0.8), at(-0.4, 0.3)], grey, ink));
                    for x in [-0.25f32, 0.25] {
                        p.circle_filled(at(x, -0.1), s * 0.07, fade(Color32::from_rgb(240, 200, 60), alpha));
                    }
                    p.circle_filled(at(0.0, 0.62), s * 0.1, fade(Color32::from_rgb(30, 26, 24), alpha));
                }
                _ => {
                    // A bird with its wings spread wide.
                    let wing = |side: f32| vec![at(0.0, -0.05), at(side * 0.45, -0.4), at(side * 0.95, -0.3), at(side * 0.6, 0.0), at(side * 0.2, 0.15)];
                    let brown = fade(Color32::from_rgb(120, 84, 52), alpha);
                    for side in [-1.0f32, 1.0] {
                        let pts = wing(side);
                        let pts = if side < 0.0 { pts.into_iter().rev().collect() } else { pts };
                        p.add(Shape::convex_polygon(pts, brown, ink));
                    }
                    p.add(Shape::ellipse_filled(at(0.0, 0.15), Vec2::new(s * 0.14, s * 0.34), brown));
                    p.circle_filled(at(0.0, -0.22), s * 0.13, fade(Color32::from_rgb(236, 230, 214), alpha));
                    p.add(Shape::convex_polygon(vec![at(-0.18, 0.42), at(0.18, 0.42), at(0.0, 0.7)], brown, ink));
                }
            }
        }
        Model::Claws => {
            // Three claw marks.
            for k in 0..3 {
                let x = -0.4 + k as f32 * 0.4;
                p.line_segment([at(x - 0.2, -0.6), at(x + 0.2, 0.6)], Stroke::new(s * 0.12, fade(Color32::from_rgb(220, 210, 190), alpha)));
            }
        }
        Model::Flame | Model::Frost | Model::Heal | Model::Illusion if spell_icon(p, def, &at, s, alpha) => {}
        Model::Flame | Model::Frost | Model::Heal | Model::Illusion => {
            let col = match def.model {
                Model::Flame => Color32::from_rgb(255, 120, 40),
                Model::Frost => Color32::from_rgb(120, 210, 255),
                Model::Heal => Color32::from_rgb(130, 255, 150),
                _ => Color32::from_rgb(190, 120, 255),
            };
            for (r, a) in [(0.8f32, 0.12f32), (0.6, 0.25), (0.42, 0.55)] {
                p.circle_filled(c, s * r, fade(col, alpha * a));
            }
            p.circle_filled(c, s * 0.24, fade(Color32::from_rgb(255, 250, 235), alpha));
            for k in 0..8 {
                let a = k as f32 / 8.0 * std::f32::consts::TAU;
                p.circle_filled(at(a.cos() * 0.7, a.sin() * 0.7), s * 0.05, fade(shade(col, 1.2), alpha * 0.9));
            }
        }
        Model::Armor => {
            let cloth = material_class(def) == Some(MaterialClass::Cloth);
            let fill = if cloth { m } else { shade(m, 1.05) };
            match def.armor().map(|(slot, _)| slot) {
                Some(ArmorSlot::Head) => {
                    if cloth {
                        poly(vec![at(0.0, -0.8), at(0.6, -0.1), at(0.62, 0.62), at(-0.62, 0.62), at(-0.6, -0.1)], fill);
                        poly(vec![at(-0.34, 0.0), at(0.34, 0.0), at(0.34, 0.5), at(-0.34, 0.5)], fade(OUTLINE, 0.85));
                    } else {
                        let dome: Vec<Pos2> = (0..=12).map(|k| {
                            let a = std::f32::consts::PI * (1.0 + k as f32 / 12.0);
                            at(a.cos() * 0.62, a.sin() * 0.62 + 0.05)
                        }).chain([at(0.62, 0.6), at(-0.62, 0.6)]).collect();
                        poly(dome, fill);
                        poly(vec![at(-0.45, 0.12), at(0.45, 0.12), at(0.45, 0.22), at(-0.45, 0.22)], fade(OUTLINE, 0.9));
                        poly(vec![at(-0.06, -0.6), at(0.06, -0.6), at(0.06, 0.6), at(-0.06, 0.6)], shade(fill, 0.8));
                    }
                }
                Some(ArmorSlot::UpperBody) => {
                    poly(vec![at(-0.72, -0.55), at(-0.2, -0.7), at(0.2, -0.7), at(0.72, -0.55), at(0.5, 0.75), at(-0.5, 0.75)], fill);
                    p.circle_filled(at(0.0, -0.72), s * 0.2, fade(Color32::from_rgb(28, 30, 32), alpha));
                    p.line_segment([at(0.0, -0.5), at(0.0, 0.7)], Stroke::new(s * 0.04, fade(shade(fill, 0.7), alpha)));
                    if !cloth {
                        for y in [-0.1f32, 0.3] {
                            p.line_segment([at(-0.55, y), at(0.55, y)], Stroke::new(s * 0.03, fade(shade(fill, 0.75), alpha)));
                        }
                    }
                }
                Some(ArmorSlot::Gloves) => {
                    poly(vec![at(-0.38, -0.1), at(0.32, -0.1), at(0.32, 0.55), at(-0.38, 0.55)], fill);
                    for k in 0..4 {
                        let x = -0.33 + k as f32 * 0.17;
                        poly(vec![at(x, -0.62 + (k as f32 - 1.5).abs() * 0.08), at(x + 0.13, -0.62 + (k as f32 - 1.5).abs() * 0.08), at(x + 0.13, -0.05), at(x, -0.05)], fill);
                    }
                    poly(vec![at(0.3, 0.05), at(0.62, -0.18), at(0.7, -0.05), at(0.34, 0.3)], fill);
                    poly(vec![at(-0.42, 0.5), at(0.36, 0.5), at(0.36, 0.75), at(-0.42, 0.75)], shade(fill, 0.75));
                }
                Some(ArmorSlot::Pants) => {
                    poly(vec![at(-0.55, -0.7), at(0.55, -0.7), at(0.55, -0.45), at(-0.55, -0.45)], shade(fill, 0.75));
                    poly(vec![at(-0.55, -0.47), at(0.02, -0.47), at(-0.06, 0.8), at(-0.5, 0.8)], fill);
                    poly(vec![at(-0.02, -0.47), at(0.55, -0.47), at(0.5, 0.8), at(0.06, 0.8)], fill);
                }
                Some(ArmorSlot::Boots) => {
                    poly(vec![at(-0.42, -0.72), at(0.12, -0.72), at(0.12, 0.42), at(-0.42, 0.42)], fill);
                    poly(vec![at(-0.42, 0.3), at(0.5, 0.36), at(0.72, 0.56), at(0.72, 0.74), at(-0.42, 0.74)], fill);
                    poly(vec![at(-0.46, -0.78), at(0.16, -0.78), at(0.16, -0.62), at(-0.46, -0.62)], shade(fill, 0.75));
                }
                None => {}
            }
        }
    }
}

/// A faint outline of what goes in an empty armor slot on the paper doll.
pub fn slot_ghost(p: &Painter, rect: Rect, slot: ArmorSlot) {
    let def = items::ITEMS.iter().find(|d| d.armor().is_some_and(|(s, _)| s == slot) && d.material.as_deref() == Some("iron")).or_else(|| items::ITEMS.iter().find(|d| d.armor().is_some_and(|(s, _)| s == slot)));
    if let Some(d) = def {
        let gray = ItemDef { color: Some(0x5a6066), material: None, ..d.clone() };
        draw(p, rect.shrink(rect.width() * 0.12), &gray, 0.22);
    }
}

/// A two handed weapon fills its set's tile; these are drawn across both halves.
pub fn wide(def: &ItemDef) -> bool {
    def.hands == items::Hands::Two
}

/// Icons for the destruction spells that are not a plain orb: Fire Cast (a jet of flame), Meteor (a burning rock
/// with its tail) and Ice Cone. Returns false for the others.
fn spell_icon(p: &Painter, def: &ItemDef, at: &dyn Fn(f32, f32) -> Pos2, s: f32, alpha: f32) -> bool {
    use sim::items::Spell;
    let sim::items::ItemKind::Spell { spell, .. } = def.kind else { return false };
    match spell {
        Spell::FireCast => {
            // Flames widening from the bottom left to the top right.
            for k in 0..7 {
                let t = k as f32 / 6.0;
                let (x, y) = (-0.7 + t * 1.35, 0.6 - t * 1.15);
                let col = if k < 2 { Color32::from_rgb(255, 240, 180) } else if k < 4 { Color32::from_rgb(255, 170, 60) } else { Color32::from_rgb(230, 80, 30) };
                p.circle_filled(at(x, y), s * (0.1 + 0.16 * t), fade(col, alpha * (1.0 - 0.35 * t)));
            }
            true
        }
        Spell::Meteor => {
            for k in 0..6 {
                let t = k as f32 / 5.0;
                p.circle_filled(at(-0.55 + t * 0.7, -0.55 + t * 0.7), s * (0.06 + 0.12 * t), fade(Color32::from_rgb(255, 150, 50), alpha * (0.3 + 0.5 * t)));
            }
            p.circle_filled(at(0.3, 0.3), s * 0.36, fade(Color32::from_rgb(255, 110, 30), alpha));
            p.circle_filled(at(0.3, 0.3), s * 0.27, fade(Color32::from_rgb(110, 60, 40), alpha));
            p.circle_filled(at(0.22, 0.24), s * 0.08, fade(Color32::from_rgb(255, 200, 90), alpha));
            true
        }
        Spell::IceCone => {
            let pts = vec![at(0.75, -0.75), at(-0.55, 0.2), at(-0.2, 0.55)];
            p.add(engine::egui::Shape::convex_polygon(pts, fade(Color32::from_rgb(150, 220, 255), alpha), Stroke::new(1.2, fade(Color32::from_rgb(40, 90, 140), alpha))));
            p.line_segment([at(0.7, -0.7), at(-0.35, 0.35)], Stroke::new(s * 0.04, fade(Color32::from_rgb(240, 250, 255), alpha)));
            true
        }
        Spell::HealOther | Spell::HealCircle => {
            for (r, a) in [(0.8f32, 0.12f32), (0.6, 0.25), (0.42, 0.55)] {
                p.circle_filled(at(0.0, 0.0), s * r, fade(Color32::from_rgb(130, 255, 150), alpha * a));
            }
            p.circle_filled(at(0.0, 0.0), s * 0.24, fade(Color32::from_rgb(240, 255, 235), alpha));
            grace_mark(p, def, at, s, alpha, Color32::from_rgb(40, 120, 50));
            true
        }
        _ => false,
    }
}

/// The mark on a Grace spell's icon: an arrow for one meant for someone else, a ring for a circle.
fn grace_mark(p: &Painter, def: &ItemDef, at: &dyn Fn(f32, f32) -> Pos2, s: f32, alpha: f32, col: Color32) {
    use sim::items::Spell;
    let sim::items::ItemKind::Spell { spell, .. } = def.kind else { return };
    match spell {
        Spell::HealOther | Spell::WardOther => {
            p.line_segment([at(-0.45, 0.45), at(0.55, -0.55)], Stroke::new(s * 0.07, fade(col, alpha)));
            p.add(engine::egui::Shape::convex_polygon(vec![at(0.7, -0.7), at(0.25, -0.58), at(0.58, -0.25)], fade(col, alpha), Stroke::NONE));
        }
        Spell::HealCircle | Spell::WardCircle => {
            p.circle_stroke(at(0.0, 0.0), s * 0.86, Stroke::new(s * 0.06, fade(col, alpha)));
        }
        _ => {}
    }
}

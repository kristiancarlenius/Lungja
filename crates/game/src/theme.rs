//! Fonts, colors and frames for all UI, in a steampunk style: brass and walnut, ink on parchment, ivory dials.
//!
//! Fonts (see assets/fonts for their licenses):
//! - Alegreya: everyday text, a lively book serif (SIL Open Font License).
//! - IM Fell English SC: headings, Victorian letterpress small capitals (SIL Open Font License).
//! - Special Elite: numbers and readouts, a worn typewriter face (Apache License 2.0).
//! - Cinzel: titles, carved Roman capitals (SIL Open Font License).
//!
//! Windows and panels are parchment in a walnut and brass frame (`window`, `panel`), drawn from the art in
//! assets/ui made by the uiart crate.

use std::sync::{Arc, OnceLock};

use engine::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect, Shape, Stroke, TextStyle, Vec2};
use sim::items::Tier;
use uiart::layout::{FRAME, FRAME_BORDER, FRAME_INSET, PARCHMENT_PX, PLAQUE, PLAQUE_CAP};

/// Polished brass, for text and lines on dark wood or over the world.
pub const BRASS: Color32 = Color32::from_rgb(214, 172, 96);
pub const BRASS_DARK: Color32 = Color32::from_rgb(104, 70, 30);
/// Brass dark enough to read on parchment: headings and labels.
pub const BRASS_INK: Color32 = Color32::from_rgb(120, 78, 18);
/// Ink on parchment.
pub const INK: Color32 = Color32::from_rgb(40, 26, 14);
pub const INK_FADED: Color32 = Color32::from_rgb(112, 86, 58);
/// Red ink, for what matters most (and the compass's north).
pub const OXBLOOD: Color32 = Color32::from_rgb(132, 32, 24);
/// Green ink, for the player's own words and things in hand.
pub const VERDIGRIS: Color32 = Color32::from_rgb(34, 98, 80);
pub const PARCHMENT: Color32 = Color32::from_rgb(232, 214, 172);
pub const IVORY: Color32 = Color32::from_rgb(240, 230, 204);
/// Gaslight: glowing things, highlights while dragging.
pub const AMBER: Color32 = Color32::from_rgb(255, 178, 70);
/// Light text over the world (with a shadow).
pub const LIGHT: Color32 = Color32::from_rgb(244, 230, 200);

pub fn title() -> FontFamily {
    FontFamily::Name("title".into())
}

pub fn heading() -> FontFamily {
    FontFamily::Name("heading".into())
}

pub fn title_font(size: f32) -> FontId {
    FontId::new(size, title())
}

pub fn heading_font(size: f32) -> FontId {
    FontId::new(size, heading())
}

/// An item tier's color, darkened to read as ink on parchment.
pub fn tier_ink(t: Tier) -> Color32 {
    match t {
        Tier::Common => INK,
        Tier::Skilled => Color32::from_rgb(40, 104, 34),
        Tier::Veteran => Color32::from_rgb(30, 74, 150),
        Tier::Expert => Color32::from_rgb(168, 82, 10),
        Tier::Legendary => Color32::from_rgb(110, 36, 150),
    }
}

/// The frame and parchment textures.
struct Skin {
    frame: egui::TextureHandle,
    parchment: egui::TextureHandle,
    plaque: egui::TextureHandle,
}

static SKIN: OnceLock<Skin> = OnceLock::new();

fn load(ctx: &egui::Context, name: &str, bytes: &[u8], wrap: egui::TextureWrapMode) -> egui::TextureHandle {
    let img = image::load_from_memory(bytes).unwrap_or_else(|e| panic!("assets/ui/{name} is not a valid image: {e}")).to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let options = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), wrap_mode: wrap, ..egui::TextureOptions::LINEAR };
    ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), options)
}

/// Installs the fonts, the look and the frame textures. Call once.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    add("alegreya", include_bytes!("../../../assets/fonts/Alegreya-Variable.ttf"));
    add("imfell", include_bytes!("../../../assets/fonts/IMFellEnglishSC-Regular.ttf"));
    add("elite", include_bytes!("../../../assets/fonts/SpecialElite-Regular.ttf"));
    add("cinzel", include_bytes!("../../../assets/fonts/Cinzel-Variable.ttf"));
    // Our fonts first, egui's defaults behind them for symbols they lack.
    let defaults_prop = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let defaults_mono = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    fonts.families.insert(FontFamily::Proportional, [vec!["alegreya".to_string()], defaults_prop.clone()].concat());
    fonts.families.insert(FontFamily::Monospace, [vec!["elite".to_string()], defaults_mono].concat());
    fonts.families.insert(heading(), [vec!["imfell".to_string()], defaults_prop.clone()].concat());
    fonts.families.insert(title(), [vec!["cinzel".to_string()], defaults_prop].concat());
    ctx.set_fonts(fonts);

    let _ = SKIN.set(Skin {
        frame: load(ctx, "frame.png", include_bytes!("../../../assets/ui/frame.png"), egui::TextureWrapMode::ClampToEdge),
        parchment: load(ctx, "parchment.png", include_bytes!("../../../assets/ui/parchment.png"), egui::TextureWrapMode::Repeat),
        plaque: load(ctx, "plaque.png", include_bytes!("../../../assets/ui/plaque.png"), egui::TextureWrapMode::ClampToEdge),
    });

    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(14.0)),
            (TextStyle::Body, FontId::proportional(17.5)),
            (TextStyle::Button, FontId::proportional(17.5)),
            (TextStyle::Heading, FontId::new(25.0, heading())),
            (TextStyle::Monospace, FontId::monospace(15.0)),
        ]
        .into();
        let mut v = egui::Visuals::light();
        v.override_text_color = None;
        v.window_fill = PARCHMENT;
        v.panel_fill = PARCHMENT;
        v.window_stroke = Stroke::new(2.0, BRASS_DARK);
        v.window_corner_radius = CornerRadius::same(4);
        v.menu_corner_radius = CornerRadius::same(3);
        v.window_shadow = egui::Shadow { offset: [4, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(110) };
        v.popup_shadow = egui::Shadow { offset: [3, 4], blur: 10, spread: 0, color: Color32::from_black_alpha(90) };
        v.extreme_bg_color = Color32::from_rgb(246, 236, 210);
        v.text_edit_bg_color = Some(Color32::from_rgb(246, 236, 210));
        v.faint_bg_color = Color32::from_rgb(222, 200, 156);
        v.selection.bg_fill = Color32::from_rgb(132, 40, 28);
        v.selection.stroke = Stroke::new(1.0, IVORY);
        v.hyperlink_color = VERDIGRIS;
        v.warn_fg_color = Color32::from_rgb(150, 90, 10);
        v.error_fg_color = OXBLOOD;
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = PARCHMENT;
        w.noninteractive.weak_bg_fill = PARCHMENT;
        w.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(170, 132, 84));
        w.noninteractive.fg_stroke = Stroke::new(1.0, INK);
        // Buttons are brass plates with ink on them; pressed they go dark with light letters.
        w.inactive.weak_bg_fill = Color32::from_rgb(200, 158, 82);
        w.inactive.bg_fill = Color32::from_rgb(190, 150, 84);
        w.inactive.bg_stroke = Stroke::new(1.0, BRASS_DARK);
        w.inactive.fg_stroke = Stroke::new(1.3, INK);
        w.hovered.weak_bg_fill = Color32::from_rgb(228, 190, 108);
        w.hovered.bg_fill = Color32::from_rgb(222, 182, 104);
        w.hovered.bg_stroke = Stroke::new(1.5, Color32::from_rgb(80, 50, 18));
        w.hovered.fg_stroke = Stroke::new(1.5, INK);
        w.active.weak_bg_fill = Color32::from_rgb(120, 82, 34);
        w.active.bg_fill = Color32::from_rgb(120, 82, 34);
        w.active.bg_stroke = Stroke::new(1.5, Color32::from_rgb(60, 36, 12));
        w.active.fg_stroke = Stroke::new(1.5, IVORY);
        w.open = w.hovered;
        for s in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            s.corner_radius = CornerRadius::same(3);
        }
        style.visuals = v;
        style.spacing.button_padding = Vec2::new(10.0, 4.0);
    });
}

// --- drawing the frames ---------------------------------------------------------------------------------

/// A textured mesh over a grid of x and y edges with matching texture coordinates (nine slices and the like).
fn sliced(tex: egui::TextureId, xs: &[f32], ys: &[f32], us: &[f32], vs: &[f32], tint: Color32) -> Shape {
    let mut m = egui::Mesh::with_texture(tex);
    let cols = xs.len();
    for (y, v) in ys.iter().zip(vs) {
        for (x, u) in xs.iter().zip(us) {
            m.vertices.push(egui::epaint::Vertex { pos: Pos2::new(*x, *y), uv: Pos2::new(*u, *v), color: tint });
        }
    }
    for j in 0..ys.len() - 1 {
        for i in 0..cols - 1 {
            let k = (j * cols + i) as u32;
            let c = cols as u32;
            m.add_triangle(k, k + 1, k + c + 1);
            m.add_triangle(k, k + c + 1, k + c);
        }
    }
    Shape::mesh(m)
}

/// Parchment tiled over a rect, with the edges browned as if by age.
fn parchment(rect: Rect, out: &mut Vec<Shape>) {
    let Some(skin) = SKIN.get() else {
        out.push(Shape::rect_filled(rect, CornerRadius::same(2), PARCHMENT));
        return;
    };
    // One tile spans this many points.
    let tile = PARCHMENT_PX as f32 * 1.25;
    let (u0, v0) = (rect.left() / tile, rect.top() / tile);
    let (u1, v1) = (rect.right() / tile, rect.bottom() / tile);
    out.push(sliced(skin.parchment.id(), &[rect.left(), rect.right()], &[rect.top(), rect.bottom()], &[u0, u1], &[v0, v1], Color32::WHITE));
    // Browned edges: four gradients from the edge inwards.
    let burn = 28.0f32.min(rect.width() / 3.0).min(rect.height() / 3.0);
    let dark = Color32::from_rgba_unmultiplied(96, 56, 20, 70);
    let clear = Color32::from_rgba_unmultiplied(96, 56, 20, 0);
    let inner = rect.shrink(burn);
    let mut m = egui::Mesh::default();
    let quads = [
        ([rect.left_top(), rect.right_top(), inner.right_top(), inner.left_top()]),
        ([rect.right_top(), rect.right_bottom(), inner.right_bottom(), inner.right_top()]),
        ([rect.right_bottom(), rect.left_bottom(), inner.left_bottom(), inner.right_bottom()]),
        ([rect.left_bottom(), rect.left_top(), inner.left_top(), inner.left_bottom()]),
    ];
    for q in quads {
        let k = m.vertices.len() as u32;
        m.colored_vertex(q[0], dark);
        m.colored_vertex(q[1], dark);
        m.colored_vertex(q[2], clear);
        m.colored_vertex(q[3], clear);
        m.add_triangle(k, k + 1, k + 2);
        m.add_triangle(k, k + 2, k + 3);
    }
    out.push(Shape::mesh(m));
}

/// The frame's shapes around `rect` (its outer edge), at `scale` (1 for windows, smaller for little panels).
pub fn frame_shapes(rect: Rect, scale: f32) -> Vec<Shape> {
    let mut out = Vec::new();
    let inset = (FRAME_INSET - 2.0) * scale;
    parchment(rect.shrink(inset), &mut out);
    if let Some(skin) = SKIN.get() {
        let b = FRAME_BORDER * scale;
        let t = FRAME_BORDER / FRAME;
        let (l, r, top, bot) = (rect.left(), rect.right(), rect.top(), rect.bottom());
        out.push(sliced(skin.frame.id(), &[l, l + b, r - b, r], &[top, top + b, bot - b, bot], &[0.0, t, 1.0 - t, 1.0], &[0.0, t, 1.0 - t, 1.0], Color32::WHITE));
    } else {
        out.push(Shape::rect_stroke(rect, CornerRadius::same(6), Stroke::new(6.0 * scale, BRASS_DARK), egui::StrokeKind::Inside));
    }
    out
}

/// A brass name plate centered on `center`, wide enough for `text`, with the text engraved on it. Returns its
/// rect.
pub fn plaque(p: &egui::Painter, center: Pos2, text: &str, font: FontId) -> Rect {
    let galley = p.layout_no_wrap(text.to_string(), font, INK);
    let h = (galley.size().y + 14.0).max(30.0);
    let cap = PLAQUE_CAP * h / PLAQUE.1;
    let w = galley.size().x + cap * 2.0 + 16.0;
    let rect = Rect::from_center_size(center, Vec2::new(w, h));
    if let Some(skin) = SKIN.get() {
        let u = PLAQUE_CAP / PLAQUE.0;
        p.add(sliced(skin.plaque.id(), &[rect.left(), rect.left() + cap, rect.right() - cap, rect.right()], &[rect.top(), rect.bottom()], &[0.0, u, 1.0 - u, 1.0], &[0.0, 1.0], Color32::WHITE));
    } else {
        p.rect_filled(rect, CornerRadius::same(4), BRASS);
    }
    // Engraved: a light edge under dark letters.
    let at = rect.center() - galley.size() / 2.0;
    p.galley_with_override_text_color(at + Vec2::new(0.6, 0.9), galley.clone(), Color32::from_rgba_unmultiplied(255, 230, 170, 120));
    p.galley(at, galley, INK);
    rect
}

/// Text over the world: light letters with a soft dark shadow.
pub fn shadowed(p: &egui::Painter, at: Pos2, anchor: egui::Align2, text: impl ToString, font: FontId, color: Color32) -> Rect {
    let shadow = Color32::from_black_alpha((color.a() as f32 * 0.7) as u8);
    for d in [Vec2::new(1.5, 1.5), Vec2::new(0.0, 1.8), Vec2::new(1.2, 0.0)] {
        p.text(at + d, anchor, text.to_string(), font.clone(), shadow);
    }
    p.text(at, anchor, text.to_string(), font, color)
}

/// Margin inside a frame at `scale`.
fn margin(scale: f32) -> f32 {
    FRAME_BORDER * scale + 6.0
}

/// Wraps contents in a framed parchment panel at `scale` (for dialogs, notes and the like, inside an Area).
pub fn panel<R>(ui: &mut egui::Ui, scale: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let m = margin(scale);
    let screen = ui.ctx().content_rect();
    egui::Frame::NONE
        .inner_margin(egui::Margin::same(m as i8))
        .show(ui, |ui| {
            let bg = ui.painter().with_clip_rect(screen);
            let slot = bg.add(Shape::Noop);
            let r = add(ui);
            bg.set(slot, Shape::Vec(frame_shapes(ui.min_rect().expand(m), scale)));
            r
        })
        .inner
}

/// A window: parchment in the walnut and brass frame, its title on a brass plate across the top edge and a
/// brass knob to close it. Centered on the screen. Returns None when closed.
pub fn window<R>(ctx: &egui::Context, title: &str, open: &mut bool, add: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
    if !*open {
        return None;
    }
    let m = margin(1.0);
    let top = 22.0;
    let screen = ctx.content_rect();
    let rect_id = egui::Id::unique(("window rect", title));
    let shown = egui::Window::new(title)
        .id(egui::Id::unique(("window", title)))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(egui::Frame::NONE.inner_margin(egui::Margin { left: m as i8, right: m as i8, top: (m + top) as i8, bottom: m as i8 }))
        .show(ctx, |ui| {
            let bg = ui.painter().with_clip_rect(screen);
            let slot = bg.add(Shape::Noop);
            let r = add(ui);
            let outer = Rect::from_min_max(ui.min_rect().min - Vec2::new(m, m + top), ui.min_rect().max + Vec2::splat(m));
            let mut shapes = frame_shapes(outer, 1.0);
            // A dark shadow under the whole frame.
            shapes.insert(0, Shape::rect_filled(outer.translate(Vec2::new(5.0, 8.0)).expand(2.0), CornerRadius::same(12), Color32::from_black_alpha(80)));
            bg.set(slot, Shape::Vec(shapes));
            plaque(&bg, Pos2::new(outer.center().x, outer.top() + 14.0), title, heading_font(24.0));
            ctx.data_mut(|d| d.insert_temp(rect_id, outer));
            r
        });
    // The close knob, on the frame's top right corner.
    if let Some(outer) = ctx.data(|d| d.get_temp::<Rect>(rect_id)) {
        let c = outer.right_top() + Vec2::new(-26.0, 26.0);
        egui::Area::new(egui::Id::unique(("window close", title))).order(egui::Order::Foreground).fixed_pos(c - Vec2::splat(13.0)).show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::click());
            let p = ui.painter();
            let hot = resp.hovered();
            p.circle_filled(r.center() + Vec2::new(1.0, 2.0), 12.0, Color32::from_black_alpha(90));
            p.circle_filled(r.center(), 12.0, if hot { Color32::from_rgb(150, 46, 30) } else { Color32::from_rgb(112, 34, 24) });
            p.circle_stroke(r.center(), 12.0, Stroke::new(2.5, BRASS));
            p.circle_stroke(r.center(), 9.5, Stroke::new(1.0, BRASS_DARK));
            let d = 4.5;
            for (a, b) in [(Vec2::new(-d, -d), Vec2::new(d, d)), (Vec2::new(-d, d), Vec2::new(d, -d))] {
                p.line_segment([r.center() + a, r.center() + b], Stroke::new(2.2, IVORY));
            }
            if resp.clicked() {
                *open = false;
            }
        });
    }
    shown.and_then(|s| s.inner)
}

/// A heading in a window: engraved capitals in dark brass.
pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(heading_font(20.0)).color(BRASS_INK));
}

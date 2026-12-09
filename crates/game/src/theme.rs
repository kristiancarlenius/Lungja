//! Fonts and colors for all UI: bronze, dark glass and teal light, to match the HUD art.
//!
//! Fonts (SIL Open Font License, see assets/fonts/OFL-*.txt):
//! - Rajdhani: everyday text, a narrow technical sans.
//! - Share Tech Mono: numbers and readouts.
//! - Cinzel: titles, carved Roman capitals.

use std::sync::Arc;

use engine::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle};

pub const BRONZE: Color32 = Color32::from_rgb(196, 140, 78);
pub const BRONZE_DARK: Color32 = Color32::from_rgb(92, 60, 32);
pub const TEAL: Color32 = Color32::from_rgb(120, 240, 230);
pub const TEAL_DIM: Color32 = Color32::from_rgb(70, 150, 150);
pub const GLASS: Color32 = Color32::from_rgb(10, 18, 20);
pub const TEXT: Color32 = Color32::from_rgb(232, 224, 210);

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

/// Installs the fonts and the look. Call once.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    add("rajdhani", include_bytes!("../../../assets/fonts/Rajdhani-SemiBold.ttf"));
    add("rajdhani-bold", include_bytes!("../../../assets/fonts/Rajdhani-Bold.ttf"));
    add("sharetech", include_bytes!("../../../assets/fonts/ShareTechMono-Regular.ttf"));
    add("cinzel", include_bytes!("../../../assets/fonts/Cinzel-Variable.ttf"));
    // Our fonts first, egui's defaults behind them for symbols they lack.
    let defaults_prop = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let defaults_mono = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    fonts.families.insert(FontFamily::Proportional, [vec!["rajdhani".to_string()], defaults_prop.clone()].concat());
    fonts.families.insert(FontFamily::Monospace, [vec!["sharetech".to_string()], defaults_mono].concat());
    fonts.families.insert(heading(), [vec!["rajdhani-bold".to_string()], defaults_prop.clone()].concat());
    fonts.families.insert(title(), [vec!["cinzel".to_string()], defaults_prop].concat());
    ctx.set_fonts(fonts);

    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(13.0)),
            (TextStyle::Body, FontId::proportional(16.5)),
            (TextStyle::Button, FontId::proportional(17.0)),
            (TextStyle::Heading, FontId::new(24.0, heading())),
            (TextStyle::Monospace, FontId::monospace(15.0)),
        ]
        .into();
        let v = &mut style.visuals;
        v.dark_mode = true;
        v.override_text_color = Some(TEXT);
        v.window_fill = Color32::from_rgba_unmultiplied(12, 16, 18, 240);
        v.panel_fill = GLASS;
        v.window_stroke = Stroke::new(1.5, BRONZE_DARK);
        v.window_corner_radius = CornerRadius::same(6);
        v.extreme_bg_color = Color32::from_rgb(6, 10, 12);
        v.faint_bg_color = Color32::from_rgb(18, 24, 26);
        v.selection.bg_fill = Color32::from_rgb(30, 90, 90);
        v.selection.stroke = Stroke::new(1.0, TEAL);
        v.hyperlink_color = TEAL;
        let w = &mut v.widgets;
        w.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(60, 48, 36));
        w.inactive.weak_bg_fill = Color32::from_rgb(34, 30, 26);
        w.inactive.bg_fill = Color32::from_rgb(34, 30, 26);
        w.inactive.bg_stroke = Stroke::new(1.0, BRONZE_DARK);
        w.hovered.weak_bg_fill = Color32::from_rgb(60, 44, 28);
        w.hovered.bg_fill = Color32::from_rgb(60, 44, 28);
        w.hovered.bg_stroke = Stroke::new(1.5, BRONZE);
        w.active.weak_bg_fill = Color32::from_rgb(30, 90, 90);
        w.active.bg_fill = Color32::from_rgb(30, 90, 90);
        w.active.bg_stroke = Stroke::new(1.5, TEAL);
        for s in [&mut w.inactive, &mut w.hovered, &mut w.active] {
            s.corner_radius = CornerRadius::same(3);
        }
    });
}

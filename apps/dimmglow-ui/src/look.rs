//! Colours, letters and sizes. The controls are grey: the only colour is the one of the LEDs.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Shadow,
    Stroke, TextStyle, Theme, Visuals, epaint::text::VariationCoords, vec2,
};

pub const RADIUS: CornerRadius = CornerRadius::same(4);

pub struct Palette {
    /// Inside the PC, behind the modules.
    pub case: Color32,
    pub case_ink: Color32,
    pub slot: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub line: Color32,
    pub hover: Color32,
}

const fn hex(rgb: u32) -> Color32 {
    let [_, red, green, blue] = rgb.to_be_bytes();
    Color32::from_rgb(red, green, blue)
}

pub static LIGHT: Palette = Palette {
    case: hex(0x262b3a),
    case_ink: hex(0xc5cad6),
    slot: hex(0x1b1f2b),
    panel: hex(0xf2f3f5),
    raised: hex(0xffffff),
    ink: hex(0x1b2030),
    muted: hex(0x596073),
    line: hex(0xcfd3d9),
    hover: hex(0xe5e7eb),
};

pub static DARK: Palette = Palette {
    case: hex(0x1d2130),
    case_ink: hex(0xc5cad6),
    slot: hex(0x141722),
    panel: hex(0x2e3444),
    raised: hex(0x3a4154),
    ink: hex(0xf0f2f5),
    muted: hex(0xaeb5c3),
    line: hex(0x4a5267),
    hover: hex(0x394053),
};

/// The aluminium of the modules, from its edge.
pub const METAL: [Color32; 2] = [hex(0x7c8391), hex(0xb4bac4)];

pub fn palette(ui: &egui::Ui) -> &'static Palette {
    of(Theme::from_dark_mode(ui.visuals().dark_mode))
}

fn of(theme: Theme) -> &'static Palette {
    match theme {
        Theme::Light => &LIGHT,
        Theme::Dark => &DARK,
    }
}

/// The letters of the buttons and of the headings.
pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}

/// Gives the window its colours and its letters. The `font` has to be variable in weight.
pub fn install(ctx: &egui::Context, font: Option<Vec<u8>>) {
    ctx.set_fonts(fonts(font));
    for theme in [Theme::Light, Theme::Dark] {
        ctx.set_visuals_of(theme, visuals(theme));
    }
    ctx.all_styles_mut(|style| {
        for (text, size) in [
            (TextStyle::Body, 15.0),
            (TextStyle::Button, 15.0),
            (TextStyle::Small, 13.0),
            (TextStyle::Monospace, 14.0),
        ] {
            style.text_styles.insert(text, FontId::proportional(size));
        }
        style.text_styles.insert(TextStyle::Heading, strong(24.0));
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.spacing.button_padding = vec2(12.0, 6.0);
        style.spacing.slider_width = 268.0;
        style.spacing.slider_rail_height = 6.0;
        style.interaction.selectable_labels = false;
    });
}

fn fonts(font: Option<Vec<u8>>) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let mut strong = fonts.families[&FontFamily::Proportional].clone();
    if let Some(bytes) = font {
        for (name, weight) in [("regular", 400.0), ("strong", 600.0)] {
            let data = FontData::from_owned(bytes.clone()).tweak(FontTweak {
                coords: VariationCoords::new([(b"wght", weight)]),
                // Its letters stand too high in their line.
                y_offset_factor: 0.1,
                ..FontTweak::default()
            });
            fonts.font_data.insert(name.into(), Arc::new(data));
        }
        let regular = fonts.families.entry(FontFamily::Proportional).or_default();
        regular.insert(0, "regular".into());
        strong.insert(0, "strong".into());
    }
    let family = FontFamily::Name("strong".into());
    fonts.families.insert(family, strong);
    fonts
}

fn visuals(theme: Theme) -> Visuals {
    let palette = of(theme);
    let mut visuals = theme.default_visuals();
    visuals.panel_fill = palette.panel;
    visuals.window_fill = palette.panel;
    visuals.window_stroke = Stroke::new(1.0, palette.line);
    visuals.popup_shadow = Shadow::NONE;
    visuals.extreme_bg_color = palette.raised;
    visuals.weak_text_color = Some(palette.muted);
    visuals.slider_trailing_fill = true;
    let widgets = &mut visuals.widgets;
    for widget in [
        &mut widgets.noninteractive,
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        widget.bg_fill = palette.line;
        widget.weak_bg_fill = Color32::TRANSPARENT;
        widget.bg_stroke = Stroke::new(1.0, palette.line);
        widget.fg_stroke = Stroke::new(1.0, palette.ink);
        widget.corner_radius = RADIUS;
        widget.expansion = 0.0;
    }
    widgets.hovered.weak_bg_fill = palette.hover;
    // Also what shows where the keyboard is.
    widgets.active.bg_stroke = Stroke::new(2.0, palette.ink);
    visuals
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The contrast of two colours, from 1 to 21, as WCAG 2 defines it.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let light = |color: Color32| {
            let [red, green, blue, _] = egui::Rgba::from(color).to_array();
            0.2126 * red + 0.7152 * green + 0.0722 * blue + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    #[test]
    fn every_text_can_be_read() {
        for palette in [&LIGHT, &DARK] {
            for (ink, paper) in [
                (palette.ink, palette.panel),
                (palette.ink, palette.raised),
                (palette.ink, palette.hover),
                (palette.muted, palette.panel),
                (palette.panel, palette.ink),
                (palette.case_ink, palette.case),
            ] {
                let contrast = contrast(ink, paper);
                assert!(contrast >= 4.5, "{ink:?} on {paper:?}: {contrast}");
            }
        }
    }

    #[test]
    fn strong_letters_exist_without_the_system_font() {
        let family = FontFamily::Name("strong".into());
        let plain = fonts(None);
        assert_eq!(
            plain.families[&family],
            plain.families[&FontFamily::Proportional]
        );
        let with_font = fonts(Some(vec![1]));
        assert_eq!(with_font.families[&family][0], "strong");
        assert_eq!(with_font.families[&FontFamily::Proportional][0], "regular");
        for (name, weight) in [("regular", 400.0), ("strong", 600.0)] {
            let tweak = &with_font.font_data[name].tweak;
            let coords = VariationCoords::new([(b"wght", weight)]);
            assert_eq!((&tweak.coords, tweak.y_offset_factor), (&coords, 0.1));
        }
        // What the system font does not have comes from the others.
        assert_eq!(with_font.families[&family][1..], plain.families[&family]);
    }

    #[test]
    fn both_themes_use_their_palette() {
        let ctx = egui::Context::default();
        install(&ctx, None);
        for theme in [Theme::Light, Theme::Dark] {
            let style = ctx.style_of(theme);
            assert_eq!(style.visuals.panel_fill, of(theme).panel);
            assert_eq!(
                style.visuals.widgets.inactive.fg_stroke.color,
                of(theme).ink
            );
            assert_eq!(style.text_styles[&TextStyle::Heading], strong(24.0));
        }
        let family = FontFamily::Name("strong".into());
        assert_eq!(strong(24.0), FontId::new(24.0, family));
    }
}

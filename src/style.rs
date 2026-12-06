use eframe::egui::{self, Color32, Frame, Margin, RichText, Stroke};
pub const PURPLE: Color32 = Color32::from_rgb(125, 75, 224);
pub const GREEN: Color32 = Color32::from_rgb(65, 190, 126);
pub const AMBER: Color32 = Color32::from_rgb(230, 176, 81);
pub fn icon() -> egui::IconData {
    egui::IconData {
        rgba: include_bytes!("../assets/cube-64.rgba").to_vec(),
        width: 64,
        height: 64,
    }
}
pub fn fonts_for_language(ctx: &egui::Context, language: crate::i18n::Language) {
    #[cfg(windows)]
    {
        use crate::i18n::Language;
        let win = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
        let dir = std::path::PathBuf::from(win).join("Fonts");
        let mut fonts = egui::FontDefinitions::default();
        let primary = match language {
            Language::Chinese => &["msyh.ttc", "simsun.ttc"][..],
            Language::Japanese => &["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc"][..],
            Language::Korean => &["malgun.ttf", "gulim.ttc"][..],
            Language::Thai => &["leelawui.ttf", "tahoma.ttf"][..],
            _ => &["segoeui.ttf"][..],
        };
        // Language-specific CJK faces precede other fallback faces.
        let candidates = primary.iter().copied().chain([
            "segoeui.ttf",
            "arial.ttf",
            "tahoma.ttf",
            "consola.ttf",
            "cour.ttf",
            "msyh.ttc",
            "meiryo.ttc",
            "malgun.ttf",
            "leelawui.ttf",
        ]);
        let mut loaded = Vec::new();
        for file in candidates {
            if loaded.iter().any(|name: &String| name == file) {
                continue;
            }
            if let Ok(bytes) = std::fs::read(dir.join(file)) {
                fonts
                    .font_data
                    .insert(file.to_owned(), egui::FontData::from_owned(bytes).into());
                loaded.push(file.to_owned());
            }
        }
        let family = fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default();
        for name in loaded.iter().rev() {
            family.insert(0, name.clone());
        }
        let mono = fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default();
        for name in ["consola.ttf", "cour.ttf"] {
            if loaded.iter().any(|f| f == name) {
                mono.push(name.to_owned());
            }
        }
        for name in loaded {
            if !mono.contains(&name) {
                mono.push(name);
            }
        }
        ctx.set_fonts(fonts);
    }
    #[cfg(not(windows))]
    {
        let _ = language;
        let mut fonts = egui::FontDefinitions::empty();
        for (name, path, family) in [
            (
                "sans",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                egui::FontFamily::Proportional,
            ),
            (
                "mono",
                "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
                egui::FontFamily::Monospace,
            ),
        ] {
            if let Ok(bytes) = std::fs::read(path) {
                fonts
                    .font_data
                    .insert(name.into(), egui::FontData::from_owned(bytes).into());
                fonts.families.entry(family).or_default().push(name.into());
            }
        }
        ctx.set_fonts(fonts);
    }
}
pub fn apply(ctx: &egui::Context, dark: bool) {
    let mut s = (*ctx.style()).clone();
    let mut v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    let (bg, surface, border, text, subtle) = if dark {
        (
            Color32::from_rgb(20, 19, 30),
            Color32::from_rgb(31, 30, 44),
            Color32::from_rgb(58, 54, 76),
            Color32::from_rgb(239, 236, 250),
            Color32::from_rgb(42, 40, 58),
        )
    } else {
        (
            Color32::from_rgb(245, 243, 250),
            Color32::WHITE,
            Color32::from_rgb(216, 210, 231),
            Color32::from_rgb(33, 28, 47),
            Color32::from_rgb(236, 232, 245),
        )
    };
    v.panel_fill = bg;
    v.window_fill = surface;
    v.extreme_bg_color = bg;
    v.faint_bg_color = subtle;
    v.override_text_color = Some(text);
    v.selection.bg_fill = PURPLE;
    v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    for w in [&mut v.widgets.inactive, &mut v.widgets.noninteractive] {
        w.bg_fill = surface;
        w.weak_bg_fill = surface;
        w.bg_stroke = Stroke::new(1.0_f32, border);
        w.corner_radius = egui::CornerRadius::same(7);
        w.fg_stroke = Stroke::new(1.0_f32, text);
    }
    v.widgets.hovered.bg_fill = subtle;
    v.widgets.hovered.weak_bg_fill = subtle;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, PURPLE);
    v.widgets.hovered.corner_radius = egui::CornerRadius::same(7);
    v.widgets.active.bg_fill = PURPLE;
    v.widgets.active.weak_bg_fill = PURPLE;
    v.widgets.active.corner_radius = egui::CornerRadius::same(7);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    s.visuals = v;
    s.spacing.item_spacing = egui::vec2(9.0, 7.0);
    s.spacing.button_padding = egui::vec2(12.0, 6.0);
    s.spacing.interact_size.y = 32.0;
    for (kind, size) in [
        (egui::TextStyle::Heading, 27.0),
        (egui::TextStyle::Body, 15.0),
        (egui::TextStyle::Button, 15.0),
        (egui::TextStyle::Small, 12.0),
        (egui::TextStyle::Monospace, 14.0),
    ] {
        let family = if kind == egui::TextStyle::Monospace {
            egui::FontFamily::Monospace
        } else {
            egui::FontFamily::Proportional
        };
        s.text_styles.insert(kind, egui::FontId::new(size, family));
    }
    ctx.set_style(s);
}
pub fn card(ui: &egui::Ui) -> Frame {
    Frame::new()
        .fill(ui.visuals().window_fill())
        .stroke(Stroke::new(
            1.0_f32,
            ui.visuals().widgets.inactive.bg_stroke.color,
        ))
        .corner_radius(10)
        .inner_margin(Margin::same(12))
}
pub fn title(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).size(27.0).strong());
    ui.label(RichText::new(subtitle).weak().size(14.0));
    ui.add_space(5.0);
}
pub fn metric(ui: &mut egui::Ui, label: &str, value: &str, detail: &str) {
    full_card(ui, |ui| {
        ui.label(RichText::new(label).weak().size(13.0));
        ui.label(RichText::new(value).size(25.0).strong());
        ui.label(RichText::new(detail).weak().size(12.0));
    });
}
pub fn primary(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).color(Color32::WHITE).strong())
        .fill(PURPLE)
        .min_size(egui::vec2(135.0, 38.0))
}
pub fn cube(ui: &mut egui::Ui, size: f32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let p = |x: f32, y: f32| r.min + egui::vec2(x * size / 64.0, y * size / 64.0);
    for (points, color) in [
        (
            vec![p(32., 3.), p(59., 18.), p(32., 33.), p(5., 18.)],
            Color32::from_rgb(184, 143, 255),
        ),
        (
            vec![p(5., 18.), p(32., 33.), p(32., 61.), p(5., 46.)],
            Color32::from_rgb(119, 65, 215),
        ),
        (
            vec![p(32., 33.), p(59., 18.), p(59., 46.), p(32., 61.)],
            Color32::from_rgb(148, 85, 242),
        ),
        (
            vec![p(32., 10.), p(46., 18.), p(32., 26.), p(18., 18.)],
            Color32::from_rgb(33, 25, 55),
        ),
    ] {
        ui.painter()
            .add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
    }
}

pub fn full_card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let width = (ui.available_width() - 26.0).max(0.0);
    card(ui)
        .show(ui, |ui| {
            ui.set_min_width(width);
            ui.set_max_width(width);
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            add(ui)
        })
        .inner
}
pub fn danger(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).color(Color32::WHITE))
        .fill(Color32::from_rgb(151, 57, 74))
}
pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).strong().size(18.0));
}

#[cfg(windows)]
pub fn admin_button(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    let r = ui.add_enabled(enabled, egui::Button::new(format!("    {text}")));
    let x = r.rect.left() + 8.0;
    let y = r.rect.center().y - 7.0;
    let p = |a: f32, b: f32| egui::pos2(x + a, y + b);
    ui.painter().add(egui::Shape::convex_polygon(
        vec![p(0., 0.), p(7., 0.), p(7., 14.), p(2., 10.), p(0., 6.)],
        Color32::from_rgb(44, 118, 210),
        Stroke::NONE,
    ));
    ui.painter().add(egui::Shape::convex_polygon(
        vec![p(7., 0.), p(14., 0.), p(14., 6.), p(12., 10.), p(7., 14.)],
        Color32::from_rgb(243, 193, 52),
        Stroke::NONE,
    ));
    r
}

pub fn confirmation_frame(ctx: &egui::Context) -> Frame {
    Frame::popup(&ctx.style())
        .fill(ctx.style().visuals.window_fill())
        .inner_margin(Margin::same(24))
        .corner_radius(12)
        .stroke(Stroke::new(
            1.0_f32,
            ctx.style().visuals.widgets.inactive.bg_stroke.color,
        ))
}

pub fn singleline(text: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).margin(Margin::symmetric(8, 5))
}
pub fn multiline(text: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    egui::TextEdit::multiline(text).margin(Margin::symmetric(8, 5))
}

#[cfg(test)]
mod confirmation_tests {
    use super::*;
    #[test]
    fn confirmation_has_padding_on_all_sides() {
        let ctx = egui::Context::default();
        let frame = confirmation_frame(&ctx);
        assert_eq!(frame.inner_margin, Margin::same(24));
    }
}

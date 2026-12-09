use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, Margin, Rounding, Stroke, Vec2};

pub const BG_DEEP: Color32 = Color32::from_rgb(13, 17, 23);
pub const BG_PANEL: Color32 = Color32::from_rgb(17, 22, 31);
pub const BG_CARD: Color32 = Color32::from_rgb(22, 29, 40);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(31, 41, 55);
pub const BG_HOVER: Color32 = Color32::from_rgb(40, 52, 70);

pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(44, 55, 72);
pub const ACCENT: Color32 = Color32::from_rgb(56, 189, 248);
pub const PRIMARY: Color32 = Color32::from_rgb(37, 99, 235);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(230, 237, 243);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(139, 148, 158);

pub const SUCCESS: Color32 = Color32::from_rgb(34, 197, 94);
pub const WARNING: Color32 = Color32::from_rgb(245, 158, 11);
pub const DANGER: Color32 = Color32::from_rgb(239, 68, 68);
pub const YELLOW: Color32 = Color32::from_rgb(250, 204, 21);

pub fn apply_theme(ctx: &egui::Context) {
    install_cjk_fallback_font(ctx);
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(10.0, 6.0);
    style.spacing.window_margin = Margin::same(12.0);
    style.spacing.slider_width = 180.0;

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG_DEEP;
    visuals.window_fill = BG_CARD;
    visuals.extreme_bg_color = BG_DEEP;
    visuals.faint_bg_color = BG_PANEL;
    visuals.code_bg_color = BG_ELEVATED;

    visuals.selection.bg_fill = PRIMARY;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.hyperlink_color = ACCENT;

    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.weak_bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.rounding = Rounding::same(6.0);

    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.weak_bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = Rounding::same(6.0);

    visuals.widgets.hovered.bg_fill = BG_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    visuals.widgets.hovered.rounding = Rounding::same(6.0);

    visuals.widgets.active.bg_fill = PRIMARY;
    visuals.widgets.active.weak_bg_fill = PRIMARY;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    visuals.widgets.active.rounding = Rounding::same(6.0);

    visuals.window_rounding = Rounding::same(10.0);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);

    style.visuals = visuals;
    ctx.set_style(style);
}

/// Adds a CJK font as fallback so profile names like "常规游戏配置" render.
fn install_cjk_fallback_font(ctx: &egui::Context) {
    const CANDIDATES: &[(&str, u32)] = &[
        ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 2),
        ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
        ("/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc", 2),
        ("/usr/share/fonts/noto-cjk/NotoSansCJK-Medium.ttc", 2),
        ("/usr/share/fonts/wenquanyi/wqy-zenhei/wqy-zenhei.ttc", 0),
        ("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc", 0),
        ("/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc", 0),
    ];
    let mut fonts = FontDefinitions::default();
    if let Some((bytes, index)) = CANDIDATES
        .iter()
        .find_map(|(path, idx)| std::fs::read(path).ok().map(|b| (b, *idx)))
    {
        let mut data = FontData::from_owned(bytes);
        data.index = index;
        fonts.font_data.insert("cjk".into(), data);
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts.families.entry(family).or_default().push("cjk".into());
        }
    }
    ctx.set_fonts(fonts);
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::same(14.0))
}

pub fn subcard_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(BG_PANEL)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::same(10.0))
}

pub fn section_header(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.vertical(|ui| {
        ui.label(
            egui::RichText::new(title)
                .size(16.0)
                .strong()
                .color(TEXT_PRIMARY),
        );
        if !subtitle.is_empty() {
            ui.label(egui::RichText::new(subtitle).size(12.0).color(TEXT_MUTED));
        }
    });
    ui.add_space(4.0);
}

pub fn pill_button(ui: &mut egui::Ui, selected: bool, label: &str) -> egui::Response {
    let fill = if selected { PRIMARY } else { BG_ELEVATED };
    let stroke = if selected {
        Stroke::new(1.0_f32, ACCENT)
    } else {
        Stroke::new(1.0_f32, BORDER_SUBTLE)
    };
    let text_color = if selected { Color32::WHITE } else { TEXT_PRIMARY };
    ui.add(
        egui::Button::new(egui::RichText::new(label).color(text_color).size(12.5))
            .fill(fill)
            .stroke(stroke)
            .rounding(Rounding::same(6.0)),
    )
}

pub fn primary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(
            egui::RichText::new(label)
                .color(Color32::WHITE)
                .strong()
                .size(13.0),
        )
        .fill(PRIMARY)
        .stroke(Stroke::new(1.0_f32, ACCENT))
        .rounding(Rounding::same(6.0)),
    )
}

pub fn danger_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(egui::RichText::new(label).color(DANGER).size(12.0))
            .fill(Color32::from_rgb(45, 20, 24))
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(120, 40, 45)))
            .rounding(Rounding::same(6.0)),
    )
}

pub fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    let bg = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 28);
    let border = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 110);
    egui::Frame::none()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .rounding(Rounding::same(12.0))
        .inner_margin(Margin::symmetric(8.0, 3.0))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).color(color).size(11.5).strong());
        });
}

/// Renders a row of mutually exclusive pill buttons.
pub fn segmented_pills<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        for (opt, label) in options {
            let selected = *value == *opt;
            if pill_button(ui, selected, label).clicked() && !selected {
                *value = *opt;
                changed = true;
            }
        }
    });
    changed
}

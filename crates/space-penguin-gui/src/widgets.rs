use std::collections::HashSet;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Stroke, Vec2};
use space_penguin_core::model::{
    ButtonAction, ButtonMapping, CircularityMode, ControllerCapabilities, CurvePoint,
    ForceFeedback, LedMode, LightingConfig, PhysicalButton, StickConfig, TriggerConfig,
};

use crate::theme::{
    ACCENT, BG_DEEP, BG_ELEVATED, BG_PANEL, BORDER_SUBTLE, DANGER, PRIMARY, SUCCESS, TEXT_MUTED,
    TEXT_PRIMARY, WARNING, YELLOW,
};

/// Interactive response curve editor with draggable control points and quick presets.
pub fn draw_curve_editor(ui: &mut egui::Ui, id_prefix: &str, curve: &mut Vec<CurvePoint>) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Response Curve").strong().size(13.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if curve.len() == 4 {
                if ui.small_button("Delayed").clicked() {
                    curve[0] = CurvePoint { x: 0, y: 0 };
                    curve[1] = CurvePoint { x: 35, y: 15 };
                    curve[2] = CurvePoint { x: 75, y: 55 };
                    curve[3] = CurvePoint { x: 100, y: 100 };
                }
                if ui.small_button("Precision").clicked() {
                    curve[0] = CurvePoint { x: 0, y: 0 };
                    curve[1] = CurvePoint { x: 25, y: 14 };
                    curve[2] = CurvePoint { x: 65, y: 78 };
                    curve[3] = CurvePoint { x: 100, y: 100 };
                }
                if ui.small_button("Aggressive").clicked() {
                    curve[0] = CurvePoint { x: 0, y: 0 };
                    curve[1] = CurvePoint { x: 20, y: 40 };
                    curve[2] = CurvePoint { x: 60, y: 82 };
                    curve[3] = CurvePoint { x: 100, y: 100 };
                }
                if ui.small_button("Linear").clicked() {
                    curve[0] = CurvePoint { x: 0, y: 0 };
                    curve[1] = CurvePoint { x: 33, y: 33 };
                    curve[2] = CurvePoint { x: 66, y: 66 };
                    curve[3] = CurvePoint { x: 100, y: 100 };
                }
            }
        });
    });

    let size = Vec2::new(ui.available_width().clamp(210.0, 340.0), 165.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, Rounding::same(8.0), BG_DEEP);
    painter.rect_stroke(
        rect,
        Rounding::same(8.0),
        Stroke::new(1.0_f32, BORDER_SUBTLE),
    );

    let pad = 14.0;
    let inner = Rect::from_min_max(
        Pos2::new(rect.left() + pad, rect.top() + pad),
        Pos2::new(rect.right() - pad, rect.bottom() - pad),
    );

    let to_screen = |x: u8, y: u8| -> Pos2 {
        let nx = (x as f32 / 100.0).clamp(0.0, 1.0);
        let ny = (y as f32 / 100.0).clamp(0.0, 1.0);
        Pos2::new(
            inner.left() + nx * inner.width(),
            inner.bottom() - ny * inner.height(),
        )
    };

    // Gridlines at 25%, 50%, 75%
    for pct in [25u8, 50, 75] {
        let p = to_screen(pct, pct);
        painter.line_segment(
            [Pos2::new(p.x, inner.top()), Pos2::new(p.x, inner.bottom())],
            Stroke::new(1.0_f32, Color32::from_gray(32)),
        );
        painter.line_segment(
            [Pos2::new(inner.left(), p.y), Pos2::new(inner.right(), p.y)],
            Stroke::new(1.0_f32, Color32::from_gray(32)),
        );
    }

    // 1:1 linear reference diagonal
    painter.line_segment(
        [to_screen(0, 0), to_screen(100, 100)],
        Stroke::new(1.0_f32, Color32::from_gray(55)),
    );

    if curve.len() >= 2 {
        let screen_pts: Vec<Pos2> = curve.iter().map(|p| to_screen(p.x, p.y)).collect();

        // Subtle area fill under curve
        for pair in screen_pts.windows(2) {
            let poly = vec![
                pair[0],
                pair[1],
                Pos2::new(pair[1].x, inner.bottom()),
                Pos2::new(pair[0].x, inner.bottom()),
            ];
            painter.add(egui::Shape::convex_polygon(
                poly,
                Color32::from_rgba_unmultiplied(56, 189, 248, 24),
                Stroke::NONE,
            ));
        }

        painter.add(egui::Shape::line(
            screen_pts.clone(),
            Stroke::new(2.5_f32, ACCENT),
        ));

        // Interactive draggable control points for interior points
        let len = curve.len();
        for idx in 0..len {
            let pt_pos = to_screen(curve[idx].x, curve[idx].y);
            let is_interior = idx > 0 && idx + 1 < len;
            let hit_rect = Rect::from_center_size(pt_pos, Vec2::splat(18.0));
            let resp = ui.interact(
                hit_rect,
                egui::Id::new((id_prefix, "curve_pt", idx)),
                if is_interior {
                    Sense::drag()
                } else {
                    Sense::hover()
                },
            );

            if is_interior && resp.dragged() {
                if let Some(pointer) = resp.interact_pointer_pos() {
                    let nx = ((pointer.x - inner.left()) / inner.width()).clamp(0.0, 1.0);
                    let ny = ((inner.bottom() - pointer.y) / inner.height()).clamp(0.0, 1.0);
                    let min_x = curve[idx - 1].x;
                    let max_x = curve[idx + 1].x;
                    curve[idx].x = ((nx * 100.0).round() as u8).clamp(min_x, max_x);
                    curve[idx].y = (ny * 100.0).round() as u8;
                }
            }

            let radius = if resp.hovered() || resp.dragged() {
                6.5
            } else if is_interior {
                5.0
            } else {
                3.5
            };
            let fill = if is_interior { YELLOW } else { ACCENT };
            painter.circle_filled(pt_pos, radius, fill);
            painter.circle_stroke(pt_pos, radius, Stroke::new(1.5_f32, BG_DEEP));

            if is_interior && (resp.hovered() || resp.dragged()) {
                painter.text(
                    Pos2::new(pt_pos.x, pt_pos.y - 12.0),
                    Align2::CENTER_BOTTOM,
                    format!("{}%, {}%", curve[idx].x, curve[idx].y),
                    FontId::proportional(11.0),
                    TEXT_PRIMARY,
                );
            }
        }
    }

    // Fine-tune numeric controls for interior points
    let len = curve.len();
    if len > 2 {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for idx in 1..len.saturating_sub(1) {
                let min_x = curve[idx - 1].x;
                let max_x = curve[idx + 1].x;
                ui.label(egui::RichText::new(format!("P{idx}:")).color(TEXT_MUTED).size(12.0));
                ui.add(
                    egui::DragValue::new(&mut curve[idx].x)
                        .range(min_x..=max_x)
                        .prefix("X ")
                        .suffix("%"),
                );
                ui.add(
                    egui::DragValue::new(&mut curve[idx].y)
                        .range(0..=100)
                        .prefix("Y ")
                        .suffix("%"),
                );
            }
        });
    }
}

/// Visualizes stick inner/outer deadzone and anti-deadzone inside a circular or square gate.
pub fn draw_stick_visualizer(ui: &mut egui::Ui, stick: &StickConfig) {
    let size = Vec2::splat(132.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);

    let center = rect.center();
    let max_r = rect.width() * 0.44;

    painter.rect_filled(rect, Rounding::same(8.0), BG_DEEP);
    painter.rect_stroke(rect, Rounding::same(8.0), Stroke::new(1.0_f32, BORDER_SUBTLE));

    // Gate outline (Radial vs Square)
    match stick.circularity {
        CircularityMode::Radial => {
            painter.circle_filled(center, max_r, BG_PANEL);
            painter.circle_stroke(center, max_r, Stroke::new(1.5_f32, BORDER_SUBTLE));
        }
        CircularityMode::Square => {
            let sq = Rect::from_center_size(center, Vec2::splat(max_r * 2.0));
            painter.rect_filled(sq, Rounding::same(4.0), BG_PANEL);
            painter.rect_stroke(sq, Rounding::same(4.0), Stroke::new(1.5_f32, BORDER_SUBTLE));
        }
    }

    // Outer deadzone boundary
    let outer_r = max_r * (stick.outer_deadzone as f32 / 100.0);
    painter.circle_stroke(
        center,
        outer_r,
        Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(56, 189, 248, 170)),
    );

    // Anti-deadzone ring
    if stick.anti_deadzone > 0 {
        let anti_r = max_r * (stick.anti_deadzone as f32 / 100.0);
        painter.circle_stroke(
            center,
            anti_r,
            Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(34, 197, 94, 180)),
        );
    }

    // Inner deadzone shaded circle
    let inner_r = max_r * (stick.inner_deadzone as f32 / 100.0);
    if inner_r > 0.5 {
        painter.circle_filled(
            center,
            inner_r,
            Color32::from_rgba_unmultiplied(239, 68, 68, 60),
        );
        painter.circle_stroke(center, inner_r, Stroke::new(1.2_f32, DANGER));
    }

    // Crosshair
    painter.line_segment(
        [
            Pos2::new(center.x - max_r, center.y),
            Pos2::new(center.x + max_r, center.y),
        ],
        Stroke::new(1.0_f32, Color32::from_gray(45)),
    );
    painter.line_segment(
        [
            Pos2::new(center.x, center.y - max_r),
            Pos2::new(center.x, center.y + max_r),
        ],
        Stroke::new(1.0_f32, Color32::from_gray(45)),
    );
    painter.circle_filled(center, 3.0, ACCENT);
}

/// Visualizes trigger travel range, inner/outer deadzones, and force-feedback markers.
pub fn draw_trigger_visualizer(
    ui: &mut egui::Ui,
    trig: &TriggerConfig,
    caps: ControllerCapabilities,
) {
    let size = Vec2::new(ui.available_width().max(180.0), 30.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, Rounding::same(6.0), BG_DEEP);
    painter.rect_stroke(rect, Rounding::same(6.0), Stroke::new(1.0_f32, BORDER_SUBTLE));

    let inner_w = rect.width() - 8.0;
    let x0 = rect.left() + 4.0;
    let y0 = rect.top() + 4.0;
    let h = rect.height() - 8.0;

    // Active zone
    let start_x = x0 + inner_w * (trig.inner_deadzone as f32 / 100.0);
    let end_x = x0 + inner_w * (trig.outer_deadzone as f32 / 100.0);
    let active_rect = Rect::from_min_max(Pos2::new(start_x, y0), Pos2::new(end_x, y0 + h));
    painter.rect_filled(
        active_rect,
        Rounding::same(4.0),
        Color32::from_rgba_unmultiplied(56, 189, 248, 45),
    );

    // Inner deadzone
    if trig.inner_deadzone > 0 {
        let dz_rect = Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(start_x, y0 + h));
        painter.rect_filled(
            dz_rect,
            Rounding::same(3.0),
            Color32::from_rgba_unmultiplied(239, 68, 68, 70),
        );
    }

    // Force-feedback zone markers (raw 0..=255 byte range)
    let mut mode_label = None;
    if caps.has_force_feedback_triggers {
        let draw_mark = |byte: u8, color: Color32| {
            let mx = x0 + inner_w * (byte as f32 / 255.0).clamp(0.0, 1.0);
            painter.line_segment(
                [Pos2::new(mx, rect.top() + 2.0), Pos2::new(mx, rect.bottom() - 2.0)],
                Stroke::new(2.2_f32, color),
            );
        };
        match trig.force_feedback {
            ForceFeedback::Normal => {}
            ForceFeedback::Race { start, .. } => {
                draw_mark(start, YELLOW);
                mode_label = Some(format!("Race @ {start}"));
            }
            ForceFeedback::Sniper { start, .. } => {
                draw_mark(start, YELLOW);
                mode_label = Some(format!("Sniper @ {start}"));
            }
            ForceFeedback::Recoil { start, end, .. } => {
                draw_mark(start, YELLOW);
                draw_mark(end, WARNING);
                mode_label = Some(format!("Recoil {start}–{end}"));
            }
            ForceFeedback::Lock { start } => {
                draw_mark(start, DANGER);
                mode_label = Some(format!("Lock @ {start}"));
            }
            ForceFeedback::Vibration { stroke, .. } => {
                draw_mark(stroke, SUCCESS);
                mode_label = Some(format!("Vibration @ {stroke}"));
            }
        }
    }

    let mode_txt = if let Some(ff) = mode_label {
        format!(
            "Active {}% – {}% · {ff}",
            trig.inner_deadzone, trig.outer_deadzone
        )
    } else {
        format!(
            "Active range: {}% – {}%",
            trig.inner_deadzone, trig.outer_deadzone
        )
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        mode_txt,
        FontId::proportional(11.5),
        TEXT_PRIMARY,
    );
}

/// Interactive Flydigi controller diagram driven by [`ControllerCapabilities`].
/// Clicking a button returns `Some(PhysicalButton)`.
pub fn draw_controller_diagram(
    ui: &mut egui::Ui,
    mappings: &[ButtonMapping],
    selected: Option<PhysicalButton>,
    caps: ControllerCapabilities,
) -> Option<PhysicalButton> {
    let mapped_set: HashSet<PhysicalButton> = mappings
        .iter()
        .filter(|m| !matches!(m.action, ButtonAction::Default))
        .map(|m| m.physical)
        .collect();

    let width = ui.available_width().clamp(340.0, 520.0);
    let height = if caps.back_button_count > 0 { 232.0 } else { 195.0 };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, Rounding::same(10.0), BG_DEEP);
    painter.rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, BORDER_SUBTLE));

    let cx = rect.center().x;
    let cy = rect.top() + 94.0;

    // Stylized controller shell
    let body = Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(280.0, 128.0));
    painter.rect_filled(body, Rounding::same(32.0), BG_ELEVATED);
    painter.rect_stroke(body, Rounding::same(32.0), Stroke::new(1.5_f32, BORDER_SUBTLE));

    // Subtle onboard LCD screen bezel on models with a display (e.g. Apex 4)
    if caps.has_screen {
        let lcd = Rect::from_center_size(Pos2::new(cx, cy - 42.0), Vec2::new(54.0, 22.0));
        painter.rect_filled(lcd, Rounding::same(4.0), BG_DEEP);
        painter.rect_stroke(lcd, Rounding::same(4.0), Stroke::new(1.0_f32, ACCENT));
        painter.text(
            lcd.center(),
            Align2::CENTER_CENTER,
            "LCD",
            FontId::proportional(8.5),
            ACCENT,
        );
    }

    let mut clicked: Option<PhysicalButton> = None;

    let mut draw_btn = |pos: Pos2, r: f32, label: &str, btn: PhysicalButton, base_color: Color32| {
        let is_selected = selected == Some(btn);
        let is_mapped = mapped_set.contains(&btn);
        let hit = Rect::from_center_size(pos, Vec2::splat(r * 2.2));
        let resp = ui.interact(hit, egui::Id::new(("diag_btn", btn as u8)), Sense::click());
        if resp.clicked() {
            clicked = Some(btn);
        }

        let fill = if is_selected {
            PRIMARY
        } else if resp.hovered() {
            Color32::from_rgb(55, 72, 98)
        } else {
            BG_PANEL
        };
        let stroke = if is_selected {
            Stroke::new(2.0_f32, Color32::WHITE)
        } else if is_mapped {
            Stroke::new(2.0_f32, ACCENT)
        } else {
            Stroke::new(1.2_f32, base_color)
        };

        painter.circle_filled(pos, r, fill);
        painter.circle_stroke(pos, r, stroke);
        painter.text(
            pos,
            Align2::CENTER_CENTER,
            label,
            FontId::proportional((r * 0.85).clamp(8.5, 12.0)),
            if is_selected || is_mapped {
                Color32::WHITE
            } else {
                base_color
            },
        );
    };

    // Shoulder / Trigger row
    let trig_color = if caps.has_force_feedback_triggers {
        WARNING
    } else {
        TEXT_MUTED
    };
    draw_btn(Pos2::new(cx - 102.0, cy - 72.0), 13.0, "LT", PhysicalButton::Lt, trig_color);
    draw_btn(Pos2::new(cx - 66.0, cy - 66.0), 13.0, "LB", PhysicalButton::Lb, TEXT_MUTED);
    draw_btn(Pos2::new(cx + 66.0, cy - 66.0), 13.0, "RB", PhysicalButton::Rb, TEXT_MUTED);
    draw_btn(Pos2::new(cx + 102.0, cy - 72.0), 13.0, "RT", PhysicalButton::Rt, trig_color);

    // Left stick & D-pad
    draw_btn(Pos2::new(cx - 86.0, cy - 16.0), 16.0, "LS", PhysicalButton::Ls, ACCENT);
    draw_btn(Pos2::new(cx - 52.0, cy + 16.0), 9.0, "▲", PhysicalButton::DpadUp, TEXT_PRIMARY);
    draw_btn(Pos2::new(cx - 52.0, cy + 44.0), 9.0, "▼", PhysicalButton::DpadDown, TEXT_PRIMARY);
    draw_btn(Pos2::new(cx - 67.0, cy + 30.0), 9.0, "◀", PhysicalButton::DpadLeft, TEXT_PRIMARY);
    draw_btn(Pos2::new(cx - 37.0, cy + 30.0), 9.0, "▶", PhysicalButton::DpadRight, TEXT_PRIMARY);

    // Center menu & optional C/Z + Menu buttons
    draw_btn(Pos2::new(cx - 24.0, cy - 18.0), 10.0, "SEL", PhysicalButton::Select, TEXT_MUTED);
    draw_btn(Pos2::new(cx, cy - 4.0), 11.0, "HM", PhysicalButton::Home, ACCENT);
    draw_btn(Pos2::new(cx + 24.0, cy - 18.0), 10.0, "ST", PhysicalButton::Start, TEXT_MUTED);
    if caps.has_menu_button {
        draw_btn(Pos2::new(cx, cy + 16.0), 9.5, "MN", PhysicalButton::Menu, TEXT_MUTED);
    }
    if caps.has_c_z_buttons {
        draw_btn(Pos2::new(cx - 16.0, cy + 38.0), 10.5, "C", PhysicalButton::C, WARNING);
        draw_btn(Pos2::new(cx + 16.0, cy + 38.0), 10.5, "Z", PhysicalButton::Z, WARNING);
    }

    // Right stick & ABXY
    draw_btn(Pos2::new(cx + 48.0, cy + 26.0), 16.0, "RS", PhysicalButton::Rs, ACCENT);
    draw_btn(Pos2::new(cx + 88.0, cy - 34.0), 11.0, "Y", PhysicalButton::Y, YELLOW);
    draw_btn(Pos2::new(cx + 108.0, cy - 16.0), 11.0, "B", PhysicalButton::B, DANGER);
    draw_btn(Pos2::new(cx + 68.0, cy - 16.0), 11.0, "X", PhysicalButton::X, ACCENT);
    draw_btn(Pos2::new(cx + 88.0, cy + 2.0), 11.0, "A", PhysicalButton::A, SUCCESS);

    // Dynamic rear paddles row based on caps.back_button_count
    let paddles = [
        ("M1", PhysicalButton::M1),
        ("M2", PhysicalButton::M2),
        ("M3", PhysicalButton::M3),
        ("M4", PhysicalButton::M4),
    ];
    let back_count = usize::from(caps.back_button_count).min(paddles.len());
    if back_count > 0 {
        let paddle_y = rect.bottom() - 24.0;
        painter.text(
            Pos2::new(cx - 130.0, paddle_y),
            Align2::RIGHT_CENTER,
            "Rear:",
            FontId::proportional(11.0),
            TEXT_MUTED,
        );
        let offsets: &[f32] = match back_count {
            1 => &[0.0],
            2 => &[-56.0, 56.0],
            3 => &[-75.0, 0.0, 75.0],
            _ => &[-90.0, -32.0, 32.0, 90.0],
        };
        for (idx, (label, btn)) in paddles.iter().take(back_count).enumerate() {
            draw_btn(
                Pos2::new(cx + offsets[idx], paddle_y),
                14.0,
                label,
                *btn,
                ACCENT,
            );
        }
    }

    clicked
}

/// Live RGB LED strip preview.
pub fn draw_led_preview(ui: &mut egui::Ui, lighting: &LightingConfig) {
    let size = Vec2::new(ui.available_width().max(200.0), 48.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, Rounding::same(8.0), BG_DEEP);
    painter.rect_stroke(rect, Rounding::same(8.0), Stroke::new(1.0_f32, BORDER_SUBTLE));

    let time = ui.ctx().input(|i| i.time) as f32;
    let bright = (lighting.brightness as f32 / 100.0).clamp(0.0, 1.0);
    let speed = 0.5 + (lighting.speed as f32 / 100.0) * 2.5;

    let preview_color = match lighting.mode {
        LedMode::Off => Color32::from_gray(28),
        LedMode::Static | LedMode::Reactive => Color32::from_rgb(
            (lighting.color.r as f32 * bright) as u8,
            (lighting.color.g as f32 * bright) as u8,
            (lighting.color.b as f32 * bright) as u8,
        ),
        LedMode::Breathing => {
            ui.ctx().request_repaint();
            let pulse = 0.25 + 0.75 * ((time * speed * 2.0).sin() * 0.5 + 0.5);
            let k = bright * pulse;
            Color32::from_rgb(
                (lighting.color.r as f32 * k) as u8,
                (lighting.color.g as f32 * k) as u8,
                (lighting.color.b as f32 * k) as u8,
            )
        }
        LedMode::Rainbow => {
            ui.ctx().request_repaint();
            let hue = (time * speed * 0.25) % 1.0;
            hsv_to_rgb(hue, 0.9, bright.max(0.15))
        }
    };

    let strip = rect.shrink2(Vec2::new(14.0, 14.0));
    painter.rect_filled(
        strip.expand(4.0),
        Rounding::same(10.0),
        Color32::from_rgba_unmultiplied(
            preview_color.r(),
            preview_color.g(),
            preview_color.b(),
            48,
        ),
    );
    painter.rect_filled(strip, Rounding::same(6.0), preview_color);
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> Color32 {
    let i = (h * 6.0).floor() as i32;
    let f = h * 6.0 - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    let (r, g, b) = match i.rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

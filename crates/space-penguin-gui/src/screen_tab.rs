use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui;
use space_penguin_core::protocol::screen::{self, MAX_FRAMES};
use space_penguin_core::protocol::screen_image::{self, Fit, Prepared};

use crate::picker;
use crate::theme;

pub struct ScreenState {
    pub path: String,
    pub fit: Fit,
    pub interval_override: Option<u32>,
    pub prepared: Option<Prepared>,
    pub textures: Vec<egui::TextureHandle>,
    pub error: Option<String>,
    pub started: Instant,
}

impl Default for ScreenState {
    fn default() -> Self {
        Self {
            path: String::new(),
            fit: Fit::Cover,
            interval_override: None,
            prepared: None,
            textures: Vec::new(),
            error: None,
            started: Instant::now(),
        }
    }
}

impl ScreenState {
    pub fn load_image(&mut self, ctx: &egui::Context) {
        self.error = None;
        self.textures.clear();
        self.prepared = None;

        let trimmed = self.path.trim();
        if trimmed.is_empty() {
            return;
        }
        match screen_image::prepare(Path::new(trimmed), self.fit, self.interval_override) {
            Ok(prep) => {
                for (idx, frame) in prep.frames.iter().enumerate() {
                    match screen::decode_frame_rgb888(frame) {
                        Ok(rgb) => {
                            let img = egui::ColorImage::from_rgb(
                                [screen::SCREEN_WIDTH, screen::SCREEN_HEIGHT],
                                &rgb,
                            );
                            let tex = ctx.load_texture(
                                format!("screen_frame_{idx}"),
                                img,
                                egui::TextureOptions::NEAREST,
                            );
                            self.textures.push(tex);
                        }
                        Err(e) => {
                            self.error = Some(format!("Frame {idx} decode error: {e}"));
                            return;
                        }
                    }
                }
                self.started = Instant::now();
                self.prepared = Some(prep);
            }
            Err(e) => {
                self.error = Some(e.to_string());
            }
        }
    }
}

pub enum ScreenAction {
    None,
    Browse,
    Upload {
        frames: Vec<Vec<u8>>,
        interval_ms: u32,
    },
}

pub fn render(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    state: &mut ScreenState,
    connected: bool,
    is_wireless: bool,
    busy: bool,
    picker_open: bool,
) -> ScreenAction {
    theme::section_header(
        ui,
        "Onboard Screen",
        "Upload a PNG, JPEG, animated GIF (up to 35 frames), or raw .bin animation to the 160×80 display.",
    );

    let mut action = ScreenAction::None;
    let mut reload = false;
    let mut browse = false;

    theme::card_frame().show(ui, |ui| {
        ui.label(
            egui::RichText::new("Image Source")
                .size(14.5)
                .strong()
                .color(theme::TEXT_PRIMARY),
        );
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut state.path)
                    .hint_text("Drop an image here or browse…")
                    .desired_width((ui.available_width() - 165.0).max(180.0)),
            );
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                reload = true;
            }
            browse = ui
                .add_enabled(
                    picker::available() && !picker_open,
                    egui::Button::new("Browse…"),
                )
                .clicked();
            reload |= ui.button("Load").clicked();
        });

        ui.add_space(8.0);
        let raw_bin = state.path.to_ascii_lowercase().ends_with(".bin");
        if !raw_bin {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("Fit mode:").color(theme::TEXT_MUTED));
                reload |= theme::segmented_pills(
                    ui,
                    &mut state.fit,
                    &[
                        (Fit::Cover, "Fill (crop)"),
                        (Fit::Contain, "Fit (bars)"),
                        (Fit::Stretch, "Stretch"),
                    ],
                );
            });
        }

        let animated = state
            .prepared
            .as_ref()
            .is_some_and(|p| p.frames.len() > 1);
        if animated {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Frame interval:").color(theme::TEXT_MUTED));
                let mut ms = state
                    .interval_override
                    .or(state.prepared.as_ref().map(|p| p.interval_ms))
                    .unwrap_or(100);
                if ui
                    .add(
                        egui::DragValue::new(&mut ms)
                            .range(100..=2500)
                            .speed(10)
                            .suffix(" ms"),
                    )
                    .changed()
                {
                    state.interval_override = Some((ms / 100).max(1) * 100);
                    reload = true;
                }
                ui.label(
                    egui::RichText::new("(100 ms steps)")
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
            });
        }
    });

    if browse {
        action = ScreenAction::Browse;
    }
    if reload {
        state.load_image(ctx);
    }

    if let Some(err) = &state.error {
        ui.add_space(8.0);
        ui.colored_label(theme::DANGER, err);
    }

    let Some(prepared) = &state.prepared else {
        return action;
    };

    let frames = prepared.frames.clone();
    let upload_interval = prepared.interval_ms;
    let preview_interval = prepared.interval_ms.max(100);
    let notes = prepared.notes.clone();

    ui.add_space(10.0);
    theme::card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("160 × 80 Display Preview")
                    .size(14.5)
                    .strong()
                    .color(theme::TEXT_PRIMARY),
            );
            theme::badge(
                ui,
                &format!("{} / {MAX_FRAMES} frames", frames.len()),
                theme::ACCENT,
            );
            if is_wireless {
                theme::badge(ui, "USB Cable Required", theme::WARNING);
            }
        });
        ui.add_space(8.0);

        if !state.textures.is_empty() {
            let n = state.textures.len();
            let idx = if n > 1 {
                (state.started.elapsed().as_millis() as u64 / u64::from(preview_interval)) as usize
                    % n
            } else {
                0
            };
            if n > 1 {
                ctx.request_repaint_after(Duration::from_millis(u64::from(preview_interval) / 2));
            }

            egui::Frame::none()
                .fill(egui::Color32::BLACK)
                .rounding(10.0)
                .inner_margin(10.0)
                .stroke(egui::Stroke::new(1.5_f32, theme::BORDER_SUBTLE))
                .show(ui, |ui| {
                    ui.add(
                        egui::Image::new(&state.textures[idx])
                            .fit_to_exact_size(egui::vec2(320.0, 160.0))
                            .rounding(4.0),
                    );
                });
            ui.add_space(4.0);
            let frame_info = if n > 1 {
                format!("Frame {} of {n} · {preview_interval} ms per frame", idx + 1)
            } else {
                "Still image (160×80 RGB565)".to_string()
            };
            ui.label(
                egui::RichText::new(frame_info)
                    .size(12.0)
                    .color(theme::TEXT_MUTED),
            );
        }

        for note in &notes {
            ui.add_space(4.0);
            ui.colored_label(theme::WARNING, format!("Note: {note}"));
        }

        ui.add_space(10.0);
        let ready = connected && !is_wireless && !busy;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled_ui(ready, |ui| theme::primary_button(ui, "⬆ Upload to Controller"))
                .inner
                .clicked()
            {
                action = ScreenAction::Upload {
                    frames,
                    interval_ms: upload_interval,
                };
            }
            if !connected {
                ui.label(
                    egui::RichText::new("Connect the controller over USB cable to upload.")
                        .size(12.0)
                        .color(theme::TEXT_MUTED),
                );
            } else if is_wireless {
                ui.label(
                    egui::RichText::new(
                        "Screen uploads are cable-only (just like Flydigi Space Station).",
                    )
                    .size(12.0)
                    .color(theme::WARNING),
                );
            } else {
                let eta = (state.textures.len() as f32 * 4.5).ceil();
                ui.label(
                    egui::RichText::new(format!(
                        "Writes to controller flash (~{eta:.0} s). Keep the USB cable plugged in."
                    ))
                    .size(12.0)
                    .color(theme::TEXT_MUTED),
                );
            }
        });
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(
                "Note: Uploaded artwork displays in wireless/dongle mode; wired XInput shows the connection screen.",
            )
            .size(11.5)
            .color(theme::TEXT_MUTED),
        );
    });

    action
}

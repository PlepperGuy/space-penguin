mod theme;
mod widgets;

use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use eframe::egui::{self, Color32, Margin, Rounding, Stroke, Vec2};
use vader4_core::model::{
    ButtonAction, ButtonMapping, CircularityMode, GyroActivation, GyroOutputMode, LedMode,
    MacroDefinition, MacroStep, MacroTriggerMode, MouseButton, PhysicalButton, Profile, RgbColor,
    Slot, TriggerConfig, TriggerMode, TriggerVibrationMode, TurboConfig,
};
use vader4_core::profile::{load_from_path, save_to_path};
use vader4_core::protocol::codec::{ProfileCodec, Vader4Codec};
use vader4_core::protocol::{GlobalSettings, RawFlashBlob};
use vader4_core::transport::usb::WiredUsbTransport;
use vader4_core::transport::{ControllerTransport, MockTransport};
use vader4_core::update::{
    check_latest_release, detect_install_kind, self_update, InstallKind, ReleaseInfo,
    CURRENT_VERSION,
};

const ALL_BUTTONS: [PhysicalButton; 23] = [
    PhysicalButton::A,
    PhysicalButton::B,
    PhysicalButton::X,
    PhysicalButton::Y,
    PhysicalButton::Lb,
    PhysicalButton::Rb,
    PhysicalButton::Lt,
    PhysicalButton::Rt,
    PhysicalButton::Ls,
    PhysicalButton::Rs,
    PhysicalButton::Start,
    PhysicalButton::Select,
    PhysicalButton::Home,
    PhysicalButton::DpadUp,
    PhysicalButton::DpadDown,
    PhysicalButton::DpadLeft,
    PhysicalButton::DpadRight,
    PhysicalButton::C,
    PhysicalButton::Z,
    PhysicalButton::M1,
    PhysicalButton::M2,
    PhysicalButton::M3,
    PhysicalButton::M4,
];

const ALL_MOUSE_BUTTONS: [MouseButton; 5] = [
    MouseButton::Left,
    MouseButton::Right,
    MouseButton::Middle,
    MouseButton::Back,
    MouseButton::Forward,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Overview,
    Buttons,
    Sticks,
    Triggers,
    Macros,
    Gyro,
    Lighting,
}

impl Tab {
    const ALL: [Self; 7] = [
        Self::Overview,
        Self::Buttons,
        Self::Sticks,
        Self::Triggers,
        Self::Macros,
        Self::Gyro,
        Self::Lighting,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview & Slots",
            Self::Buttons => "Button Mapping",
            Self::Sticks => "Thumbsticks",
            Self::Triggers => "Triggers",
            Self::Macros => "Macros",
            Self::Gyro => "Gyroscope",
            Self::Lighting => "Lighting & Rumble",
        }
    }
}

enum UpdateMsg {
    Checked(std::result::Result<ReleaseInfo, String>),
    Applied(std::result::Result<String, String>),
}

#[derive(Clone)]
enum UpdateState {
    Idle,
    Checking,
    UpToDate(String),
    Available(ReleaseInfo),
    Updating(ReleaseInfo),
    Updated(String),
    Error(String),
}

struct Vader4App {
    tab: Tab,
    profile: Profile,
    profile_path: String,
    backup_dir: String,
    target_slot: Slot,
    status: String,
    connection_label: String,
    transport: Option<Box<dyn ControllerTransport>>,
    is_mock: bool,
    global_settings: Option<GlobalSettings>,
    cached_base: Option<RawFlashBlob>,
    selected_button: Option<PhysicalButton>,
    update_state: UpdateState,
    update_rx: Option<Receiver<UpdateMsg>>,
    update_banner_dismissed: bool,
    show_update_modal: bool,
}

impl Vader4App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply_theme(&cc.egui_ctx);
        let mut app = Self {
            tab: Tab::Overview,
            profile: Profile::default(),
            profile_path: "examples/default-profile.toml".to_string(),
            backup_dir: "backups".to_string(),
            target_slot: Slot::Slot1,
            status: "Ready (V3.1 codec active)".to_string(),
            connection_label: "Disconnected".to_string(),
            transport: None,
            is_mock: false,
            global_settings: None,
            cached_base: None,
            selected_button: None,
            update_state: UpdateState::Idle,
            update_rx: None,
            update_banner_dismissed: false,
            show_update_modal: false,
        };
        app.connect_usb_or_mock();
        app.start_update_check(cc.egui_ctx.clone());
        app
    }

    fn start_update_check(&mut self, ctx: egui::Context) {
        self.update_state = UpdateState::Checking;
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);
        std::thread::spawn(move || {
            let res = check_latest_release().map_err(|e| e.to_string());
            let _ = tx.send(UpdateMsg::Checked(res));
            ctx.request_repaint();
        });
    }

    fn start_self_update(&mut self, release: ReleaseInfo, ctx: egui::Context) {
        self.update_state = UpdateState::Updating(release.clone());
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);
        std::thread::spawn(move || {
            let res = self_update(&release)
                .map(|out| out.version)
                .map_err(|e| e.to_string());
            let _ = tx.send(UpdateMsg::Applied(res));
            ctx.request_repaint();
        });
    }

    fn poll_update_channel(&mut self) {
        let Some(rx) = &self.update_rx else {
            return;
        };
        if let Ok(msg) = rx.try_recv() {
            self.update_rx = None;
            match msg {
                UpdateMsg::Checked(Ok(info)) => {
                    if info.is_newer {
                        self.update_banner_dismissed = false;
                        self.status = format!("New release available: {}", info.tag_name);
                        self.update_state = UpdateState::Available(info);
                    } else {
                        self.update_state = UpdateState::UpToDate(info.tag_name);
                    }
                }
                UpdateMsg::Checked(Err(err)) => {
                    self.update_state = UpdateState::Error(err);
                }
                UpdateMsg::Applied(Ok(version)) => {
                    self.status = format!("Updated to v{version}. Restart vader4-gui to use it.");
                    self.update_state = UpdateState::Updated(version);
                }
                UpdateMsg::Applied(Err(err)) => {
                    self.status = format!("Update failed: {err}");
                    self.update_state = UpdateState::Error(err);
                }
            }
        }
    }

    fn attach_usb_device(&mut self, mut dev: WiredUsbTransport) {
        let info = dev.device_info();
        self.global_settings = dev.read_global_settings().ok().flatten();
        self.connection_label = match &info {
            Ok(i) => {
                self.target_slot = i.active_slot;
                format!("{} · {} · FW {}", i.model, i.mode, i.firmware_version)
            }
            Err(_) => "Vader 4 Pro (Wired USB)".to_string(),
        };
        self.transport = Some(Box::new(dev));
        self.is_mock = false;
        self.cached_base = None;
        self.status = "Connected to controller over wired USB".to_string();
        self.read_slot_from_controller();
    }

    fn connect_usb(&mut self) {
        self.transport = None;
        self.cached_base = None;
        match WiredUsbTransport::open() {
            Ok(dev) => self.attach_usb_device(dev),
            Err(err) => {
                self.connection_label = "Disconnected".to_string();
                self.status = format!("USB connect failed: {err}");
            }
        }
    }

    fn use_mock(&mut self) {
        let mut mock = MockTransport::default();
        if let Ok(default_blob) = Vader4Codec.encode_profile(&Profile::default()) {
            for n in 1..=4u8 {
                if let Ok(slot) = Slot::try_from(n) {
                    let _ = mock.write_raw_slot(slot, &default_blob);
                }
            }
        }
        self.global_settings = mock.read_global_settings().ok().flatten();
        self.connection_label = "Mock Controller (Simulation)".to_string();
        self.transport = Some(Box::new(mock));
        self.is_mock = true;
        self.cached_base = None;
        self.status = "Switched to in-memory Mock Controller".to_string();
    }

    fn connect_usb_or_mock(&mut self) {
        match WiredUsbTransport::open() {
            Ok(dev) => self.attach_usb_device(dev),
            Err(err) => {
                self.use_mock();
                self.status = format!("No wired Vader 4 Pro detected ({err}); using Mock mode");
            }
        }
    }

    fn read_slot_from_controller(&mut self) {
        let Some(transport) = self.transport.as_mut() else {
            self.status = "No controller connected".into();
            return;
        };
        match transport.read_raw_slot(self.target_slot) {
            Ok(blob) => match Vader4Codec.decode_profile(&blob) {
                Ok(decoded) => {
                    self.cached_base = Some(blob);
                    self.profile = decoded;
                    if let Ok(Some(gs)) = transport.read_global_settings() {
                        self.global_settings = Some(gs);
                    }
                    self.status = format!("Read {} from controller", self.target_slot);
                }
                Err(e) => self.status = format!("Decode error on {}: {e}", self.target_slot),
            },
            Err(e) => self.status = format!("Read failed on {}: {e}", self.target_slot),
        }
    }

    fn apply_profile_to_controller(&mut self) {
        if let Err(e) = self.profile.validate() {
            self.status = format!("Validation failed: {e}");
            return;
        }
        let Some(transport) = self.transport.as_mut() else {
            self.status = "No controller connected".into();
            return;
        };

        let existing = match transport.read_raw_slot(self.target_slot) {
            Ok(blob) => {
                let dir = PathBuf::from(&self.backup_dir);
                if let Err(e) = fs::create_dir_all(&dir) {
                    self.status = format!("Backup dir error: {e}");
                    return;
                }
                let backup_file = dir.join(format!("slot-{}.bin", self.target_slot.as_u8()));
                if let Err(e) = fs::write(&backup_file, blob.to_archive_bytes()) {
                    self.status = format!("Backup write error: {e}");
                    return;
                }
                Some(blob)
            }
            Err(_) => self.cached_base.clone(),
        };

        let encoded = match Vader4Codec.encode_profile_onto(&self.profile, existing.as_ref()) {
            Ok(b) => b,
            Err(e) => {
                self.status = format!("Encode failed: {e}");
                return;
            }
        };

        if let Err(e) = transport.write_raw_slot(self.target_slot, &encoded) {
            self.status = format!("Write failed: {e}");
            return;
        }
        if let Err(e) = transport.save_flash() {
            self.status = format!("Flash save commit failed: {e}");
            return;
        }
        self.cached_base = Some(encoded);
        self.status = format!(
            "Applied '{}' and committed flash for {} (backup saved)",
            self.profile.name, self.target_slot
        );
    }

    fn backup_all_slots(&mut self) {
        let Some(transport) = self.transport.as_mut() else {
            self.status = "No controller connected".into();
            return;
        };
        let dir = PathBuf::from(&self.backup_dir);
        if let Err(e) = fs::create_dir_all(&dir) {
            self.status = format!("Backup dir error: {e}");
            return;
        }
        for n in 1..=4u8 {
            if let Ok(slot) = Slot::try_from(n) {
                match transport.read_raw_slot(slot) {
                    Ok(blob) => {
                        let out = dir.join(format!("slot-{n}.bin"));
                        if let Err(e) = fs::write(&out, blob.to_archive_bytes()) {
                            self.status = format!("Failed writing {}: {e}", out.display());
                            return;
                        }
                    }
                    Err(e) => {
                        self.status = format!("Backup failed on {slot}: {e}");
                        return;
                    }
                }
            }
        }
        self.status = format!("Backed up all 4 slots to {}/", self.backup_dir);
    }

    fn switch_active_slot(&mut self, slot: Slot) {
        let Some(transport) = self.transport.as_mut() else {
            self.status = "No controller connected".into();
            return;
        };
        match transport.set_active_slot(slot) {
            Ok(()) => {
                self.target_slot = slot;
                self.profile.basic.active_slot = slot;
                self.status = format!("Controller switched to {slot}");
            }
            Err(e) => self.status = format!("Switch slot failed: {e}"),
        }
    }
}

impl eframe::App for Vader4App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_update_channel();

        // Top Header Bar
        egui::TopBottomPanel::top("header_bar")
            .frame(
                egui::Frame::none()
                    .fill(theme::BG_PANEL)
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .inner_margin(Margin::symmetric(14.0, 10.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("vader4ctl")
                            .size(18.0)
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    theme::badge(ui, &format!("v{CURRENT_VERSION}"), theme::ACCENT);

                    let conn_color = if self.transport.is_none() {
                        theme::DANGER
                    } else if self.is_mock {
                        theme::WARNING
                    } else {
                        theme::SUCCESS
                    };
                    theme::badge(ui, &self.connection_label, conn_color);

                    if let UpdateState::Available(info) = &self.update_state {
                        let btn = ui.add(
                            egui::Button::new(
                                egui::RichText::new(format!("⬆ Update {}", info.tag_name))
                                    .color(Color32::BLACK)
                                    .strong()
                                    .size(12.0),
                            )
                            .fill(theme::YELLOW)
                            .rounding(Rounding::same(12.0)),
                        );
                        if btn.clicked() {
                            self.show_update_modal = true;
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::primary_button(ui, "Apply to Controller").clicked() {
                            self.apply_profile_to_controller();
                        }
                        if ui.button("Read Slot").clicked() {
                            self.read_slot_from_controller();
                        }
                        if ui.button("Set Active").clicked() {
                            self.switch_active_slot(self.target_slot);
                        }
                        if ui.button("Backup All").clicked() {
                            self.backup_all_slots();
                        }
                        ui.separator();
                        for n in (1..=4u8).rev() {
                            if let Ok(slot) = Slot::try_from(n) {
                                let selected = self.target_slot == slot;
                                if theme::pill_button(ui, selected, &format!("S{n}")).clicked() {
                                    self.target_slot = slot;
                                }
                            }
                        }
                        ui.label(
                            egui::RichText::new("Slot:")
                                .color(theme::TEXT_MUTED)
                                .size(12.0),
                        );
                    });
                });

                // Update Notification Banner
                if !self.update_banner_dismissed {
                    if let UpdateState::Available(info) = self.update_state.clone() {
                        ui.add_space(6.0);
                        egui::Frame::none()
                            .fill(Color32::from_rgb(20, 42, 66))
                            .stroke(Stroke::new(1.0_f32, theme::ACCENT))
                            .rounding(Rounding::same(8.0))
                            .inner_margin(Margin::symmetric(10.0, 6.0))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "New release {} is available on GitHub (current: v{}).",
                                            info.tag_name, CURRENT_VERSION
                                        ))
                                        .color(theme::TEXT_PRIMARY)
                                        .strong(),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.small_button("Dismiss").clicked() {
                                                self.update_banner_dismissed = true;
                                            }
                                            if ui.small_button("Details & Update").clicked() {
                                                self.show_update_modal = true;
                                            }
                                        },
                                    );
                                });
                            });
                    } else if let UpdateState::Updated(ver) = &self.update_state {
                        ui.add_space(6.0);
                        egui::Frame::none()
                            .fill(Color32::from_rgb(16, 52, 34))
                            .stroke(Stroke::new(1.0_f32, theme::SUCCESS))
                            .rounding(Rounding::same(8.0))
                            .inner_margin(Margin::symmetric(10.0, 6.0))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Updated binaries to v{ver}! Please restart vader4-gui to launch the new version."
                                    ))
                                    .color(theme::SUCCESS)
                                    .strong(),
                                );
                            });
                    }
                }

                // Host-only emulation notice
                let warnings = Vader4Codec::host_emulation_warnings(&self.profile);
                if !warnings.is_empty() {
                    ui.add_space(6.0);
                    egui::Frame::none()
                        .fill(Color32::from_rgb(56, 40, 14))
                        .stroke(Stroke::new(1.0_f32, theme::WARNING))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(Margin::symmetric(10.0, 6.0))
                        .show(ui, |ui| {
                            for warn in &warnings {
                                ui.colored_label(
                                    Color32::from_rgb(255, 215, 130),
                                    format!("Host-only notice: {warn}"),
                                );
                            }
                        });
                }
            });

        // Bottom Status Bar
        egui::TopBottomPanel::bottom("status_bar")
            .frame(
                egui::Frame::none()
                    .fill(theme::BG_PANEL)
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .inner_margin(Margin::symmetric(14.0, 6.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(&self.status)
                            .color(theme::TEXT_MUTED)
                            .size(12.0),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Use Mock").clicked() {
                            self.use_mock();
                        }
                        if ui.small_button("Reconnect USB").clicked() {
                            self.connect_usb();
                        }
                    });
                });
            });

        // Left Navigation Sidebar
        egui::SidePanel::left("nav_panel")
            .resizable(false)
            .default_width(225.0)
            .frame(
                egui::Frame::none()
                    .fill(theme::BG_PANEL)
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .inner_margin(Margin::same(12.0)),
            )
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("CONFIGURATION")
                        .size(11.0)
                        .strong()
                        .color(theme::TEXT_MUTED),
                );
                ui.add_space(4.0);

                for tab in Tab::ALL {
                    let selected = self.tab == tab;
                    let fill = if selected {
                        theme::BG_ELEVATED
                    } else {
                        Color32::TRANSPARENT
                    };
                    let stroke = if selected {
                        Stroke::new(1.0_f32, theme::ACCENT)
                    } else {
                        Stroke::NONE
                    };
                    let text_color = if selected {
                        theme::ACCENT
                    } else {
                        theme::TEXT_PRIMARY
                    };
                    let resp = ui.add_sized(
                        Vec2::new(ui.available_width(), 32.0),
                        egui::Button::new(egui::RichText::new(tab.label()).color(text_color).size(13.5))
                            .fill(fill)
                            .stroke(stroke)
                            .rounding(Rounding::same(6.0)),
                    );
                    if resp.clicked() {
                        self.tab = tab;
                    }
                }

                ui.add_space(12.0);
                theme::subcard_frame().show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("PROFILE FILE")
                            .size(11.0)
                            .strong()
                            .color(theme::TEXT_MUTED),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.profile_path)
                            .desired_width(ui.available_width()),
                    );
                    ui.horizontal(|ui| {
                        if ui.button("Load").clicked() {
                            match load_from_path(&PathBuf::from(&self.profile_path)) {
                                Ok(p) => {
                                    self.profile = p;
                                    self.status = format!("Loaded {}", self.profile_path);
                                }
                                Err(e) => self.status = format!("Load error: {e}"),
                            }
                        }
                        if ui.button("Save").clicked() {
                            match save_to_path(&self.profile, &PathBuf::from(&self.profile_path)) {
                                Ok(()) => self.status = format!("Saved {}", self.profile_path),
                                Err(e) => self.status = format!("Save error: {e}"),
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("Backup directory:")
                            .size(11.5)
                            .color(theme::TEXT_MUTED),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.backup_dir)
                            .desired_width(ui.available_width()),
                    );
                });

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    let checking = matches!(self.update_state, UpdateState::Checking);
                    let btn_label = if checking {
                        "Checking GitHub..."
                    } else {
                        "Check for Updates"
                    };
                    if ui
                        .add_enabled(
                            !checking,
                            egui::Button::new(btn_label).min_size(Vec2::new(ui.available_width(), 28.0)),
                        )
                        .clicked()
                    {
                        self.start_update_check(ctx.clone());
                    }

                    match &self.update_state {
                        UpdateState::UpToDate(tag) => {
                            ui.label(
                                egui::RichText::new(format!("Up to date ({tag})"))
                                    .size(11.5)
                                    .color(theme::SUCCESS),
                            );
                        }
                        UpdateState::Error(err) => {
                            ui.label(
                                egui::RichText::new(format!("Update check: {err}"))
                                    .size(11.0)
                                    .color(theme::DANGER),
                            );
                        }
                        _ => {}
                    }
                });
            });

        // Main Content Area
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(theme::BG_DEEP)
                    .inner_margin(Margin::same(16.0)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
                    Tab::Overview => self.render_overview(ui),
                    Tab::Buttons => self.render_buttons(ui),
                    Tab::Sticks => self.render_sticks(ui),
                    Tab::Triggers => self.render_triggers(ui),
                    Tab::Macros => self.render_macros(ui),
                    Tab::Gyro => self.render_gyro(ui),
                    Tab::Lighting => self.render_lighting(ui),
                });
            });

        // Update Modal
        if self.show_update_modal {
            self.render_update_modal(ctx);
        }
    }
}

impl Vader4App {
    fn render_update_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_update_modal;
        egui::Window::new("Software Update")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(460.0, 320.0))
            .show(ctx, |ui| match self.update_state.clone() {
                UpdateState::Available(info) => {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("vader4ctl {}", info.tag_name))
                                .size(17.0)
                                .strong(),
                        );
                        theme::badge(ui, &format!("Current: v{CURRENT_VERSION}"), theme::TEXT_MUTED);
                    });
                    if !info.name.is_empty() {
                        ui.label(egui::RichText::new(&info.name).color(theme::ACCENT));
                    }
                    ui.separator();

                    egui::ScrollArea::vertical()
                        .max_height(150.0)
                        .show(ui, |ui| {
                            let notes = if info.body.trim().is_empty() {
                                "No release notes provided."
                            } else {
                                info.body.trim()
                            };
                            ui.label(notes);
                        });
                    ui.separator();

                    match detect_install_kind() {
                        InstallKind::WritableDir(dir) => {
                            ui.label(
                                egui::RichText::new(format!(
                                    "Ready to update binaries in {}",
                                    dir.display()
                                ))
                                .size(12.0)
                                .color(theme::SUCCESS),
                            );
                            ui.horizontal(|ui| {
                                if theme::primary_button(ui, "Download & Install Update").clicked()
                                {
                                    self.start_self_update(info.clone(), ctx.clone());
                                }
                                if ui.button("Open on GitHub").clicked() {
                                    let _ = open_url(&info.html_url);
                                }
                            });
                        }
                        InstallKind::NixStore => {
                            ui.colored_label(
                                theme::WARNING,
                                "Nix-managed install (/nix/store). Update via `nix profile upgrade` or your flake.",
                            );
                            if ui.button("Open Release on GitHub").clicked() {
                                let _ = open_url(&info.html_url);
                            }
                        }
                        InstallKind::ReadOnlyDir(dir) => {
                            ui.colored_label(
                                theme::WARNING,
                                format!(
                                    "{} is read-only. Run `sudo vader4ctl update` in terminal, or download from GitHub.",
                                    dir.display()
                                ),
                            );
                            if ui.button("Open Release on GitHub").clicked() {
                                let _ = open_url(&info.html_url);
                            }
                        }
                    }
                }
                UpdateState::Updating(info) => {
                    ui.spinner();
                    ui.label(format!("Downloading and installing {}...", info.tag_name));
                }
                UpdateState::Updated(ver) => {
                    ui.colored_label(
                        theme::SUCCESS,
                        format!("Successfully updated to v{ver}! Restart vader4-gui to apply."),
                    );
                }
                UpdateState::Error(err) => {
                    ui.colored_label(theme::DANGER, format!("Update error: {err}"));
                }
                _ => {
                    ui.label("No pending update.");
                }
            });
        self.show_update_modal = open;
    }

    fn render_overview(&mut self, ui: &mut egui::Ui) {
        theme::section_header(
            ui,
            "Overview & Slots",
            "Configure onboard slot identity, polling rate, and controller-wide hardware settings.",
        );

        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                theme::card_frame().show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Onboard Profile Settings")
                            .size(14.5)
                            .strong(),
                    );
                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        ui.label("Profile Name:");
                        ui.text_edit_singleline(&mut self.profile.name);
                    });
                    let char_count = self.profile.name.encode_utf16().count();
                    if char_count > 8 {
                        ui.colored_label(
                            theme::WARNING,
                            format!("{char_count}/8 flash chars (truncated on controller)"),
                        );
                    }

                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Slot Hint:");
                        for n in 1..=4u8 {
                            if let Ok(slot) = Slot::try_from(n) {
                                let sel = self.profile.basic.active_slot == slot;
                                if theme::pill_button(ui, sel, &format!("Slot {n}")).clicked() {
                                    self.profile.basic.active_slot = slot;
                                }
                            }
                        }
                    });

                    ui.horizontal_wrapped(|ui| {
                        ui.label("Polling Rate:");
                        for hz in [125u16, 250, 500, 1000] {
                            let sel = self.profile.basic.polling_rate_hz == hz;
                            if theme::pill_button(ui, sel, &format!("{hz} Hz")).clicked() {
                                self.profile.basic.polling_rate_hz = hz;
                            }
                        }
                    });

                    ui.add(
                        egui::Slider::new(&mut self.profile.basic.sleep_timeout_min, 0..=120)
                            .text("Sleep timeout (min)"),
                    );
                    ui.checkbox(&mut self.profile.basic.dpad_8way, "8-Way D-Pad");
                });
            });

            cols[1].vertical(|ui| {
                theme::card_frame().show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Hardware Global Settings (FuncSetConfig)")
                            .size(14.5)
                            .strong(),
                    );
                    ui.add_space(6.0);

                    if let Some(gs) = &mut self.global_settings {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Hardware Polling:");
                            for hz in [125u16, 250, 500, 1000] {
                                let sel = gs.polling_rate_hz == hz;
                                if theme::pill_button(ui, sel, &format!("{hz} Hz")).clicked() {
                                    gs.polling_rate_hz = hz;
                                }
                            }
                        });

                        ui.horizontal_wrapped(|ui| {
                            ui.label("Stick Resolution:");
                            for bits in 8..=12u8 {
                                let sel = gs.stick_resolution_bits == bits;
                                if theme::pill_button(ui, sel, &format!("{bits}-bit")).clicked() {
                                    gs.stick_resolution_bits = bits;
                                }
                            }
                        });

                        ui.add(
                            egui::Slider::new(&mut gs.sleep_timeout_min, 0..=120)
                                .text("Hardware Sleep (min)"),
                        );
                        ui.checkbox(&mut gs.trigger_anti_jitter, "Trigger Anti-Jitter");
                        ui.checkbox(&mut gs.stick_auto_correct, "Stick Auto-Correct");
                        ui.checkbox(&mut gs.stick_rebounce_algorithm, "Stick Rebounce Filter");

                        ui.add_space(6.0);
                        let mut read_clicked = false;
                        let mut write_clicked = false;
                        ui.horizontal(|ui| {
                            read_clicked = ui.button("Refresh Global").clicked();
                            write_clicked = theme::primary_button(ui, "Write Global Settings").clicked();
                        });
                        if read_clicked {
                            if let Some(t) = self.transport.as_mut() {
                                match t.read_global_settings() {
                                    Ok(Some(fresh)) => {
                                        self.global_settings = Some(fresh);
                                        self.status = "Refreshed controller global settings".into();
                                    }
                                    Ok(None) => {
                                        self.status = "Controller returned no global settings".into();
                                    }
                                    Err(e) => self.status = format!("Global read failed: {e}"),
                                }
                            }
                        }
                        if write_clicked {
                            let copy = self.global_settings.clone();
                            if let (Some(t), Some(cfg)) = (self.transport.as_mut(), copy) {
                                match t.write_global_settings(&cfg) {
                                    Ok(()) => {
                                        self.status = "Wrote global controller settings".into();
                                    }
                                    Err(e) => self.status = format!("Global write failed: {e}"),
                                }
                            }
                        }
                    } else {
                        ui.label(
                            egui::RichText::new(
                                "Global settings unavailable (reconnect controller to query 0x50).",
                            )
                            .color(theme::TEXT_MUTED),
                        );
                    }
                });
            });
        });

        ui.add_space(10.0);
        theme::card_frame().show(ui, |ui| {
            ui.label(
                egui::RichText::new("Active Profile Snapshot")
                    .size(14.0)
                    .strong(),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                theme::badge(
                    ui,
                    &format!("{} Button Mappings", self.profile.buttons.mappings.len()),
                    theme::ACCENT,
                );
                theme::badge(
                    ui,
                    &format!(
                        "LS DZ {}% | RS DZ {}%",
                        self.profile.sticks.left.inner_deadzone,
                        self.profile.sticks.right.inner_deadzone
                    ),
                    theme::PRIMARY,
                );
                theme::badge(
                    ui,
                    &format!(
                        "LT {:?} | RT {:?}",
                        self.profile.triggers.left.mode, self.profile.triggers.right.mode
                    ),
                    theme::WARNING,
                );
                theme::badge(
                    ui,
                    &format!("{} / 5 Macros", self.profile.macros.definitions.len()),
                    theme::SUCCESS,
                );
                theme::badge(
                    ui,
                    &format!("Gyro: {:?}", self.profile.gyro.output_mode),
                    theme::ACCENT,
                );
                theme::badge(
                    ui,
                    &format!("LED: {:?}", self.profile.lighting.mode),
                    Color32::from_rgb(
                        self.profile.lighting.color.r,
                        self.profile.lighting.color.g,
                        self.profile.lighting.color.b,
                    ),
                );
            });
        });
    }

    fn render_buttons(&mut self, ui: &mut egui::Ui) {
        theme::section_header(
            ui,
            "Button Mapping",
            "Click any button on the controller diagram to highlight or create its mapping.",
        );

        theme::card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(clicked_btn) = widgets::draw_controller_diagram(
                    ui,
                    &self.profile.buttons.mappings,
                    self.selected_button,
                ) {
                    self.selected_button = Some(clicked_btn);
                    if !self
                        .profile
                        .buttons
                        .mappings
                        .iter()
                        .any(|m| m.physical == clicked_btn)
                    {
                        self.profile.buttons.mappings.push(ButtonMapping {
                            physical: clicked_btn,
                            action: ButtonAction::GamepadButton {
                                button: clicked_btn,
                            },
                            turbo: None,
                        });
                    }
                }
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("Quick Actions")
                            .size(14.0)
                            .strong(),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "Configured mappings: {}",
                            self.profile.buttons.mappings.len()
                        ))
                        .color(theme::TEXT_MUTED),
                    );
                    if let Some(sel) = self.selected_button {
                        theme::badge(ui, &format!("Selected: {sel:?}"), theme::ACCENT);
                    }
                    ui.add_space(6.0);
                    if theme::primary_button(ui, "+ Add Mapping").clicked() {
                        let next_btn = ALL_BUTTONS
                            .iter()
                            .copied()
                            .find(|b| !self.profile.buttons.mappings.iter().any(|m| m.physical == *b));
                        if let Some(physical) = next_btn {
                            self.selected_button = Some(physical);
                            self.profile.buttons.mappings.push(ButtonMapping {
                                physical,
                                action: ButtonAction::GamepadButton {
                                    button: PhysicalButton::A,
                                },
                                turbo: None,
                            });
                        } else {
                            self.status = "All physical buttons already mapped".into();
                        }
                    }
                    if self.selected_button.is_some() && ui.button("Clear Selection").clicked() {
                        self.selected_button = None;
                    }
                });
            });
        });

        ui.add_space(10.0);

        let macro_ids: Vec<u8> = self
            .profile
            .macros
            .definitions
            .iter()
            .map(|m| m.id)
            .collect();
        let mut remove_idx: Option<usize> = None;

        for (idx, mapping) in self.profile.buttons.mappings.iter_mut().enumerate() {
            let is_selected = self.selected_button == Some(mapping.physical);
            let frame = if is_selected {
                theme::card_frame().stroke(Stroke::new(1.5_f32, theme::ACCENT))
            } else {
                theme::card_frame()
            };

            frame.show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    button_combo(ui, format!("phys_{idx}"), "Physical", &mut mapping.physical);

                    let mut kind_idx = match &mapping.action {
                        ButtonAction::Default => 0,
                        ButtonAction::Disabled => 1,
                        ButtonAction::GamepadButton { .. } => 2,
                        ButtonAction::Macro { .. } => 3,
                        ButtonAction::KeyboardKey { .. } => 4,
                        ButtonAction::MouseButton { .. } => 5,
                        ButtonAction::Combo { .. } => 6,
                    };
                    let labels = [
                        "Default",
                        "Disabled",
                        "Gamepad Button",
                        "Onboard Macro",
                        "Keyboard (Host)",
                        "Mouse (Host)",
                        "Combo",
                    ];
                    let prev_kind = kind_idx;
                    egui::ComboBox::from_id_salt(format!("act_kind_{idx}"))
                        .selected_text(labels[kind_idx])
                        .show_ui(ui, |ui| {
                            for (k, lbl) in labels[..6].iter().enumerate() {
                                ui.selectable_value(&mut kind_idx, k, *lbl);
                            }
                        });

                    if kind_idx != prev_kind {
                        mapping.action = match kind_idx {
                            0 => ButtonAction::Default,
                            1 => ButtonAction::Disabled,
                            2 => ButtonAction::GamepadButton {
                                button: PhysicalButton::A,
                            },
                            3 => ButtonAction::Macro {
                                id: macro_ids.first().copied().unwrap_or(1),
                            },
                            4 => ButtonAction::KeyboardKey {
                                key: "F12".into(),
                            },
                            _ => ButtonAction::MouseButton {
                                button: MouseButton::Left,
                            },
                        };
                    }

                    match &mut mapping.action {
                        ButtonAction::GamepadButton { button } => {
                            button_combo(ui, format!("target_{idx}"), "Target", button);
                        }
                        ButtonAction::Macro { id } => {
                            if macro_ids.is_empty() {
                                ui.colored_label(theme::DANGER, "Define a macro in Macros tab");
                            } else {
                                egui::ComboBox::from_id_salt(format!("macro_id_{idx}"))
                                    .selected_text(format!("Macro #{id}"))
                                    .show_ui(ui, |ui| {
                                        for &mid in &macro_ids {
                                            ui.selectable_value(id, mid, format!("Macro #{mid}"));
                                        }
                                    });
                            }
                        }
                        ButtonAction::KeyboardKey { key } => {
                            ui.label("Key:");
                            ui.text_edit_singleline(key);
                        }
                        ButtonAction::MouseButton { button } => {
                            egui::ComboBox::from_id_salt(format!("mouse_btn_{idx}"))
                                .selected_text(format!("{button:?}"))
                                .show_ui(ui, |ui| {
                                    for mb in ALL_MOUSE_BUTTONS {
                                        ui.selectable_value(button, mb, format!("{mb:?}"));
                                    }
                                });
                        }
                        _ => {}
                    }

                    let mut turbo_on = mapping.turbo.as_ref().is_some_and(|t| t.enabled);
                    let prev_turbo = turbo_on;
                    ui.checkbox(&mut turbo_on, "Turbo");
                    if turbo_on != prev_turbo {
                        mapping.turbo = if turbo_on {
                            Some(TurboConfig {
                                enabled: true,
                                rate_hz: 10,
                            })
                        } else {
                            None
                        };
                    }
                    if let Some(turbo) = &mut mapping.turbo {
                        if turbo.enabled {
                            ui.add(egui::Slider::new(&mut turbo.rate_hz, 1..=30).text("Hz"));
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::danger_button(ui, "Remove").clicked() {
                            remove_idx = Some(idx);
                        }
                    });
                });
            });
            ui.add_space(4.0);
        }

        if let Some(idx) = remove_idx {
            self.profile.buttons.mappings.remove(idx);
        }
    }

    fn render_sticks(&mut self, ui: &mut egui::Ui) {
        theme::section_header(
            ui,
            "Thumbsticks",
            "Tune deadzones, circularity gates, and drag response curve control points directly.",
        );

        ui.columns(2, |cols| {
            let (left_col, right_col) = cols.split_at_mut(1);
            for (col, id_prefix, title, stick) in [
                (&mut left_col[0], "ls", "Left Stick", &mut self.profile.sticks.left),
                (&mut right_col[0], "rs", "Right Stick", &mut self.profile.sticks.right),
            ] {
                theme::card_frame().show(col, |ui| {
                    ui.label(egui::RichText::new(title).size(15.0).strong());
                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        widgets::draw_stick_visualizer(ui, stick);
                        ui.vertical(|ui| {
                            let max_inner = stick.outer_deadzone.saturating_sub(1);
                            ui.add(
                                egui::Slider::new(&mut stick.inner_deadzone, 0..=max_inner.min(50))
                                    .text("Inner DZ %"),
                            );
                            let min_outer = (stick.inner_deadzone + 1).max(50);
                            ui.add(
                                egui::Slider::new(&mut stick.outer_deadzone, min_outer..=100)
                                    .text("Outer DZ %"),
                            );
                            ui.add(
                                egui::Slider::new(&mut stick.anti_deadzone, 0..=50)
                                    .text("Anti-DZ %"),
                            );
                            ui.horizontal(|ui| {
                                ui.label("Gate:");
                                if theme::pill_button(
                                    ui,
                                    stick.circularity == CircularityMode::Radial,
                                    "Radial",
                                )
                                .clicked()
                                {
                                    stick.circularity = CircularityMode::Radial;
                                }
                                if theme::pill_button(
                                    ui,
                                    stick.circularity == CircularityMode::Square,
                                    "Square",
                                )
                                .clicked()
                                {
                                    stick.circularity = CircularityMode::Square;
                                }
                            });
                        });
                    });

                    ui.add_space(8.0);
                    widgets::draw_curve_editor(ui, id_prefix, &mut stick.curve);
                });
            }
        });
    }

    fn render_triggers(&mut self, ui: &mut egui::Ui) {
        theme::section_header(
            ui,
            "Triggers",
            "Configure analog travel, hair-trigger actuation, vibration, and response curves.",
        );

        ui.columns(2, |cols| {
            let (left_col, right_col) = cols.split_at_mut(1);
            for (col, id_prefix, title, trig) in [
                (&mut left_col[0], "lt", "Left Trigger (LT)", &mut self.profile.triggers.left),
                (&mut right_col[0], "rt", "Right Trigger (RT)", &mut self.profile.triggers.right),
            ] {
                theme::card_frame().show(col, |ui| {
                    ui.label(egui::RichText::new(title).size(15.0).strong());
                    ui.add_space(6.0);
                    render_single_trigger(ui, id_prefix, trig);
                });
            }
        });
    }

    fn render_macros(&mut self, ui: &mut egui::Ui) {
        theme::section_header(
            ui,
            "Onboard Macros",
            "Create up to 5 hardware-stored button sequences with millisecond timing.",
        );

        ui.horizontal(|ui| {
            theme::badge(
                ui,
                &format!("{} / 5 Macros Defined", self.profile.macros.definitions.len()),
                theme::ACCENT,
            );
            if self.profile.macros.definitions.len() < 5
                && theme::primary_button(ui, "+ Add Macro").clicked()
            {
                let next_id = (1..=5u8)
                    .find(|id| !self.profile.macros.definitions.iter().any(|m| m.id == *id))
                    .unwrap_or(1);
                self.profile.macros.definitions.push(MacroDefinition {
                    id: next_id,
                    name: format!("Macro {next_id}"),
                    trigger_mode: MacroTriggerMode::Once,
                    steps: vec![
                        MacroStep::Press {
                            button: PhysicalButton::A,
                        },
                        MacroStep::WaitMs { ms: 50 },
                        MacroStep::Release {
                            button: PhysicalButton::A,
                        },
                    ],
                });
            }
        });
        ui.add_space(8.0);

        let mut remove_macro: Option<usize> = None;
        for (m_idx, def) in self.profile.macros.definitions.iter_mut().enumerate() {
            theme::card_frame().show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    theme::badge(ui, &format!("Macro #{}", def.id), theme::PRIMARY);
                    ui.label("Name:");
                    ui.text_edit_singleline(&mut def.name);
                    for (mode, label) in [
                        (MacroTriggerMode::Once, "Once"),
                        (MacroTriggerMode::HoldLoop, "Hold Loop"),
                        (MacroTriggerMode::ToggleLoop, "Toggle Loop"),
                    ] {
                        if theme::pill_button(ui, def.trigger_mode == mode, label).clicked() {
                            def.trigger_mode = mode;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::danger_button(ui, "Delete Macro").clicked() {
                            remove_macro = Some(m_idx);
                        }
                    });
                });

                ui.add_space(6.0);
                let mut remove_step: Option<usize> = None;
                let mut swap_steps: Option<(usize, usize)> = None;
                let step_len = def.steps.len();
                let can_remove_step = step_len > 1;

                for (s_idx, step) in def.steps.iter_mut().enumerate() {
                    theme::subcard_frame().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("{}.", s_idx + 1))
                                    .color(theme::TEXT_MUTED)
                                    .strong(),
                            );
                            let mut kind = match step {
                                MacroStep::Press { .. } => 0,
                                MacroStep::Release { .. } => 1,
                                MacroStep::WaitMs { .. } => 2,
                            };
                            let prev = kind;
                            egui::ComboBox::from_id_salt(format!("m_{m_idx}_step_{s_idx}"))
                                .selected_text(["Press", "Release", "Wait (ms)"][kind])
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut kind, 0, "Press");
                                    ui.selectable_value(&mut kind, 1, "Release");
                                    ui.selectable_value(&mut kind, 2, "Wait (ms)");
                                });
                            if kind != prev {
                                *step = match kind {
                                    0 => MacroStep::Press {
                                        button: PhysicalButton::A,
                                    },
                                    1 => MacroStep::Release {
                                        button: PhysicalButton::A,
                                    },
                                    _ => MacroStep::WaitMs { ms: 50 },
                                };
                            }

                            match step {
                                MacroStep::Press { button } | MacroStep::Release { button } => {
                                    button_combo(ui, format!("m_{m_idx}_btn_{s_idx}"), "", button);
                                }
                                MacroStep::WaitMs { ms } => {
                                    ui.add(
                                        egui::DragValue::new(ms).range(1..=60_000).suffix(" ms"),
                                    );
                                }
                            }

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if can_remove_step && theme::danger_button(ui, "×").clicked() {
                                        remove_step = Some(s_idx);
                                    }
                                    if s_idx + 1 < step_len && ui.small_button("↓").clicked() {
                                        swap_steps = Some((s_idx, s_idx + 1));
                                    }
                                    if s_idx > 0 && ui.small_button("↑").clicked() {
                                        swap_steps = Some((s_idx - 1, s_idx));
                                    }
                                },
                            );
                        });
                    });
                }

                if let Some((a, b)) = swap_steps {
                    def.steps.swap(a, b);
                }
                if let Some(si) = remove_step {
                    def.steps.remove(si);
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("+ Press").clicked() {
                        def.steps.push(MacroStep::Press {
                            button: PhysicalButton::A,
                        });
                    }
                    if ui.button("+ Release").clicked() {
                        def.steps.push(MacroStep::Release {
                            button: PhysicalButton::A,
                        });
                    }
                    if ui.button("+ Wait 50ms").clicked() {
                        def.steps.push(MacroStep::WaitMs { ms: 50 });
                    }
                });
            });
            ui.add_space(8.0);
        }

        if let Some(mi) = remove_macro {
            self.profile.macros.definitions.remove(mi);
        }
    }

    fn render_gyro(&mut self, ui: &mut egui::Ui) {
        theme::section_header(
            ui,
            "Gyroscope",
            "Map onboard motion sensing to stick emulation or host mouse movement.",
        );

        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                theme::card_frame().show(ui, |ui| {
                    ui.label(egui::RichText::new("Output & Activation").size(14.5).strong());
                    ui.add_space(6.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.label("Output Mode:");
                        for (mode, label) in [
                            (GyroOutputMode::Off, "Off"),
                            (GyroOutputMode::RightStick, "Right Stick"),
                            (GyroOutputMode::LeftStick, "Left Stick"),
                            (GyroOutputMode::Mouse, "Mouse (Host)"),
                        ] {
                            if theme::pill_button(ui, self.profile.gyro.output_mode == mode, label)
                                .clicked()
                            {
                                self.profile.gyro.output_mode = mode;
                            }
                        }
                    });

                    let mut act_kind = match self.profile.gyro.activation {
                        GyroActivation::AlwaysOn => 0,
                        GyroActivation::HoldButton { .. } => 1,
                        GyroActivation::ToggleButton { .. } => 2,
                    };
                    let prev_act = act_kind;
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Activation:");
                        if theme::pill_button(ui, act_kind == 0, "Always On").clicked() {
                            act_kind = 0;
                        }
                        if theme::pill_button(ui, act_kind == 1, "Hold Button").clicked() {
                            act_kind = 1;
                        }
                        if theme::pill_button(ui, act_kind == 2, "Toggle Button").clicked() {
                            act_kind = 2;
                        }
                    });
                    if act_kind != prev_act {
                        self.profile.gyro.activation = match act_kind {
                            0 => GyroActivation::AlwaysOn,
                            1 => GyroActivation::HoldButton {
                                button: PhysicalButton::Lt,
                            },
                            _ => GyroActivation::ToggleButton {
                                button: PhysicalButton::Lt,
                            },
                        };
                    }
                    match &mut self.profile.gyro.activation {
                        GyroActivation::HoldButton { button }
                        | GyroActivation::ToggleButton { button } => {
                            ui.horizontal(|ui| {
                                button_combo(ui, "gyro_btn", "Trigger Button:", button);
                            });
                        }
                        GyroActivation::AlwaysOn => {}
                    }

                    ui.add_space(6.0);
                    ui.add(
                        egui::Slider::new(&mut self.profile.gyro.sensitivity_x, 1..=200)
                            .text("Sensitivity X"),
                    );
                    ui.add(
                        egui::Slider::new(&mut self.profile.gyro.sensitivity_y, 1..=200)
                            .text("Sensitivity Y"),
                    );
                    ui.add(
                        egui::Slider::new(&mut self.profile.gyro.deadzone, 0..=50).text("Deadzone"),
                    );
                });
            });

            cols[1].vertical(|ui| {
                theme::card_frame().show(ui, |ui| {
                    widgets::draw_curve_editor(ui, "gyro", &mut self.profile.gyro.curve);
                });
            });
        });
    }

    fn render_lighting(&mut self, ui: &mut egui::Ui) {
        theme::section_header(
            ui,
            "Lighting & Rumble",
            "Customize the front RGB LED strip and independent grip/trigger haptics.",
        );

        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                theme::card_frame().show(ui, |ui| {
                    ui.label(egui::RichText::new("RGB Lighting").size(14.5).strong());
                    ui.add_space(6.0);

                    widgets::draw_led_preview(ui, &self.profile.lighting);
                    ui.add_space(8.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.label("Mode:");
                        for (mode, label) in [
                            (LedMode::Off, "Off"),
                            (LedMode::Static, "Static"),
                            (LedMode::Breathing, "Breathing"),
                            (LedMode::Rainbow, "Rainbow"),
                            (LedMode::Reactive, "Reactive"),
                        ] {
                            if theme::pill_button(ui, self.profile.lighting.mode == mode, label)
                                .clicked()
                            {
                                self.profile.lighting.mode = mode;
                            }
                        }
                    });

                    ui.horizontal_wrapped(|ui| {
                        ui.label("Color:");
                        let mut rgb = [
                            self.profile.lighting.color.r,
                            self.profile.lighting.color.g,
                            self.profile.lighting.color.b,
                        ];
                        if ui.color_edit_button_srgb(&mut rgb).changed() {
                            self.profile.lighting.color = RgbColor {
                                r: rgb[0],
                                g: rgb[1],
                                b: rgb[2],
                            };
                        }
                        ui.label(
                            egui::RichText::new(format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]))
                                .monospace()
                                .color(theme::TEXT_MUTED),
                        );
                        for (name, preset) in [
                            ("Cyan", RgbColor { r: 56, g: 189, b: 248 }),
                            ("Crimson", RgbColor { r: 239, g: 68, b: 68 }),
                            ("Emerald", RgbColor { r: 34, g: 197, b: 94 }),
                            ("Violet", RgbColor { r: 168, g: 85, b: 247 }),
                        ] {
                            if ui.small_button(name).clicked() {
                                self.profile.lighting.color = preset;
                            }
                        }
                    });

                    ui.add(
                        egui::Slider::new(&mut self.profile.lighting.brightness, 0..=100)
                            .text("Brightness %"),
                    );
                    ui.add(
                        egui::Slider::new(&mut self.profile.lighting.speed, 0..=100)
                            .text("Speed %"),
                    );
                });
            });

            cols[1].vertical(|ui| {
                theme::card_frame().show(ui, |ui| {
                    ui.label(egui::RichText::new("Rumble Motors").size(14.5).strong());
                    ui.add_space(6.0);
                    ui.add(
                        egui::Slider::new(&mut self.profile.rumble.grip_left, 0..=100)
                            .text("Grip Rumble Left %"),
                    );
                    ui.add(
                        egui::Slider::new(&mut self.profile.rumble.grip_right, 0..=100)
                            .text("Grip Rumble Right %"),
                    );
                    ui.add(
                        egui::Slider::new(&mut self.profile.rumble.trigger_left, 0..=100)
                            .text("Trigger Rumble Left %"),
                    );
                    ui.add(
                        egui::Slider::new(&mut self.profile.rumble.trigger_right, 0..=100)
                            .text("Trigger Rumble Right %"),
                    );
                });
            });
        });
    }
}

fn button_combo(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash,
    label: &str,
    selected: &mut PhysicalButton,
) {
    if !label.is_empty() {
        ui.label(label);
    }
    egui::ComboBox::from_id_salt(id)
        .selected_text(format!("{selected:?}"))
        .show_ui(ui, |ui| {
            for btn in ALL_BUTTONS {
                ui.selectable_value(selected, btn, format!("{btn:?}"));
            }
        });
}

fn render_single_trigger(ui: &mut egui::Ui, id_prefix: &str, trig: &mut TriggerConfig) {
    widgets::draw_trigger_visualizer(ui, trig);
    ui.add_space(6.0);

    ui.horizontal(|ui| {
        ui.label("Mode:");
        if theme::pill_button(ui, trig.mode == TriggerMode::Analog, "Analog").clicked() {
            trig.mode = TriggerMode::Analog;
        }
        if theme::pill_button(ui, trig.mode == TriggerMode::HairTrigger, "Hair Trigger").clicked() {
            trig.mode = TriggerMode::HairTrigger;
        }
    });

    let max_inner = trig.outer_deadzone.saturating_sub(1);
    ui.add(
        egui::Slider::new(&mut trig.inner_deadzone, 0..=max_inner.min(50)).text("Inner Deadzone %"),
    );
    let min_outer = (trig.inner_deadzone + 1).max(20);
    ui.add(
        egui::Slider::new(&mut trig.outer_deadzone, min_outer..=100).text("Outer Deadzone %"),
    );
    ui.add(
        egui::Slider::new(&mut trig.hair_trigger_point, 1..=100).text("Hair Trigger Point %"),
    );

    ui.horizontal_wrapped(|ui| {
        ui.label("Vibration:");
        for (mode, label) in [
            (TriggerVibrationMode::Off, "Off"),
            (TriggerVibrationMode::SyncGrip, "SyncGrip"),
            (TriggerVibrationMode::Independent, "Independent"),
        ] {
            if theme::pill_button(ui, trig.vibration_mode == mode, label).clicked() {
                trig.vibration_mode = mode;
            }
        }
    });
    ui.add(
        egui::Slider::new(&mut trig.vibration_strength, 0..=100).text("Trigger Vibration %"),
    );

    ui.add_space(8.0);
    widgets::draw_curve_editor(ui, id_prefix, &mut trig.curve);
}

fn open_url(url: &str) -> std::io::Result<()> {
    std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map(|_| ())
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1160.0, 760.0])
            .with_min_inner_size([860.0, 580.0]),
        ..Default::default()
    };
    eframe::run_native(
        "vader4ctl - Vader 4 Pro Configurator",
        options,
        Box::new(|cc| Ok(Box::new(Vader4App::new(cc)))),
    )
}

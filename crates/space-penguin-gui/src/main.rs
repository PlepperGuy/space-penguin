mod jobs;
mod picker;
mod screen_tab;
mod theme;
mod widgets;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use eframe::egui::{self, Color32, Margin, Rounding, Stroke, Vec2};
use space_penguin_core::model::{
    ButtonAction, ButtonMapping, CircularityMode, ConnectionMode, ControllerCapabilities,
    ControllerModel, DEFAULT_MACRO_LOOP_INTERVAL, DeviceInfo, ForceFeedback, GyroActivation,
    GyroOutputMode, LedMode, LiveTriggerEffect, MacroDefinition, MacroStep, MacroTriggerMode,
    MouseButton, PhysicalButton, Profile, RgbColor, Slot, TriggerConfig, TriggerSide, TurboConfig,
    TurboMode,
};
use space_penguin_core::profile::{load_from_path, save_to_path};
use space_penguin_core::protocol::codec::{MAX_MACRO_ACTIONS, ProfileCodec, FlydigiCodec};
use space_penguin_core::protocol::{
    APEX4_SLEEP_OPTIONS_MIN, Apex4Settings, GlobalSettings, RawFlashBlob,
};
use space_penguin_core::transport::{ControllerTransport, MockTransport};
use space_penguin_core::update::{
    CURRENT_VERSION, InstallKind, ReleaseInfo, check_latest_release, detect_install_kind,
    self_update,
};

use jobs::{Job, Outcome, Running, Transport};
use screen_tab::{ScreenAction, ScreenState};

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
    Screen,
}

impl Tab {
    const ALL: [Self; 8] = [
        Self::Overview,
        Self::Buttons,
        Self::Sticks,
        Self::Triggers,
        Self::Macros,
        Self::Gyro,
        Self::Lighting,
        Self::Screen,
    ];

    fn from_arg(name: &str) -> Option<Self> {
        let needle = name.to_ascii_lowercase();
        Self::ALL
            .into_iter()
            .find(|t| t.base_label().to_ascii_lowercase().starts_with(&needle))
    }

    fn base_label(self) -> &'static str {
        match self {
            Self::Overview => "Overview & Slots",
            Self::Buttons => "Button Mapping",
            Self::Sticks => "Thumbsticks",
            Self::Triggers => "Triggers",
            Self::Macros => "Macros",
            Self::Gyro => "Gyroscope",
            Self::Lighting => "Lighting & Rumble",
            Self::Screen => "Screen",
        }
    }

    fn label_for(self, caps: ControllerCapabilities) -> &'static str {
        match self {
            Self::Lighting if !caps.has_rgb_lighting => "Rumble",
            _ => self.base_label(),
        }
    }

    fn supported(self, caps: ControllerCapabilities) -> bool {
        match self {
            Self::Gyro => caps.has_gyro,
            Self::Screen => caps.has_screen,
            _ => true,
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

struct SpacePenguinApp {
    tab: Tab,
    profile: Profile,
    saved_profile: Profile,
    profile_path: String,
    backup_dir: String,
    target_slot: Slot,
    status: String,
    status_is_error: bool,
    device_info: Option<DeviceInfo>,
    caps: ControllerCapabilities,
    transport: Option<Transport>,
    is_mock: bool,
    global_settings: Option<GlobalSettings>,
    apex_settings: Option<Apex4Settings>,
    allow_wireless_writes: bool,
    cached_base: Option<RawFlashBlob>,
    selected_button: Option<PhysicalButton>,
    running: Option<Running>,
    picker: Option<picker::Pending>,
    screen_state: ScreenState,
    update_state: UpdateState,
    update_rx: Option<Receiver<UpdateMsg>>,
    update_banner_dismissed: bool,
    show_update_modal: bool,
}

impl SpacePenguinApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply_theme(&cc.egui_ctx);

        let args: Vec<String> = std::env::args().collect();
        let initial_tab = args
            .iter()
            .position(|a| a == "--tab")
            .and_then(|i| args.get(i + 1))
            .and_then(|name| Tab::from_arg(name))
            .unwrap_or(Tab::Overview);

        let default_profile = Profile::default();
        let mut app = Self {
            tab: initial_tab,
            profile: default_profile.clone(),
            saved_profile: default_profile,
            profile_path: "examples/default-profile.toml".to_string(),
            backup_dir: "backups".to_string(),
            target_slot: Slot::Slot1,
            status: "Looking for Flydigi controller…".to_string(),
            status_is_error: false,
            device_info: None,
            caps: ControllerModel::Vader4Pro.capabilities(),
            transport: None,
            is_mock: false,
            global_settings: None,
            apex_settings: None,
            allow_wireless_writes: false,
            cached_base: None,
            selected_button: None,
            running: None,
            picker: None,
            screen_state: ScreenState::default(),
            update_state: UpdateState::Idle,
            update_rx: None,
            update_banner_dismissed: false,
            show_update_modal: false,
        };

        if let Some(file) = find_positional_file(&args) {
            app.open_file(&file, &cc.egui_ctx);
        }

        app.start_job(Job::Connect, "Connecting to controller…", &cc.egui_ctx);
        app.start_update_check(cc.egui_ctx.clone());
        app
    }

    fn connected(&self) -> bool {
        self.device_info.is_some()
    }

    fn is_wireless(&self) -> bool {
        self.device_info
            .as_ref()
            .is_some_and(|d| d.mode == ConnectionMode::WirelessDongle)
    }

    fn busy(&self) -> bool {
        self.running.is_some()
    }

    fn is_dirty(&self) -> bool {
        self.profile != self.saved_profile
    }

    fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status = msg.into();
        self.status_is_error = is_error;
    }

    fn start_job(&mut self, job: Job, label: &str, ctx: &egui::Context) {
        if self.running.is_some() {
            return;
        }
        let transport = self.transport.take();
        self.running = Some(jobs::spawn(job, transport, label.to_string(), ctx.clone()));
    }

    fn poll_job(&mut self) {
        let Some(running) = &self.running else {
            return;
        };
        let Some((transport, result)) = running.poll() else {
            return;
        };
        self.running = None;
        self.transport = transport;
        match result {
            Ok(outcome) => self.apply_outcome(outcome),
            Err(err) => {
                if self.transport.is_none() && !self.is_mock {
                    // Initial or reconnect failed: fall back smoothly to Mock mode.
                    let msg = err.to_string();
                    self.use_mock(ControllerModel::Vader4Pro);
                    self.set_status(format!("No controller found ({msg}); using Mock mode"), false);
                } else {
                    self.set_status(err.to_string(), true);
                }
            }
        }
    }

    fn apply_outcome(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Connected {
                info,
                apex,
                global,
                slot,
            } => {
                self.is_mock = false;
                self.allow_wireless_writes = false;
                self.caps = info.capabilities();
                self.target_slot = info.active_slot;
                self.apex_settings = apex;
                self.global_settings = global;
                let model = info.model.clone();
                self.device_info = Some(info);
                if !self.tab.supported(self.caps) {
                    self.tab = Tab::Overview;
                }
                match slot {
                    Ok((slot, blob)) => {
                        if self.load_decoded_blob(slot, blob) {
                            self.set_status(format!("Connected to {model} · loaded {slot}"), false);
                        }
                    }
                    Err(e) => self.set_status(
                        format!("Connected to {model}, but reading { } failed: {e}", self.target_slot),
                        true,
                    ),
                }
            }
            Outcome::SlotRead(slot, blob) => {
                if self.load_decoded_blob(slot, blob) {
                    self.set_status(format!("Read {slot} from controller"), false);
                }
            }
            Outcome::Applied {
                slot,
                encoded,
                backup,
            } => {
                self.cached_base = Some(encoded);
                self.saved_profile = self.profile.clone();
                self.set_status(
                    format!(
                        "Applied '{}' to {slot} (backup: {})",
                        self.profile.name,
                        backup.display()
                    ),
                    false,
                );
            }
            Outcome::BackedUp(dir) => {
                self.set_status(format!("Backed up all 4 slots to {}/", dir.display()), false);
            }
            Outcome::Switched(slot) => {
                if let Some(info) = &mut self.device_info {
                    info.active_slot = slot;
                }
                self.target_slot = slot;
                self.profile.basic.active_slot = slot;
                self.set_status(format!("Active controller slot switched to {slot}"), false);
            }
            Outcome::ApexSettings(apex, msg) => {
                self.apex_settings = apex;
                self.set_status(msg, false);
            }
            Outcome::GlobalSettings(global, msg) => {
                self.global_settings = global;
                self.set_status(msg, false);
            }
            Outcome::Message(msg) => {
                self.set_status(msg, false);
            }
        }
    }

    fn load_decoded_blob(&mut self, slot: Slot, blob: RawFlashBlob) -> bool {
        match FlydigiCodec.decode_profile(&blob) {
            Ok(decoded) => {
                self.target_slot = slot;
                self.cached_base = Some(blob);
                self.profile = decoded.clone();
                self.saved_profile = decoded;
                true
            }
            Err(e) => {
                self.set_status(format!("Decode error on {slot}: {e}"), true);
                false
            }
        }
    }

    fn use_mock(&mut self, model: ControllerModel) {
        let mut mock = MockTransport::for_model(model);
        let info = mock.device_info().expect("mock device info");
        self.caps = info.capabilities();
        self.target_slot = info.active_slot;
        self.apex_settings = mock.read_apex4_settings().ok().flatten();
        self.global_settings = mock.read_global_settings().ok().flatten();
        if let Ok(blob) = mock.read_raw_slot(self.target_slot) {
            let _ = self.load_decoded_blob(self.target_slot, blob);
        }
        self.device_info = Some(info);
        self.transport = Some(Box::new(mock));
        self.is_mock = true;
        self.allow_wireless_writes = false;
        if !self.tab.supported(self.caps) {
            self.tab = Tab::Overview;
        }
        self.set_status(
            format!("Switched to in-memory Mock ({})", self.caps.display_name),
            false,
        );
    }

    fn open_file(&mut self, path: &Path, ctx: &egui::Context) {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase);
        match ext.as_deref() {
            Some("toml" | "json") => {
                self.profile_path = path.display().to_string();
                match load_from_path(path) {
                    Ok(p) => {
                        self.profile = p;
                        self.set_status(format!("Loaded {}", path.display()), false);
                    }
                    Err(e) => self.set_status(format!("Load error: {e}"), true),
                }
            }
            Some("png" | "jpg" | "jpeg" | "gif" | "bin") => {
                self.screen_state.path = path.display().to_string();
                self.screen_state.interval_override = None;
                self.screen_state.load_image(ctx);
                if self.caps.has_screen {
                    self.tab = Tab::Screen;
                }
                if let Some(err) = &self.screen_state.error {
                    self.set_status(err.clone(), true);
                } else {
                    self.set_status(format!("Loaded screen image {}", path.display()), false);
                }
            }
            _ => {
                self.set_status(
                    format!(
                        "Unsupported file '{}'; expected .toml/.json or .png/.jpg/.gif/.bin",
                        path.display()
                    ),
                    true,
                );
            }
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(file) = dropped.into_iter().find_map(|f| f.path) {
            self.open_file(&file, ctx);
        }
    }

    fn open_picker(&mut self, purpose: picker::Purpose, start: &str, ctx: &egui::Context) {
        if self.picker.is_some() {
            return;
        }
        self.picker = Some(picker::open(purpose, start, ctx.clone()));
    }

    fn poll_picker(&mut self, ctx: &egui::Context) {
        let Some(pending) = &self.picker else {
            return;
        };
        let Some(result) = pending.poll() else {
            return;
        };
        let purpose = pending.purpose;
        self.picker = None;
        let Some(path) = result else {
            return;
        };
        match purpose {
            picker::Purpose::OpenProfile => self.open_file(&path, ctx),
            picker::Purpose::SaveProfile => {
                self.profile_path = path.display().to_string();
                match save_to_path(&self.profile, &path) {
                    Ok(()) => self.set_status(format!("Saved {}", path.display()), false),
                    Err(e) => self.set_status(format!("Save error: {e}"), true),
                }
            }
            picker::Purpose::OpenImage => {
                self.screen_state.path = path.display().to_string();
                self.screen_state.interval_override = None;
                self.screen_state.load_image(ctx);
            }
        }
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
                        self.set_status(format!("New release available: {}", info.tag_name), false);
                        self.update_state = UpdateState::Available(info);
                    } else {
                        self.update_state = UpdateState::UpToDate(info.tag_name);
                    }
                }
                UpdateMsg::Checked(Err(err)) => {
                    self.update_state = UpdateState::Error(err);
                }
                UpdateMsg::Applied(Ok(version)) => {
                    self.set_status(
                        format!("Updated to v{version}. Restart spacepenguin-gui to use it."),
                        false,
                    );
                    self.update_state = UpdateState::Updated(version);
                }
                UpdateMsg::Applied(Err(err)) => {
                    self.set_status(format!("Update failed: {err}"), true);
                    self.update_state = UpdateState::Error(err);
                }
            }
        }
    }

    fn trigger_apply(&mut self, ctx: &egui::Context) {
        if let Err(e) = self.profile.validate() {
            self.set_status(format!("Profile validation failed: {e}"), true);
            return;
        }
        self.start_job(
            Job::Apply {
                slot: self.target_slot,
                profile: Box::new(self.profile.clone()),
                backup_dir: PathBuf::from(&self.backup_dir),
                wireless: self.allow_wireless_writes,
            },
            &format!("Applying to {}", self.target_slot),
            ctx,
        );
    }
}

impl eframe::App for SpacePenguinApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_job();
        self.poll_picker(ctx);
        self.poll_update_channel();
        self.handle_dropped_files(ctx);

        let busy = self.busy();
        let connected = self.connected();
        let can_write = connected && !busy && (!self.is_wireless() || self.allow_wireless_writes);
        let active_slot = self.device_info.as_ref().map(|d| d.active_slot);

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
                        egui::RichText::new("Space Penguin")
                            .size(18.0)
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    theme::badge(ui, &format!("v{CURRENT_VERSION}"), theme::ACCENT);

                    let conn_color = if !connected {
                        theme::DANGER
                    } else if self.is_mock {
                        theme::WARNING
                    } else {
                        theme::SUCCESS
                    };
                    let conn_text = match &self.device_info {
                        Some(info) => format!(
                            "{} · {} · FW {}",
                            self.caps.short_name, info.mode, info.firmware_version
                        ),
                        None => "Disconnected".to_string(),
                    };
                    theme::badge(ui, &conn_text, conn_color);

                    if self.is_dirty() {
                        theme::badge(ui, "Unsaved changes", theme::WARNING);
                    }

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
                        let apply_clicked = ui
                            .add_enabled_ui(can_write, |ui| {
                                theme::primary_button(ui, "Apply to Controller")
                            })
                            .inner
                            .on_hover_text(if self.is_wireless() && !self.allow_wireless_writes {
                                "Enable wireless writes in Overview & Slots first"
                            } else {
                                "Back up the target slot and write this profile"
                            })
                            .clicked();
                        if apply_clicked {
                            self.trigger_apply(ctx);
                        }

                        if ui
                            .add_enabled(connected && !busy, egui::Button::new("Read Slot"))
                            .clicked()
                        {
                            self.start_job(
                                Job::ReadSlot(self.target_slot),
                                &format!("Reading {}", self.target_slot),
                                ctx,
                            );
                        }
                        if ui
                            .add_enabled(
                                connected && !busy && active_slot != Some(self.target_slot),
                                egui::Button::new("Set Active"),
                            )
                            .clicked()
                        {
                            self.start_job(
                                Job::SwitchSlot(self.target_slot),
                                &format!("Switching to {}", self.target_slot),
                                ctx,
                            );
                        }
                        if ui
                            .add_enabled(connected && !busy, egui::Button::new("Backup All"))
                            .clicked()
                        {
                            self.start_job(
                                Job::BackupAll(PathBuf::from(&self.backup_dir)),
                                "Backing up all slots",
                                ctx,
                            );
                        }

                        ui.separator();
                        for n in (1..=4u8).rev() {
                            if let Ok(slot) = Slot::try_from(n) {
                                let selected = self.target_slot == slot;
                                let is_active = active_slot == Some(slot);
                                let label = if is_active {
                                    format!("S{n}*")
                                } else {
                                    format!("S{n}")
                                };
                                if theme::pill_button(ui, selected, &label).clicked() {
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
                                        "Updated binaries to v{ver}! Please restart spacepenguin-gui to launch the new version."
                                    ))
                                    .color(theme::SUCCESS)
                                    .strong(),
                                );
                            });
                    }
                }

                // Host-only emulation notice
                let warnings = FlydigiCodec::host_emulation_warnings(&self.profile);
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
                    if let Some(job) = &self.running {
                        ui.spinner();
                        ui.label(
                            egui::RichText::new(&job.label)
                                .color(theme::ACCENT)
                                .size(12.0),
                        );
                        if let Some(frac) = job.progress.fraction() {
                            ui.add(
                                egui::ProgressBar::new(frac)
                                    .desired_width(140.0)
                                    .show_percentage(),
                            );
                        }
                    } else {
                        let status_color = if self.status_is_error {
                            theme::DANGER
                        } else {
                            theme::TEXT_MUTED
                        };
                        ui.label(
                            egui::RichText::new(&self.status)
                                .color(status_color)
                                .size(12.0),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(!busy, egui::Button::new("Use Mock").small())
                            .clicked()
                        {
                            self.use_mock(self.caps.model);
                        }
                        if ui
                            .add_enabled(!busy, egui::Button::new("Reconnect USB").small())
                            .clicked()
                        {
                            self.start_job(Job::Connect, "Reconnecting controller…", ctx);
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
                    if !tab.supported(self.caps) {
                        continue;
                    }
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
                        egui::Button::new(
                            egui::RichText::new(tab.label_for(self.caps))
                                .color(text_color)
                                .size(13.5),
                        )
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
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Load").clicked() {
                            let path = PathBuf::from(&self.profile_path);
                            self.open_file(&path, ctx);
                        }
                        if ui.button("Save").clicked() {
                            match save_to_path(&self.profile, &PathBuf::from(&self.profile_path)) {
                                Ok(()) => {
                                    self.set_status(format!("Saved {}", self.profile_path), false);
                                }
                                Err(e) => self.set_status(format!("Save error: {e}"), true),
                            }
                        }
                        if picker::available() {
                            if ui
                                .add_enabled(self.picker.is_none(), egui::Button::new("Browse…"))
                                .clicked()
                            {
                                let start = self.profile_path.clone();
                                self.open_picker(picker::Purpose::OpenProfile, &start, ctx);
                            }
                            if ui
                                .add_enabled(self.picker.is_none(), egui::Button::new("Save As…"))
                                .clicked()
                            {
                                let start = self.profile_path.clone();
                                self.open_picker(picker::Purpose::SaveProfile, &start, ctx);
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
                            egui::Button::new(btn_label)
                                .min_size(Vec2::new(ui.available_width(), 28.0)),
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
                    Tab::Overview => self.render_overview(ui, ctx),
                    Tab::Buttons => self.render_buttons(ui),
                    Tab::Sticks => self.render_sticks(ui),
                    Tab::Triggers => self.render_triggers(ui, ctx),
                    Tab::Macros => self.render_macros(ui),
                    Tab::Gyro => self.render_gyro(ui),
                    Tab::Lighting => self.render_lighting(ui),
                    Tab::Screen => self.render_screen(ui, ctx),
                });
            });

        if self.show_update_modal {
            self.render_update_modal(ctx);
        }
    }
}

impl SpacePenguinApp {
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
                            egui::RichText::new(format!("Space Penguin {}", info.tag_name))
                                .size(17.0)
                                .strong(),
                        );
                        theme::badge(
                            ui,
                            &format!("Current: v{CURRENT_VERSION}"),
                            theme::TEXT_MUTED,
                        );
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
                                    "{} is read-only. Run `sudo spacepenguin update` in terminal, or download from GitHub.",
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
                        format!("Successfully updated to v{ver}! Restart spacepenguin-gui to apply."),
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

    fn render_overview(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        theme::section_header(
            ui,
            "Overview & Slots",
            "Configure profile name, connection mode, and controller-wide hardware settings.",
        );

        let busy = self.busy();
        let connected = self.connected();

        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                theme::card_frame().show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Onboard Profile")
                            .size(14.5)
                            .strong(),
                    );
                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        ui.label("Profile Name:");
                        ui.text_edit_singleline(&mut self.profile.name);
                    });
                    let char_count = self.profile.name.encode_utf16().count();
                    if char_count > 10 {
                        ui.colored_label(
                            theme::WARNING,
                            format!("{char_count}/10 UTF-16 chars (truncated on controller)"),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new(format!("{char_count} / 10 chars stored in flash"))
                                .size(11.5)
                                .color(theme::TEXT_MUTED),
                        );
                    }

                    if let Some(info) = &self.device_info {
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "Device: {} · VID:PID {:04X}:{:04X}",
                                info.model, info.vid, info.pid
                            ))
                            .size(12.0)
                            .color(theme::TEXT_MUTED),
                        );
                    }

                    if self.is_mock {
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new("Preview Model (Mock Mode)")
                                .size(13.0)
                                .strong(),
                        );
                        ui.horizontal_wrapped(|ui| {
                            for &model in ControllerModel::all_supported() {
                                let mcaps = model.capabilities();
                                if theme::pill_button(
                                    ui,
                                    self.caps.model == model,
                                    mcaps.short_name,
                                )
                                .clicked()
                                    && self.caps.model != model
                                {
                                    self.use_mock(model);
                                    break;
                                }
                            }
                        });
                    }

                    if self.is_wireless() {
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(4.0);
                        ui.checkbox(
                            &mut self.allow_wireless_writes,
                            "Allow profile writes over 2.4 GHz dongle",
                        );
                        ui.label(
                            egui::RichText::new(
                                "Opt-in: wireless writes verify by read-back (~7–13 s). The USB cable is safer if the dongle resets after saving.",
                            )
                            .size(11.5)
                            .color(theme::WARNING),
                        );
                    }
                });
            });

            cols[1].vertical(|ui| {
                theme::card_frame().show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Hardware Controller Settings")
                            .size(14.5)
                            .strong(),
                    );
                    ui.add_space(6.0);

                    if self.caps.has_apex4_settings {
                        if let Some(apex) = &mut self.apex_settings {
                            ui.label("Sleep Timeout:");
                            ui.horizontal_wrapped(|ui| {
                                for &min in &APEX4_SLEEP_OPTIONS_MIN {
                                    let label = match min {
                                        0 => "Never".to_string(),
                                        m => format!("{m}m"),
                                    };
                                    if theme::pill_button(
                                        ui,
                                        apex.sleep_timeout_min == min,
                                        &label,
                                    )
                                    .clicked()
                                    {
                                        apex.sleep_timeout_min = min;
                                    }
                                }
                            });
                            ui.add_space(4.0);
                            ui.checkbox(
                                &mut apex.quick_switch_config,
                                "Quick-switch onboard profiles (button combo)",
                            );
                            match &mut apex.status_bar_always_on {
                                Some(always_on) => {
                                    ui.checkbox(always_on, "Keep screen status bar always on");
                                }
                                None => {
                                    ui.label(
                                        egui::RichText::new(
                                            "Screen status bar setting requires a USB cable (not relayed over dongle).",
                                        )
                                        .size(12.0)
                                        .color(theme::TEXT_MUTED),
                                    );
                                }
                            }

                            ui.add_space(8.0);
                            let apex_copy = *apex;
                            ui.horizontal(|ui| {
                                if ui
                                    .add_enabled(connected && !busy, egui::Button::new("Refresh"))
                                    .clicked()
                                {
                                    self.start_job(
                                        Job::ReadApexSettings,
                                        "Reading controller settings…",
                                        ctx,
                                    );
                                }
                                if ui
                                    .add_enabled_ui(connected && !busy, |ui| {
                                        theme::primary_button(ui, "Save Controller Settings")
                                    })
                                    .inner
                                    .clicked()
                                {
                                    self.start_job(
                                        Job::WriteApexSettings(apex_copy),
                                        "Saving controller settings…",
                                        ctx,
                                    );
                                }
                            });
                        } else {
                            ui.label(
                                egui::RichText::new(
                                    "Controller settings unavailable (click Refresh or reconnect).",
                                )
                                .color(theme::TEXT_MUTED),
                            );
                            if ui
                                .add_enabled(connected && !busy, egui::Button::new("Refresh"))
                                .clicked()
                            {
                                self.start_job(
                                    Job::ReadApexSettings,
                                    "Reading controller settings…",
                                    ctx,
                                );
                            }
                        }
                    } else if self.caps.has_func_global_settings {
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
                                    if theme::pill_button(ui, sel, &format!("{bits}-bit")).clicked()
                                    {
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
                            let gs_copy = gs.clone();
                            ui.horizontal(|ui| {
                                if ui
                                    .add_enabled(
                                        connected && !busy,
                                        egui::Button::new("Refresh Global"),
                                    )
                                    .clicked()
                                {
                                    self.start_job(
                                        Job::ReadGlobal,
                                        "Reading global settings…",
                                        ctx,
                                    );
                                }
                                if ui
                                    .add_enabled_ui(connected && !busy, |ui| {
                                        theme::primary_button(ui, "Write Global Settings")
                                    })
                                    .inner
                                    .clicked()
                                {
                                    self.start_job(
                                        Job::WriteGlobal(gs_copy),
                                        "Writing global settings…",
                                        ctx,
                                    );
                                }
                            });
                        } else {
                            ui.label(
                                egui::RichText::new(
                                    "Global settings unavailable (reconnect or click Refresh).",
                                )
                                .color(theme::TEXT_MUTED),
                            );
                            if ui
                                .add_enabled(connected && !busy, egui::Button::new("Refresh Global"))
                                .clicked()
                            {
                                self.start_job(Job::ReadGlobal, "Reading global settings…", ctx);
                            }
                        }
                    } else {
                        ui.label(
                            egui::RichText::new(
                                "Hardware-wide settings are not mapped for this controller model.",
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
                let ff_label = if self.caps.has_force_feedback_triggers {
                    format!(
                        "LT {} | RT {}",
                        ff_short_name(&self.profile.triggers.left.force_feedback),
                        ff_short_name(&self.profile.triggers.right.force_feedback)
                    )
                } else {
                    format!(
                        "LT {}–{}% | RT {}–{}%",
                        self.profile.triggers.left.inner_deadzone,
                        self.profile.triggers.left.outer_deadzone,
                        self.profile.triggers.right.inner_deadzone,
                        self.profile.triggers.right.outer_deadzone,
                    )
                };
                theme::badge(ui, &ff_label, theme::WARNING);
                theme::badge(
                    ui,
                    &format!("{} / 5 Macros", self.profile.macros.definitions.len()),
                    theme::SUCCESS,
                );
                if self.caps.has_gyro {
                    theme::badge(
                        ui,
                        &format!("Gyro: {:?}", self.profile.gyro.output_mode),
                        theme::ACCENT,
                    );
                }
                if self.caps.has_rgb_lighting {
                    theme::badge(
                        ui,
                        &format!("LED: {:?}", self.profile.lighting.mode),
                        Color32::from_rgb(
                            self.profile.lighting.color.r,
                            self.profile.lighting.color.g,
                            self.profile.lighting.color.b,
                        ),
                    );
                }
            });
        });
    }

    fn render_buttons(&mut self, ui: &mut egui::Ui) {
        theme::section_header(
            ui,
            "Button Mapping",
            "Click any button on the controller diagram to highlight or create its mapping.",
        );

        let supported_buttons = self.caps.supported_buttons();

        theme::card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(clicked_btn) = widgets::draw_controller_diagram(
                    ui,
                    &self.profile.buttons.mappings,
                    self.selected_button,
                    self.caps,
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
                    ui.label(egui::RichText::new("Quick Actions").size(14.0).strong());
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
                        let next_btn = supported_buttons.iter().copied().find(|b| {
                            !self
                                .profile
                                .buttons
                                .mappings
                                .iter()
                                .any(|m| m.physical == *b)
                        });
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
                            self.set_status("All physical buttons already mapped", false);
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
                    button_combo(
                        ui,
                        format!("phys_{idx}"),
                        "Physical",
                        &mut mapping.physical,
                        &supported_buttons,
                    );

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
                            4 => ButtonAction::KeyboardKey { key: "F12".into() },
                            _ => ButtonAction::MouseButton {
                                button: MouseButton::Left,
                            },
                        };
                    }

                    match &mut mapping.action {
                        ButtonAction::GamepadButton { button } => {
                            button_combo(
                                ui,
                                format!("target_{idx}"),
                                "Target",
                                button,
                                &supported_buttons,
                            );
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
                                mode: TurboMode::Hold,
                            })
                        } else {
                            None
                        };
                    }
                    if let Some(turbo) = &mut mapping.turbo {
                        if turbo.enabled {
                            theme::segmented_pills(
                                ui,
                                &mut turbo.mode,
                                &[(TurboMode::Hold, "Hold"), (TurboMode::Toggle, "Toggle")],
                            );
                            ui.add(egui::Slider::new(&mut turbo.rate_hz, 1..=254).text("Freq"));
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

        let show_circularity = self.caps.has_stick_circularity;
        ui.columns(2, |cols| {
            let (left_col, right_col) = cols.split_at_mut(1);
            for (col, id_prefix, title, stick) in [
                (&mut left_col[0], "ls", "Left Stick", &mut self.profile.sticks.left),
                (
                    &mut right_col[0],
                    "rs",
                    "Right Stick",
                    &mut self.profile.sticks.right,
                ),
            ] {
                theme::card_frame().show(col, |ui| {
                    ui.label(egui::RichText::new(title).size(15.0).strong());
                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        widgets::draw_stick_visualizer(ui, stick);
                        ui.vertical(|ui| {
                            let max_inner = stick.outer_deadzone.saturating_sub(1);
                            ui.add(
                                egui::Slider::new(
                                    &mut stick.inner_deadzone,
                                    0..=max_inner.min(50),
                                )
                                .text("Inner DZ %"),
                            );
                            let min_outer = (stick.inner_deadzone + 1).max(50);
                            ui.add(
                                egui::Slider::new(&mut stick.outer_deadzone, min_outer..=100)
                                    .text("Outer DZ %"),
                            );
                            if show_circularity {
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
                            }
                        });
                    });

                    ui.add_space(8.0);
                    widgets::draw_curve_editor(ui, id_prefix, &mut stick.curve);
                });
            }
        });
    }

    fn render_triggers(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let subtitle = if self.caps.has_force_feedback_triggers {
            "Configure deadzones, response curves, and adaptive force-feedback effects."
        } else {
            "Configure analog trigger travel deadzones and response curves."
        };
        theme::section_header(ui, "Triggers", subtitle);

        let caps = self.caps;
        let can_preview = caps.has_force_feedback_triggers && self.connected() && !self.busy();
        let mut preview_side: Option<(TriggerSide, LiveTriggerEffect)> = None;

        ui.columns(2, |cols| {
            let (left_col, right_col) = cols.split_at_mut(1);
            for (col, id_prefix, title, side, trig) in [
                (
                    &mut left_col[0],
                    "lt",
                    "Left Trigger (LT)",
                    TriggerSide::Left,
                    &mut self.profile.triggers.left,
                ),
                (
                    &mut right_col[0],
                    "rt",
                    "Right Trigger (RT)",
                    TriggerSide::Right,
                    &mut self.profile.triggers.right,
                ),
            ] {
                theme::card_frame().show(col, |ui| {
                    ui.label(egui::RichText::new(title).size(15.0).strong());
                    ui.add_space(6.0);
                    if render_single_trigger(ui, id_prefix, trig, caps, can_preview) {
                        preview_side = Some((side, ff_preview(&trig.force_feedback)));
                    }
                });
            }
        });

        if let Some((side, effect)) = preview_side {
            let label = match side {
                TriggerSide::Left => "Previewing left trigger…",
                TriggerSide::Right => "Previewing right trigger…",
            };
            self.start_job(
                Job::TriggerEffect {
                    sides: vec![side],
                    effect,
                },
                label,
                ctx,
            );
        }

        if caps.has_force_feedback_triggers {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(can_preview, egui::Button::new("■ Stop Preview"))
                    .on_hover_text("Restore the trigger settings stored in the active slot")
                    .clicked()
                {
                    self.start_job(Job::TriggerReset, "Restoring trigger settings…", ctx);
                }
            });
        }
    }

    fn render_macros(&mut self, ui: &mut egui::Ui) {
        theme::section_header(
            ui,
            "Onboard Macros",
            "Create up to 5 hardware-stored button sequences with millisecond timing.",
        );

        let supported_buttons = self.caps.supported_buttons();
        let total_actions: usize = self
            .profile
            .macros
            .definitions
            .iter()
            .map(|m| {
                m.steps
                    .iter()
                    .filter(|s| !matches!(s, MacroStep::WaitMs { .. }))
                    .count()
            })
            .sum();

        ui.horizontal(|ui| {
            theme::badge(
                ui,
                &format!("{} / 5 Macros Defined", self.profile.macros.definitions.len()),
                theme::ACCENT,
            );
            let budget_color = if total_actions > MAX_MACRO_ACTIONS {
                theme::DANGER
            } else {
                theme::SUCCESS
            };
            theme::badge(
                ui,
                &format!("{total_actions} / {MAX_MACRO_ACTIONS} Actions"),
                budget_color,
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
                    loop_interval: DEFAULT_MACRO_LOOP_INTERVAL,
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
                    ui.text_edit_singleline(&mut def.name).on_hover_text(
                        "Saved in local TOML/JSON files only; onboard flash always decodes as Macro 1..5",
                    );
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

                if !self.caps.v30_layout {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Loop Interval (MacroRepeat):");
                        ui.add(egui::DragValue::new(&mut def.loop_interval).range(0..=254))
                            .on_hover_text(
                                "Stored in V3.1 onboard flash at byte 820 (MacroRepeat / cycleInterval) in 10 ms units for Hold Loop and Toggle Loop modes.",
                            );
                        ui.label(
                            egui::RichText::new(format!(
                                "× 10 ms = {} ms (0–254, default 3 = 30 ms)",
                                u32::from(def.loop_interval) * 10
                            ))
                            .size(11.5)
                            .color(theme::TEXT_MUTED),
                        );
                    });
                }

                let trailing_ms = def.trailing_wait_ms();
                if trailing_ms > 0 {
                    let last_btn = def.steps.iter().rev().find_map(|s| match s {
                        MacroStep::Press { button } | MacroStep::Release { button } => {
                            Some(*button)
                        }
                        MacroStep::WaitMs { .. } => None,
                    });
                    ui.add_space(4.0);
                    egui::Frame::none()
                        .fill(Color32::from_rgb(56, 40, 14))
                        .stroke(Stroke::new(1.0_f32, theme::WARNING))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(Margin::symmetric(10.0, 6.0))
                        .show(ui, |ui| {
                            ui.colored_label(
                                Color32::from_rgb(255, 215, 130),
                                format!(
                                    "Trailing Wait ({trailing_ms} ms) is not saved to onboard flash (only waits before a Press/Release action are stored)."
                                ),
                            );
                            ui.horizontal_wrapped(|ui| {
                                if let Some(btn) = last_btn {
                                    if ui
                                        .small_button(format!("Append trailing Release ({btn:?})"))
                                        .clicked()
                                    {
                                        def.steps.push(MacroStep::Release { button: btn });
                                    }
                                }
                                if ui.small_button("Move Wait to start").clicked() {
                                    let split = def
                                        .steps
                                        .iter()
                                        .rposition(|s| !matches!(s, MacroStep::WaitMs { .. }))
                                        .map_or(0, |i| i + 1);
                                    if split > 0 && split < def.steps.len() {
                                        let tail = def.steps.split_off(split);
                                        let mut reordered = tail;
                                        reordered.append(&mut def.steps);
                                        def.steps = reordered;
                                    }
                                }
                            });
                        });
                }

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
                                    button_combo(
                                        ui,
                                        format!("m_{m_idx}_btn_{s_idx}"),
                                        "",
                                        button,
                                        &supported_buttons,
                                    );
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

        let supported_buttons = self.caps.supported_buttons();
        let show_curve = self.caps.has_gyro_curve;

        let draw_settings = |ui: &mut egui::Ui, gyro: &mut space_penguin_core::model::GyroConfig| {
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
                        if theme::pill_button(ui, gyro.output_mode == mode, label).clicked() {
                            gyro.output_mode = mode;
                        }
                    }
                });

                let mut act_kind = match gyro.activation {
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
                    gyro.activation = match act_kind {
                        0 => GyroActivation::AlwaysOn,
                        1 => GyroActivation::HoldButton {
                            button: PhysicalButton::Lt,
                        },
                        _ => GyroActivation::ToggleButton {
                            button: PhysicalButton::Lt,
                        },
                    };
                }
                match &mut gyro.activation {
                    GyroActivation::HoldButton { button }
                    | GyroActivation::ToggleButton { button } => {
                        ui.horizontal(|ui| {
                            button_combo(
                                ui,
                                "gyro_btn",
                                "Trigger Button:",
                                button,
                                &supported_buttons,
                            );
                        });
                    }
                    GyroActivation::AlwaysOn => {}
                }

                ui.add_space(6.0);
                ui.add(
                    egui::Slider::new(&mut gyro.sensitivity_x, 1..=200).text("Sensitivity X"),
                );
                ui.add(
                    egui::Slider::new(&mut gyro.sensitivity_y, 1..=200).text("Sensitivity Y"),
                );
                ui.add(egui::Slider::new(&mut gyro.deadzone, 0..=50).text("Deadzone"));
                ui.checkbox(&mut gyro.racing_mode, "Racing / Steering Wheel Mode");
            });
        };

        if show_curve {
            ui.columns(2, |cols| {
                cols[0].vertical(|ui| draw_settings(ui, &mut self.profile.gyro));
                cols[1].vertical(|ui| {
                    theme::card_frame().show(ui, |ui| {
                        widgets::draw_curve_editor(ui, "gyro", &mut self.profile.gyro.curve);
                    });
                });
            });
        } else {
            draw_settings(ui, &mut self.profile.gyro);
        }
    }

    fn render_lighting(&mut self, ui: &mut egui::Ui) {
        let title = if self.caps.has_rgb_lighting {
            "Lighting & Rumble"
        } else {
            "Rumble"
        };
        let subtitle = if self.caps.has_rgb_lighting {
            "Customize the onboard RGB lighting and haptic rumble motors."
        } else {
            "Customize onboard grip rumble motor intensity."
        };
        theme::section_header(ui, title, subtitle);

        let show_rgb = self.caps.has_rgb_lighting;
        let show_trig_rumble = self.caps.has_trigger_rumble;

        let draw_rumble = |ui: &mut egui::Ui, rumble: &mut space_penguin_core::model::RumbleConfig| {
            theme::card_frame().show(ui, |ui| {
                ui.label(egui::RichText::new("Rumble Motors").size(14.5).strong());
                ui.add_space(6.0);
                ui.add(egui::Slider::new(&mut rumble.grip_left, 0..=100).text("Grip Rumble Left %"));
                ui.add(
                    egui::Slider::new(&mut rumble.grip_right, 0..=100).text("Grip Rumble Right %"),
                );
                if show_trig_rumble {
                    ui.add(
                        egui::Slider::new(&mut rumble.trigger_left, 0..=100)
                            .text("Trigger Rumble Left %"),
                    );
                    ui.add(
                        egui::Slider::new(&mut rumble.trigger_right, 0..=100)
                            .text("Trigger Rumble Right %"),
                    );
                }
            });
        };

        if show_rgb {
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
                                if theme::pill_button(
                                    ui,
                                    self.profile.lighting.mode == mode,
                                    label,
                                )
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
                                egui::RichText::new(format!(
                                    "#{:02X}{:02X}{:02X}",
                                    rgb[0], rgb[1], rgb[2]
                                ))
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

                cols[1].vertical(|ui| draw_rumble(ui, &mut self.profile.rumble));
            });
        } else {
            draw_rumble(ui, &mut self.profile.rumble);
        }
    }

    fn render_screen(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let connected = self.connected();
        let is_wireless = self.is_wireless();
        let busy = self.busy();
        let picker_open = self.picker.is_some();
        let action = screen_tab::render(
            ui,
            ctx,
            &mut self.screen_state,
            connected,
            is_wireless,
            busy,
            picker_open,
        );
        match action {
            ScreenAction::None => {}
            ScreenAction::Browse => {
                let start = self.screen_state.path.clone();
                self.open_picker(picker::Purpose::OpenImage, &start, ctx);
            }
            ScreenAction::Upload {
                frames,
                interval_ms,
            } => {
                self.start_job(
                    Job::UploadScreen {
                        frames,
                        interval_ms,
                    },
                    "Uploading screen image…",
                    ctx,
                );
            }
        }
    }
}

fn find_positional_file(args: &[String]) -> Option<PathBuf> {
    let mut skip_next = false;
    for arg in args.iter().skip(1) {
        if skip_next {
            skip_next = false;
            continue;
        }
        if arg == "--tab" {
            skip_next = true;
            continue;
        }
        if arg.starts_with('-') {
            continue;
        }
        return Some(PathBuf::from(arg));
    }
    None
}

fn button_combo(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash,
    label: &str,
    selected: &mut PhysicalButton,
    buttons: &[PhysicalButton],
) {
    if !label.is_empty() {
        ui.label(label);
    }
    egui::ComboBox::from_id_salt(id)
        .selected_text(format!("{selected:?}"))
        .show_ui(ui, |ui| {
            for &btn in buttons {
                ui.selectable_value(selected, btn, format!("{btn:?}"));
            }
        });
}

fn ff_short_name(ff: &ForceFeedback) -> &'static str {
    match ff {
        ForceFeedback::Normal => "Normal",
        ForceFeedback::Race { .. } => "Race",
        ForceFeedback::Sniper { .. } => "Sniper",
        ForceFeedback::Recoil { .. } => "Recoil",
        ForceFeedback::Lock { .. } => "Lock",
        ForceFeedback::Vibration { .. } => "Vibration",
    }
}

fn ff_default(kind: u8) -> ForceFeedback {
    match kind {
        1 => ForceFeedback::Race {
            start: 0,
            resistance: 30,
        },
        2 => ForceFeedback::Sniper {
            start: 0,
            press_level: 1,
            vibration_level: 50,
            vibration_frequency: 15,
            match_start: 1,
        },
        3 => ForceFeedback::Recoil {
            start: 50,
            end: 30,
            resistance: 1,
            match_start: 1,
        },
        4 => ForceFeedback::Lock { start: 50 },
        5 => ForceFeedback::Vibration {
            stroke: 0,
            frequency: 15,
        },
        _ => ForceFeedback::Normal,
    }
}

fn ff_description(kind: u8) -> &'static str {
    match kind {
        1 => "Constant resistance from the start point",
        2 => "Resistance with a vibrating click point",
        3 => "Resistance section that kicks back",
        4 => "Trigger locks at the start point",
        5 => "Continuous trigger vibration",
        _ => "Standard smooth analog travel (no resistance)",
    }
}

fn ff_preview(ff: &ForceFeedback) -> LiveTriggerEffect {
    match *ff {
        ForceFeedback::Normal => LiveTriggerEffect::Off,
        ForceFeedback::Race { start, resistance } => LiveTriggerEffect::Race {
            stroke: start,
            resistance,
            match_stroke: false,
        },
        ForceFeedback::Sniper {
            start,
            press_level,
            vibration_level,
            vibration_frequency,
            match_start,
        } => LiveTriggerEffect::Sniper {
            stroke: start,
            pressure: press_level,
            strength: vibration_level,
            frequency: vibration_frequency,
            match_stroke: match_start != 0,
        },
        ForceFeedback::Recoil {
            start,
            end,
            resistance,
            match_start,
        } => LiveTriggerEffect::Recoil {
            stroke: start,
            recoil_stroke: end,
            strength: resistance,
            match_stroke: match_start != 0,
        },
        ForceFeedback::Lock { start } => LiveTriggerEffect::Lock {
            stroke: start,
            strength: 1,
            match_stroke: false,
        },
        ForceFeedback::Vibration { stroke, frequency } => LiveTriggerEffect::Vibration {
            stroke,
            pressure: 1,
            strength: 50,
            frequency,
            match_stroke: false,
        },
    }
}

/// Returns `true` when "Feel it now" preview was clicked.
fn render_single_trigger(
    ui: &mut egui::Ui,
    id_prefix: &str,
    trig: &mut TriggerConfig,
    caps: ControllerCapabilities,
    can_preview: bool,
) -> bool {
    let mut preview = false;
    widgets::draw_trigger_visualizer(ui, trig, caps);
    ui.add_space(6.0);

    let max_inner = trig.outer_deadzone.saturating_sub(1);
    ui.add(
        egui::Slider::new(&mut trig.inner_deadzone, 0..=max_inner.min(50)).text("Inner Deadzone %"),
    );
    let min_outer = (trig.inner_deadzone + 1).max(20);
    ui.add(
        egui::Slider::new(&mut trig.outer_deadzone, min_outer..=100).text("Outer Deadzone %"),
    );

    if caps.has_force_feedback_triggers {
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Force Feedback").strong().size(13.0));
        let mut kind = trig.force_feedback.wire_mode();
        if theme::segmented_pills(
            ui,
            &mut kind,
            &[
                (0, "Normal"),
                (1, "Race"),
                (2, "Sniper"),
                (3, "Recoil"),
                (4, "Lock"),
                (5, "Vibration"),
            ],
        ) {
            trig.force_feedback = ff_default(kind);
        }
        ui.label(
            egui::RichText::new(ff_description(kind))
                .size(12.0)
                .color(theme::TEXT_MUTED),
        );
        match &mut trig.force_feedback {
            ForceFeedback::Normal => {}
            ForceFeedback::Race { start, resistance } => {
                ui.add(egui::Slider::new(start, 0..=255).text("Start"));
                ui.add(egui::Slider::new(resistance, 0..=255).text("Resistance"));
            }
            ForceFeedback::Sniper {
                start,
                press_level,
                vibration_level,
                vibration_frequency,
                match_start,
            } => {
                ui.add(egui::Slider::new(start, 0..=255).text("Start"));
                ui.add(egui::Slider::new(press_level, 0..=255).text("Press force"));
                ui.add(egui::Slider::new(vibration_level, 0..=255).text("Vibration"));
                ui.add(egui::Slider::new(vibration_frequency, 0..=255).text("Frequency"));
                ui.add(egui::Slider::new(match_start, 0..=255).text("Match start"));
            }
            ForceFeedback::Recoil {
                start,
                end,
                resistance,
                match_start,
            } => {
                ui.add(egui::Slider::new(start, 0..=255).text("Start"));
                ui.add(egui::Slider::new(end, 0..=255).text("End"));
                ui.add(egui::Slider::new(resistance, 0..=255).text("Resistance"));
                ui.add(egui::Slider::new(match_start, 0..=255).text("Match start"));
            }
            ForceFeedback::Lock { start } => {
                ui.add(egui::Slider::new(start, 0..=255).text("Start"));
            }
            ForceFeedback::Vibration { stroke, frequency } => {
                ui.add(egui::Slider::new(stroke, 0..=255).text("Stroke"));
                ui.add(egui::Slider::new(frequency, 0..=255).text("Frequency"));
            }
        }
        ui.add_space(4.0);
        preview = ui
            .add_enabled(can_preview, egui::Button::new("▶ Feel it now"))
            .on_hover_text("Apply this effect live on the controller (not saved)")
            .clicked();
    }

    ui.add_space(8.0);
    widgets::draw_curve_editor(ui, id_prefix, &mut trig.curve);
    preview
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
        "Space Penguin — Configurator for Flydigi Controllers",
        options,
        Box::new(|cc| Ok(Box::new(SpacePenguinApp::new(cc)))),
    )
}

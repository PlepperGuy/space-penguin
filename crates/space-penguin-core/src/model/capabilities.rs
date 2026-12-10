use serde::{Deserialize, Serialize};

use super::PhysicalButton;

/// Supported Flydigi controller hardware models.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControllerModel {
    #[default]
    Vader4Pro,
    Apex4,
    Direwolf4,
    Unknown,
}

/// Hardware capabilities exposed per controller model.
///
/// The GUI and CLI use these flags to show only controls and tabs supported by the
/// active controller, making it straightforward to add new models (e.g., Direwolf 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControllerCapabilities {
    pub model: ControllerModel,
    pub display_name: &'static str,
    pub short_name: &'static str,
    pub v30_layout: bool,
    pub has_c_z_buttons: bool,
    pub back_button_count: u8,
    pub has_menu_button: bool,
    pub has_stick_circularity: bool,
    pub has_gyro: bool,
    pub has_gyro_curve: bool,
    pub has_force_feedback_triggers: bool,
    pub has_trigger_rumble: bool,
    pub has_rgb_lighting: bool,
    pub has_screen: bool,
    pub has_func_global_settings: bool,
    pub has_apex4_settings: bool,
}

impl ControllerModel {
    /// Returns the capability descriptor for this controller model.
    pub const fn capabilities(self) -> ControllerCapabilities {
        match self {
            Self::Vader4Pro => ControllerCapabilities {
                model: Self::Vader4Pro,
                display_name: "Flydigi Vader 4 Pro",
                short_name: "Vader 4 Pro",
                v30_layout: false,
                has_c_z_buttons: true,
                back_button_count: 4,
                has_menu_button: true,
                has_stick_circularity: true,
                has_gyro: true,
                has_gyro_curve: true,
                has_force_feedback_triggers: false,
                has_trigger_rumble: true,
                has_rgb_lighting: true,
                has_screen: false,
                has_func_global_settings: true,
                has_apex4_settings: false,
            },
            Self::Apex4 => ControllerCapabilities {
                model: Self::Apex4,
                display_name: "Flydigi Apex 4",
                short_name: "Apex 4",
                v30_layout: true,
                has_c_z_buttons: true,
                back_button_count: 4,
                has_menu_button: true,
                has_stick_circularity: false,
                has_gyro: true,
                has_gyro_curve: false,
                has_force_feedback_triggers: true,
                has_trigger_rumble: false,
                has_rgb_lighting: true,
                has_screen: true,
                has_func_global_settings: false,
                has_apex4_settings: true,
            },
            Self::Direwolf4 => ControllerCapabilities {
                model: Self::Direwolf4,
                display_name: "Flydigi Direwolf 4",
                short_name: "Direwolf 4",
                v30_layout: false,
                has_c_z_buttons: false,
                back_button_count: 2,
                has_menu_button: false,
                has_stick_circularity: true,
                has_gyro: true,
                has_gyro_curve: true,
                has_force_feedback_triggers: false,
                has_trigger_rumble: false,
                has_rgb_lighting: false,
                has_screen: false,
                has_func_global_settings: true,
                has_apex4_settings: false,
            },
            Self::Unknown => ControllerCapabilities {
                model: Self::Unknown,
                display_name: "Flydigi Controller",
                short_name: "Unknown",
                v30_layout: false,
                has_c_z_buttons: false,
                back_button_count: 2,
                has_menu_button: true,
                has_stick_circularity: false,
                has_gyro: true,
                has_gyro_curve: false,
                has_force_feedback_triggers: false,
                has_trigger_rumble: false,
                has_rgb_lighting: true,
                has_screen: false,
                has_func_global_settings: false,
                has_apex4_settings: false,
            },
        }
    }

    /// Supported models shown in offline/mock model selectors.
    pub const fn all_supported() -> &'static [ControllerModel] {
        &[Self::Vader4Pro, Self::Apex4, Self::Direwolf4]
    }
}

impl ControllerCapabilities {
    /// Physical buttons available for remapping on this controller.
    pub fn supported_buttons(&self) -> Vec<PhysicalButton> {
        let mut buttons = vec![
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
        ];
        if self.has_c_z_buttons {
            buttons.push(PhysicalButton::C);
            buttons.push(PhysicalButton::Z);
        }
        let back_buttons = [
            PhysicalButton::M1,
            PhysicalButton::M2,
            PhysicalButton::M3,
            PhysicalButton::M4,
        ];
        for btn in back_buttons.into_iter().take(self.back_button_count as usize) {
            buttons.push(btn);
        }
        if self.has_menu_button {
            buttons.push(PhysicalButton::Menu);
        }
        buttons
    }
}

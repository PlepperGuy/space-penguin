use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// RGB color triplet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

/// Onboard RGB lighting effect mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LedMode {
    Off,
    Static,
    Breathing,
    Rainbow,
    Reactive,
}

/// RGB lighting configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LightingConfig {
    pub mode: LedMode,
    pub brightness: u8,
    pub speed: u8,
    pub color: RgbColor,
}

impl Default for LightingConfig {
    fn default() -> Self {
        Self {
            mode: LedMode::Static,
            brightness: 60,
            speed: 50,
            color: RgbColor { r: 0, g: 180, b: 255 },
        }
    }
}

impl LightingConfig {
    pub fn validate(&self) -> Result<()> {
        if self.brightness > 100 {
            return Err(Error::Validation(format!(
                "lighting brightness {} exceeds 100",
                self.brightness
            )));
        }
        if self.speed > 100 {
            return Err(Error::Validation(format!(
                "lighting speed {} exceeds 100",
                self.speed
            )));
        }
        Ok(())
    }
}

/// Rumble motor strength percentages (`0..=100`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RumbleConfig {
    pub grip_left: u8,
    pub grip_right: u8,
    pub trigger_left: u8,
    pub trigger_right: u8,
}

impl Default for RumbleConfig {
    fn default() -> Self {
        Self {
            grip_left: 70,
            grip_right: 70,
            trigger_left: 50,
            trigger_right: 50,
        }
    }
}

impl RumbleConfig {
    pub fn validate(&self) -> Result<()> {
        for (name, val) in [
            ("grip_left", self.grip_left),
            ("grip_right", self.grip_right),
            ("trigger_left", self.trigger_left),
            ("trigger_right", self.trigger_right),
        ] {
            if val > 100 {
                return Err(Error::Validation(format!("rumble {name} {val} exceeds 100")));
            }
        }
        Ok(())
    }
}

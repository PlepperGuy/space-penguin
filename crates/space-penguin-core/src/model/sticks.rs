use serde::{Deserialize, Serialize};

use super::validate_curve;
use crate::{Error, Result};

/// A `(input%, output%)` point on a response curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CurvePoint {
    pub x: u8,
    pub y: u8,
}

/// Outer boundary shape for thumbstick input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CircularityMode {
    Radial,
    Square,
}

/// Tuning parameters for a single thumbstick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickConfig {
    pub inner_deadzone: u8,
    pub outer_deadzone: u8,
    pub anti_deadzone: u8,
    pub center_sensitivity: u8,
    pub circularity: CircularityMode,
    pub invert_x: bool,
    pub invert_y: bool,
    pub curve: Vec<CurvePoint>,
}

impl Default for StickConfig {
    fn default() -> Self {
        Self {
            inner_deadzone: 3,
            outer_deadzone: 100,
            anti_deadzone: 0,
            center_sensitivity: 100,
            circularity: CircularityMode::Radial,
            invert_x: false,
            invert_y: false,
            curve: vec![
                CurvePoint { x: 0, y: 0 },
                CurvePoint { x: 35, y: 35 },
                CurvePoint { x: 70, y: 70 },
                CurvePoint { x: 100, y: 100 },
            ],
        }
    }
}

impl StickConfig {
    pub fn validate(&self, side: &str) -> Result<()> {
        if self.inner_deadzone >= self.outer_deadzone || self.outer_deadzone > 100 {
            return Err(Error::Validation(format!(
                "{side} stick deadzone range ({}..={}) is invalid",
                self.inner_deadzone, self.outer_deadzone
            )));
        }
        if self.anti_deadzone > 50 {
            return Err(Error::Validation(format!(
                "{side} stick anti_deadzone {} exceeds 50%",
                self.anti_deadzone
            )));
        }
        if !(10..=200).contains(&self.center_sensitivity) {
            return Err(Error::Validation(format!(
                "{side} stick center_sensitivity {} must be 10..=200",
                self.center_sensitivity
            )));
        }
        validate_curve(&format!("{side} stick"), &self.curve)
    }
}

/// Left & right thumbstick configurations.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SticksConfig {
    pub left: StickConfig,
    pub right: StickConfig,
}

impl SticksConfig {
    pub fn validate(&self) -> Result<()> {
        self.left.validate("left")?;
        self.right.validate("right")?;
        Ok(())
    }
}

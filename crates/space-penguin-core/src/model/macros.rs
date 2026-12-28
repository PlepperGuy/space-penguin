use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::buttons::PhysicalButton;
use crate::{Error, Result};

/// How an onboard macro executes when triggered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MacroTriggerMode {
    Once,
    HoldLoop,
    ToggleLoop,
}

/// Single timed event inside an onboard macro sequence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MacroStep {
    Press { button: PhysicalButton },
    Release { button: PhysicalButton },
    WaitMs { ms: u32 },
}

/// Default V3.1 onboard `MacroRepeat` (`cycleInterval`) value at `buf[820 + idx]` in 10 ms units (`3` = `30 ms`).
pub const DEFAULT_MACRO_LOOP_INTERVAL: u8 = 3;

fn default_macro_loop_interval() -> u8 {
    DEFAULT_MACRO_LOOP_INTERVAL
}

/// One onboard hardware macro definition referenced by ID from a button mapping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroDefinition {
    pub id: u8,
    pub name: String,
    pub trigger_mode: MacroTriggerMode,
    /// V3.1 onboard `MacroRepeat` (`cycleInterval`) value at `buf[820 + idx]` in 10 ms units
    /// (`0..=254` = `0..=2540 ms`, factory default `3` = `30 ms`). Unused on V3.0 (Apex 4) slots.
    #[serde(default = "default_macro_loop_interval")]
    pub loop_interval: u8,
    pub steps: Vec<MacroStep>,
}

impl MacroDefinition {
    /// Returns the total duration of consecutive trailing `WaitMs` steps after the last
    /// `Press`/`Release` action (`0` if the sequence ends on a button event).
    pub fn trailing_wait_ms(&self) -> u32 {
        self.steps
            .iter()
            .rev()
            .take_while(|step| matches!(step, MacroStep::WaitMs { .. }))
            .map(|step| match step {
                MacroStep::WaitMs { ms } => *ms,
                _ => 0,
            })
            .fold(0u32, u32::saturating_add)
    }
}

/// Collection of onboard macro definitions for a profile.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacrosConfig {
    #[serde(default)]
    pub definitions: Vec<MacroDefinition>,
}

impl MacrosConfig {
    pub fn validate(&self) -> Result<()> {
        let mut ids = HashSet::new();
        for def in &self.definitions {
            if def.id == 0 {
                return Err(Error::Validation("macro id must be >= 1".into()));
            }
            if !ids.insert(def.id) {
                return Err(Error::Validation(format!("duplicate macro id {}", def.id)));
            }
            if def.loop_interval == 0xFF {
                return Err(Error::Validation(format!(
                    "macro {} loop_interval must be 0..=254 (255 is reserved padding)",
                    def.id
                )));
            }
            if def.steps.is_empty() {
                return Err(Error::Validation(format!(
                    "macro {} ('{}') must contain at least one step",
                    def.id, def.name
                )));
            }
            for step in &def.steps {
                if let MacroStep::WaitMs { ms } = step {
                    if *ms == 0 || *ms > 60_000 {
                        return Err(Error::Validation(format!(
                            "macro {} wait_ms {ms} must be 1..=60000",
                            def.id
                        )));
                    }
                }
            }
        }
        Ok(())
    }
}

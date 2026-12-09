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

/// One onboard hardware macro definition referenced by ID from a button mapping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroDefinition {
    pub id: u8,
    pub name: String,
    pub trigger_mode: MacroTriggerMode,
    pub steps: Vec<MacroStep>,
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

//! Core library for Space Penguin: onboard memory configuration for Flydigi controllers.

pub mod error;
pub mod model;
pub mod profile;
pub mod protocol;
pub mod transport;
#[cfg(feature = "update")]
pub mod update;

pub use error::{Error, Result};
pub use model::{ConnectionMode, DeviceInfo, Profile, Slot};

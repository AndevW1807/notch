#![forbid(unsafe_code)]

mod arrow;
mod meter;

use device_query::{DeviceQuery, DeviceState};

pub use arrow::{ArrowSpec, NativeArrow};
pub use meter::{AudioMeter, BAND_COUNT};

/// Platform helpers that stay independent of the operating system.
pub fn platform_name() -> &'static str {
    #[cfg(windows)]
    {
        "windows"
    }

    #[cfg(not(windows))]
    {
        "unknown"
    }
}

/// Polls the primary mouse button without requiring a focused window.
pub struct PointerButtons {
    device: DeviceState,
}

impl PointerButtons {
    pub fn new() -> Option<Self> {
        DeviceState::checked_new().map(|device| Self { device })
    }

    pub fn primary_pressed(&self) -> bool {
        self.device
            .get_mouse()
            .button_pressed
            .get(1)
            .copied()
            .unwrap_or(false)
    }
}

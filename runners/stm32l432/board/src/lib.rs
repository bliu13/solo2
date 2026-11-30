#![no_std]

//! SoloKey 1 board support package.
//!
//! The BSP owns the pin map, LED and presence drivers, and the timing values
//! derived from the controller clock. The firmware runner owns the memory map,
//! storage, USB transport and trussed integration.
//!
//! Add a board as `src/<name>.rs`, give it a feature, and select exactly one
//! board in this file.

#[cfg(not(feature = "solokey1"))]
compile_error!("select a board feature (e.g. `solokey1`)");

pub use stm32l4xx_hal as hal;

pub use stm32l432_layout::{
    APPLICATION_PID, APPLICATION_VID, PROBE_SETTLE_CYCLES, TOUCH_THRESHOLD, TSC_IOHCR,
};

pub mod led;
pub mod presence;

#[cfg(feature = "solokey1")]
pub mod solokey1;
#[cfg(feature = "solokey1")]
pub use solokey1 as specifics;

#[cfg(feature = "nfc")]
pub use specifics::Ams;
pub use specifics::{init, Leds, Presence, UsbPins};
pub use specifics::{USB_MANUFACTURER, USB_PID, USB_PRODUCT, USB_VID};

/// System clock (MSI range 11) in MHz.
pub const SYSTEM_CLOCK_MHZ: u32 = 48;
pub const SYSTEM_CLOCK_HZ: u32 = SYSTEM_CLOCK_MHZ * 1_000_000;

/// Presence debounce interval (5 ms).
pub const PRESENCE_DEBOUNCE_CYCLES: u32 = SYSTEM_CLOCK_HZ / 200;

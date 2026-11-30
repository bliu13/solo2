//! Bootloader protocol and board constants.

pub use stm32l432_layout::*;

// ── Protocol / USB identity ──
pub const USB_VID: u16 = BOOTLOADER_VID;
pub const USB_PID: u16 = BOOTLOADER_PID;
pub const USB_MANUFACTURER: &str = "SoloKeys";
pub const USB_PRODUCT: &str = "SoloKey Bootloader";
pub const CTAPHID_MAJOR: u8 = 0;
pub const CTAPHID_MINOR: u8 = 1;
pub const CTAPHID_BUILD: u8 = 0;

// ── CTAPHID vendor command 0x40 operations ──
pub const OP_STATUS: u8 = 1;
pub const OP_BEGIN: u8 = 2;
pub const OP_WRITE: u8 = 3;
pub const OP_FINISH: u8 = 4;
pub const OP_REBOOT: u8 = 5;
pub const OP_DFU: u8 = 6;
pub const OP_VERSION: u8 = 7;

/// Bootloader protocol version, independent of the application version.
pub const BOOTLOADER_VERSION: (u8, u8, u8) = (1, 0, 0);

// ── Config page layout ──
pub const CONFIG_MAGIC_OFFSET: usize = 0;
pub const CONFIG_VERSION_OFFSET: usize = 4;
pub const CONFIG_VERSION_LEN: usize = 4;
pub const CONFIG_SIGNATURE_OFFSET: usize = CONFIG_VERSION_OFFSET + CONFIG_VERSION_LEN;
pub const CONFIG_SIGNATURE_LEN: usize = 64;
pub const CONFIG_CRC_OFFSET: usize = CONFIG_SIGNATURE_OFFSET + CONFIG_SIGNATURE_LEN;
pub const CONFIG_SIZE: usize = CONFIG_CRC_OFFSET + 4;

#[cfg(not(feature = "hacker"))]
pub const SHA256_CHUNK_SIZE: usize = 256;

pub const CRC32_INITIAL: u32 = 0xffff_ffff;
pub const CRC32_POLYNOMIAL: u32 = 0xedb8_8320;
pub const NO_VERSION: u32 = u32::MAX;

// ── Board: touch/button at boot ──
// PROBE_SETTLE_CYCLES and WATCHDOG_TIMEOUT_MS come from the shared layout.
pub const HEARTBEAT_CYCLES: u32 = 12_000_000; // 250 ms at 48 MHz

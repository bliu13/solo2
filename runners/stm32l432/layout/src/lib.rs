// Shared STM32L432 / SoloKey 1 bootloader-custom layout.
//
// Used by the application, bootloader, board and host tools so flash geometry
// and shared hardware identity have one source of truth.

#![no_std]

#[allow(dead_code)]
pub const MCU_FLASH_BASE: u32 = 0x0800_0000;
#[allow(dead_code)]
pub const TOTAL_FLASH_KIB: u32 = 256;
#[allow(dead_code)]
pub const SRAM_BASE: u32 = 0x2000_0000;
#[allow(dead_code)]
pub const SRAM_KIB: u32 = 64;
#[allow(dead_code)]
pub const SRAM_END: u32 = SRAM_BASE + SRAM_KIB * 1024;
#[allow(dead_code)]
pub const ROM_DFU_BASE: u32 = 0x1fff_0000;
#[allow(dead_code)]
pub const P256_COORDINATE_LEN: usize = 32;
#[allow(dead_code)]
pub const P256_PUBLIC_KEY_LEN: usize = 2 * P256_COORDINATE_LEN;
#[allow(dead_code)]
pub const SEC1_UNCOMPRESSED_TAG: u8 = 0x04;
#[allow(dead_code)]
pub const VECTOR_RESET_OFFSET: u32 = 4;
#[allow(dead_code)]
pub const WATCHDOG_TIMEOUT_MS: u32 = 8_000;
#[allow(dead_code)]
pub const PROBE_SETTLE_CYCLES: u32 = 480_000;
#[allow(dead_code)]
pub const PAGE_SIZE: usize = 2048;
#[allow(dead_code)]
pub const BOOTLOADER_KIB: u32 = 34;
#[allow(dead_code)]
pub const APP_BASE: u32 = MCU_FLASH_BASE + BOOTLOADER_KIB * 1024;
#[allow(dead_code)]
pub const APP_END_PAGE: u32 = 119;
#[allow(dead_code)]
pub const APP_OFFSET: usize = (APP_BASE - MCU_FLASH_BASE) as usize;
#[allow(dead_code)]
pub const APP_LENGTH: usize = APP_END_PAGE as usize * PAGE_SIZE - 8 - APP_OFFSET;
#[allow(dead_code)]
pub const CONFIG_PAGE: u32 = APP_END_PAGE;
#[allow(dead_code)]
pub const CONFIG_ADDR: u32 = MCU_FLASH_BASE + CONFIG_PAGE * PAGE_SIZE as u32;
#[allow(dead_code)]
pub const CONFIG_MAGIC: u32 = 0x534f_4c4f; // "SOLO"
#[allow(dead_code)]
pub const BOOT_REQUEST_MAGIC: u32 = 0x424f_4f54; // "BOOT" in RTC BKP0R
#[allow(dead_code)]
pub const BOOT_REQUEST_COMMAND: u8 = 0x42;
#[allow(dead_code)]
pub const RCC_APB1ENR1_RTCAPBEN: u32 = 1 << 10;
#[allow(dead_code)]
pub const PWR_CR1_DBP: u32 = 1 << 8;
#[allow(dead_code)]
pub const APPLICATION_VID: u16 = 0x0483;
#[allow(dead_code)]
pub const APPLICATION_PID: u16 = 0xa2ca;
#[allow(dead_code)]
pub const BOOTLOADER_VID: u16 = 0x0483;
#[allow(dead_code)]
pub const BOOTLOADER_PID: u16 = 0xa2cb;
#[allow(dead_code)]
pub const TOUCH_THRESHOLD: u16 = 45;
#[allow(dead_code)]
pub const TSC_IOHCR: u32 = 0xffff_ff8f;

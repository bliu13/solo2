//! littlefs storage over the STM32L432 internal flash.
//!
//! The reserved `FILESYSTEM` region is described by the generated constants in
//! `crate::config` (from the selected `storage-*` feature, via `build.rs`).
//! Reads are direct memory-mapped accesses; writes/erases go through the HAL
//! flash programming interface.

use stm32l4xx_hal as hal;

use hal::flash::{FlashPage, Parts, WriteErase};

use crate::config::{
    APP_BASE, APP_LENGTH, FILESYSTEM_BASE, FILESYSTEM_BLOCK_COUNT, FILESYSTEM_KB, MCU_FLASH_BASE,
    PAGE_SIZE,
};

// The filesystem must be page-aligned and lie after the linked firmware.
const _: () = assert!(FILESYSTEM_BASE as usize % PAGE_SIZE == 0);
const _: () = assert!(FILESYSTEM_BASE as usize >= APP_BASE as usize + APP_LENGTH as usize);

const FILESYSTEM_SIZE: usize = FILESYSTEM_KB as usize * 1024;

// littlefs only wear-levels metadata pairs when block_cycles is positive.
// The 8 KiB filesystem has four erase blocks, so leave this off unless the
// wear behaviour has been validated on hardware.
#[cfg(feature = "wear-level")]
const FILESYSTEM_BLOCK_CYCLES: isize = 500;
#[cfg(not(feature = "wear-level"))]
const FILESYSTEM_BLOCK_CYCLES: isize = -1;

fn in_range(off: usize, len: usize) -> bool {
    off.checked_add(len)
        .map_or(false, |end| end <= FILESYSTEM_SIZE)
}

/// Internal-flash storage for littlefs over the reserved partition.
pub struct FlashStorage {
    parts: Parts,
}

impl FlashStorage {
    /// Create storage from the constrained flash peripheral parts.
    pub fn new(parts: Parts) -> Self {
        Self { parts }
    }
}

impl littlefs2::driver::Storage for FlashStorage {
    const READ_SIZE: usize = crate::config::PROGRAM_GRANULE;
    const WRITE_SIZE: usize = crate::config::PROGRAM_GRANULE;
    const BLOCK_SIZE: usize = PAGE_SIZE;
    const BLOCK_COUNT: usize = FILESYSTEM_BLOCK_COUNT;
    const BLOCK_CYCLES: isize = FILESYSTEM_BLOCK_CYCLES;

    // littlefs cache/lookahead sizes, in bytes.
    type CACHE_SIZE = littlefs2::consts::U512;
    type LOOKAHEAD_SIZE = littlefs2::consts::U32;

    fn read(&mut self, off: usize, buf: &mut [u8]) -> littlefs2::io::Result<usize> {
        if !in_range(off, buf.len()) {
            return Err(littlefs2::io::Error::IO);
        }
        let src = (FILESYSTEM_BASE as usize + off) as *const u8;
        for (i, byte) in buf.iter_mut().enumerate() {
            // SAFETY: reads within the reserved, memory-mapped flash region.
            *byte = unsafe { core::ptr::read_volatile(src.add(i)) };
        }
        Ok(buf.len())
    }

    fn write(&mut self, off: usize, data: &[u8]) -> littlefs2::io::Result<usize> {
        if !in_range(off, data.len()) {
            return Err(littlefs2::io::Error::IO);
        }
        let mut prog = self
            .parts
            .keyr
            .unlock_flash(&mut self.parts.sr, &mut self.parts.cr)
            .map_err(|_| littlefs2::io::Error::IO)?;
        prog.write(FILESYSTEM_BASE as usize + off, data)
            .map_err(|_| littlefs2::io::Error::IO)?;
        Ok(data.len())
    }

    fn erase(&mut self, off: usize, len: usize) -> littlefs2::io::Result<usize> {
        if off % PAGE_SIZE != 0 || len % PAGE_SIZE != 0 || !in_range(off, len) {
            return Err(littlefs2::io::Error::IO);
        }
        let mut prog = self
            .parts
            .keyr
            .unlock_flash(&mut self.parts.sr, &mut self.parts.cr)
            .map_err(|_| littlefs2::io::Error::IO)?;
        // Page index is relative to the MCU flash base (see `FlashPage::to_address`).
        let first = (FILESYSTEM_BASE as usize - MCU_FLASH_BASE as usize + off) / PAGE_SIZE;
        for page in 0..(len / PAGE_SIZE) {
            prog.erase_page(FlashPage(first + page))
                .map_err(|_| littlefs2::io::Error::IO)?;
        }
        Ok(len)
    }
}

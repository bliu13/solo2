//! STM32L432 internal-flash programming for the bootloader.

use stm32l4xx_hal as hal;

use hal::flash::{FlashPage, Parts as FlashParts, WriteErase};

#[cfg(not(feature = "hacker"))]
use crate::constants::SHA256_CHUNK_SIZE;
use crate::constants::{
    APP_BASE, APP_END_PAGE, APP_LENGTH, CONFIG_ADDR, CONFIG_CRC_OFFSET, CONFIG_MAGIC,
    CONFIG_MAGIC_OFFSET, CONFIG_PAGE, CONFIG_SIGNATURE_LEN, CONFIG_SIGNATURE_OFFSET, CONFIG_SIZE,
    CONFIG_VERSION_OFFSET, CRC32_INITIAL, CRC32_POLYNOMIAL, MCU_FLASH_BASE, PAGE_SIZE,
};

/// Boot configuration stored in the config page: version, app signature and CRC.
pub struct Config {
    pub version: u32,
    pub signature: [u8; CONFIG_SIGNATURE_LEN],
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = CRC32_INITIAL;
    for byte in data {
        crc ^= *byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ CRC32_POLYNOMIAL
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// Internal-flash programming helpers.
pub struct Flash {
    parts: FlashParts,
}

impl Flash {
    pub fn new(parts: FlashParts) -> Self {
        Self { parts }
    }

    pub fn read(&self, address: u32, buf: &mut [u8]) {
        let src = address as *const u8;
        for (i, byte) in buf.iter_mut().enumerate() {
            *byte = unsafe { core::ptr::read_volatile(src.add(i)) };
        }
    }

    pub fn config(&self) -> Option<Config> {
        let mut raw = [0u8; CONFIG_SIZE];
        self.read(CONFIG_ADDR, &mut raw);
        let magic = u32::from_le_bytes(
            raw[CONFIG_MAGIC_OFFSET..CONFIG_VERSION_OFFSET]
                .try_into()
                .unwrap(),
        );
        if magic != CONFIG_MAGIC {
            return None;
        }
        let stored_crc =
            u32::from_le_bytes(raw[CONFIG_CRC_OFFSET..CONFIG_SIZE].try_into().unwrap());
        if stored_crc != crc32(&raw[..CONFIG_CRC_OFFSET]) {
            return None;
        }
        let version = u32::from_le_bytes(
            raw[CONFIG_VERSION_OFFSET..CONFIG_SIGNATURE_OFFSET]
                .try_into()
                .unwrap(),
        );
        let mut signature = [0u8; CONFIG_SIGNATURE_LEN];
        signature.copy_from_slice(&raw[CONFIG_SIGNATURE_OFFSET..CONFIG_CRC_OFFSET]);
        Some(Config { version, signature })
    }

    pub fn erase_application(&mut self) -> Result<(), ()> {
        let mut prog = self
            .parts
            .keyr
            .unlock_flash(&mut self.parts.sr, &mut self.parts.cr)
            .map_err(|_| ())?;
        let first = (APP_BASE - MCU_FLASH_BASE) / PAGE_SIZE as u32;
        let last = APP_END_PAGE - 1;
        for page in first..=last {
            prog.erase_page(FlashPage(page as usize)).map_err(|_| ())?;
        }
        Ok(())
    }

    pub fn write_application(&mut self, offset: usize, data: &[u8]) -> Result<(), ()> {
        if offset % 8 != 0 || data.len() % 8 != 0 || offset + data.len() > APP_LENGTH {
            return Err(());
        }
        let mut prog = self
            .parts
            .keyr
            .unlock_flash(&mut self.parts.sr, &mut self.parts.cr)
            .map_err(|_| ())?;
        prog.write(APP_BASE as usize + offset, data).map_err(|_| ())
    }

    pub fn write_config(
        &mut self,
        version: u32,
        signature: &[u8; CONFIG_SIGNATURE_LEN],
    ) -> Result<(), ()> {
        let mut prog = self
            .parts
            .keyr
            .unlock_flash(&mut self.parts.sr, &mut self.parts.cr)
            .map_err(|_| ())?;
        prog.erase_page(FlashPage(CONFIG_PAGE as usize))
            .map_err(|_| ())?;
        let mut config = [0u8; CONFIG_SIZE];
        config[CONFIG_MAGIC_OFFSET..CONFIG_VERSION_OFFSET]
            .copy_from_slice(&CONFIG_MAGIC.to_le_bytes());
        config[CONFIG_VERSION_OFFSET..CONFIG_SIGNATURE_OFFSET]
            .copy_from_slice(&version.to_le_bytes());
        config[CONFIG_SIGNATURE_OFFSET..CONFIG_CRC_OFFSET].copy_from_slice(signature);
        let crc = crc32(&config[..CONFIG_CRC_OFFSET]);
        config[CONFIG_CRC_OFFSET..CONFIG_SIZE].copy_from_slice(&crc.to_le_bytes());
        prog.write(CONFIG_ADDR as usize, &config).map_err(|_| ())
    }

    /// SHA-256 over the exact application signature region.
    #[cfg(not(feature = "hacker"))]
    pub fn digest(&self) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        let mut chunk = [0u8; SHA256_CHUNK_SIZE];
        let mut offset = 0;
        while offset < APP_LENGTH {
            let len = (APP_LENGTH - offset).min(chunk.len());
            self.read(APP_BASE + offset as u32, &mut chunk[..len]);
            hasher.update(&chunk[..len]);
            offset += len;
        }
        hasher.finalize().into()
    }
}

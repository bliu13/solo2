//! CTAPHID vendor command `0x40` protocol state machine.

use core::sync::atomic::{AtomicU8, Ordering};

use ctaphid_app::{App, Command, Error as AppError, VendorCommand};
use heapless_bytes::BytesView;

use crate::constants::*;
use crate::flash::Flash;
use crate::jump;
use crate::verify::{app_is_valid, verify_signature};

pub const STATE_IDLE: u8 = 0;
pub const STATE_UPDATING: u8 = 1;
pub const STATE_VERIFIED: u8 = 2;

static STATE: AtomicU8 = AtomicU8::new(STATE_IDLE);

pub fn state() -> u8 {
    STATE.load(Ordering::Relaxed)
}

pub struct BootloaderApp {
    flash: Flash,
    offset: usize,
    pending_version: u32,
    active: bool,
}

impl BootloaderApp {
    pub const fn new(flash: Flash) -> Self {
        Self {
            flash,
            offset: 0,
            pending_version: 0,
            active: false,
        }
    }

    fn respond(response: &mut BytesView, data: &[u8]) -> Result<(), AppError> {
        response
            .extend_from_slice(data)
            .map_err(|_| AppError::InvalidLength)
    }

    fn status(&self, response: &mut BytesView) -> Result<(), AppError> {
        let version = self.flash.config().map(|c| c.version).unwrap_or(NO_VERSION);
        let mut data = [0u8; 13];
        data[0] = 1;
        data[1..5].copy_from_slice(&version.to_le_bytes());
        data[5..9].copy_from_slice(&(APP_LENGTH as u32).to_le_bytes());
        data[9..13].copy_from_slice(&(self.offset as u32).to_le_bytes());
        Self::respond(response, &data)
    }

    fn version(&self, response: &mut BytesView) -> Result<(), AppError> {
        let app_version = self.flash.config().map(|c| c.version).unwrap_or(NO_VERSION);
        let mut data = [0u8; 12];
        data[0] = BOOTLOADER_VERSION.0;
        data[1] = BOOTLOADER_VERSION.1;
        data[2] = BOOTLOADER_VERSION.2;
        data[3] = 0;
        data[4..8].copy_from_slice(&app_version.to_le_bytes());
        data[8..12].copy_from_slice(&(APP_LENGTH as u32).to_le_bytes());
        Self::respond(response, &data)
    }
}

impl App<'_> for BootloaderApp {
    fn commands(&self) -> &'static [Command] {
        &[Command::Vendor(VendorCommand::H40)]
    }

    fn call(
        &mut self,
        _command: Command,
        request: &[u8],
        response: &mut BytesView,
    ) -> Result<(), AppError> {
        let Some((&op, body)) = request.split_first() else {
            return Err(AppError::InvalidLength);
        };

        match op {
            OP_STATUS => self.status(response),
            OP_BEGIN => {
                if body.len() != 8 {
                    return Err(AppError::InvalidLength);
                }
                let version = u32::from_le_bytes(body[0..4].try_into().unwrap());
                let length = u32::from_le_bytes(body[4..8].try_into().unwrap()) as usize;
                if length != APP_LENGTH {
                    return Err(AppError::InvalidLength);
                }
                if let Some(stored) = self.flash.config() {
                    if version < stored.version {
                        return Err(AppError::InvalidCommand);
                    }
                }
                self.flash
                    .erase_application()
                    .map_err(|_| AppError::InvalidCommand)?;
                self.offset = 0;
                self.pending_version = version;
                self.active = true;
                STATE.store(STATE_UPDATING, Ordering::Relaxed);
                Self::respond(response, &[1])
            }
            OP_WRITE => {
                if !self.active {
                    return Err(AppError::InvalidCommand);
                }
                if body.len() < 4 {
                    return Err(AppError::InvalidLength);
                }
                let offset = u32::from_le_bytes(body[0..4].try_into().unwrap()) as usize;
                if offset != self.offset {
                    return Err(AppError::InvalidCommand);
                }
                let data = &body[4..];
                self.flash
                    .write_application(offset, data)
                    .map_err(|_| AppError::InvalidCommand)?;
                self.offset += data.len();
                Self::respond(response, &(self.offset as u32).to_le_bytes())
            }
            OP_FINISH => {
                if !self.active || self.offset != APP_LENGTH || body.len() != CONFIG_SIGNATURE_LEN {
                    return Err(AppError::InvalidLength);
                }
                if !verify_signature(&self.flash, body.try_into().unwrap()) {
                    return Err(AppError::InvalidCommand);
                }
                self.flash
                    .write_config(self.pending_version, body.try_into().unwrap())
                    .map_err(|_| AppError::InvalidCommand)?;
                self.active = false;
                STATE.store(STATE_VERIFIED, Ordering::Relaxed);
                Self::respond(response, &[1])
            }
            OP_REBOOT => {
                if app_is_valid(&self.flash) {
                    jump::jump_to_application();
                }
                Err(AppError::InvalidCommand)
            }
            OP_DFU => jump::jump_to_rom_dfu(),
            OP_VERSION => self.version(response),
            _ => Err(AppError::InvalidCommand),
        }
    }
}

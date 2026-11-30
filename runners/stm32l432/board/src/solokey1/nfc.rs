//! AS3956 NFC frontend on SPI1 (PA5/PA6/PA7), CS PB0, IRQ PC15.

use stm32l4xx_hal as hal;

use hal::gpio::gpiob::PB0;
use hal::gpio::gpioc::PC15;
use hal::gpio::{Input, Output, PullUp, PushPull};
use hal::pac::SPI1;

use nfc_device::traits::nfc;

const AS3956_PRODUCT_TYPE: u8 = 0x14;
const REG_PRODUCT_TYPE: u8 = 0x1c;
const REG_IC_CONFIG_0: u8 = 0x02;
const REG_IC_CONFIG_1: u8 = 0x03;
const REG_BUF2: u8 = 0x0c;
const REG_RFID_STATUS: u8 = 0x04;

const RFID_FIELD_PRESENT: u8 = 0x80;
const RFID_STATE_MASK: u8 = 0x78;
const STATE_SELECTED: u8 = 6 << 3;
const BUF2_ERROR: u8 = 0x80;
const BUF2_LENGTH_MASK: u8 = 0x1f;

const CMD_READ_REGISTER: u8 = 0x20;
const REGISTER_ADDRESS_MASK: u8 = 0x1f;
const CMD_READ_BUFFER: u8 = 0xa0;
const CMD_WRITE_BUFFER: u8 = 0x80;
const CMD_READ_EEPROM: u8 = 0x7f;
const CMD_WRITE_EEPROM: u8 = 0x40;
const CMD_EXECUTE: u8 = 0xc0;
const CMD_DEFAULT_STATE: u8 = 0x02;
const CMD_CLEAR_BUFFER: u8 = 0x04;
const CMD_TRANSMIT_BUFFER: u8 = 0x08;

const EEPROM_BLOCK_CONFIG_0: u8 = 0x7e;
const EEPROM_BLOCK_CONFIG_1: u8 = 0x7f;
const CONFIG_BLOCK_0: [u8; 4] = [0x44, 0x00, 0x20, 0x00];
const CONFIG_BLOCK_1: [u8; 4] = [0x05, 0x40, 0x80, 0x00];
const IC_CONFIG_0: u8 = 0x05;
const IC_CONFIG_1: u8 = 0x40;

const SPI1_CR1_CONFIG: u32 = (1 << 9) | (1 << 8) | (1 << 6) | (0b010 << 3) | (1 << 2) | 1;
const SPI_SR_RXNE: u32 = 1;
const SPI_SR_TXE: u32 = 1 << 1;
const EEPROM_WRITE_DELAY_CYCLES: u32 = 480_000;
const NFC_FRAME_SIZE: usize = 32;

pub struct Ams {
    cs: PB0<Output<PushPull>>,
    irq: PC15<Input<PullUp>>,
    selected: bool,
}

impl Ams {
    pub fn new(_spi1: SPI1, cs: PB0<Output<PushPull>>, irq: PC15<Input<PullUp>>) -> Option<Self> {
        // SPI1 is enabled in the board init; the pins are already AF5.
        let mut ams = Self {
            cs,
            irq,
            selected: false,
        };
        ams.cs_high();
        if ams.read_reg(REG_PRODUCT_TYPE) != AS3956_PRODUCT_TYPE {
            return None;
        }
        ams.configure();
        Some(ams)
    }

    fn cs_low(&mut self) {
        let _ = self.cs.set_low();
    }

    fn cs_high(&mut self) {
        let _ = self.cs.set_high();
    }

    fn transfer(&mut self, byte: u8) -> u8 {
        let spi = unsafe { &*SPI1::ptr() };
        while spi.sr.read().bits() & SPI_SR_TXE == 0 {}
        spi.dr.write(|w| unsafe { w.bits(byte as u32) });
        while spi.sr.read().bits() & SPI_SR_RXNE == 0 {}
        spi.dr.read().bits() as u8
    }

    fn read_reg(&mut self, address: u8) -> u8 {
        self.cs_low();
        self.transfer(CMD_READ_REGISTER | (address & REGISTER_ADDRESS_MASK));
        let value = self.transfer(0);
        self.cs_high();
        value
    }

    fn write_reg(&mut self, address: u8, value: u8) {
        self.cs_low();
        self.transfer(address);
        self.transfer(value);
        self.cs_high();
    }

    fn read_buffer(&mut self, data: &mut [u8]) {
        self.cs_low();
        self.transfer(CMD_READ_BUFFER);
        for byte in data.iter_mut() {
            *byte = self.transfer(0);
        }
        self.cs_high();
    }

    fn write_buffer(&mut self, data: &[u8]) {
        self.cs_low();
        self.transfer(CMD_WRITE_BUFFER);
        for byte in data {
            self.transfer(*byte);
        }
        self.cs_high();
    }

    fn read_eeprom_block(&mut self, block: u8) -> [u8; 4] {
        self.cs_low();
        self.transfer(CMD_READ_EEPROM);
        self.transfer(block << 1);
        let mut data = [0u8; 4];
        for byte in data.iter_mut() {
            *byte = self.transfer(0);
        }
        self.cs_high();
        data
    }

    fn write_eeprom_block(&mut self, block: u8, data: [u8; 4]) {
        self.cs_low();
        self.transfer(CMD_WRITE_EEPROM);
        self.transfer(block << 1);
        for byte in data {
            self.transfer(byte);
        }
        self.cs_high();
        cortex_m::asm::delay(EEPROM_WRITE_DELAY_CYCLES);
    }

    fn command(&mut self, command: u8) {
        self.cs_low();
        self.transfer(CMD_EXECUTE | command);
        self.cs_high();
    }

    /// Whether an external NFC field is currently present.
    pub fn field_present(&mut self) -> bool {
        self.read_reg(REG_RFID_STATUS) & RFID_FIELD_PRESENT != 0
    }

    fn configure(&mut self) {
        // Sense/SAK and the IC output/tuning configuration.
        let block0 = self.read_eeprom_block(EEPROM_BLOCK_CONFIG_0);
        if block0 != CONFIG_BLOCK_0 {
            self.write_eeprom_block(EEPROM_BLOCK_CONFIG_0, CONFIG_BLOCK_0);
        }

        let block1 = self.read_eeprom_block(EEPROM_BLOCK_CONFIG_1);
        if block1[0] != IC_CONFIG_0 || block1[1] != IC_CONFIG_1 {
            self.write_reg(REG_IC_CONFIG_0, IC_CONFIG_0);
            self.write_reg(REG_IC_CONFIG_1, IC_CONFIG_1);
            self.write_eeprom_block(EEPROM_BLOCK_CONFIG_1, CONFIG_BLOCK_1);
        }

        self.command(CMD_DEFAULT_STATE);
    }
}

impl nfc::Device for Ams {
    fn read(&mut self, buffer: &mut [u8]) -> Result<nfc::State, nfc::Error> {
        if self.irq.is_high() {
            return Err(nfc::Error::NoActivity);
        }

        let status = self.read_reg(REG_BUF2);
        let length = (status & BUF2_LENGTH_MASK) as usize;
        if status & BUF2_ERROR != 0 || length == 0 || length > buffer.len() {
            return Err(nfc::Error::NoActivity);
        }
        self.read_buffer(&mut buffer[..length]);
        self.command(CMD_CLEAR_BUFFER);

        let selected = self.read_reg(REG_RFID_STATUS) & RFID_STATE_MASK == STATE_SELECTED;
        if selected && !self.selected {
            self.selected = true;
            Ok(nfc::State::NewSession(length as u8))
        } else {
            self.selected = selected;
            Ok(nfc::State::Continue(length as u8))
        }
    }

    fn send(&mut self, buffer: &[u8]) -> Result<(), nfc::Error> {
        self.write_buffer(buffer);
        self.command(CMD_TRANSMIT_BUFFER);
        Ok(())
    }

    fn frame_size(&self) -> usize {
        NFC_FRAME_SIZE
    }
}

// SPI1 is configured by the BSP before constructing `Ams`.
pub fn enable_spi1() {
    let rcc = unsafe { &*hal::pac::RCC::ptr() };
    rcc.apb2enr.modify(|_, w| w.spi1en().set_bit());
    let spi = unsafe { &*SPI1::ptr() };
    // Master, software NSS, CPOL=0, CPHA=1, BR=div8, SPE.
    spi.cr1.write(|w| unsafe { w.bits(SPI1_CR1_CONFIG) });
}

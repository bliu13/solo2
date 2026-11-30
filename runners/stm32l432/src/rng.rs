//! Hardware TRNG with health-check handling.
//!
//! `stm32l4xx-hal`'s `Rng` ignores the seed/clock error flags and returns
//! possibly-invalid data. This wrapper clears a latched error, restarts the
//! TRNG, and fails closed (system reset) if the source does not recover.

use rand_core::{CryptoRng, RngCore};
use stm32l4xx_hal as hal;

use crate::config::TRNG_RECOVERY_RETRIES;

/// Checked hardware TRNG used by the trussed platform.
pub struct Rng {
    // Keeps the HAL handle (and thus the peripheral) alive.
    _hal: hal::rng::Rng,
}

impl Rng {
    pub fn new(hal_rng: hal::rng::Rng) -> Self {
        Self { _hal: hal_rng }
    }

    fn next_word(&mut self) -> u32 {
        let regs = unsafe { &*hal::pac::RNG::ptr() };
        let mut retries = 0u32;

        loop {
            let sr = regs.sr.read();
            if sr.secs().bit_is_set() || sr.cecs().bit_is_set() {
                // Clear the latched error and restart conditioning.
                unsafe {
                    regs.sr.write(|w| w.bits(0));
                }
                regs.cr.modify(|_, w| w.rngen().clear_bit());
                regs.cr.modify(|_, w| w.rngen().set_bit());
            } else if sr.drdy().bit_is_set() {
                return regs.dr.read().rndata().bits();
            }

            retries += 1;
            if retries >= TRNG_RECOVERY_RETRIES {
                // Without a trustworthy entropy source, do not continue.
                cortex_m::peripheral::SCB::sys_reset();
            }
        }
    }
}

impl RngCore for Rng {
    fn next_u32(&mut self) -> u32 {
        self.next_word()
    }

    fn next_u64(&mut self) -> u64 {
        rand_core::impls::next_u64_via_u32(self)
    }

    fn fill_bytes(&mut self, dest: &mut [u8]) {
        rand_core::impls::fill_bytes_via_next(self, dest)
    }

    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand_core::Error> {
        self.fill_bytes(dest);
        Ok(())
    }
}

impl CryptoRng for Rng {}

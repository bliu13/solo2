//! Trussed platform and FIDO app wiring for the STM32L432.

use hal::hal::watchdog::Watchdog;
use hal::watchdog::IndependentWatchdog;
use stm32l4xx_hal as hal;

use trussed::client::MultiplexedClient;
use trussed::store::DynFilesystem;
use trussed::types::ui;
use trussed_core::types::consent;
use trussed_core::types::reboot;
#[cfg(feature = "fido-authenticator")]
use trussed_core::InterruptFlag;

#[cfg(feature = "nfc")]
use apdu_dispatch::App as ApduApp;
#[cfg(feature = "ndef")]
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
#[cfg(feature = "ndef")]
use solo_apps::ndef::{FidoNdefStamp, NdefFidoGate};

use ctaphid_app::{
    App as CtaphidApp, Command as CtaphidCommand, Error as CtaphidError, VendorCommand,
};

use crate::config::{BOOT_REQUEST_COMMAND, PWR_CR1_DBP, RCC_APB1ENR1_RTCAPBEN};

pub use solo_apps::dispatch::{BackendIds, Dispatch, RunnerContext};

/// Internal-flash littlefs exported to trussed. A single filesystem backs the
/// internal, external and volatile locations (the L432 has no separate flash or
/// volatile store); trussed isolates apps by path namespace.
#[derive(Clone, Copy)]
pub struct Store {
    fs: &'static dyn DynFilesystem,
}

// `&dyn DynFilesystem` is not auto-`Send`; the store is only used from one core.
unsafe impl Send for Store {}

impl Store {
    pub fn new(fs: &'static dyn DynFilesystem) -> Self {
        Self { fs }
    }
}

impl trussed::store::Store for Store {
    fn ifs(&self) -> &dyn DynFilesystem {
        self.fs
    }
    fn efs(&self) -> &dyn DynFilesystem {
        self.fs
    }
    fn vfs(&self) -> &dyn DynFilesystem {
        self.fs
    }
}

/// Board user interface: RGB status LED plus the fitted presence input.
pub struct Ui {
    status: ui::Status,
    leds: crate::config::Leds,
    presence: crate::config::Presence,
    watchdog: IndependentWatchdog,
    last_cycles: u32,
    cycle_remainder: u32,
    elapsed_ms: u64,
    wink_until_ms: u64,
}

impl Ui {
    pub fn new(
        presence: crate::config::Presence,
        leds: crate::config::Leds,
        watchdog: IndependentWatchdog,
    ) -> Self {
        let mut ui = Self {
            status: ui::Status::Idle,
            leds,
            presence,
            watchdog,
            last_cycles: cortex_m::peripheral::DWT::cycle_count(),
            cycle_remainder: 0,
            elapsed_ms: 0,
            wink_until_ms: 0,
        };
        ui.show();
        ui
    }

    /// Milliseconds since `Ui::new`, extended past the 32-bit DWT wrap.
    fn uptime_ms(&mut self) -> u64 {
        const CYCLES_PER_MS: u32 = crate::config::SYSTEM_CLOCK_HZ / 1_000;
        let now = cortex_m::peripheral::DWT::cycle_count();
        self.cycle_remainder = self
            .cycle_remainder
            .wrapping_add(now.wrapping_sub(self.last_cycles));
        self.last_cycles = now;
        self.elapsed_ms += u64::from(self.cycle_remainder / CYCLES_PER_MS);
        self.cycle_remainder %= CYCLES_PER_MS;
        self.elapsed_ms
    }

    /// Drive the LED from the current status. Blinking is handled in
    /// `refresh`, which trussed calls from the idle loop and the
    /// user-presence loop.
    fn show(&mut self) {
        match self.status {
            ui::Status::Idle => self.leds.set(false, false, false),
            // Blue while processing.
            ui::Status::Processing => self.leds.set(false, false, true),
            // Orange while waiting for the user.
            ui::Status::WaitingForUserPresence => self.leds.set(true, true, false),
            ui::Status::Error => self.leds.set(true, false, false),
            _ => self.leds.set(false, false, false),
        }
    }
}

fn request_update_mode() {
    unsafe {
        let rcc = &*hal::pac::RCC::ptr();
        // RTC APB clock (RTCAPBEN).
        rcc.apb1enr1
            .modify(|r, w| w.bits(r.bits() | RCC_APB1ENR1_RTCAPBEN));
        let pwr = &*hal::pac::PWR::ptr();
        // Disable backup-domain write protection (DBP).
        pwr.cr1.modify(|r, w| w.bits(r.bits() | PWR_CR1_DBP));
        let rtc = &*hal::pac::RTC::ptr();
        rtc.bkpr[0].write(|w| w.bits(crate::config::BOOT_REQUEST_MAGIC));
    }
}

#[cfg(feature = "ndef")]
static FIDO_OVER_NFC: AtomicBool = AtomicBool::new(false);
#[cfg(feature = "ndef")]
static LAST_FIDO_SEC: AtomicU32 = AtomicU32::new(u32::MAX - 7);

#[cfg(feature = "ndef")]
pub struct NfcClock;

#[cfg(feature = "ndef")]
impl solo_apps::ndef::NfcClock for NfcClock {
    const SUPPRESS_WINDOW: u32 = 7;

    fn now() -> u32 {
        cortex_m::peripheral::DWT::cycle_count() / crate::config::SYSTEM_CLOCK_HZ
    }

    fn last_fido() -> &'static AtomicU32 {
        &LAST_FIDO_SEC
    }

    fn set_fido_over_nfc(contactless: bool) {
        FIDO_OVER_NFC.store(contactless, Ordering::Relaxed);
    }
}

impl trussed::platform::UserInterface for Ui {
    fn set_status(&mut self, status: ui::Status) {
        self.status = status;
        self.show();
    }

    fn status(&self) -> ui::Status {
        self.status
    }

    fn check_user_presence(&mut self) -> consent::Level {
        if self.presence.is_pressed() {
            return consent::Level::Strong;
        }
        #[cfg(feature = "ndef")]
        if FIDO_OVER_NFC.load(Ordering::Relaxed) {
            return consent::Level::Strong;
        }
        consent::Level::None
    }

    fn refresh(&mut self) {
        self.watchdog.feed();
        let now = self.uptime_ms();

        if now < self.wink_until_ms {
            self.leds.set(true, true, true);
            return;
        }

        let half_period_on = (now / crate::config::BLINK_MS) % 2 == 0;
        match self.status {
            ui::Status::WaitingForUserPresence => {
                self.leds.set(half_period_on, half_period_on, false)
            }
            ui::Status::Error => self.leds.set(half_period_on, false, false),
            _ => self.show(),
        }
    }

    fn uptime(&mut self) -> core::time::Duration {
        core::time::Duration::from_millis(self.uptime_ms())
    }

    fn wink(&mut self, duration: core::time::Duration) {
        let duration_ms = duration.as_millis() as u64;
        self.wink_until_ms = self
            .uptime_ms()
            .saturating_add(duration_ms.max(crate::config::WINK_MIN_MS));
    }

    fn reboot(&mut self, to: reboot::To) -> ! {
        if to == reboot::To::ApplicationUpdate {
            request_update_mode();
        }
        cortex_m::peripheral::SCB::sys_reset()
    }
}

/// Wakes the trussed service from a client call. Uses a spare NVIC interrupt
/// (`USART2`, unused by this runner) as the "syscall" vector.
#[derive(Default)]
pub struct Syscall {}

impl trussed::platform::Syscall for Syscall {
    fn syscall(&mut self) {
        rtic::pend(hal::pac::Interrupt::USART2);
    }
}

pub use trussed::platform;
platform!(Board, R: crate::rng::Rng, S: Store, UI: Ui, );

pub type TrussedClient = MultiplexedClient<Syscall, Dispatch>;
pub type Trussed = solo_apps::client::Trussed<Board>;

#[cfg(feature = "fido-authenticator")]
pub type FidoApp = fido_authenticator::Authenticator<fido_authenticator::Conforming, TrussedClient>;

#[cfg(feature = "ndef")]
pub type NdefApp = ndef_app::App<TrussedClient>;

/// Firmware version 0, up to 50 resident credentials (flash budget). The
/// authenticator is USB-only, so `getInfo` must not advertise NFC.
#[cfg(feature = "fido-authenticator")]
pub const FIDO_CONFIG: fido_authenticator::Config = {
    let mut config = solo_apps::config::fido_config(
        crate::config::FIRMWARE_VERSION,
        crate::config::MAX_RESIDENT_CREDENTIALS,
        solo_apps::config::MAX_LARGE_BLOB_SIZE,
    );
    config.nfc_transport = cfg!(feature = "nfc");
    config
};

#[cfg(feature = "fido-authenticator")]
pub static FIDO_INTERRUPT: InterruptFlag = InterruptFlag::new();

/// A small vendor command that lets a host request update mode without opening
/// the case or using BOOT0. The signature-protected bootloader still verifies
/// whatever image is installed.
pub struct BootloaderCommand;

impl CtaphidApp<'static> for BootloaderCommand {
    fn commands(&self) -> &'static [CtaphidCommand] {
        &[CtaphidCommand::Vendor(VendorCommand::H40)]
    }

    fn call(
        &mut self,
        _command: CtaphidCommand,
        request: &[u8],
        _response: &mut heapless_bytes::BytesView,
    ) -> Result<(), CtaphidError> {
        if request == [BOOT_REQUEST_COMMAND] {
            request_update_mode();
            cortex_m::peripheral::SCB::sys_reset();
        }
        Err(CtaphidError::InvalidCommand)
    }
}

/// Applications served over CTAPHID.
pub struct Apps {
    #[cfg(feature = "fido-authenticator")]
    pub fido: FidoApp,
    #[cfg(feature = "ndef")]
    pub ndef: NdefApp,
    pub bootloader: BootloaderCommand,
}

impl Apps {
    #[cfg(feature = "nfc")]
    pub fn apdu_dispatch<F, T>(&mut self, f: F) -> T
    where
        F: FnOnce(&mut [&mut dyn ApduApp]) -> T,
    {
        #[cfg(all(feature = "fido-authenticator", feature = "ndef"))]
        {
            f(&mut [
                &mut NdefFidoGate::<NfcClock, _>::new(&mut self.ndef),
                &mut FidoNdefStamp::<NfcClock, _>::new(&mut self.fido),
            ])
        }
        #[cfg(all(feature = "fido-authenticator", not(feature = "ndef")))]
        {
            f(&mut [&mut self.fido])
        }
        #[cfg(all(not(feature = "fido-authenticator"), feature = "ndef"))]
        {
            f(&mut [&mut self.ndef])
        }
        #[cfg(all(not(feature = "fido-authenticator"), not(feature = "ndef")))]
        {
            f(&mut [])
        }
    }

    pub fn ctaphid_dispatch<F, T>(&mut self, f: F) -> T
    where
        F: FnOnce(&mut [&mut dyn ctaphid_dispatch::app::App<'static>]) -> T,
    {
        #[cfg(feature = "fido-authenticator")]
        {
            f(&mut [&mut self.fido, &mut self.bootloader])
        }
        #[cfg(not(feature = "fido-authenticator"))]
        {
            f(&mut [&mut self.bootloader])
        }
    }
}

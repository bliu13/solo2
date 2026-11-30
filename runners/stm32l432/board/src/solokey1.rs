//! SoloKey 1 board support: pin map, LED / presence wiring, NFC, USB identity.
//!
//! Board-specific types live in `solokey1/led.rs`, `solokey1/presence.rs` and
//! `solokey1/nfc.rs`. New boards implement the same items and are selected in
//! `src/lib.rs`.

pub mod led;
#[cfg(feature = "nfc")]
pub mod nfc;
pub mod presence;

pub use led::Leds;
#[cfg(feature = "nfc")]
pub use nfc::Ams;
pub use presence::Presence;

use crate::hal;

use hal::gpio::gpioa::{PA11, PA12};
use hal::gpio::GpioExt;
use hal::gpio::{Alternate, PushPull};
use hal::pac::{GPIOA, GPIOB, GPIOC, SPI1, TSC};
use hal::rcc::{AHB1, AHB2};
use hal::tsc::{ChargeDischargeTime, ClockPrescaler, Config as TscConfig, MaxCountError, Tsc};

use crate::presence::{Button as ButtonPresence, Touch};
use crate::{APPLICATION_PID, APPLICATION_VID, PROBE_SETTLE_CYCLES, TOUCH_THRESHOLD, TSC_IOHCR};

// ---- Board identity ----

/// USB identity (ST VID with the SoloKey 1 product ID).
pub const USB_VID: u16 = APPLICATION_VID;
pub const USB_PID: u16 = APPLICATION_PID;
pub const USB_MANUFACTURER: &str = "SoloKeys";
pub const USB_PRODUCT: &str = "SoloKey";

// ---- Timing / thresholds ----

/// Delay after enabling the PB1 pull-up before sampling it (10 ms at 48 MHz).
/// Presence probe settle delay (10 ms at 48 MHz).
const PRESENCE_PROBE_SETTLE_CYCLES: u32 = PROBE_SETTLE_CYCLES;

// ---- Board types ----

/// USB full-speed pins PA11/PA12 (AF10).
pub type UsbPins = (PA11<Alternate<PushPull, 10>>, PA12<Alternate<PushPull, 10>>);

#[cfg(feature = "nfc")]
pub type Nfc = Option<nfc::Ams>;
#[cfg(not(feature = "nfc"))]
pub type Nfc = ();

/// Configure all board GPIO and return the drivers used by the runner.
pub fn init(
    gpio_a: GPIOA,
    gpio_b: GPIOB,
    gpio_c: GPIOC,
    spi1: SPI1,
    tsc_peripheral: TSC,
    ahb1: &mut AHB1,
    ahb2: &mut AHB2,
) -> (Leds, Presence, UsbPins, Nfc) {
    let mut gpioa = gpio_a.split(ahb2);
    let mut gpiob = gpio_b.split(ahb2);
    #[cfg(feature = "nfc")]
    let mut gpioc = gpio_c.split(ahb2);
    #[cfg(not(feature = "nfc"))]
    let _ = (gpio_c, spi1);

    // RGB LED, active low: drive high for off.
    let mut blue = gpioa
        .pa1
        .into_push_pull_output(&mut gpioa.moder, &mut gpioa.otyper);
    let mut red = gpioa
        .pa2
        .into_push_pull_output(&mut gpioa.moder, &mut gpioa.otyper);
    let mut green = gpioa
        .pa3
        .into_push_pull_output(&mut gpioa.moder, &mut gpioa.otyper);
    let _ = blue.set_high();
    let _ = red.set_high();
    let _ = green.set_high();
    let leds = Leds::new(blue, red, green);

    // PB1 reads low when the capacitive touch sensor is populated.
    let probe = gpiob
        .pb1
        .into_pull_up_input(&mut gpiob.moder, &mut gpiob.pupdr);
    cortex_m::asm::delay(PRESENCE_PROBE_SETTLE_CYCLES);
    let has_touch_sensor = probe.is_low();
    let _ = probe.into_floating_input(&mut gpiob.moder, &mut gpiob.pupdr);

    let presence = if has_touch_sensor {
        // TSC group 2: electrodes on PB4/PB5, sampling capacitor on PB6.
        // Timing/count settings match the original firmware (`tsc_init`).
        let electrode0 =
            gpiob
                .pb4
                .into_alternate::<9>(&mut gpiob.moder, &mut gpiob.otyper, &mut gpiob.afrl);
        let electrode1 =
            gpiob
                .pb5
                .into_alternate::<9>(&mut gpiob.moder, &mut gpiob.otyper, &mut gpiob.afrl);
        let sample = gpiob.pb6.into_alternate_open_drain::<9>(
            &mut gpiob.moder,
            &mut gpiob.otyper,
            &mut gpiob.afrl,
        );
        let tsc = Tsc::tsc(
            tsc_peripheral,
            sample,
            ahb1,
            Some(TscConfig {
                clock_prescale: Some(ClockPrescaler::HclkDiv16),
                max_count_error: Some(MaxCountError::U16383),
                charge_transfer_high: Some(ChargeDischargeTime::C8),
                charge_transfer_low: Some(ChargeDischargeTime::C10),
                spread_spectrum_deviation: None,
            }),
        );
        // Hysteresis off on both electrodes and the sampling pin (the HAL
        // enables it on the sampling pin only).
        unsafe {
            (*hal::pac::TSC::ptr()).iohcr.write(|w| w.bits(TSC_IOHCR));
        }
        Presence::touch(Touch::new(tsc, electrode0, electrode1, TOUCH_THRESHOLD))
    } else {
        let button = gpioa
            .pa0
            .into_pull_up_input(&mut gpioa.moder, &mut gpioa.pupdr);
        Presence::button(ButtonPresence::new(button))
    };

    let usb_pins = (
        gpioa
            .pa11
            .into_alternate::<10>(&mut gpioa.moder, &mut gpioa.otyper, &mut gpioa.afrh),
        gpioa
            .pa12
            .into_alternate::<10>(&mut gpioa.moder, &mut gpioa.otyper, &mut gpioa.afrh),
    );

    // NFC AMS AS3956 on SPI1: PA5 SCK, PA6 MISO, PA7 MOSI, PB0 CS, PC15 IRQ.
    #[cfg(feature = "nfc")]
    let nfc = {
        let _ = gpioa
            .pa5
            .into_alternate::<5>(&mut gpioa.moder, &mut gpioa.otyper, &mut gpioa.afrl);
        let _ = gpioa
            .pa6
            .into_alternate::<5>(&mut gpioa.moder, &mut gpioa.otyper, &mut gpioa.afrl);
        let _ = gpioa
            .pa7
            .into_alternate::<5>(&mut gpioa.moder, &mut gpioa.otyper, &mut gpioa.afrl);
        let cs = gpiob
            .pb0
            .into_push_pull_output(&mut gpiob.moder, &mut gpiob.otyper);
        let irq = gpioc
            .pc15
            .into_pull_up_input(&mut gpioc.moder, &mut gpioc.pupdr);
        nfc::enable_spi1();
        nfc::Ams::new(spi1, cs, irq)
    };
    #[cfg(not(feature = "nfc"))]
    let nfc = ();

    (leds, presence, usb_pins, nfc)
}

#![no_std]
#![no_main]

//! Rust bootloader for the STM32L432 / SoloKey 1.
//!
//! It occupies the bootloader region defined by `stm32l432-layout`
//! (`BOOTLOADER_KIB`), verifies the application signature during updates and
//! on every boot, stores the signature and version in the configuration page,
//! and jumps to the application only when both match.
//! Application updates arrive over CTAPHID vendor command `0x40`:
//! status(1), begin(2: version+length), write(3: offset+data),
//! finish(4: signature), reboot(5), ROM DFU(6), version(7).

use panic_halt as _;

use cortex_m_rt::entry;
use stm32l4xx_hal as hal;

use hal::gpio::GpioExt;
use hal::hal::watchdog::{Watchdog, WatchdogEnable};
use hal::prelude::*;
use hal::time::MilliSeconds;
use hal::tsc::{ChargeDischargeTime, ClockPrescaler, Config as TscConfig, MaxCountError, Tsc};
use hal::watchdog::IndependentWatchdog;

use ctaphid_dispatch::Dispatch;
use usb_device::{
    bus::UsbBusAllocator,
    device::{UsbDevice, UsbDeviceBuilder, UsbVidPid},
};
use usbd_ctaphid::{CtapHid, Version};

use static_cell::StaticCell;

mod constants;
mod flash;
mod jump;
mod led;
mod protocol;
mod verify;

use constants::*;
use flash::Flash;
use led::Led;
use protocol::BootloaderApp;
use verify::app_is_valid;

const MESSAGE_SIZE: usize = ctaphid_dispatch::DEFAULT_MESSAGE_SIZE;

static USB_BUS: StaticCell<UsbBusAllocator<hal::usb::UsbBusType>> = StaticCell::new();
static CTAP_CHANNEL: ctaphid_dispatch::Channel<MESSAGE_SIZE> = ctaphid_dispatch::Channel::new();

fn touch_pressed(
    mut gpiob: hal::gpio::gpiob::Parts,
    tsc_peripheral: hal::pac::TSC,
    ahb1: &mut hal::rcc::AHB1,
) -> bool {
    let probe = gpiob
        .pb1
        .into_pull_up_input(&mut gpiob.moder, &mut gpiob.pupdr);
    cortex_m::asm::delay(PROBE_SETTLE_CYCLES);
    let present = probe.is_low();
    let _ = probe.into_floating_input(&mut gpiob.moder, &mut gpiob.pupdr);
    if !present {
        return false;
    }

    let mut electrode0 =
        gpiob
            .pb4
            .into_alternate::<9>(&mut gpiob.moder, &mut gpiob.otyper, &mut gpiob.afrl);
    let mut electrode1 =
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
    unsafe {
        (*hal::pac::TSC::ptr()).iohcr.write(|w| w.bits(TSC_IOHCR));
    }
    let pressed =
        |reading: Result<u16, hal::tsc::Error>| matches!(reading, Ok(v) if v < TOUCH_THRESHOLD);
    pressed(tsc.acquire(&mut electrode0)) || pressed(tsc.acquire(&mut electrode1))
}

fn enable_crs() {
    let rcc = unsafe { &*hal::pac::RCC::ptr() };
    rcc.apb1enr1.modify(|_, w| w.crsen().set_bit());
    let crs = unsafe { &*hal::pac::CRS::ptr() };
    crs.cr.modify(|_, w| w.autotrimen().set_bit());
    crs.cr.modify(|_, w| w.cen().set_bit());
}

fn enable_usb_pwr() {
    let rcc = unsafe { &*hal::pac::RCC::ptr() };
    rcc.apb1enr1.modify(|_, w| w.pwren().set_bit());
    let pwr = unsafe { &*hal::pac::PWR::ptr() };
    pwr.cr2.modify(|_, w| w.usv().set_bit());
}

fn take_boot_request() -> bool {
    unsafe {
        let rcc = &*hal::pac::RCC::ptr();
        // RTC APB clock (RTCAPBEN).
        rcc.apb1enr1
            .modify(|r, w| w.bits(r.bits() | RCC_APB1ENR1_RTCAPBEN));
        let pwr = &*hal::pac::PWR::ptr();
        // Disable backup-domain write protection (DBP).
        pwr.cr1.modify(|r, w| w.bits(r.bits() | PWR_CR1_DBP));
        let rtc = &*hal::pac::RTC::ptr();
        let requested = rtc.bkpr[0].read().bits() == BOOT_REQUEST_MAGIC;
        rtc.bkpr[0].write(|w| w.bits(0));
        requested
    }
}

#[entry]
fn main() -> ! {
    let p = hal::pac::Peripherals::take().unwrap();

    let mut flash_parts = p.FLASH.constrain();
    let mut rcc = p.RCC.constrain();
    let mut pwr = p.PWR.constrain(&mut rcc.apb1r1);
    let clocks = rcc
        .cfgr
        .msi(hal::rcc::MsiFreq::RANGE48M)
        .hsi48(true)
        .sysclk(48.MHz())
        .freeze(&mut flash_parts.acr, &mut pwr);
    let _ = clocks;

    let mut gpioa = p.GPIOA.split(&mut rcc.ahb2);
    let gpiob = p.GPIOB.split(&mut rcc.ahb2);
    let blue = gpioa
        .pa1
        .into_push_pull_output(&mut gpioa.moder, &mut gpioa.otyper);
    let red = gpioa
        .pa2
        .into_push_pull_output(&mut gpioa.moder, &mut gpioa.otyper);
    let green = gpioa
        .pa3
        .into_push_pull_output(&mut gpioa.moder, &mut gpioa.otyper);
    let mut led = Led::new(blue, red, green);

    // Button or touch at boot forces update mode even when a valid application exists.
    let button = gpioa
        .pa0
        .into_pull_up_input(&mut gpioa.moder, &mut gpioa.pupdr);
    let force_update =
        button.is_low() || touch_pressed(gpiob, p.TSC, &mut rcc.ahb1) || take_boot_request();

    let flash = Flash::new(flash_parts);
    let app_valid = app_is_valid(&flash);
    if !force_update && app_valid {
        jump::jump_to_application();
    }

    // Red: no valid application. Blue heartbeat: valid application, update forced.
    let heartbeat = force_update && app_valid;
    led.set_red(!app_valid);
    if heartbeat {
        led.set_blue(true);
    }

    let mut core = cortex_m::Peripherals::take().unwrap();
    core.DCB.enable_trace();
    core.DWT.enable_cycle_counter();
    let mut last_heartbeat = cortex_m::peripheral::DWT::cycle_count();
    let mut led_on = true;

    let mut watchdog = IndependentWatchdog::new(p.IWDG);
    watchdog.start(MilliSeconds::from_ticks(WATCHDOG_TIMEOUT_MS));

    enable_crs();
    enable_usb_pwr();

    let usb = hal::usb::Peripheral {
        usb: p.USB,
        pin_dm: gpioa
            .pa11
            .into_alternate(&mut gpioa.moder, &mut gpioa.otyper, &mut gpioa.afrh),
        pin_dp: gpioa
            .pa12
            .into_alternate(&mut gpioa.moder, &mut gpioa.otyper, &mut gpioa.afrh),
    };
    let bus = USB_BUS.init(hal::usb::UsbBus::new(usb));
    let (requester, responder) = CTAP_CHANNEL.split().unwrap();

    let mut ctaphid: CtapHid<'_, '_, '_, _, MESSAGE_SIZE> = CtapHid::new(bus, requester, 0);
    ctaphid.set_version(Version {
        major: CTAPHID_MAJOR,
        minor: CTAPHID_MINOR,
        build: CTAPHID_BUILD,
    });
    let mut dispatch = Dispatch::new(responder);

    let mut usb_device: UsbDevice<'_, hal::usb::UsbBusType> =
        UsbDeviceBuilder::new(bus, UsbVidPid(USB_VID, USB_PID))
            .manufacturer(USB_MANUFACTURER)
            .product(USB_PRODUCT)
            .build();

    let mut app = BootloaderApp::new(flash);

    loop {
        watchdog.feed();
        usb_device.poll(&mut [&mut ctaphid]);
        dispatch.poll(&mut [&mut app]);
        ctaphid.check_for_app_response();
        ctaphid.did_start_processing();

        if heartbeat || protocol::state() != protocol::STATE_IDLE {
            let now = cortex_m::peripheral::DWT::cycle_count();
            if now.wrapping_sub(last_heartbeat) >= HEARTBEAT_CYCLES {
                match protocol::state() {
                    protocol::STATE_UPDATING => {
                        led_on = !led_on;
                        led.set_blue(led_on);
                    }
                    protocol::STATE_VERIFIED => led.set(false, true, false),
                    _ if heartbeat => {
                        led_on = !led_on;
                        led.set_blue(led_on);
                    }
                    _ => {}
                }
                last_heartbeat = now;
            }
        }
    }
}

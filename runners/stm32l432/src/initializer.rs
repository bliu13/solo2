//! Controller bring-up for the STM32L432:
//!
//! - **Clock:** 48 MHz system clock from MSI range 11, with HSI48 enabled as the
//!   USB-FS clock source. With the `usb` feature, CRS trimming and
//!   `PWR_CR2.USV` are also configured.
//! - **Board:** GPIO, LEDs and presence input come from the selected board
//!   module (`crate::config::init`); the pin map is not part of the controller.
//! - **RNG:** the hardware TRNG on AHB2.

use stm32l4xx_hal as hal;

use hal::hal::watchdog::WatchdogEnable;
use hal::prelude::*;
use hal::rcc::MsiFreq;
use hal::time::MilliSeconds;
use hal::watchdog::IndependentWatchdog;

use crate::config as board;

use littlefs2::fs::{Allocation, Filesystem};
use static_cell::StaticCell;

use crate::flash::FlashStorage;

#[cfg(feature = "nfc")]
use apdu_dispatch::dispatch::ApduDispatch;
#[cfg(feature = "nfc")]
use apdu_dispatch::interchanges as apdu_interchanges;
#[cfg(feature = "nfc")]
use nfc_device::Iso14443;

#[cfg(feature = "usb")]
use usb_device::{
    bus::UsbBusAllocator,
    device::{UsbDevice, UsbDeviceBuilder, UsbVidPid},
};
#[cfg(feature = "usb")]
use usbd_ctaphid::CtapHid;

static STORAGE: StaticCell<FlashStorage> = StaticCell::new();
static ALLOC: StaticCell<Allocation<FlashStorage>> = StaticCell::new();
static FS: StaticCell<Filesystem<'static, FlashStorage>> = StaticCell::new();

// ---- USB / CTAPHID transport types and state (behind the `usb` feature) ----
#[cfg(feature = "usb")]
pub type UsbBus = hal::usb::UsbBusType;
/// CTAPHID message buffer size. Must match CTAP 2.1 `getInfo.maxMsgSize` (which
/// fido takes from `FIDO_CONFIG.max_msg_size`) — enforced below. It is also the
/// maximum CTAPHID message per the FIDO spec (7609 bytes).
#[cfg(feature = "usb")]
pub const CTAPHID_MESSAGE_SIZE: usize = ctaphid_dispatch::DEFAULT_MESSAGE_SIZE;
#[cfg(feature = "usb")]
pub type CtapHidClass = CtapHid<'static, 'static, 'static, UsbBus, CTAPHID_MESSAGE_SIZE>;
#[cfg(feature = "usb")]
pub type CtaphidDispatch = ctaphid_dispatch::Dispatch<'static, 'static, CTAPHID_MESSAGE_SIZE>;

// The advertised `maxMsgSize` and the transport buffer must agree. Lowering the
// buffer is not supported: `ctaphid_dispatch` builds replies into `Bytes<N>` and
// panics if a response exceeds N, and maxMsgSize must cover every response.
#[cfg(all(feature = "usb", feature = "fido-authenticator"))]
const _: () = assert!(
    crate::types::FIDO_CONFIG.max_msg_size == CTAPHID_MESSAGE_SIZE,
    "getInfo maxMsgSize must equal the CTAPHID transport buffer (CTAP 2.1 §6.4)"
);

#[cfg(feature = "usb")]
static USB_BUS: StaticCell<UsbBusAllocator<UsbBus>> = StaticCell::new();
#[cfg(feature = "usb")]
static CTAP_CHANNEL: ctaphid_dispatch::Channel<CTAPHID_MESSAGE_SIZE> =
    ctaphid_dispatch::Channel::new();

/// Enable the USB clock-recovery system so HSI48 is trimmed to the USB host SOF.
#[cfg(feature = "usb")]
fn enable_crs() {
    let rcc = unsafe { &*hal::pac::RCC::ptr() };
    rcc.apb1enr1.modify(|_, w| w.crsen().set_bit());
    let crs = unsafe { &*hal::pac::CRS::ptr() };
    crs.cr.modify(|_, w| w.autotrimen().set_bit());
    crs.cr.modify(|_, w| w.cen().set_bit());
}

/// Disable VddUSB power isolation (`PWR_CR2.USV`) so the USB PHY is powered.
#[cfg(feature = "usb")]
fn enable_usb_pwr() {
    let rcc = unsafe { &*hal::pac::RCC::ptr() };
    rcc.apb1enr1.modify(|_, w| w.pwren().set_bit());
    let pwr = unsafe { &*hal::pac::PWR::ptr() };
    pwr.cr2.modify(|_, w| w.usv().set_bit());
}

/// USB/CTAPHID objects shared with the RTIC idle loop (unit when disabled).
#[cfg(feature = "usb")]
pub struct UsbState {
    pub usbd: UsbDevice<'static, UsbBus>,
    pub ctaphid: CtapHidClass,
    pub ctaphid_dispatch: CtaphidDispatch,
}
#[cfg(not(feature = "usb"))]
pub struct UsbState;

/// Components assembled by [`initialize`].
#[cfg(feature = "nfc")]
pub struct NfcState {
    pub apdu: ApduDispatch<'static>,
    pub iso: Option<Iso14443<'static, ::board::Ams>>,
}
#[cfg(not(feature = "nfc"))]
pub struct NfcState;

pub struct BoardComponents {
    pub trussed: crate::types::Trussed,
    pub apps: crate::types::Apps,
    pub usb: UsbState,
    pub nfc: NfcState,
}

#[cfg(feature = "nfc")]
static NFC_APDU_CHANNEL: apdu_interchanges::Channel = apdu_interchanges::Channel::new();
#[cfg(feature = "nfc")]
static USB_APDU_CHANNEL: apdu_interchanges::Channel = apdu_interchanges::Channel::new();

/// Bring up the clocks, GPIO and hardware RNG, mount littlefs, and assemble the
/// trussed service with the FIDO app. With the `usb` feature this also builds
/// the CTAPHID USB class and its dispatch.
pub fn initialize(p: hal::pac::Peripherals, mut core: cortex_m::Peripherals) -> BoardComponents {
    // Cycle counter for the trussed user-interface uptime (UP timeouts, reset
    // window, wink duration).
    core.DCB.enable_trace();
    core.DWT.enable_cycle_counter();

    // 1 Hz tick: wakes the idle loop from WFI while USB is suspended and feeds
    // the watchdog through the normal UI refresh path.
    let mut systick = core.SYST;
    systick.set_clock_source(cortex_m::peripheral::syst::SystClkSource::Core);
    systick.set_reload(crate::config::SYSTEM_CLOCK_HZ);
    systick.clear_current();
    systick.enable_interrupt();
    systick.enable_counter();

    let mut flash = p.FLASH.constrain();
    let mut rcc = p.RCC.constrain();
    let mut pwr = p.PWR.constrain(&mut rcc.apb1r1);

    // 48 MHz system clock from MSI range 11; HSI48 as the USB-FS clock.
    let clocks = rcc
        .cfgr
        .msi(MsiFreq::RANGE48M)
        .hsi48(true)
        .sysclk(board::SYSTEM_CLOCK_MHZ.MHz())
        .freeze(&mut flash.acr, &mut pwr);

    // Independent watchdog, fed from the UI refresh (including the
    // user-presence loop).
    let mut watchdog = IndependentWatchdog::new(p.IWDG);
    watchdog.start(MilliSeconds::from_ticks(board::WATCHDOG_TIMEOUT_MS));

    // Board GPIO: LEDs, presence input, USB pins and optional NFC frontend.
    let (leds, presence, usb_pins, nfc_ams) = board::init(
        p.GPIOA,
        p.GPIOB,
        p.GPIOC,
        p.SPI1,
        p.TSC,
        &mut rcc.ahb1,
        &mut rcc.ahb2,
    );
    #[cfg(not(feature = "usb"))]
    let _ = usb_pins;

    // Hardware true-random-number generator.
    let rng = crate::rng::Rng::new(p.RNG.enable(&mut rcc.ahb2, clocks));

    // Mount littlefs on the reserved partition, formatting it on first use.
    let storage = STORAGE.init(FlashStorage::new(flash));
    let alloc = ALLOC.init(Filesystem::allocate());
    let fs = Filesystem::mount_or_else(alloc, storage, |_err, storage, _alloc| {
        Filesystem::format(storage)
    })
    .expect("mount littlefs");
    let fs = FS.init(fs);

    // trussed service over the Board platform (RNG + store + UI).
    let store = crate::types::Store::new(fs);

    // Test-only attestation PKI (feature `test-attestation`); see README
    // "Security notes".
    #[cfg(feature = "test-attestation")]
    {
        use trussed::store::Store as _;
        const ATTESTATION_CERT: &[u8] = include_bytes!("../../pc/data/fido-cert.der");
        const ATTESTATION_KEY: &[u8] = include_bytes!("../../pc/data/fido-key.trussed");
        let ifs = store.ifs();
        if !ifs.exists(littlefs2::path!("fido/x5c/00"))
            || !ifs.exists(littlefs2::path!("fido/sec/00"))
        {
            let _ = ifs.create_dir_all(littlefs2::path!("fido/x5c"));
            let _ = ifs.create_dir_all(littlefs2::path!("fido/sec"));
            let _ = ifs.write(littlefs2::path!("fido/x5c/00"), ATTESTATION_CERT);
            let _ = ifs.write(littlefs2::path!("fido/sec/00"), ATTESTATION_KEY);
        }
    }

    let board =
        crate::types::Board::new(rng, store, crate::types::Ui::new(presence, leds, watchdog));
    let service =
        trussed::service::Service::with_dispatch(board, crate::types::Dispatch::default());
    #[cfg_attr(not(feature = "fido-authenticator"), allow(unused_mut))]
    let mut trussed = crate::types::Trussed::new(service);

    #[cfg(feature = "fido-authenticator")]
    let fido = {
        use solo_apps::client::{client_tag, make_client, STAGING_BACKENDS};
        let client = make_client::<crate::types::Board, crate::types::Syscall>(
            client_tag::FIDO,
            littlefs2::path!("fido"),
            &mut trussed,
            Some(&crate::types::FIDO_INTERRUPT),
            &STAGING_BACKENDS,
        );
        fido_authenticator::Authenticator::new(
            client,
            fido_authenticator::Conforming {},
            crate::types::FIDO_CONFIG,
        )
    };

    #[cfg(feature = "ndef")]
    let ndef = {
        use solo_apps::client::{client_tag, make_client, STAGING_BACKENDS};
        let client = make_client::<crate::types::Board, crate::types::Syscall>(
            client_tag::NDEF,
            littlefs2::path!("ndef"),
            &mut trussed,
            None,
            &STAGING_BACKENDS,
        );
        ndef_app::App::new(client)
    };

    let apps = crate::types::Apps {
        #[cfg(feature = "fido-authenticator")]
        fido,
        #[cfg(feature = "ndef")]
        ndef,
        bootloader: crate::types::BootloaderCommand,
    };

    #[cfg(feature = "nfc")]
    let nfc = {
        let (nfc_apdu_rq, nfc_apdu_rp) = NFC_APDU_CHANNEL.split().unwrap();
        let (_usb_apdu_rq, usb_apdu_rp) = USB_APDU_CHANNEL.split().unwrap();
        NfcState {
            apdu: ApduDispatch::new(usb_apdu_rp, nfc_apdu_rp),
            iso: nfc_ams.map(|ams| Iso14443::new(ams, nfc_apdu_rq)),
        }
    };
    #[cfg(not(feature = "nfc"))]
    let nfc = NfcState;
    #[cfg(not(feature = "nfc"))]
    let _ = nfc_ams;

    // USB / CTAPHID: build the USB device and the FIDO CTAPHID class. The idle
    // loop polls them (see `main.rs`).
    #[cfg(feature = "usb")]
    let (usbd, ctaphid, ctaphid_dispatch) = {
        enable_crs();
        enable_usb_pwr();

        let usb = hal::usb::Peripheral {
            usb: p.USB,
            pin_dm: usb_pins.0,
            pin_dp: usb_pins.1,
        };
        let usb_bus = USB_BUS.init(hal::usb::UsbBus::new(usb));
        let (ctaphid_rq, ctaphid_rp) = CTAP_CHANNEL.split().unwrap();

        let mut ctaphid = CtapHidClass::new(usb_bus, ctaphid_rq, 0)
            .implements_ctap1()
            .implements_ctap2()
            .implements_wink();
        ctaphid.set_version(usbd_ctaphid::Version {
            major: board::CTAPHID_VERSION.0,
            minor: board::CTAPHID_VERSION.1,
            build: board::CTAPHID_VERSION.2,
        });

        let usbd = UsbDeviceBuilder::new(usb_bus, UsbVidPid(board::USB_VID, board::USB_PID))
            .manufacturer(board::USB_MANUFACTURER)
            .product(board::USB_PRODUCT)
            .build();

        let ctaphid_dispatch = CtaphidDispatch::new(ctaphid_rp);
        (usbd, ctaphid, ctaphid_dispatch)
    };

    #[cfg(feature = "usb")]
    return BoardComponents {
        trussed,
        apps,
        usb: UsbState {
            usbd,
            ctaphid,
            ctaphid_dispatch,
        },
        nfc,
    };

    #[cfg(not(feature = "usb"))]
    BoardComponents {
        trussed,
        apps,
        usb: UsbState,
        nfc,
    }
}

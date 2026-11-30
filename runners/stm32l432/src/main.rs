//! Firmware entry point: an RTIC application hosting the trussed service, with
//! USB / CTAPHID polled from the idle loop.

#![no_std]
#![no_main]

use panic_halt as _;

use runner_stm32l432::{initializer, types};

#[cfg(feature = "usb")]
use usb_device::device::UsbDeviceState;

// `USART2` is a spare vector used as the trussed syscall wakeup (STM32 has no
// OS_EVENT). USB is polled from the idle loop.
#[rtic::app(
    device = stm32l4xx_hal::pac,
    peripherals = true,
    dispatchers = []
)]
mod app {
    use super::*;

    #[shared]
    struct Shared {
        trussed: types::Trussed,
        apps: types::Apps,
        usb: initializer::UsbState,
        nfc: initializer::NfcState,
    }

    #[local]
    struct Local {}

    #[init]
    fn init(cx: init::Context) -> (Shared, Local) {
        let board = initializer::initialize(cx.device, cx.core);
        (
            Shared {
                trussed: board.trussed,
                apps: board.apps,
                usb: board.usb,
                nfc: board.nfc,
            },
            Local {},
        )
    }

    #[idle(shared = [trussed, apps, usb, nfc])]
    fn idle(mut cx: idle::Context) -> ! {
        loop {
            cx.shared.trussed.lock(|trussed| trussed.update_ui());

            #[cfg(feature = "nfc")]
            {
                cx.shared.nfc.lock(|nfc| {
                    if let Some(iso) = &mut nfc.iso {
                        iso.poll();
                    }
                    cx.shared
                        .apps
                        .lock(|apps| apps.apdu_dispatch(|app_slice| nfc.apdu.poll(app_slice)));
                });
            }

            // USB: hand any queued CTAPHID request to the apps, then poll the
            // device (which also flushes CTAPHID responses). Polled here rather
            // than interrupt-driven so no RTIC dispatcher is needed.
            #[cfg(feature = "usb")]
            {
                let suspended = cx.shared.apps.lock(|apps| {
                    cx.shared.usb.lock(|usb| {
                        apps.ctaphid_dispatch(|app_slice| usb.ctaphid_dispatch.poll(app_slice));
                        usb.ctaphid.check_for_app_response();
                        usb.usbd.poll(&mut [&mut usb.ctaphid]);
                        usb.ctaphid.did_start_processing();
                        usb.usbd.state() == UsbDeviceState::Suspend
                    })
                });

                // Host has suspended the bus. Sleep the core; the 1 Hz SysTick
                // feeds the watchdog and USB resume interrupts wake us.
                if suspended {
                    cortex_m::asm::wfi();
                }
            }

            // No transport: keep refreshing the UI so the watchdog is fed.
        }
    }

    /// 1 Hz wakeup while suspended; refreshes the UI and feeds the watchdog.
    #[task(binds = SysTick, shared = [trussed], priority = 2)]
    fn systick(mut cx: systick::Context) {
        cx.shared.trussed.lock(|trussed| trussed.update_ui());
    }

    /// Trussed syscall wakeup: process the pending client request.
    #[task(binds = USART2, shared = [trussed], priority = 5)]
    fn os_event(mut cx: os_event::Context) {
        cx.shared.trussed.lock(|trussed| trussed.process());
    }
}

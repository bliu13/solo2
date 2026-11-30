//! Jump helpers for leaving the bootloader.
//!
//! Both paths disable interrupts, set the vector table where applicable, load
//! the target stack pointer and branch to its reset vector.

use crate::constants::{APP_BASE, ROM_DFU_BASE, SRAM_BASE, SRAM_END, VECTOR_RESET_OFFSET};

pub fn jump_to_application() -> ! {
    let stack = unsafe { core::ptr::read_volatile(APP_BASE as *const u32) };
    let reset = unsafe { core::ptr::read_volatile((APP_BASE + VECTOR_RESET_OFFSET) as *const u32) };
    if stack < SRAM_BASE || stack > SRAM_END || reset & 1 == 0 {
        loop {
            cortex_m::asm::wfi();
        }
    }

    cortex_m::interrupt::disable();
    unsafe {
        (*cortex_m::peripheral::SCB::PTR).vtor.write(APP_BASE);
        core::arch::asm!("msr msp, {}", in(reg) stack);
        core::arch::asm!("bx {}", in(reg) reset);
    }
    loop {}
}

pub fn jump_to_rom_dfu() -> ! {
    let stack = unsafe { core::ptr::read_volatile(ROM_DFU_BASE as *const u32) };
    let reset =
        unsafe { core::ptr::read_volatile((ROM_DFU_BASE + VECTOR_RESET_OFFSET) as *const u32) };
    cortex_m::interrupt::disable();
    unsafe {
        core::arch::asm!("msr msp, {}", in(reg) stack);
        core::arch::asm!("bx {}", in(reg) reset);
    }
    loop {}
}

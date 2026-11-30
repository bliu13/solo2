//! User-presence drivers: capacitive touch (TSC) and discrete button.
//!
//! Both are polled synchronously. A press must survive the debounce interval
//! exported by this crate.

use crate::hal;
use crate::PRESENCE_DEBOUNCE_CYCLES;

use hal::hal::digital::v2::InputPin;
use hal::tsc::{ChannelPin, Tsc};

/// Capacitive touch sensor over a TSC group.
pub struct Touch<SPIN, ELECTRODE0, ELECTRODE1> {
    tsc: Tsc<SPIN>,
    electrode0: ELECTRODE0,
    electrode1: ELECTRODE1,
    threshold: u16,
}

impl<SPIN, ELECTRODE0, ELECTRODE1> Touch<SPIN, ELECTRODE0, ELECTRODE1>
where
    ELECTRODE0: ChannelPin<hal::pac::TSC>,
    ELECTRODE1: ChannelPin<hal::pac::TSC>,
{
    pub fn new(
        tsc: Tsc<SPIN>,
        electrode0: ELECTRODE0,
        electrode1: ELECTRODE1,
        threshold: u16,
    ) -> Self {
        Self {
            tsc,
            electrode0,
            electrode1,
            threshold,
        }
    }

    fn sample(&mut self) -> bool {
        let threshold = self.threshold;
        is_touched(self.tsc.acquire(&mut self.electrode0), threshold)
            || is_touched(self.tsc.acquire(&mut self.electrode1), threshold)
    }
}

/// Discrete push button, active low.
pub struct Button<PIN>(PIN);

impl<PIN: InputPin> Button<PIN> {
    pub fn new(pin: PIN) -> Self {
        Self(pin)
    }

    fn sample(&mut self) -> bool {
        self.0.is_low().unwrap_or(false)
    }
}

/// One presence input.
pub trait Press {
    fn sample(&mut self) -> bool;
}

impl<SPIN, ELECTRODE0, ELECTRODE1> Press for Touch<SPIN, ELECTRODE0, ELECTRODE1>
where
    ELECTRODE0: ChannelPin<hal::pac::TSC>,
    ELECTRODE1: ChannelPin<hal::pac::TSC>,
{
    fn sample(&mut self) -> bool {
        Touch::sample(self)
    }
}

impl<PIN: InputPin> Press for Button<PIN> {
    fn sample(&mut self) -> bool {
        Button::sample(self)
    }
}

/// The presence input fitted to the board.
pub enum Presence<TOUCH, BUTTON> {
    Touch(TOUCH),
    Button(BUTTON),
}

impl<TOUCH: Press, BUTTON: Press> Presence<TOUCH, BUTTON> {
    pub fn touch(touch: TOUCH) -> Self {
        Self::Touch(touch)
    }

    pub fn button(button: BUTTON) -> Self {
        Self::Button(button)
    }

    /// Whether the user is touching the sensor / holding the button.
    ///
    /// A press must survive the debounce interval. On a TSC read error
    /// (max-count error) the electrode is treated as untouched; a later poll
    /// retries.
    pub fn is_pressed(&mut self) -> bool {
        let first = self.sample();
        if !first {
            return false;
        }
        cortex_m::asm::delay(PRESENCE_DEBOUNCE_CYCLES);
        self.sample()
    }

    fn sample(&mut self) -> bool {
        match self {
            Self::Touch(touch) => touch.sample(),
            Self::Button(button) => button.sample(),
        }
    }
}

fn is_touched(reading: Result<u16, hal::tsc::Error>, threshold: u16) -> bool {
    match reading {
        Ok(count) => count < threshold,
        Err(_) => false,
    }
}

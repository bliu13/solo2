//! Bootloader status LED: PA1 blue, PA2 red, PA3 green (active low).

use stm32l4xx_hal as hal;

use hal::gpio::gpioa::{PA1, PA2, PA3};
use hal::gpio::{Output, PushPull};

pub struct Led {
    red: PA2<Output<PushPull>>,
    green: PA3<Output<PushPull>>,
    blue: PA1<Output<PushPull>>,
}

impl Led {
    pub fn new(
        blue: PA1<Output<PushPull>>,
        red: PA2<Output<PushPull>>,
        green: PA3<Output<PushPull>>,
    ) -> Self {
        let mut led = Self { red, green, blue };
        led.set(false, false, false);
        led
    }

    pub fn set(&mut self, red: bool, green: bool, blue: bool) {
        let _ = if red {
            self.red.set_low()
        } else {
            self.red.set_high()
        };
        let _ = if green {
            self.green.set_low()
        } else {
            self.green.set_high()
        };
        let _ = if blue {
            self.blue.set_low()
        } else {
            self.blue.set_high()
        };
    }

    pub fn set_red(&mut self, on: bool) {
        self.set(on, false, false);
    }

    pub fn set_blue(&mut self, on: bool) {
        self.set(false, false, on);
    }
}

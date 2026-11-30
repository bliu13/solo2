//! RGB status LED driver, generic over the three output pins.
//!
//! Pins are active low: driving a pin low lights its channel.

use crate::hal;
use hal::hal::digital::v2::OutputPin;

/// On/off RGB LED over three GPIO outputs.
pub struct Leds<RED, GREEN, BLUE> {
    red: RED,
    green: GREEN,
    blue: BLUE,
}

impl<RED, GREEN, BLUE> Leds<RED, GREEN, BLUE>
where
    RED: OutputPin,
    GREEN: OutputPin,
    BLUE: OutputPin,
{
    /// Take the three configured output pins and turn the LED off.
    pub fn new(blue: BLUE, red: RED, green: GREEN) -> Self {
        let mut leds = Self { red, green, blue };
        leds.set(false, false, false);
        leds
    }

    /// Set the R/G/B channels. `true` lights a channel.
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
}

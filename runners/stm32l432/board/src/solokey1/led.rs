//! SoloKey 1 RGB LED: PA1 = blue, PA2 = red, PA3 = green (active low).

use crate::hal;
use crate::led;

use hal::gpio::gpioa::{PA1, PA2, PA3};
use hal::gpio::{Output, PushPull};

/// RGB LED wired to the SoloKey 1 pins.
pub type Leds = led::Leds<PA2<Output<PushPull>>, PA3<Output<PushPull>>, PA1<Output<PushPull>>>;

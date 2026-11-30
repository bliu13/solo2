//! SoloKey 1 presence: TSC touch on PB4/PB5 (PB6 sampling) or PA0 button.

use crate::hal;
use crate::presence;

use hal::gpio::gpioa::PA0;
use hal::gpio::gpiob::{PB4, PB5, PB6};
use hal::gpio::{Alternate, Input, OpenDrain, PullUp, PushPull};

use presence::{Button as ButtonPresence, Presence as PresenceDriver, Touch};

/// TSC touch sensor: electrodes PB4/PB5, sampling capacitor PB6.
pub type TouchPresence =
    Touch<PB6<Alternate<OpenDrain, 9>>, PB4<Alternate<PushPull, 9>>, PB5<Alternate<PushPull, 9>>>;

/// Discrete button on PA0.
pub type ButtonPresencePin = ButtonPresence<PA0<Input<PullUp>>>;

/// Presence input fitted to the board (touch or button).
pub type Presence = PresenceDriver<TouchPresence, ButtonPresencePin>;

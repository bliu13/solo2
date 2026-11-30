# board-stm32l432

Board support package for the SoloKey 1 (STM32L432KC).

- `src/solokey1.rs`: pin map, board detection and USB identity.
- `src/solokey1/led.rs`: SoloKey 1 LED types.
- `src/solokey1/nfc.rs`: AMS AS3956 register/buffer driver over SPI1.
- `src/solokey1/presence.rs`: SoloKey 1 touch/button types and thresholds.
- `src/led.rs`: generic active-low RGB LED driver.
- `src/presence.rs`: generic TSC touch and button presence drivers.
- `src/lib.rs`: board selection and board timing constants.

The firmware runner selects a board through the `board-solokey1` feature, which
maps to this crate's `solokey1` feature. `nfc` enables the AMS AS3956 frontend.
Add a new board as `src/<name>.rs`, add its feature in `Cargo.toml`, and select it
in `src/lib.rs`.

This crate contains no memory map or storage policy; those belong to the runner
(`src/config.rs`, generated from the `layout` crate). It follows the same split as
`runners/lpc55/board`.

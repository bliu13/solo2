# SoloKey 1 (STM32L432) — Solo 2 firmware runner

FIDO2 authenticator for SoloKey 1 hardware, built on the Solo 2 `trussed` /
`fido-authenticator` stack and [`components/solo-apps`](../../components/solo-apps).

Status: implementation complete; hardware validation pending. Supported over
USB/CTAPHID and NFC/APDU: ES256 + EdDSA, PIN/UV, resident credentials, a 1 KiB
(1,024 B) largeBlob array, RGB status LED (including `WINK`) and touch/button
user presence. Production attestation is not implemented.

## Hardware

| Item | Detail |
|---|---|
| MCU | STM32L432KC — Cortex-M4F, 256 KiB (262,144 B) flash, 64 KiB (65,536 B) SRAM |
| Clocks | 48 MHz from MSI range 11; HSI48 + CRS for USB |
| USB | Full-speed device, PA11/PA12 (AF10), HID class |
| LED / presence | PA1/PA2/PA3 RGB (active low); TSC touch PB4/PB5 with PB6 sampling, or PA0 button; PB1 probe |
| RNG | hardware TRNG |
| Watchdog | independent watchdog, 8 s |
| Storage | internal flash, littlefs |

## Layout

| Path | Purpose |
|---|---|
| `src/main.rs` | RTIC application: init, idle USB/CTAPHID loop, syscall IRQ |
| `src/initializer.rs` | clocks, RNG, watchdog, littlefs, trussed service, USB |
| `src/config.rs` | controller constants and memory-map values from `build.rs` |
| `src/types.rs` | `Board` platform, `Store`, `UserInterface`, FIDO config, app set |
| `src/flash.rs` | littlefs `Storage` over the internal-flash partition |
| `src/rng.rs` | checked hardware-TRNG wrapper |
| `board/` | board support crate: `solokey1/` pin map, LED/presence types, USB identity |
| `bootloader/` | separate Rust bootloader: verification, update, recovery |
| `tools/` | host tools: key generation, signing, bundling, USB update, bootloader/DFU entry |
| `layout/` | shared flash and hardware constants for the app, bootloader, board and tools |
| `Makefile` | build, sign, bundle, backup, flash and update targets |

The runner follows the `runners/lpc55` split: `board/` is a separate workspace
crate, and the controller/transport code remains in the runner crate.

## Architecture

- **Runner/controller** (`src/`): STM32L432 clocks, flash, RNG, littlefs, USB,
  trussed service and the FIDO app set.
- **Board support** (`board/`): `solokey1.rs` owns the pin map and board
  detection; `solokey1/led.rs` and `solokey1/presence.rs` hold the board types;
  root `led.rs` and `presence.rs` are reusable drivers.
- **Bootloader** (`bootloader/`): verifies the app on every boot and during
  updates, writes only the app region and config page, and never rewrites itself.
- **Host tools** (`tools/`): Rust signing, bundling and USB update tools; no
  Python or OpenSSL CLI required.

To add a board, copy `board/src/solokey1.rs` and `board/src/solokey1/`, add a
board feature in `board/Cargo.toml` and select it in `board/src/lib.rs`, then map
it from the runner feature (`board-<name> = ["board/<name>"]`).

## Memory map

`layout/` is the single source of truth. The default bench image — linked at
`0x0800_0000` with no bootloader — overwrites any installed bootloader. The
bootloader-aware layout is:

| Region | Address | Size |
|---|---|---:|
| Bootloader | `0x0800_0000` | 34 KiB (34,816 B) |
| Application | `0x0800_8800` | 208,888 B (204.0 KiB) |
| Boot config | `0x0803_B800` | 2 KiB (2,048 B) |
| littlefs (`storage-8k` / `storage-16k`) | `0x0803_C000` | 8 or 16 KiB (16 KiB default) |

`storage-*` selects the littlefs size:

- `storage-16k` — default; supported by `bootloader-custom`. It starts at
  `0x0803_C000` and uses the full area after the config page.
- `storage-8k` — supported by `bootloader-custom`. The filesystem starts at the
  same address and leaves the top 8 KiB unused.
- `storage-32k` — bench image only. It cannot fit after the config page and is
  rejected by `build.rs`.

`bootloader-custom` is the production layout. It uses the 34 KiB bootloader
above and supports 8 or 16 KiB littlefs. The original 20 KiB SoloKey 1
bootloader is incompatible: the application is larger than its slot and uses a
different signed-update format.

The application base is 2 KiB/128-byte aligned. The signature covers exactly
`APP_LENGTH` bytes and ends 8 bytes before the config page. Flash programming
uses the STM32L4 8-byte double-word granule; littlefs uses 2 KiB blocks and
8-byte read/write sizes.

## Build variants

| Goal | Application features | Bootloader |
|---|---|---|
| Bench image at `0x0800_0000` | default (`storage-16k`) | none |
| Bench image with 8/32 KiB filesystem | `storage-8k` / `storage-32k` | none |
| Official-key update flow | `bootloader-custom` (default `storage-16k`) | official default |
| Official-key update flow, 8 KiB FS | `bootloader-custom`, `storage-8k` | official default |
| Your own signing key | `bootloader-custom` (default `storage-16k`) | `dev-key` |
| Unsigned development | `bootloader-custom` (default `storage-16k`) | `hacker` |

The application signature is detached and produced by
`stm32l432-tools sign`.

```sh
make                       # bench image at 0x0800_0000, 16 KiB littlefs
make build-8k              # bench image, 8 KiB littlefs
make build-32k             # bench image, 32 KiB littlefs
make build-bootloader-custom   # 34 KiB bootloader layout, 16 KiB littlefs
make build-bootloader-8k       # 34 KiB bootloader layout, 8 KiB littlefs

make bootloader-image         # official public key
make bootloader-image-dev DEV_PUBKEY=$HOME/.config/solokey/dev-signing-key.pub.bin
make bootloader-image-hacker  # no signature verification; never ship
make tools
```

Feature flags: `fido-authenticator`, `usb`, `storage-8k|16k|32k`,
`board-solokey1`, `bootloader-custom`, `nfc`, `ndef`, `no-reset-time-window`,
`test-attestation`, `wear-level`. Exactly one board and at most one storage
feature may be selected; omitting storage defaults to 16 KiB. `nfc` and `ndef`
are enabled by default; `test-attestation` and `wear-level` are opt-in and
experimental/test-only.

## Signing and updates

The official build embeds the SoloKeys application-signing public key from the
original bootloader. The private key is not in this repository. Any unofficial
image must be signed by a key you control.

`dev-key` is the supported way to use your own key:

```sh
make keygen
make bootloader-image-dev DEV_PUBKEY=$HOME/.config/solokey/dev-signing-key.pub.bin
make factory-image BOOTLOADER_BIN=solo-bootloader-dev.bin
make sign-app SIGNING_KEY=$HOME/.config/solokey/dev-signing-key.bin
make update-app
make bootloader-version
```

This changes the trust anchor: a device with the official bootloader rejects
your signatures and vice versa. Losing the private key leaves no update path
except ST ROM DFU. Use it for your own hardware, not retail units.

Images:

| Image | Contents | Use |
|---|---|---|
| `solo-bootloader.bin` | 34 KiB (34,816 B) bootloader | manufacturing/recovery |
| `solo-factory.bin` | bootloader + app + 0xFF padding, 256 KiB (262,144 B) | one-time migration via ST ROM DFU/SWD |
| `solo-app.bin` + `.sig` | app and 64-byte ECDSA signature | normal update through the bootloader |

The factory image is only for the initial transition. Later updates are
app-only over CTAPHID vendor command `0x40`; the bootloader binary is not
updated by this flow. An application can also request update mode through
trussed's `reboot::To::ApplicationUpdate`; the bootloader consumes the RTC
backup-register marker at the next boot.

### USB-only testing

No ST-Link is needed once the application and this bootloader are installed:

```sh
make enter-bootloader      # ask the running app to reboot into update mode
make bootloader-version    # query the bootloader over USB
make update-app            # sign and flash an application update
make bootloader-dfu        # jump from the bootloader to ST ROM DFU
```

`make enter-bootloader` uses CTAPHID vendor `0x40` request `0x42`. Holding the
button or touch sensor while plugging in is the fallback when the app is not
running. `make bootloader-dfu` requires the device to be in update mode and
allows `dfu-util` to restore a full backup. The initial installation of this
bootloader still needs an existing compatible bootloader, ST ROM DFU via
`BOOT0`, or SWD.

## Power modes

### USB suspend

Implemented: the USB stack detects suspend, the idle loop enters `WFI`, and a
1 Hz SysTick feeds the watchdog and refreshes the UI until USB resume. This is
core sleep only; clocks and the USB peripheral remain configured.

### STOP2

Not implemented. STOP2 requires RTC and USB wakeup, HSI48/CRS restoration, USB
state restoration, and watchdog validation. The current path deliberately avoids
an unvalidated sleep mode that could leave the key unresponsive.

### Passive NFC power

Not implemented. Passive mode means the key is powered by the reader field, with
no USB/VBUS: firmware must start at a low clock/voltage, skip USB setup, keep the
AMS NFC frontend and APDU/NDEF stack running, and recover on field loss. The
board exposes AMS field presence, but startup always uses the normal 48 MHz
USB-oriented path.

## Flash wear

The default 16 KiB filesystem has eight 2 KiB erase blocks; the 8 KiB option has
four. By default `BLOCK_CYCLES` is `-1`, which disables littlefs metadata-pair
relocation; the same pair of blocks absorbs all metadata updates. Data blocks
are copy-on-write, but long-lived data and metadata still concentrate wear on a
small region.

There is an opt-in `wear-level` feature that sets `block_cycles = 500`, causing
littlefs to relocate metadata pairs periodically. It is not enabled by default:
with the 8 KiB four-block filesystem there may be too little free space for
relocation once the filesystem is nearly full, and the exact behavior needs
hardware validation (full filesystem, repeated credential/UI updates, power loss
during relocation, and mount recovery). Treat it as experimental until that
testing is done.

More filesystem capacity reduces wear density. Reducing unnecessary persistent
writes also helps; do not add periodic counters or logs to flash-backed storage
without budgeting their erase rate.

## Recovery

| Path | Trigger | Hardware |
|---|---|---|
| Signed app update | USB HID through bootloader | none |
| App-requested update mode | `reboot::To::ApplicationUpdate` | none |
| Bootloader update mode | hold button/touch while plugging in | none |
| ST ROM DFU | bootloader command 6 | none |
| Full backup restore | ROM DFU + `make restore CONFIRM_RESTORE=1` | none if DFU entered in software |
| ROM DFU via `BOOT0` | last resort | yes |
| SWD | manufacturing/rework | yes |

Take and verify a full backup before replacing the bootloader:

```sh
make backup
make verify-backup
make restore CONFIRM_RESTORE=1
```

The bootloader never writes its own region. A broken application never requires
hardware; a broken bootloader requires ROM DFU (`BOOT0`) or SWD, which is why
normal updates cannot touch it. Do not enable RDP level 2 or a permanent debug
lock while recovery is still needed.

### Upgrading from the original firmware

The original 20 KiB bootloader cannot install this application, and this
application cannot run under it. Replacing the bootloader is a one-time
migration performed through ST ROM DFU; rollback is a full-flash restore.

## Dependencies and size

The bootloader uses `p256 0.14` and `sha2 0.11`. `sha2` is built with its compact
software backend through the workspace ARM rustflags
(`sha2_backend_soft="compact"`). The bootloader's public key is fixed, so its
verifier parses the uncompressed `(x, y)` coordinates directly instead of
linking SEC1 compressed-point decompression.

`rand_core` is pinned to minimum `0.6.4`, not 0.10, because `trussed 0.2` and
`stm32l4xx-hal 0.7.1` still use the 0.6 traits. `0.6.4` includes the fixes for
RUSTSEC-2021-0023 and RUSTSEC-2019-0035.

## Size

Application sizes below are for the default feature set: FIDO2, USB CTAPHID,
NFC and NDEF. `none` means the app is linked at `0x0800_0000`; that image is for
bench/ROM-DFU use and overwrites any installed bootloader.

| Features | Bootloader | Storage | Size (B) | Flash limit (B) | App-slot free (B) | Unused flash (B) |
|---|---|---|---:|---:|---:|---:|
| default | none | 16 KiB (default) | 203,352 | 245,760 | 42,408 | 0 |
| default | none | 8 KiB | 203,356 | 253,952 | 50,596 | 0 |
| default | none | 32 KiB | 203,364 | 229,376 | 26,012 | 0 |
| default | `bootloader-custom` (34 KiB) | 16 KiB (default) | 203,348 | 208,888 | 5,540 | 0 |
| default | `bootloader-custom` (34 KiB) | 8 KiB | 203,360 | 208,888 | 5,528 | 8,192 |
| no NFC/NDEF | none | 8 KiB | 196,632 | 253,952 | 57,320 | 0 |

With the default feature set, all three storage sizes fit when no bootloader is
used. Production requires the custom 34 KiB bootloader, which supports 8 or
16 KiB littlefs. Both production images have the same application slot and
therefore the same **application** headroom; the filesystem always starts at
`0x0803_C000`. The 8 KiB variant leaves an additional 8 KiB unused at the top of
flash, while the 16 KiB variant uses it. The `.bin` for the default production
build is 203,356 bytes, leaving 5,532 bytes of application headroom.

Bootloader sizes:

| Variant | Size (B) | Size (KiB) | Static RAM (B) | Flash limit (B) | Free (B) |
|---|---:|---:|---:|---:|---:|
| official key | 33,736 | 32.95 | 7,888 | 34,816 | 1,080 |
| development key | 33,736 | 32.95 | 7,888 | 34,816 | 1,080 |
| `hacker` | 16,472 | 16.09 | 7,888 | 34,816 | 18,344 |

The application enables only the trussed clients it uses (certificate, crypto,
filesystem, management and UI). The attestation and counter clients are not
enabled: this runner reads its attestation certificate from the filesystem and
never calls `AttestationClient`. Keep these choices in mind before adding a
dependency or enabling `all-clients`; `make size` should be checked after any
feature change.

## NFC

SoloKey 1 has an AMS AS3956 NFC frontend on SPI1:

- PA5/PA6/PA7: SCK/MISO/MOSI
- PB0: chip select
- PC15: interrupt

`board/src/solokey1/nfc.rs` implements the AMS register/buffer interface, and
`nfc-device` provides ISO14443-4 framing. The FIDO app is exposed through
`apdu-dispatch` and `FIDO_CONFIG.nfc_transport` is enabled. An NDEF Type 4
tag/CC layer is provided by `ndef-app` when the `ndef` feature is enabled
(default). Field presence is readable through AMS `RFID_STATUS`; automatic
passive clock/power switching is not implemented and must be validated with a
field-powered reader.

## Security notes and known gaps

- The TRNG has seed/clock health checks; persistent failure resets the device.
- The IWDG resets on a firmware hang; panics halt and the watchdog recovers.
- Internal flash is not encrypted (no PRINCE): littlefs contents are plaintext.
- No RDP/debug lock is configured; SWD read-out exposes stored data.
- Production attestation is not provisioned; `test-attestation` only plants the
  public Nitrokey test PKI.
- NFC is implemented through the AMS frontend and APDU transport; hardware
  validation is pending.
- USB suspend uses `WFI`, not STOP2; deeper low-power states still need
  hardware validation.
- The bootloader and recovery paths still need hardware validation, and release
  images still need SoloKeys signing.

## Troubleshooting

- `failed to find tool "arm-none-eabi-gcc"` — install the ARM GNU toolchain.
- `can't find crate for core` — install `thumbv7em-none-eabihf`.
- Link fails in `FLASH` — the image exceeds the selected layout; use a smaller
  storage split or remove features.
- `cargo build` at the workspace root builds the host CLI; build firmware with
  `-p runner-stm32l432 --target thumbv7em-none-eabihf`.

## References

- STM32L432KC datasheet and RM0394 (clocks, USB-FS, RNG, flash geometry).
- Crates: `stm32l4xx-hal`, `stm32-usbd`, `trussed`, `fido-authenticator`,
  `usbd-ctaphid`, `littlefs2`.
- Shared building blocks: [`components/solo-apps`](../../components/solo-apps).
- Sibling runners: [`runners/lpc55`](../lpc55), [`runners/nrf52840dk`](../nrf52840dk).
- Bootloader details: [`bootloader/README.md`](bootloader/README.md).
- Hardware validation matrix: [`VALIDATION.md`](VALIDATION.md).

## License

MIT OR Apache-2.0 (matching the workspace).



# STM32L432 / SoloKey 1 bootloader

Status: implemented in Rust; **not yet hardware-validated**.

## Layout

| Region | Address | Size |
|---|---|---:|
| Bootloader | `0x0800_0000` | 34 KiB (34,816 B) |
| Application | `0x0800_8800` | 208,888 B (204.0 KiB) |
| Boot config page | `0x0803_B800` | 2 KiB (2,048 B) |
| littlefs (`storage-8k` / `storage-16k`) | `0x0803_C000` | 8 or 16 KiB (16 KiB default) |

The bootloader never writes its own region. It erases/programs only the
application and the config page.

## Boot behaviour

- Every boot recomputes SHA-256 over the exact 208,888-byte application region
  and verifies the stored ECDSA P-256 signature.
- If the config is missing, the signature is invalid, or the app is truncated,
  the bootloader stays in USB update mode.
- Holding the button **or touching the capacitive sensor** at boot forces update
  mode.
- A valid application can request update mode through
  `reboot::To::ApplicationUpdate`; the app writes `BOOT_REQUEST_MAGIC` to RTC
  `BKP0R` and resets, and the bootloader clears it after reading it.
- A blue heartbeat means a valid application was forced into update mode; a
  solid red LED means no valid application is present.
- The independent watchdog is enabled for update mode; a hang resets the device
  back into the bootloader.
- `OP_REBOOT` jumps to the app only after re-verification.
- `OP_DFU` jumps to the ST ROM DFU bootloader for full-image restore.

## Config page

`{ magic: u32, version: u32, signature: [u8;64], crc32: u32 }`, little-endian.
The CRC covers the first 72 bytes. The config is written only after a successful
signature verification. A lower `version` than the stored one is rejected
(anti-rollback).

## Modules

| Path | Purpose |
|---|---|
| `src/main.rs` | clocks, GPIO/touch, USB/CTAPHID, boot decision |
| `src/protocol.rs` | vendor `0x40` state machine and update policy |
| `src/verify.rs` | SHA-256 digest and P-256 signature verification |
| `src/jump.rs` | application and ST ROM DFU jumps |
| `src/led.rs` | RGB status LED and update-mode heartbeat |
| `src/flash.rs` | STM32L4 flash programming and config page |
| `src/constants.rs` | protocol, USB and board constants |

## Update protocol

CTAPHID vendor command `0x40`, binary payloads. Protocol version: `1.0.0`.

| Op | Payload | Response |
|---|---|---|
| 1 status | — | version, app length, write offset |
| 2 begin | version u32, length u32 | `[1]`; erases the app |
| 3 write | offset u32, data | next offset |
| 4 finish | 64-byte signature | `[1]`; verifies and writes config |
| 5 reboot | — | jumps to the app |
| 6 DFU | — | jumps to ST ROM DFU |
| 7 version | — | bootloader version, app version, app length |

Writes must be sequential, 8-byte aligned and within the app region. The host
tool is `stm32l432-tools update`; it chunks at 4,096 B (4 KiB). `stm32l432-tools
version` queries operation 7.

## Build modes

| Mode | Feature / command | Verification |
|---|---|---|
| Official | `make bootloader-image` | official SoloKeys public key |
| Unofficial development | `make bootloader-image-dev DEV_PUBKEY=...` | your own public key |
| Hacker | `make bootloader-image-hacker` | **disabled**; unsigned images boot |

The official build embeds the SoloKeys **application-signing** public key but is
not itself a SoloKeys release or manufacturer-signed. Images must be signed for
this layout; original SoloKey 1 images use a different length and format.

`dev-key` embeds the 64-byte public key supplied through `DEV_PUBKEY`; sign
application images with the matching private key. This changes the trust anchor,
and losing the private key leaves only ST ROM DFU recovery. Use it for your own
hardware.

The `hacker` build disables signature verification and must never ship. The
bootloader does not set RDP or disable the debug port.

## Recovery

- Button/touch at boot → bootloader USB update mode.
- Bootloader command 6 → ST ROM DFU, no `BOOT0` needed.
- Full 256 KiB (262,144 B) backup restore via ST ROM DFU (`make restore CONFIRM_RESTORE=1`).
- A broken application never requires hardware; a broken bootloader does (ST ROM
  DFU/`BOOT0` or SWD), which is why no update path writes the bootloader.

## Constants and portability

All flash-layout constants live in the `runners/stm32l432/layout` crate, shared
by the application build script, bootloader, board and host tools:
`MCU_FLASH_BASE`, `PAGE_SIZE`, `BOOTLOADER_KIB`, `APP_BASE`, `APP_END_PAGE`,
`APP_LENGTH`, `CONFIG_PAGE`/`CONFIG_ADDR`/`CONFIG_MAGIC`. Protocol, USB identity
and touch constants remain in `src/constants.rs`.

Chip-specific pieces are isolated in `src/flash.rs` (STM32L4 flash) and
`src/main.rs` (clocks, GPIO, USB). The update policy and state machine are in
`src/protocol.rs`; signature verification and jumps are separate modules.
Porting to another MCU means replacing `flash.rs` and the USB/clock setup while
keeping the shared layout and protocol.

## Size

| Build | Image (B) | Image (KiB) | `.bss` (B) |
|---|---:|---:|---:|
| signed bootloader (official key) | 33,736 | 32.95 | 7,888 |
| signed bootloader (dev key) | 33,736 | 32.95 | 7,888 |
| hacker (no P-256 verification) | 16,472 | 16.09 | 7,888 |

The P-256 verification path dominates the bootloader size. SHA-256 uses sha2's
compact backend.

Because the public key is fixed and uncompressed, `verify.rs` parses its
`(x, y)` coordinates directly instead of linking
`VerifyingKey::from_sec1_bytes` and the compressed-point decompression path.

## Compatibility

This is an ECDSA/CTAPHID bootloader for SoloKey 1, not the Solo 2 SB2/NXP ROM
bootloader. `stm32l432-tools` implements the update protocol above; the `solo2`
CLI cannot update this device unchanged.

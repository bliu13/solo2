# Hardware validation

Status: **required before production**; results are not yet recorded.

The bootloader is designed to fail back to update mode, but that must be proven
on a real SoloKey 1. Record the firmware/bootloader commit, image hashes and
results for each run.

## Prerequisites

- Full 256 KiB backup taken with `make backup` and verified with
  `make verify-backup`.
- Ability to enter ST ROM DFU via `BOOT0` and, preferably, SWD access.
- A known-good signed application and a deliberately invalid image.
- A host with the Rust tools and `dfu-util`.

## Application-update matrix

For each interruption point, remove power or reset the device, then reconnect.

| Case | Expected result |
|---|---|
| Interrupt during `OP_BEGIN` erase | Bootloader enumerates; old app is not booted |
| Interrupt during `OP_WRITE` | Bootloader enumerates; update can restart |
| Interrupt during `OP_FINISH` verification | Bootloader enumerates |
| Interrupt during config page erase/write | Bootloader enumerates |
| Complete update, then reboot | Signed app boots |
| Invalid signature | Update mode, error response; no jump |
| Truncated image | Update mode; no jump |
| Corrupted config CRC | Update mode; no jump |
| Lower app version | Rejected by anti-rollback |
| Button held at boot | Update mode |
| Touch sensor held at boot | Update mode |
| `reboot::To::ApplicationUpdate` request | Update mode after reset |
| Bootloader idle hang | IWDG resets into update mode |

After every interrupted update, run `stm32l432-tools version` and then a normal
`stm32l432-tools update`.

## Power and NFC matrix

| Case | Expected result |
|---|---|
| USB suspend for several seconds | Device remains alive; watchdog is fed; resume reconnects |
| USB suspend current | Meets the USB suspend-current requirement |
| NFC field on/off | AMS state transitions correctly; no USB reset |
| NFC SELECT/ATS | Reader selects the PICC and gets an ISO14443-4 response |
| NFC CTAP APDU | FIDO APDU completes with the expected status |
| NFC NDEF CC/NDEF | Type 4 CC and NDEF file are readable/writable |
| NFC user presence | Touch/button gates the FIDO operation |

## Recovery matrix

| Case | Expected result |
|---|---|
| Valid app, no force | App boots without bootloader enumeration |
| Invalid app | Bootloader stays in update mode |
| `OP_DFU` | ST ROM DFU enumerates |
| ROM DFU via `BOOT0` | Full backup can be restored |
| Restore full backup | Original image boots |
| Power loss during ROM-DFU application install | ROM DFU can be re-entered |
| Power loss during bootloader install | ROM DFU/SWD can recover |

The last two cases require a sacrificial unit or a board with SWD access.

## Production signing

- Build the official bootloader with the default feature set.
- Sign the application with a key whose public half is embedded in the
  bootloader; never use `dev-key` for production.
- Verify `stm32l432-tools version` reports bootloader `1.0.0`.
- Confirm the signed image and signature lengths before flashing.
- Keep the full-flash backup and signing records outside the repository.

## RDP/debug lock

Do not enable RDP level 2. If RDP level 1 is required, first prove:

1. ROM DFU recovery still works.
2. SWD is no longer needed for recovery.
3. The signed-update path works with the protected device.
4. A full backup can be restored.

Until then, leave debug access enabled; this is the recovery path for a bad
bootloader installation.

## Sign-off

Production sign-off requires:

- all update interruption cases pass,
- all recovery cases pass,
- watchdog behavior passes,
- official-key bootloader and application images verified,
- RDP policy recorded,
- commit and image hashes archived.

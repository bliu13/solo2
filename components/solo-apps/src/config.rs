//! Shared FIDO authenticator config.
//!
//! `nfc_transport` MUST stay `true`: NFC-on-USB works, so the authenticator must
//! advertise NFC in `getInfo`'s `transports`, or platforms record credentials as
//! non-NFC and won't offer NFC for `getAssertion` (symptom: makeCredential works
//! over NFC but getAssertion doesn't). The const guard below keeps it that way.

/// Default CTAP 2.1 largeBlob array size (the spec minimum, 1024 bytes).
///
/// Only has an effect when the `fido-chunked` feature is enabled. Without it,
/// fido fixes the size to `trussed_core::config::MAX_MESSAGE_LENGTH` (1024 for
/// builds without `mldsa44`, 2048 with it) — the whole array must fit in one
/// trussed message.
pub const MAX_LARGE_BLOB_SIZE: usize = 1024;

/// FIDO authenticator config. `firmware_version` is the packed CTAP 2.1 §6.4 u32
/// `(major << 22) | (minor << 6) | patch`; `max_resident` is the resident-key cap
/// (lpc55 100, nrf52840dk 50); `max_large_blob_size` is the `getInfo`
/// `maxSerializedLargeBlobArray` advertised when `fido-chunked` is enabled.
#[cfg_attr(not(feature = "fido-chunked"), allow(unused_variables))]
pub const fn fido_config(
    firmware_version: u32,
    max_resident: u32,
    max_large_blob_size: usize,
) -> fido_authenticator::Config {
    // CTAP 2.1 §6.10: when largeBlobs is supported the array must be at least
    // 1024 bytes. This function is evaluated in a `const`, so the assert is a
    // compile-time check on every runner's chosen size.
    #[cfg(feature = "fido-chunked")]
    assert!(
        max_large_blob_size >= MAX_LARGE_BLOB_SIZE,
        "CTAP 2.1 §6.10: largeBlob array must be at least 1024 bytes"
    );

    fido_authenticator::Config {
        max_msg_size: ctaphid_dispatch::DEFAULT_MESSAGE_SIZE,
        skip_up_timeout: None,
        max_resident_credential_count: Some(max_resident),
        // CTAP 2.1 §6.10. With `chunked` the size is configurable (>= 1024,
        // asserted above); without it fido fixes the value to the trussed
        // message limit and the `max_size` field does not exist.
        large_blobs: Some(fido_authenticator::LargeBlobsConfig {
            location: trussed_core::types::Location::External,
            #[cfg(feature = "fido-chunked")]
            max_size: max_large_blob_size,
        }),
        nfc_transport: true,
        ccid_transport: false,
        // Struct literal, not `.into()` (not const-callable here).
        firmware_version: Some(fido_authenticator::FirmwareVersion {
            default: firmware_version as usize,
            credential_id_v1: None,
            credential_id_v2: None,
        }),
        // V2 credential-id format: AES-256-GCM. Applied on a clean state / after
        // factory reset; existing V1 credentials persist.
        credential_id_version: Some(fido_authenticator::credential::CredentialIdVersion::V2),
        long_touch_for_reset: true,
        fido2_up_timeout: None,
    }
}

// Regression guard — the build fails if NFC advertisement is ever dropped.
const _: () = assert!(
    fido_config(0, 1, MAX_LARGE_BLOB_SIZE).nfc_transport,
    "FIDO must advertise NFC in getInfo, else getAssertion won't use NFC on phones",
);

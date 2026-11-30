use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;

use stm32l432_layout::{BOOTLOADER_KIB, MCU_FLASH_BASE, P256_PUBLIC_KEY_LEN, SRAM_BASE, SRAM_KIB};

/// Original SoloKeys bootloader public key (uncompressed P-256 point without
/// the 0x04 prefix).
const OFFICIAL_PUBKEY: [u8; P256_PUBLIC_KEY_LEN] = [
    0xd2, 0xa4, 0x2f, 0x8f, 0xb2, 0x31, 0x1c, 0xc1, 0xf7, 0x0c, 0x7e, 0x64, 0x32, 0xfb, 0xbb, 0xb4,
    0xa3, 0xdd, 0x32, 0x20, 0x0f, 0x1b, 0x88, 0x9c, 0xda, 0x62, 0xc2, 0x83, 0x25, 0x93, 0xdd, 0xb8,
    0x75, 0x9d, 0xf9, 0x86, 0xee, 0x03, 0x6c, 0xce, 0x34, 0x47, 0x71, 0x36, 0xb3, 0xb2, 0xad, 0x6d,
    0x12, 0xb7, 0xbe, 0x49, 0x3e, 0x20, 0xa4, 0x61, 0xac, 0xc7, 0x71, 0xc7, 0x1f, 0xa8, 0x14, 0xf2,
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../layout/src/lib.rs");
    println!("cargo:rerun-if-env-changed=SOLO_BOOTLOADER_DEV_PUBKEY_FILE");

    let dev_key = env::var_os("CARGO_FEATURE_DEV_KEY").is_some();
    let pubkey = if dev_key {
        let path = env::var_os("SOLO_BOOTLOADER_DEV_PUBKEY_FILE")
            .expect("dev-key build requires SOLO_BOOTLOADER_DEV_PUBKEY_FILE");
        let bytes = fs::read(path).expect("failed to read dev public key");
        assert_eq!(
            bytes.len(),
            P256_PUBLIC_KEY_LEN,
            "dev public key must be {P256_PUBLIC_KEY_LEN} raw bytes"
        );
        let mut key = [0u8; P256_PUBLIC_KEY_LEN];
        key.copy_from_slice(&bytes);
        key
    } else {
        OFFICIAL_PUBKEY
    };

    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let memory = format!(
        "MEMORY\n{{\n    FLASH : ORIGIN = 0x{MCU_FLASH_BASE:08X}, LENGTH = {BOOTLOADER_KIB}K\n    RAM   : ORIGIN = 0x{SRAM_BASE:08X}, LENGTH = {SRAM_KIB}K\n}}\n"
    );
    File::create(out.join("memory.x"))
        .unwrap()
        .write_all(memory.as_bytes())
        .unwrap();
    println!("cargo:rustc-link-search={}", out.display());

    let mut pubkey_rs = format!("pub const BOOT_PUBKEY: [u8; {P256_PUBLIC_KEY_LEN}] = [");
    for byte in pubkey {
        pubkey_rs.push_str(&format!("0x{byte:02x}, "));
    }
    pubkey_rs.push_str("];\n");
    File::create(out.join("pubkey.rs"))
        .unwrap()
        .write_all(pubkey_rs.as_bytes())
        .unwrap();
}

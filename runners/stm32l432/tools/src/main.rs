//! Host-side tooling for the STM32L432 / SoloKey 1 runner.
//!
//! `keygen`, `sign`, `bundle`, `update`, `version`, `bootloader`, and `dfu` are
//! implemented in Rust; no Python or OpenSSL CLI is required.

mod constants;
mod ctaphid;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use p256::ecdsa::signature::DigestSigner;
use p256::ecdsa::{Signature, SigningKey};
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::SecretKey;
use rand_core::OsRng;
use sha2::{Digest, Sha256};

fn refuse_repo_path(path: &Path) -> Result<PathBuf, String> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir().map_err(|e| e.to_string())?.join(path)
    };
    let text = absolute.to_string_lossy();
    if text.contains("/solo1/") || text.contains("/solo2/") {
        return Err(format!(
            "refusing to write signing material inside the repository: {}",
            absolute.display()
        ));
    }
    Ok(absolute)
}

fn parse_args() -> Result<(String, Vec<String>), String> {
    let mut args = env::args().skip(1);
    let command = args
        .next()
        .ok_or("missing command: keygen | sign | bundle")?;
    Ok((command, args.collect()))
}

fn value(args: &[String], name: &str) -> Result<String, String> {
    args.windows(2)
        .find(|pair| pair[0] == name)
        .map(|pair| pair[1].clone())
        .ok_or_else(|| format!("missing {name}"))
}

fn keygen(args: &[String]) -> Result<(), String> {
    let key_path = refuse_repo_path(Path::new(&value(args, "--key")?))?;
    let pub_path = refuse_repo_path(Path::new(&value(args, "--pub")?))?;

    if key_path.exists() || pub_path.exists() {
        return Err("refusing to overwrite existing key material".into());
    }

    let secret = SecretKey::random(&mut OsRng);
    let mut key = secret.to_bytes().to_vec();
    let public = secret.public_key().to_encoded_point(false);
    let public = public
        .as_bytes()
        .strip_prefix(&[constants::SEC1_UNCOMPRESSED_TAG])
        .ok_or_else(|| "unexpected public key encoding".to_string())?;

    fs::write(&key_path, &key).map_err(|e| e.to_string())?;
    fs::write(&pub_path, public).map_err(|e| e.to_string())?;
    key.fill(0);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&key_path)
            .map_err(|e| e.to_string())?
            .permissions();
        perms.set_mode(0o600);
        fs::set_permissions(&key_path, perms).map_err(|e| e.to_string())?;
    }

    println!("dev signing key: {}", key_path.display());
    println!("dev public key:  {}", pub_path.display());
    println!("Development only. Never ship or commit this key.");
    Ok(())
}

fn sign(args: &[String]) -> Result<(), String> {
    let key_path = PathBuf::from(value(args, "--key")?);
    let image_path = PathBuf::from(value(args, "--image")?);
    let output = PathBuf::from(value(args, "--output")?);
    let length: usize = value(args, "--length")?
        .parse()
        .map_err(|_| "invalid --length".to_string())?;

    let key = fs::read(&key_path).map_err(|e| e.to_string())?;
    let image = fs::read(&image_path).map_err(|e| e.to_string())?;
    if key.len() != 32 {
        return Err("key must be a raw 32-byte P-256 scalar".into());
    }
    if image.len() > length {
        return Err(format!(
            "image is {} B, signature region is {} B",
            image.len(),
            length
        ));
    }

    let secret = SecretKey::from_slice(&key).map_err(|e| e.to_string())?;
    let signing_key = SigningKey::from(secret);

    let mut padded = image;
    padded.resize(length, 0xff);
    let signature: Signature = signing_key.sign_digest(Sha256::new_with_prefix(&padded));

    fs::write(&output, signature.to_bytes()).map_err(|e| e.to_string())?;
    println!("{}: 64-byte signature over {} B", output.display(), length);
    Ok(())
}

fn bundle(args: &[String]) -> Result<(), String> {
    let bootloader = fs::read(value(args, "--bootloader")?).map_err(|e| e.to_string())?;
    let app = fs::read(value(args, "--app")?).map_err(|e| e.to_string())?;
    let output = PathBuf::from(value(args, "--output")?);
    let bootloader_kib: usize = value(args, "--bootloader-kib")
        .unwrap_or_else(|_| constants::BOOTLOADER_KIB.to_string())
        .parse()
        .map_err(|_| "invalid --bootloader-kib".to_string())?;
    let app_end_page: usize = value(args, "--app-end-page")
        .unwrap_or_else(|_| constants::APP_END_PAGE.to_string())
        .parse()
        .map_err(|_| "invalid --app-end-page".to_string())?;
    let total_kib: usize = value(args, "--total-kib")
        .unwrap_or_else(|_| constants::TOTAL_FLASH_KIB.to_string())
        .parse()
        .map_err(|_| "invalid --total-kib".to_string())?;
    let page_size: usize = value(args, "--page-size")
        .unwrap_or_else(|_| constants::PAGE_SIZE.to_string())
        .parse()
        .map_err(|_| "invalid --page-size".to_string())?;

    let boot_limit = bootloader_kib * 1024;
    let app_offset = boot_limit;
    let app_end = app_end_page * page_size - 8;
    let app_capacity = app_end - app_offset;

    if bootloader.len() > boot_limit {
        return Err(format!(
            "bootloader is {} B, limit {} B",
            bootloader.len(),
            boot_limit
        ));
    }
    if app.len() > app_capacity {
        return Err(format!("app is {} B, limit {} B", app.len(), app_capacity));
    }

    let mut image = vec![0xffu8; total_kib * 1024];
    image[..bootloader.len()].copy_from_slice(&bootloader);
    image[app_offset..app_offset + app.len()].copy_from_slice(&app);
    fs::write(&output, &image).map_err(|e| e.to_string())?;

    println!(
        "{}: bootloader {}/{} B, app {}/{} B, total {} B",
        output.display(),
        bootloader.len(),
        boot_limit,
        app.len(),
        app_capacity,
        image.len()
    );
    Ok(())
}

fn layout(args: &[String]) -> Result<(), String> {
    let field = args.first().map(String::as_str).unwrap_or("app-length");
    let value: usize = match field {
        "app-length" => constants::APP_LENGTH,
        "app-end-page" => constants::APP_END_PAGE as usize,
        "bootloader-kib" => constants::BOOTLOADER_KIB as usize,
        "page-size" => constants::PAGE_SIZE,
        "total-kib" => constants::TOTAL_FLASH_KIB as usize,
        _ => return Err(format!("unknown layout field: {field}")),
    };
    println!("{value}");
    Ok(())
}

fn version(args: &[String]) -> Result<(), String> {
    let vid = u16::from_str_radix(
        &value(args, "--vid").unwrap_or_else(|_| format!("{:04x}", constants::BOOTLOADER_VID)),
        16,
    )
    .map_err(|_| "invalid --vid".to_string())?;
    let pid = u16::from_str_radix(
        &value(args, "--pid").unwrap_or_else(|_| format!("{:04x}", constants::BOOTLOADER_PID)),
        16,
    )
    .map_err(|_| "invalid --pid".to_string())?;

    let mut client = ctaphid::Client::open(vid, pid)?;
    let response = client.vendor(&[7])?;
    if response.len() < 12 {
        return Err("short version response".into());
    }
    let app_version = u32::from_le_bytes(response[4..8].try_into().unwrap());
    let app_length = u32::from_le_bytes(response[8..12].try_into().unwrap());
    println!(
        "bootloader {}.{}.{}; app version 0x{app_version:08x}; app region {app_length} B",
        response[0], response[1], response[2]
    );
    Ok(())
}

fn bootloader(args: &[String]) -> Result<(), String> {
    enter_bootloader(args, constants::APPLICATION_VID, constants::APPLICATION_PID)
}

fn enter_bootloader(args: &[String], default_vid: u16, default_pid: u16) -> Result<(), String> {
    let vid = u16::from_str_radix(
        &value(args, "--vid").unwrap_or_else(|_| format!("{default_vid:04x}")),
        16,
    )
    .map_err(|_| "invalid --vid".to_string())?;
    let pid = u16::from_str_radix(
        &value(args, "--pid").unwrap_or_else(|_| format!("{default_pid:04x}")),
        16,
    )
    .map_err(|_| "invalid --pid".to_string())?;

    let mut client = ctaphid::Client::open(vid, pid)?;
    client.send_vendor(&[constants::BOOT_REQUEST_COMMAND])?;
    println!("update-mode request sent");
    Ok(())
}

fn dfu_mode(args: &[String]) -> Result<(), String> {
    let vid = u16::from_str_radix(
        &value(args, "--vid").unwrap_or_else(|_| format!("{:04x}", constants::BOOTLOADER_VID)),
        16,
    )
    .map_err(|_| "invalid --vid".to_string())?;
    let pid = u16::from_str_radix(
        &value(args, "--pid").unwrap_or_else(|_| format!("{:04x}", constants::BOOTLOADER_PID)),
        16,
    )
    .map_err(|_| "invalid --pid".to_string())?;
    let mut client = ctaphid::Client::open(vid, pid)?;
    client.send_vendor(&[6])?;
    println!("ST ROM DFU request sent");
    Ok(())
}

fn update(args: &[String]) -> Result<(), String> {
    let image_path = PathBuf::from(value(args, "--image")?);
    let signature_path = PathBuf::from(value(args, "--signature")?);
    let version: u32 = value(args, "--version")
        .unwrap_or_else(|_| "1".into())
        .parse()
        .map_err(|_| "invalid --version".to_string())?;
    let length: usize = value(args, "--length")
        .unwrap_or_else(|_| constants::APP_LENGTH.to_string())
        .parse()
        .map_err(|_| "invalid --length".to_string())?;
    let no_reboot = args.iter().any(|arg| arg == "--no-reboot");

    let mut image = fs::read(&image_path).map_err(|e| e.to_string())?;
    let signature = fs::read(&signature_path).map_err(|e| e.to_string())?;
    if image.len() > length {
        return Err(format!(
            "image is {} B, region is {} B",
            image.len(),
            length
        ));
    }
    if signature.len() != 64 {
        return Err("signature must be 64 raw bytes".into());
    }
    image.resize(length, 0xff);

    let vid = u16::from_str_radix(
        &value(args, "--vid").unwrap_or_else(|_| format!("{:04x}", constants::BOOTLOADER_VID)),
        16,
    )
    .map_err(|_| "invalid --vid".to_string())?;
    let pid = u16::from_str_radix(
        &value(args, "--pid").unwrap_or_else(|_| format!("{:04x}", constants::BOOTLOADER_PID)),
        16,
    )
    .map_err(|_| "invalid --pid".to_string())?;

    let mut client = ctaphid::Client::open(vid, pid)?;

    let mut begin = [0u8; 9];
    begin[0] = 2;
    begin[1..5].copy_from_slice(&version.to_le_bytes());
    begin[5..9].copy_from_slice(&(length as u32).to_le_bytes());
    client.vendor(&begin)?;

    let mut offset = 0;
    while offset < image.len() {
        let end = (offset + constants::CHUNK_SIZE).min(image.len());
        let mut payload = Vec::with_capacity(1 + 4 + (end - offset));
        payload.push(3);
        payload.extend_from_slice(&(offset as u32).to_le_bytes());
        payload.extend_from_slice(&image[offset..end]);
        client.vendor(&payload)?;
        offset = end;
        print!("\r{:>7} / {} B", offset, length);
        use std::io::Write as _;
        let _ = std::io::stdout().flush();
    }
    println!();

    let mut finish = Vec::with_capacity(1 + 64);
    finish.push(4);
    finish.extend_from_slice(&signature);
    client.vendor(&finish)?;

    if !no_reboot {
        client.vendor(&[5])?;
    }

    println!("update complete");
    Ok(())
}

fn main() -> ExitCode {
    let (command, args) = match parse_args() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };

    let result = match command.as_str() {
        "keygen" => keygen(&args),
        "sign" => sign(&args),
        "bundle" => bundle(&args),
        "update" => update(&args),
        "version" => version(&args),
        "layout" => layout(&args),
        "bootloader" => bootloader(&args),
        "dfu" => dfu_mode(&args),
        other => Err(format!("unknown command: {other}")),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

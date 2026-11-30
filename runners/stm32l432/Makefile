.PHONY: build build-8k build-32k build-bootloader-custom build-bootloader-8k size app-image bootloader-image bootloader-image-dev bootloader-image-hacker tools sign-app update-app bootloader-version enter-bootloader bootloader-dfu factory-image backup verify-backup restore flash flash-factory flash-dfu clean

# ── Paths ─────────────────────────────────────────────────────────────────────
TARGET  := thumbv7em-none-eabihf
PACKAGE := runner-stm32l432
ELF     := ../../target/$(TARGET)/release/$(PACKAGE)
BIN     := $(ELF).bin
FEATURES := fido-authenticator,usb,board-solokey1,nfc,ndef

# ST ROM DFU (built-in bootloader). VID:PID 0483:df11, flash @ 0x08000000.
# Requires BOOT0 high to enter the ROM bootloader; accepts unsigned images, so it
# works on both Hacker and retail units (no bootloader modification needed).
DFU_VIDPID := 0483:df11
DFU_ADDR   := 0x08000000

# Full-flash backup used before any development flash that overwrites the
# bootloader (256 KiB at 0x0800_0000).
BACKUP ?= solo-flash-backup.bin
BACKUP_SHA ?= $(BACKUP).sha256
FLASH_ALLOW_UNSAFE ?= 0
CONFIRM_RESTORE ?= 0
CONFIRM_MIGRATION ?= 0

# Application geometry for the 34 KiB project bootloader.
STORAGE ?= storage-16k
# Derived from layout.rs through the host tool; resolved after the `tools`
# prerequisite has built the binary.
APP_LENGTH = $(shell $(TOOLS) layout app-length)
APP_IMAGE ?= solo-app.bin
APP_SIGNATURE ?= solo-app.sig
FACTORY_IMAGE ?= solo-factory.bin
BOOTLOADER_BIN ?= solo-bootloader.bin
BOOTLOADER_DEV_BIN ?= solo-bootloader-dev.bin
BOOTLOADER_HACKER_BIN ?= solo-bootloader-hacker.bin
DEV_PUBKEY ?=
BOOTLOADER_ELF := ../../target/$(TARGET)/release/bootloader-stm32l432
SIGNING_KEY ?=
TOOLS := ../../target/host/release/stm32l432-tools
KEY ?= $(HOME)/.config/solokey/dev-signing-key.bin
PUBKEY ?= $(HOME)/.config/solokey/dev-signing-key.pub.bin

# ── Build ─────────────────────────────────────────────────────────────────────
# Default = functional FIDO2 over USB/CTAPHID with a 16 KiB littlefs partition.
# (Default Cargo features: fido-authenticator, usb, storage-16k.)
build:
	cargo build -p $(PACKAGE) --target $(TARGET) --release

# Bench-only filesystem variants. The default is storage-16k; storage-32k
# overlaps the boot config page.
build-8k:
	cargo build -p $(PACKAGE) --target $(TARGET) --release \
		--no-default-features --features $(FEATURES),storage-8k

build-32k:
	cargo build -p $(PACKAGE) --target $(TARGET) --release \
		--no-default-features --features $(FEATURES),storage-32k

# Bootloader-aware application image: 34 KiB bootloader, app at 0x0800_8800.
# storage-8k and storage-16k are valid; storage-32k overlaps the config page.
build-bootloader-custom:
	cargo build -p $(PACKAGE) --target $(TARGET) --release \
		--no-default-features --features $(FEATURES),$(STORAGE),bootloader-custom

# Explicit 8 KiB production layout variant. The default custom build is 16 KiB.
build-bootloader-8k:
	cargo build -p $(PACKAGE) --target $(TARGET) --release \
		--no-default-features --features $(FEATURES),storage-8k,bootloader-custom

# ── Size audit ────────────────────────────────────────────────────────────────
size: build
	arm-none-eabi-size $(ELF)
	arm-none-eabi-size -A $(ELF)

# ── Images ────────────────────────────────────────────────────────────────────
# App-only image + detached signature for updates through the bootloader.
app-image: build-bootloader-custom
	arm-none-eabi-objcopy -O binary $(ELF) $(APP_IMAGE)

bootloader-image:
	cargo build -p bootloader-stm32l432 --target $(TARGET) --release
	arm-none-eabi-objcopy -O binary $(BOOTLOADER_ELF) $(BOOTLOADER_BIN)

# Unofficial development bootloader: embed a locally generated public key.
bootloader-image-dev:
	@test -n "$(DEV_PUBKEY)" || { echo "set DEV_PUBKEY to the 64-byte public key file"; exit 1; }
	SOLO_BOOTLOADER_DEV_PUBKEY_FILE=$(DEV_PUBKEY) cargo build \
		-p bootloader-stm32l432 --target $(TARGET) --release --features dev-key
	arm-none-eabi-objcopy -O binary $(BOOTLOADER_ELF) $(BOOTLOADER_DEV_BIN)

# Hacker/non-verifying bootloader; unsafe, never ship.
bootloader-image-hacker:
	cargo build -p bootloader-stm32l432 --target $(TARGET) --release --features hacker
	arm-none-eabi-objcopy -O binary $(BOOTLOADER_ELF) $(BOOTLOADER_HACKER_BIN)

# Host tools are built for the host architecture, not the embedded target.
tools:
	cd ../.. && cargo build --release -p stm32l432-tools --target-dir target/host

sign-app: app-image tools
	@test -n "$(SIGNING_KEY)" || { echo "set SIGNING_KEY to the private key path"; exit 1; }
	$(TOOLS) sign --key "$(SIGNING_KEY)" --image $(APP_IMAGE) \
		--length $(APP_LENGTH) --output $(APP_SIGNATURE)

# One-time migration image: bootloader + app, 256 KiB, written via ST ROM DFU.
# Run `make bootloader-image` first (or set BOOTLOADER_BIN to an existing image).
factory-image: app-image tools
	@test -f "$(BOOTLOADER_BIN)" || { echo "missing $(BOOTLOADER_BIN); run 'make bootloader-image'"; exit 1; }
	$(TOOLS) bundle --bootloader "$(BOOTLOADER_BIN)" --app $(APP_IMAGE) \
		--output $(FACTORY_IMAGE)

# Development-only signing key, written outside the repository.
keygen: tools
	$(TOOLS) keygen --key $(KEY) --pub $(PUBKEY)

# Send the signed app image to a device already running the bootloader.
update-app: sign-app
	$(TOOLS) update --image $(APP_IMAGE) --signature $(APP_SIGNATURE) \
		--length $(APP_LENGTH)

# Query the bootloader version and active application metadata.
bootloader-version: tools
	$(TOOLS) version

# Ask the running application to reboot into update mode.
enter-bootloader: tools
	$(TOOLS) bootloader

# Ask the bootloader to jump to the ST ROM DFU bootloader.
bootloader-dfu: tools
	$(TOOLS) dfu

# ── Recovery ──────────────────────────────────────────────────────────────────
# Dump/restore the complete 256 KiB flash (including the vendor bootloader).
# The device must be in the ST ROM DFU bootloader (BOOT0 high).
backup:
	dfu-util -a 0 -d $(DFU_VIDPID) -s 0x08000000:262144 -U $(BACKUP)
	@size=$$(wc -c < $(BACKUP)); \
	if [ "$$size" -ne 262144 ]; then \
		echo "backup is $$size bytes, expected 262144"; rm -f $(BACKUP); exit 1; \
	fi
	sha256sum $(BACKUP) > $(BACKUP_SHA)
	@echo "backup verified: $(BACKUP) ($(BACKUP_SHA))"

verify-backup:
	@test -f $(BACKUP) || { echo "missing $(BACKUP)"; exit 1; }
	@test -f $(BACKUP_SHA) || { echo "missing $(BACKUP_SHA)"; exit 1; }
	sha256sum -c $(BACKUP_SHA)

restore:
	@test "$(CONFIRM_RESTORE)" = "1" || \
		{ echo "restore replaces the whole flash; run 'make restore CONFIRM_RESTORE=1'"; exit 1; }
	$(MAKE) verify-backup
	dfu-util -a 0 -d $(DFU_VIDPID) -s $(DFU_ADDR):leave -D $(BACKUP)

flash-factory: factory-image
	@test "$(CONFIRM_MIGRATION)" = "1" || \
		{ echo "one-time migration; run 'make flash-factory CONFIRM_MIGRATION=1'"; exit 1; }
	$(MAKE) verify-backup
	dfu-util -a 0 -d $(DFU_VIDPID) -s $(DFU_ADDR):leave -D $(FACTORY_IMAGE)

# ── Flash via ST ROM DFU ──────────────────────────────────────────────────────
# WARNING: links at 0x0800_0000 and overwrites the SoloKey bootloader. This is
# a development/bench workflow; take `make backup` first. Production must use
# the bootloader update path (see README "Bootloader compatibility").
flash: build
	@if [ "$(FLASH_ALLOW_UNSAFE)" != "1" ]; then \
		echo "refusing: this overwrites the bootloader."; \
		echo "run 'make backup' first, then 'make flash FLASH_ALLOW_UNSAFE=1'"; \
		exit 1; \
	fi
	arm-none-eabi-objcopy -O binary $(ELF) $(BIN)
	dfu-util -a 0 -d $(DFU_VIDPID) -s $(DFU_ADDR):leave -f $(BIN)

flash-dfu: flash

clean:
	cargo clean -p $(PACKAGE)
	cargo clean -p board-stm32l432

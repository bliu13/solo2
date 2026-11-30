#![no_std]

//! Firmware for SoloKey 1 hardware (STM32L432, Cortex-M4F; 256 KB flash,
//! 64 KB SRAM), built on the trussed / fido-authenticator stack.
//!
//! The controller, storage, USB and trussed integration live in this crate.
//! The pin map and presence/LED drivers live in the `board` workspace crate.
//! The trussed dispatch, canonical FIDO config and client plumbing come from
//! `solo-apps`.

pub mod config;
pub mod flash;
pub mod initializer;
pub mod rng;
pub mod types;

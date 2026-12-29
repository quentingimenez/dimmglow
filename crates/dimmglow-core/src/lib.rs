//! The parts of DimmGlow that do not depend on an operating system.

#![forbid(unsafe_code)]

pub mod bus;
pub mod ene;
pub mod smbios;

#[cfg(test)]
mod fake;

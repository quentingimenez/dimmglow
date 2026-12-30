//! The parts of DimmGlow that do not depend on an operating system.

#![forbid(unsafe_code)]

pub mod bus;
pub mod effect;
pub mod ene;
pub mod kit;
pub mod live;
pub mod paint;
pub mod session;
pub mod smbios;

#[cfg(any(test, feature = "fake"))]
pub mod fake;

//! The memory SMBus, narrowed down to what DimmGlow is allowed to do on it.
//!
//! The same bus carries the SPD and power management chips of the memory modules: a write to one
//! of them can leave a module unusable. A backend only ever receives an [`Address`], which cannot
//! hold the address of such a chip.

use std::fmt;

/// The 7-bit address of a lighting controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "u8", into = "u8")
)]
pub struct Address(u8);

impl From<Address> for u8 {
    fn from(address: Address) -> Self {
        address.0
    }
}

impl TryFrom<u8> for Address {
    type Error = &'static str;

    fn try_from(address: u8) -> Result<Self, Self::Error> {
        Self::new(address).ok_or("not the address of a lighting controller")
    }
}

impl Address {
    /// Where modules answer, all at once, until they receive an address of their own.
    pub const UNASSIGNED: Self = Self(0x77);

    /// Accepts 0x70 to 0x77 and nothing else.
    pub fn new(address: u8) -> Option<Self> {
        (0x70..=0x77).contains(&address).then_some(Self(address))
    }

    /// The addresses that a module can own, in order.
    pub fn assignable() -> impl Iterator<Item = Self> {
        (0x70..Self::UNASSIGNED.0).map(Self)
    }

    pub fn get(self) -> u8 {
        self.0
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "0x{:02X}", self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusError {
    /// No chip answered at this address.
    NoDevice,
    /// Another program kept the bus for too long.
    Busy,
    /// The transfer failed, with the error code of the system.
    Transfer(u32),
}

impl fmt::Display for BusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDevice => write!(f, "no device answered"),
            Self::Busy => write!(f, "another program is using the SMBus"),
            Self::Transfer(code) => write!(f, "SMBus transfer failed (0x{code:08X})"),
        }
    }
}

impl std::error::Error for BusError {}

/// SMBus transfers, made while the caller holds the bus.
pub trait SmBus {
    fn read_byte(&mut self, address: Address) -> Result<u8, BusError>;
    fn read_byte_data(&mut self, address: Address, command: u8) -> Result<u8, BusError>;
    fn write_byte_data(&mut self, address: Address, command: u8, value: u8)
    -> Result<(), BusError>;
    fn write_word_data(
        &mut self,
        address: Address,
        command: u8,
        value: u16,
    ) -> Result<(), BusError>;
    /// Writes a block of 1 to 32 bytes.
    fn write_block_data(
        &mut self,
        address: Address,
        command: u8,
        data: &[u8],
    ) -> Result<(), BusError>;
}

impl<T: SmBus> SmBus for &mut T {
    fn read_byte(&mut self, address: Address) -> Result<u8, BusError> {
        (**self).read_byte(address)
    }

    fn read_byte_data(&mut self, address: Address, command: u8) -> Result<u8, BusError> {
        (**self).read_byte_data(address, command)
    }

    fn write_byte_data(
        &mut self,
        address: Address,
        command: u8,
        value: u8,
    ) -> Result<(), BusError> {
        (**self).write_byte_data(address, command, value)
    }

    fn write_word_data(
        &mut self,
        address: Address,
        command: u8,
        value: u16,
    ) -> Result<(), BusError> {
        (**self).write_word_data(address, command, value)
    }

    fn write_block_data(
        &mut self,
        address: Address,
        command: u8,
        data: &[u8],
    ) -> Result<(), BusError> {
        (**self).write_block_data(address, command, data)
    }
}

/// A bus shared with other programs, which has to be locked for each group of transfers.
pub trait Bus {
    type Locked<'a>: SmBus
    where
        Self: 'a;

    /// Waits for the bus, for a limited time.
    fn lock(&mut self) -> Result<Self::Locked<'_>, BusError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lighting_addresses_are_accepted() {
        let accepted: Vec<u8> = (0..=u8::MAX)
            .filter(|&a| Address::new(a).is_some())
            .collect();
        assert_eq!(accepted, [0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77]);
        assert_eq!(Address::new(0x72).map(Address::get), Some(0x72));
    }

    #[test]
    fn the_shared_address_is_never_assigned() {
        let addresses: Vec<u8> = Address::assignable().map(Address::get).collect();
        assert_eq!(addresses, [0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76]);
    }

    #[test]
    fn messages_name_the_address_and_the_code() {
        assert_eq!(Address::UNASSIGNED.to_string(), "0x77");
        assert_eq!(BusError::NoDevice.to_string(), "no device answered");
        assert_eq!(
            BusError::Busy.to_string(),
            "another program is using the SMBus"
        );
        assert_eq!(
            BusError::Transfer(0x8007_0079).to_string(),
            "SMBus transfer failed (0x80070079)"
        );
    }
}

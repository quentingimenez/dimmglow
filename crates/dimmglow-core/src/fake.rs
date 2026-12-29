//! A simulated bus with ENE controllers, for the tests.

use std::collections::BTreeMap;

use crate::bus::{Address, Bus, BusError, SmBus};

pub struct FakeChip {
    pub registers: BTreeMap<u16, u8>,
    /// What the chip answers to the commands 0xA0 to 0xAF.
    pub signature: [u8; 16],
    pointer: u16,
}

impl FakeChip {
    pub fn new(name: &str, leds: u8) -> Self {
        let mut registers = BTreeMap::new();
        for (register, byte) in (0x1000..0x1010).zip(name.bytes()) {
            registers.insert(register, byte);
        }
        registers.insert(0x1C02, leds);
        Self {
            registers,
            signature: std::array::from_fn(|i| i as u8),
            pointer: 0,
        }
    }

    pub fn with(mut self, register: u16, value: u8) -> Self {
        self.registers.insert(register, value);
        self
    }
}

#[derive(Default)]
pub struct FakeBus {
    pub chips: BTreeMap<Address, FakeChip>,
    /// Every write: address, command, value.
    pub writes: Vec<(Address, u8, u16)>,
    /// When set, every transfer fails with this error.
    pub failure: Option<BusError>,
    pub transfers: usize,
    pub locks: usize,
}

impl FakeBus {
    pub fn with(mut self, address: u8, chip: FakeChip) -> Self {
        self.chips.insert(Address::new(address).unwrap(), chip);
        self
    }

    fn chip(&mut self, address: Address) -> Result<&mut FakeChip, BusError> {
        self.transfers += 1;
        if let Some(error) = self.failure {
            return Err(error);
        }
        self.chips.get_mut(&address).ok_or(BusError::NoDevice)
    }
}

impl SmBus for FakeBus {
    fn read_byte(&mut self, address: Address) -> Result<u8, BusError> {
        self.chip(address).map(|_| 0)
    }

    fn read_byte_data(&mut self, address: Address, command: u8) -> Result<u8, BusError> {
        let chip = self.chip(address)?;
        Ok(match command {
            0xA0..=0xAF => chip.signature[usize::from(command - 0xA0)],
            0x81 => chip.registers.get(&chip.pointer).copied().unwrap_or(0),
            _ => 0xFF,
        })
    }

    fn write_word_data(
        &mut self,
        address: Address,
        command: u8,
        value: u16,
    ) -> Result<(), BusError> {
        self.writes.push((address, command, value));
        let chip = self.chip(address)?;
        if command == 0x00 {
            chip.pointer = value.swap_bytes();
        }
        Ok(())
    }
}

/// The fake bus while it is locked.
pub struct LockedFake<'a>(&'a mut FakeBus);

impl Bus for FakeBus {
    type Locked<'a> = LockedFake<'a>;

    fn lock(&mut self) -> Result<LockedFake<'_>, BusError> {
        self.locks += 1;
        Ok(LockedFake(self))
    }
}

impl SmBus for LockedFake<'_> {
    fn read_byte(&mut self, address: Address) -> Result<u8, BusError> {
        self.0.read_byte(address)
    }

    fn read_byte_data(&mut self, address: Address, command: u8) -> Result<u8, BusError> {
        self.0.read_byte_data(address, command)
    }

    fn write_word_data(
        &mut self,
        address: Address,
        command: u8,
        value: u16,
    ) -> Result<(), BusError> {
        self.0.write_word_data(address, command, value)
    }
}

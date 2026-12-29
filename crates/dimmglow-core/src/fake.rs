//! A simulated bus with ENE controllers, for the tests.

use std::collections::BTreeMap;

use crate::bus::{Address, Bus, BusError, SmBus};

#[derive(Clone)]
pub struct FakeChip {
    pub registers: BTreeMap<u16, u8>,
    /// What the chip answers to the commands 0xA0 to 0xAF.
    pub signature: [u8; 16],
    /// The registers whose value was set, in order.
    pub written: Vec<(u16, u8)>,
    /// A register that never keeps what is written to it.
    pub stuck: Option<u16>,
    /// A register that another program sets as soon as the bus is free.
    pub rival: Option<(u16, u8)>,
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
            written: Vec::new(),
            stuck: None,
            rival: None,
            pointer: 0,
        }
    }

    pub fn with(mut self, register: u16, value: u8) -> Self {
        self.registers.insert(register, value);
        self
    }

    pub fn register(&self, register: u16) -> u8 {
        self.registers.get(&register).copied().unwrap_or(0)
    }

    /// How many times the settings were stored in the memory of the chip.
    pub fn saves(&self) -> usize {
        self.written
            .iter()
            .filter(|&&write| write == (0x80A0, 0xAA))
            .count()
    }

    fn set(&mut self, register: u16, value: u8) {
        self.written.push((register, value));
        if self.stuck != Some(register) {
            self.registers.insert(register, value);
        }
    }
}

#[derive(Default)]
pub struct FakeBus {
    pub chips: BTreeMap<Address, FakeChip>,
    /// Every selection of a register: address, command, value.
    pub writes: Vec<(Address, u8, u16)>,
    /// When set, every transfer fails with this error.
    pub failure: Option<BusError>,
    /// A register that another program sets on every chip as soon as the bus is free.
    pub rival: Option<(u16, u8)>,
    pub transfers: usize,
    pub locks: usize,
}

impl FakeBus {
    pub fn with(mut self, address: u8, chip: FakeChip) -> Self {
        self.chips
            .insert(Address::new(address).expect("a lighting address"), chip);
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

impl Bus for FakeBus {
    type Locked<'a> = &'a mut FakeBus;

    fn lock(&mut self) -> Result<&mut FakeBus, BusError> {
        self.locks += 1;
        for chip in self.chips.values_mut() {
            chip.registers.extend(self.rival.or(chip.rival));
        }
        Ok(self)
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
            0x81 => chip.register(chip.pointer),
            _ => 0xFF,
        })
    }

    fn write_byte_data(
        &mut self,
        address: Address,
        command: u8,
        value: u8,
    ) -> Result<(), BusError> {
        let chip = self.chip(address)?;
        assert_eq!(command, 0x01, "not the command that sets a register");
        chip.set(chip.pointer, value);
        Ok(())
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

    fn write_block_data(
        &mut self,
        address: Address,
        command: u8,
        data: &[u8],
    ) -> Result<(), BusError> {
        let chip = self.chip(address)?;
        assert_eq!(command, 0x03, "not the command that sets several registers");
        for (register, &value) in (chip.pointer..).zip(data) {
            chip.set(register, value);
        }
        Ok(())
    }
}

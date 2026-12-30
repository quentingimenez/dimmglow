//! The memory SMBus, through the signed modules of PawnIO.

use std::ffi::CStr;
use std::fmt;

use dimmglow_core::bus::{Address, Bus, BusError, SmBus};
use windows::Win32::Foundation::{E_ACCESSDENIED, ERROR_NO_SUCH_DEVICE, ERROR_NOT_SUPPORTED};
use windows::core::HRESULT;

use crate::mutex::{Held, Mutex};
use crate::pawnio::{Library, Module};
use crate::timer::ShortSleeps;

const AMD_MODULE: &[u8] = include_bytes!("../modules/SmbusPIIX4.bin");
const INTEL_MODULE: &[u8] = include_bytes!("../modules/SmbusI801.bin");

/// How long other programs may keep the bus before DimmGlow gives up.
const LOCK_TIMEOUT_MS: u32 = 2000;

/// The port of an AMD controller that the memory modules are on.
const AMD_MEMORY_PORT: u64 = 0;

// Transfer directions and types of `ioctl_smbus_xfer`.
const WRITE: u64 = 0;
const READ: u64 = 1;
const BYTE: u64 = 1;
const BYTE_DATA: u64 = 2;
const WORD_DATA: u64 = 3;
const BLOCK_DATA: u64 = 5;

/// The mode of `ioctl_set_sleep_mode` that sleeps for as long as the transfer should take, then
/// counts the little that is left. Without it, the module only counts.
const SLEEP_ONCE: u64 = 1;

/// The most bytes that a block carries.
const MAX_BLOCK: usize = 32;

#[derive(Debug, PartialEq, Eq)]
pub enum OpenError {
    PawnIoMissing,
    NotAdministrator,
    NoController,
    /// The driver refused the module, or the mutex could not be opened.
    System(HRESULT),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PawnIoMissing => write!(
                f,
                "PawnIO is not installed. Get it from https://pawnio.eu or run: winget install namazso.PawnIO"
            ),
            Self::NotAdministrator => {
                write!(
                    f,
                    "administrator rights are needed: open the terminal as administrator"
                )
            }
            Self::NoController => write!(f, "no supported SMBus controller on this motherboard"),
            Self::System(code) => write!(
                f,
                "PawnIO refused the SMBus module (0x{:08X}). Updating PawnIO may help.",
                code.0
            ),
        }
    }
}

impl std::error::Error for OpenError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Chipset {
    Amd,
    Intel,
}

/// Calls the functions of a PawnIO module.
pub trait Ioctl {
    fn call(&self, name: &CStr, input: &[u64], output: &mut [u64]) -> Result<(), HRESULT>;
}

impl Ioctl for Module {
    fn call(&self, name: &CStr, input: &[u64], output: &mut [u64]) -> Result<(), HRESULT> {
        self.execute(name, input, output)
    }
}

pub struct WindowsBus {
    module: Module,
    chipset: Chipset,
    mutex: Mutex,
    short_sleeps: Option<ShortSleeps>,
}

impl WindowsBus {
    pub fn open() -> Result<Self, OpenError> {
        let mut library = Library::load().ok_or(OpenError::PawnIoMissing)?;
        for (chipset, blob) in [(Chipset::Amd, AMD_MODULE), (Chipset::Intel, INTEL_MODULE)] {
            match library.start(blob) {
                Ok(module) => {
                    let mutex = Mutex::smbus().map_err(|error| OpenError::System(error.code()))?;
                    return Ok(Self {
                        module,
                        chipset,
                        mutex,
                        short_sleeps: None,
                    });
                }
                Err((unused, code)) => match start_error(code) {
                    OpenError::NoController => library = unused,
                    error => return Err(error),
                },
            }
        }
        Err(OpenError::NoController)
    }

    /// Spares the processor, for a program that uses the bus all the time: the time on the bus
    /// costs almost nothing, and each transfer takes up to a millisecond more. Changes nothing when
    /// Windows or the driver refuses.
    pub fn spare_processor(&mut self) {
        self.short_sleeps =
            ShortSleeps::start().filter(|_| sleep_during_transfers(&self.module).is_ok());
    }
}

/// Lets the processor do something else during a transfer, instead of counting the time. Only
/// worth it with [`ShortSleeps`].
fn sleep_during_transfers(module: &impl Ioctl) -> Result<(), HRESULT> {
    module.call(c"ioctl_set_sleep_mode", &[SLEEP_ONCE], &mut [])
}

/// Why the driver did not start a module.
fn start_error(code: HRESULT) -> OpenError {
    if code == E_ACCESSDENIED {
        OpenError::NotAdministrator
    } else if code == ERROR_NOT_SUPPORTED.to_hresult() {
        OpenError::NoController
    } else {
        OpenError::System(code)
    }
}

impl Bus for WindowsBus {
    type Locked<'a> = LockedBus<'a>;

    fn lock(&mut self) -> Result<LockedBus<'_>, BusError> {
        let held = self.mutex.hold(LOCK_TIMEOUT_MS).ok_or(BusError::Busy)?;
        LockedBus::start(&self.module, self.chipset, Some(held))
    }
}

/// The bus while no other well-behaved program uses it, on the port of the memory modules.
///
/// The port that was selected before comes back when this is dropped, then the mutex is released.
pub struct LockedBus<'a, I: Ioctl = Module> {
    module: &'a I,
    previous_port: u64,
    /// Absent in the tests only.
    _held: Option<Held<'a>>,
}

impl<'a, I: Ioctl> LockedBus<'a, I> {
    fn start(module: &'a I, chipset: Chipset, held: Option<Held<'a>>) -> Result<Self, BusError> {
        let previous_port = match chipset {
            Chipset::Amd => select_port(module, AMD_MEMORY_PORT)?,
            Chipset::Intel => AMD_MEMORY_PORT,
        };
        Ok(Self {
            module,
            previous_port,
            _held: held,
        })
    }

    fn transfer(
        &self,
        address: Address,
        direction: u64,
        command: u8,
        kind: u64,
        data: [u64; 5],
    ) -> Result<u8, BusError> {
        let mut input = [0; 9];
        input[..4].copy_from_slice(&[address.get().into(), direction, command.into(), kind]);
        input[4..].copy_from_slice(&data);
        let mut output = [0; 5];
        self.module
            .call(c"ioctl_smbus_xfer", &input, &mut output)
            .map_err(bus_error)?;
        // A byte is all that the transfers above return.
        Ok(output[0] as u8)
    }
}

impl<I: Ioctl> Drop for LockedBus<'_, I> {
    fn drop(&mut self) {
        if self.previous_port != AMD_MEMORY_PORT {
            // There is nobody left to report a failure to.
            let _ = select_port(self.module, self.previous_port);
        }
    }
}

/// Selects a port of an AMD controller and returns the one before it.
fn select_port(module: &impl Ioctl, port: u64) -> Result<u64, BusError> {
    let mut previous = [0];
    module
        .call(c"ioctl_piix4_port_sel", &[port], &mut previous)
        .map_err(bus_error)?;
    Ok(previous[0])
}

fn bus_error(code: HRESULT) -> BusError {
    if code == ERROR_NO_SUCH_DEVICE.to_hresult() {
        BusError::NoDevice
    } else {
        BusError::Transfer(code.0 as u32)
    }
}

impl<I: Ioctl> SmBus for LockedBus<'_, I> {
    fn read_byte(&mut self, address: Address) -> Result<u8, BusError> {
        self.transfer(address, READ, 0, BYTE, [0; 5])
    }

    fn read_byte_data(&mut self, address: Address, command: u8) -> Result<u8, BusError> {
        self.transfer(address, READ, command, BYTE_DATA, [0; 5])
    }

    fn write_byte_data(
        &mut self,
        address: Address,
        command: u8,
        value: u8,
    ) -> Result<(), BusError> {
        let data = [value.into(), 0, 0, 0, 0];
        self.transfer(address, WRITE, command, BYTE_DATA, data)
            .map(drop)
    }

    fn write_word_data(
        &mut self,
        address: Address,
        command: u8,
        value: u16,
    ) -> Result<(), BusError> {
        let data = [value.into(), 0, 0, 0, 0];
        self.transfer(address, WRITE, command, WORD_DATA, data)
            .map(drop)
    }

    fn write_block_data(
        &mut self,
        address: Address,
        command: u8,
        data: &[u8],
    ) -> Result<(), BusError> {
        assert!(
            (1..=MAX_BLOCK).contains(&data.len()),
            "a block has 1 to {MAX_BLOCK} bytes"
        );
        // The length, then the bytes, packed from the lowest byte of the first number.
        let mut bytes = [0; 40];
        bytes[0] = data.len() as u8;
        bytes[1..=data.len()].copy_from_slice(data);
        let (numbers, _) = bytes.as_chunks::<8>();
        let packed = std::array::from_fn(|i| u64::from_le_bytes(numbers[i]));
        self.transfer(address, WRITE, command, BLOCK_DATA, packed)
            .map(drop)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use windows::Win32::Foundation::WIN32_ERROR;

    use super::*;

    /// Records calls, and answers like the module of an AMD controller.
    struct FakeModule {
        calls: RefCell<Vec<(String, Vec<u64>)>>,
        port: Cell<u64>,
        answer: Result<u64, HRESULT>,
    }

    impl FakeModule {
        fn new(port: u64, answer: Result<u64, HRESULT>) -> Self {
            Self {
                calls: RefCell::default(),
                port: Cell::new(port),
                answer,
            }
        }

        fn transfers(&self) -> Vec<Vec<u64>> {
            let calls = self.calls.borrow();
            calls
                .iter()
                .filter(|(name, _)| name == "ioctl_smbus_xfer")
                .map(|c| c.1.clone())
                .collect()
        }
    }

    impl Ioctl for FakeModule {
        fn call(&self, name: &CStr, input: &[u64], output: &mut [u64]) -> Result<(), HRESULT> {
            let name = name.to_str().unwrap().to_owned();
            if name == "ioctl_piix4_port_sel" {
                output[0] = self.port.replace(input[0]);
            } else {
                let answer = self.answer?;
                output.iter_mut().take(1).for_each(|first| *first = answer);
            }
            self.calls.borrow_mut().push((name, input.to_vec()));
            Ok(())
        }
    }

    fn address() -> Address {
        Address::new(0x72).unwrap()
    }

    #[test]
    fn transfers_have_the_layout_of_the_module() {
        let module = FakeModule::new(0, Ok(0xAB));
        let mut bus = LockedBus::start(&module, Chipset::Amd, None).unwrap();
        assert_eq!(bus.read_byte(address()), Ok(0xAB));
        assert_eq!(bus.read_byte_data(address(), 0x81), Ok(0xAB));
        assert_eq!(bus.write_word_data(address(), 0x00, 0x2180), Ok(()));
        assert_eq!(bus.write_byte_data(address(), 0x01, 0xAA), Ok(()));
        assert_eq!(
            bus.write_block_data(address(), 0x03, &[0x11, 0x33, 0x22]),
            Ok(())
        );
        let full: Vec<u8> = (1..=32).collect();
        assert_eq!(bus.write_block_data(address(), 0x03, &full), Ok(()));
        assert_eq!(
            module.transfers(),
            [
                [0x72, 1, 0x00, 1, 0, 0, 0, 0, 0],
                [0x72, 1, 0x81, 2, 0, 0, 0, 0, 0],
                [0x72, 0, 0x00, 3, 0x2180, 0, 0, 0, 0],
                [0x72, 0, 0x01, 2, 0xAA, 0, 0, 0, 0],
                [0x72, 0, 0x03, 5, 0x2233_1103, 0, 0, 0, 0],
                [
                    0x72,
                    0,
                    0x03,
                    5,
                    0x0706_0504_0302_0120,
                    0x0F0E_0D0C_0B0A_0908,
                    0x1716_1514_1312_1110,
                    0x1F1E_1D1C_1B1A_1918,
                    0x20,
                ],
            ]
        );
    }

    #[test]
    fn the_module_sleeps_during_the_long_waits_only() {
        let module = FakeModule::new(0, Ok(0));
        assert_eq!(sleep_during_transfers(&module), Ok(()));
        let calls = module.calls.borrow();
        assert_eq!(*calls, [("ioctl_set_sleep_mode".to_owned(), vec![1])]);
    }

    #[test]
    fn a_block_without_a_valid_length_is_a_bug() {
        for length in [0, 33] {
            let module = FakeModule::new(0, Ok(0));
            let write = std::panic::AssertUnwindSafe(|| {
                LockedBus::start(&module, Chipset::Amd, None)
                    .unwrap()
                    .write_block_data(address(), 0x03, &vec![0; length])
            });
            assert!(std::panic::catch_unwind(write).is_err());
            assert_eq!(module.transfers().len(), 0);
        }
    }

    #[test]
    fn the_memory_port_is_selected_then_given_back() {
        let module = FakeModule::new(3, Ok(0));
        let bus = LockedBus::start(&module, Chipset::Amd, None).unwrap();
        assert_eq!(module.port.get(), 0);
        drop(bus);
        assert_eq!(module.port.get(), 3);
    }

    #[test]
    fn the_port_is_left_alone_when_it_is_already_right() {
        let module = FakeModule::new(0, Ok(0));
        drop(LockedBus::start(&module, Chipset::Amd, None).unwrap());
        assert_eq!(module.calls.borrow().len(), 1);
    }

    #[test]
    fn an_intel_controller_has_no_port() {
        let module = FakeModule::new(3, Ok(0));
        drop(LockedBus::start(&module, Chipset::Intel, None).unwrap());
        assert_eq!(module.calls.borrow().len(), 0);
    }

    #[test]
    fn errors_tell_an_empty_address_from_a_failure() {
        let error = |code: WIN32_ERROR| {
            let module = FakeModule::new(0, Err(code.to_hresult()));
            LockedBus::start(&module, Chipset::Amd, None)
                .unwrap()
                .read_byte(address())
                .unwrap_err()
        };
        assert_eq!(error(ERROR_NO_SUCH_DEVICE), BusError::NoDevice);
        assert_eq!(error(WIN32_ERROR(121)), BusError::Transfer(0x8007_0079));
    }

    #[test]
    fn open_errors_tell_what_to_do() {
        assert!(
            OpenError::PawnIoMissing
                .to_string()
                .contains("winget install namazso.PawnIO")
        );
        assert!(
            OpenError::NotAdministrator
                .to_string()
                .contains("as administrator")
        );
        assert!(
            OpenError::NoController
                .to_string()
                .contains("no supported SMBus controller")
        );
        let refused = OpenError::System(WIN32_ERROR(577).to_hresult());
        assert!(refused.to_string().contains("0x80070241"));
    }

    /// Needs PawnIO and an administrator: `cargo test -p dimmglow-windows -- --ignored`.
    /// Selects the port of the memory modules, and transfers nothing.
    #[test]
    #[ignore = "uses the real driver"]
    fn the_real_bus_leaves_no_handle_open() {
        let use_bus = || drop(WindowsBus::open().unwrap().lock().unwrap());
        use_bus();
        let before = crate::handles::count();
        for _ in 0..100 {
            use_bus();
        }
        assert!(crate::handles::count() < before + 50);
    }

    #[test]
    fn a_module_that_does_not_start_says_why() {
        assert_eq!(start_error(E_ACCESSDENIED), OpenError::NotAdministrator);
        assert_eq!(
            start_error(ERROR_NOT_SUPPORTED.to_hresult()),
            OpenError::NoController
        );
        let other = WIN32_ERROR(577).to_hresult();
        assert_eq!(start_error(other), OpenError::System(other));
    }
}

//! The memory SMBus, through the `i2c-dev` module of the kernel.

use std::fs::{File, TryLockError};
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use dimmglow_core::bus::{Address, Bus, BusError, SmBus};
use rustix::io::Errno;
use rustix::ioctl::{IntegerSetter, Opcode, Updater, ioctl};

use crate::{OpenError, adapter};

/// How long another DimmGlow may keep the bus before this one gives up.
const LOCK_TIMEOUT: Duration = Duration::from_secs(2);
const LOCK_RETRY: Duration = Duration::from_millis(5);

// From `linux/i2c-dev.h`. `I2C_SLAVE_FORCE` is left out on purpose: it would share a chip with a
// driver of the kernel.
const I2C_SLAVE: Opcode = 0x0703;
const I2C_SMBUS: Opcode = 0x0720;

// Transfer directions and types, from `linux/i2c.h`.
const WRITE: u8 = 0;
const READ: u8 = 1;
const BYTE: u32 = 1;
const BYTE_DATA: u32 = 2;
const WORD_DATA: u32 = 3;
const BLOCK_DATA: u32 = 5;

/// The most bytes that a block carries.
const MAX_BLOCK: usize = 32;

/// `union i2c_smbus_data`: a byte, a word, or a length then a block.
type Data = [u8; MAX_BLOCK + 2];

/// `struct i2c_smbus_ioctl_data`.
#[repr(C)]
struct Request<'a> {
    direction: u8,
    command: u8,
    kind: u32,
    data: &'a mut Data,
}

/// Makes the transfers of an open bus.
pub trait Device {
    /// Chooses the chip of the next transfers. Fails if a driver of the kernel owns it.
    fn select(&self, address: Address) -> Result<(), Errno>;
    fn transfer(&self, direction: u8, command: u8, kind: u32, data: &mut Data)
    -> Result<(), Errno>;
}

impl Device for File {
    fn select(&self, address: Address) -> Result<(), Errno> {
        // SAFETY: this request takes an integer, and touches no memory of the process.
        unsafe {
            ioctl(
                self,
                IntegerSetter::<I2C_SLAVE>::new_usize(address.get().into()),
            )
        }
    }

    fn transfer(
        &self,
        direction: u8,
        command: u8,
        kind: u32,
        data: &mut Data,
    ) -> Result<(), Errno> {
        let mut request = Request {
            direction,
            command,
            kind,
            data,
        };
        // SAFETY: the request has the layout that the kernel expects, and its data has the size of
        // the largest transfer.
        unsafe { ioctl(self, Updater::<I2C_SMBUS, Request>::new(&mut request)) }
    }
}

#[derive(Debug)]
pub struct LinuxBus {
    file: File,
}

impl LinuxBus {
    pub fn open() -> Result<Self, OpenError> {
        Self::open_in(Path::new("/"))
    }

    fn open_in(root: &Path) -> Result<Self, OpenError> {
        let number =
            adapter::find(&root.join("sys/bus/i2c/devices")).ok_or(OpenError::NoController)?;
        let file = File::options()
            .read(true)
            .write(true)
            .open(root.join(format!("dev/i2c-{number}")))
            .map_err(|error| OpenError::new(&error, OpenError::NoDeviceFile))?;
        Ok(Self { file })
    }
}

impl Bus for LinuxBus {
    type Locked<'a> = LockedBus<'a>;

    fn lock(&mut self) -> Result<LockedBus<'_>, BusError> {
        let held = Held::new(&self.file, LOCK_TIMEOUT)?;
        Ok(LockedBus {
            device: &self.file,
            _held: Some(held),
        })
    }
}

/// Keeps other DimmGlow processes away from the bus. The kernel itself only protects one transfer
/// at a time, and reading a register takes two.
struct Held<'a>(&'a File);

impl<'a> Held<'a> {
    fn new(file: &'a File, timeout: Duration) -> Result<Self, BusError> {
        let deadline = Instant::now() + timeout;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self(file)),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    thread::sleep(LOCK_RETRY);
                }
                Err(TryLockError::WouldBlock) => return Err(BusError::Busy),
                Err(TryLockError::Error(error)) => {
                    let code = error.raw_os_error().unwrap_or_default();
                    return Err(BusError::Transfer(code.unsigned_abs()));
                }
            }
        }
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        // There is nobody left to report a failure to, and closing the file also frees the bus.
        let _ = self.0.unlock();
    }
}

/// The bus while no other DimmGlow uses it.
pub struct LockedBus<'a, D: Device = File> {
    device: &'a D,
    /// Absent in the tests only.
    _held: Option<Held<'a>>,
}

impl<D: Device> LockedBus<'_, D> {
    fn transfer(
        &self,
        address: Address,
        direction: u8,
        command: u8,
        kind: u32,
        mut data: Data,
    ) -> Result<u8, BusError> {
        self.device.select(address).map_err(bus_error)?;
        self.device
            .transfer(direction, command, kind, &mut data)
            .map_err(bus_error)?;
        // A byte is all that the transfers below return.
        Ok(data[0])
    }
}

fn bus_error(error: Errno) -> BusError {
    match error {
        Errno::NXIO => BusError::NoDevice,
        Errno::BUSY => BusError::Busy,
        _ => BusError::Transfer(error.raw_os_error().unsigned_abs()),
    }
}

/// The data of a transfer: these bytes, then zeros.
fn data(bytes: &[u8]) -> Data {
    let mut data = [0; MAX_BLOCK + 2];
    data[..bytes.len()].copy_from_slice(bytes);
    data
}

impl<D: Device> SmBus for LockedBus<'_, D> {
    fn read_byte(&mut self, address: Address) -> Result<u8, BusError> {
        self.transfer(address, READ, 0, BYTE, data(&[]))
    }

    fn read_byte_data(&mut self, address: Address, command: u8) -> Result<u8, BusError> {
        self.transfer(address, READ, command, BYTE_DATA, data(&[]))
    }

    fn write_byte_data(
        &mut self,
        address: Address,
        command: u8,
        value: u8,
    ) -> Result<(), BusError> {
        self.transfer(address, WRITE, command, BYTE_DATA, data(&[value]))
            .map(drop)
    }

    fn write_word_data(
        &mut self,
        address: Address,
        command: u8,
        value: u16,
    ) -> Result<(), BusError> {
        // The kernel reads a number of its own byte order.
        self.transfer(
            address,
            WRITE,
            command,
            WORD_DATA,
            data(&value.to_ne_bytes()),
        )
        .map(drop)
    }

    fn write_block_data(
        &mut self,
        address: Address,
        command: u8,
        bytes: &[u8],
    ) -> Result<(), BusError> {
        assert!(
            (1..=MAX_BLOCK).contains(&bytes.len()),
            "a block has 1 to {MAX_BLOCK} bytes"
        );
        let mut block = data(&[bytes.len() as u8]);
        block[1..=bytes.len()].copy_from_slice(bytes);
        self.transfer(address, WRITE, command, BLOCK_DATA, block)
            .map(drop)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::mem::{offset_of, size_of};

    use super::*;
    use crate::scratch::Scratch;

    /// Records the transfers, and answers each with the same result.
    struct FakeDevice {
        answer: Result<u8, Errno>,
        selected: RefCell<Vec<u8>>,
        transfers: RefCell<Vec<(u8, u8, u32, Data)>>,
    }

    impl FakeDevice {
        fn new(answer: Result<u8, Errno>) -> Self {
            Self {
                answer,
                selected: RefCell::default(),
                transfers: RefCell::default(),
            }
        }

        fn bus(&self) -> LockedBus<'_, Self> {
            LockedBus {
                device: self,
                _held: None,
            }
        }
    }

    impl Device for FakeDevice {
        fn select(&self, address: Address) -> Result<(), Errno> {
            self.selected.borrow_mut().push(address.get());
            Ok(())
        }

        fn transfer(
            &self,
            direction: u8,
            command: u8,
            kind: u32,
            data: &mut Data,
        ) -> Result<(), Errno> {
            self.transfers
                .borrow_mut()
                .push((direction, command, kind, *data));
            if direction == READ {
                data[0] = self.answer?;
            }
            self.answer.map(drop)
        }
    }

    fn address() -> Address {
        Address::new(0x72).unwrap()
    }

    #[test]
    fn transfers_are_those_of_the_kernel_interface() {
        let device = FakeDevice::new(Ok(0xAB));
        let mut bus = device.bus();
        assert_eq!(bus.read_byte(address()), Ok(0xAB));
        assert_eq!(bus.read_byte_data(address(), 0x81), Ok(0xAB));
        assert_eq!(bus.write_byte_data(address(), 0x01, 0xAA), Ok(()));
        assert_eq!(bus.write_word_data(address(), 0x00, 0x2180), Ok(()));
        assert_eq!(
            bus.write_block_data(address(), 0x03, &[0x11, 0x33, 0x22]),
            Ok(())
        );
        assert_eq!(
            *device.transfers.borrow(),
            [
                (1, 0x00, 1, data(&[])),
                (1, 0x81, 2, data(&[])),
                (0, 0x01, 2, data(&[0xAA])),
                (0, 0x00, 3, data(&[0x80, 0x21])),
                (0, 0x03, 5, data(&[3, 0x11, 0x33, 0x22])),
            ]
        );
        assert_eq!(*device.selected.borrow(), [0x72; 5]);
    }

    #[test]
    fn a_block_has_one_to_32_bytes() {
        let device = FakeDevice::new(Ok(0));
        let block = [7; 32];
        assert_eq!(
            device.bus().write_block_data(address(), 0x03, &block),
            Ok(())
        );
        let sent = device.transfers.borrow()[0].3;
        assert_eq!((sent[0], sent[32], sent[33]), (32, 7, 0));
        for length in [0, 33] {
            let device = FakeDevice::new(Ok(0));
            let write = std::panic::AssertUnwindSafe(|| {
                device
                    .bus()
                    .write_block_data(address(), 0x03, &vec![0; length])
            });
            assert!(std::panic::catch_unwind(write).is_err());
            assert_eq!(device.transfers.borrow().len(), 0);
        }
    }

    #[test]
    fn errors_of_the_kernel_are_told_apart() {
        let read = |error| FakeDevice::new(Err(error)).bus().read_byte(address());
        assert_eq!(read(Errno::NXIO), Err(BusError::NoDevice));
        assert_eq!(read(Errno::BUSY), Err(BusError::Busy));
        assert_eq!(read(Errno::TIMEDOUT), Err(BusError::Transfer(110)));
        assert_eq!(read(Errno::IO), Err(BusError::Transfer(5)));
    }

    #[test]
    fn a_request_has_the_layout_of_the_kernel() {
        assert_eq!(offset_of!(Request, direction), 0);
        assert_eq!(offset_of!(Request, command), 1);
        assert_eq!(offset_of!(Request, kind), 4);
        assert_eq!(offset_of!(Request, data), 8);
        assert_eq!(size_of::<Request>(), 8 + size_of::<usize>());
    }

    /// `/dev/null` knows no I2C request, so only a call that reaches the kernel can fail that way.
    #[test]
    fn requests_reach_the_kernel() {
        let file = File::open("/dev/null").unwrap();
        assert_eq!(file.select(address()), Err(Errno::NOTTY));
        let result = Device::transfer(&file, READ, 0, BYTE, &mut data(&[]));
        assert_eq!(result, Err(Errno::NOTTY));
    }

    #[test]
    fn the_bus_is_held_by_one_process_at_a_time() {
        let scratch = Scratch::new();
        scratch.file("bus", b"");
        let open = || File::open(scratch.path().join("bus")).unwrap();
        let (first, second) = (open(), open());
        let timeout = Duration::from_millis(50);
        let held = Held::new(&first, timeout).unwrap();
        let start = Instant::now();
        assert_eq!(Held::new(&second, timeout).err(), Some(BusError::Busy));
        assert!(start.elapsed() >= timeout);
        drop(held);
        assert!(Held::new(&second, Duration::ZERO).is_ok());
    }

    #[test]
    fn waits_for_the_bus_to_be_free() {
        let scratch = Scratch::new();
        scratch.file("bus", b"");
        let open = || File::open(scratch.path().join("bus")).unwrap();
        let (first, second) = (open(), open());
        let held = Held::new(&first, Duration::ZERO).unwrap();
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| Held::new(&second, Duration::from_secs(10)).is_ok());
            std::thread::sleep(Duration::from_millis(50));
            drop(held);
            assert!(waiting.join().unwrap());
        });
    }

    fn system(files: &[(&str, &str)]) -> Scratch {
        let scratch = Scratch::new();
        for (path, content) in files {
            scratch.file(path, content.as_bytes());
        }
        scratch
    }

    #[test]
    fn opens_the_device_file_of_the_memory_bus() {
        let name = (
            "sys/bus/i2c/devices/i2c-4/name",
            "SMBus I801 adapter at 0000:00:1f.4",
        );
        let open = |files: &[_]| LinuxBus::open_in(system(files).path()).err();
        assert_eq!(open(&[]), Some(OpenError::NoController));
        assert_eq!(
            open(&[name, ("dev/i2c-3", "")]),
            Some(OpenError::NoDeviceFile)
        );
        assert_eq!(open(&[name, ("dev/i2c-4", "")]), None);
    }

    #[test]
    fn a_locked_bus_works_on_the_open_file() {
        let name = (
            "sys/bus/i2c/devices/i2c-4/name",
            "SMBus I801 adapter at 0000:00:1f.4",
        );
        let system = system(&[name, ("dev/i2c-4", "")]);
        let mut bus = LinuxBus::open_in(system.path()).unwrap();
        // Not a real bus: the request is refused by the kernel, 25 being ENOTTY.
        assert_eq!(
            bus.lock().unwrap().read_byte(address()),
            Err(BusError::Transfer(25))
        );
        let mut other = LinuxBus::open_in(system.path()).unwrap();
        assert!(other.lock().is_ok(), "the lock outlived its owner");
    }
}

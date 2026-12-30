//! Paints the LEDs of several modules one by one, for the effects that the PC animates.

use crate::bus::{Address, Bus, BusError};
use crate::effect::Color;
use crate::ene::{Controller, give_back, is_painted, paint};

/// The modules that the PC paints, and what they show. Nothing here is ever stored in a chip.
pub struct Painter {
    modules: Vec<Module>,
}

struct Module {
    address: Address,
    /// Where the colour of each LED goes.
    registers: Vec<u16>,
    /// How many LEDs in a row one transfer may paint.
    block: usize,
    /// The colours that the chip has, or nothing when nobody knows.
    shown: Option<Vec<Color>>,
}

impl Painter {
    /// Leaves out the controllers whose registers are not known.
    pub fn new(controllers: &[Controller]) -> Self {
        let modules = controllers.iter().filter_map(|controller| {
            Some(Module {
                address: controller.address,
                registers: controller.direct_registers()?,
                block: controller.direct_block()?,
                shown: None,
            })
        });
        Self {
            modules: modules.collect(),
        }
    }

    /// How many LEDs each module has.
    pub fn leds(&self) -> Vec<u8> {
        let count = |module: &Module| module.registers.len() as u8;
        self.modules.iter().map(count).collect()
    }

    /// Shows these colours on a module, and only sends what goes from the first to the last one
    /// that changed: the bus is slow, and a second transfer takes longer than a few more LEDs.
    pub fn paint(
        &mut self,
        bus: &mut impl Bus,
        module: usize,
        colors: Vec<Color>,
    ) -> Result<(), BusError> {
        let module = &mut self.modules[module];
        // Unknown until all of it is sent.
        let shown = module.shown.take();
        let differs = |&led: &usize| {
            let shown = shown.as_ref().and_then(|shown| shown.get(led));
            shown != colors.get(led)
        };
        let leds = module.registers.len().min(colors.len());
        let mut blocks = Vec::new();
        for start in (0..leds).step_by(module.block) {
            let mut changed = (start..leds.min(start + module.block)).filter(differs);
            if let Some(first) = changed.next() {
                let last = changed.next_back().unwrap_or(first);
                blocks.push((module.registers[first], &colors[first..=last]));
            }
        }
        if shown.is_none() || !blocks.is_empty() {
            paint(bus, module.address, &blocks, shown.is_none())?;
        }
        module.shown = Some(colors);
        Ok(())
    }

    /// Whether a module still shows what was painted. If not, the next colours are all sent again.
    pub fn check(&mut self, bus: &mut impl Bus, module: usize) -> Result<bool, BusError> {
        let module = &mut self.modules[module];
        let Some(&color) = module.shown.as_ref().and_then(|shown| shown.first()) else {
            return Ok(true);
        };
        let stays = is_painted(bus, module.address, module.registers[0], color)?;
        if !stays {
            module.shown = None;
        }
        Ok(stays)
    }

    /// Sends everything again next time: the modules may have lost their power.
    pub fn forget(&mut self) {
        for module in &mut self.modules {
            module.shown = None;
        }
    }

    /// Lets the modules play the effect of their chip again. Tries all of them, even after an
    /// error.
    pub fn release(&mut self, bus: &mut impl Bus) -> Result<(), BusError> {
        self.forget();
        let mut result = Ok(());
        for module in &self.modules {
            result = result.and(give_back(bus, module.address));
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::bus::Address;
    use crate::fake::{FakeBus, FakeChip};
    use crate::session::controllers;

    const DDR5: &str = "AUDA0-E6K5-0101";
    const RED: Color = Color {
        red: 255,
        green: 1,
        blue: 2,
    };

    fn at(address: u8) -> Address {
        Address::new(address).unwrap()
    }

    /// Two modules that play the rainbow of their chip, and their painter.
    fn two() -> (FakeBus, Painter) {
        let chip = FakeChip::new(DDR5, 8).with(0x8021, 5);
        let mut bus = FakeBus::default().with(0x70, chip.clone()).with(0x72, chip);
        let painter = Painter::new(&controllers(&mut bus).unwrap());
        bus.locks = 0;
        (bus, painter)
    }

    fn written(bus: &mut FakeBus, address: u8) -> Vec<(u16, u8)> {
        std::mem::take(&mut bus.chips.get_mut(&at(address)).unwrap().written)
    }

    #[test]
    fn the_first_colors_are_there_before_the_chip_shows_them() {
        let (mut bus, mut painter) = two();
        painter.paint(&mut bus, 1, vec![RED; 8]).unwrap();
        assert_eq!(written(&mut bus, 0x70), []);
        let written = written(&mut bus, 0x72);
        // Red, blue, then green.
        assert_eq!(written[..3], [(0x8100, 255), (0x8101, 2), (0x8102, 1)]);
        assert_eq!(written[21..24], [(0x8115, 255), (0x8116, 2), (0x8117, 1)]);
        assert_eq!(written[24..], [(0x8020, 1), (0x80A0, 1)]);
        assert_eq!(bus.locks, 1);
    }

    #[test]
    fn an_older_controller_has_its_colors_elsewhere() {
        let mut bus = FakeBus::default().with(0x70, FakeChip::new("DIMM_LED-0103", 5));
        let mut painter = Painter::new(&controllers(&mut bus).unwrap());
        assert_eq!(painter.leds(), [5]);
        painter.paint(&mut bus, 0, vec![RED; 5]).unwrap();
        let written = written(&mut bus, 0x70);
        assert_eq!((written[0], written[14]), ((0x8000, 255), (0x800E, 1)));
        assert_eq!(written.len(), 17);
    }

    #[test]
    fn only_what_changed_is_sent() {
        let (mut bus, mut painter) = two();
        painter.paint(&mut bus, 0, vec![RED; 8]).unwrap();
        written(&mut bus, 0x70);
        bus.locks = 0;
        painter.paint(&mut bus, 0, vec![RED; 8]).unwrap();
        assert_eq!((written(&mut bus, 0x70).len(), bus.locks), (0, 0));
        let mut colors = vec![RED; 8];
        colors[2] = Color::BLACK;
        painter.paint(&mut bus, 0, colors).unwrap();
        assert_eq!(
            written(&mut bus, 0x70),
            [(0x8106, 0), (0x8107, 0), (0x8108, 0)]
        );
    }

    /// The transfers of a painting: each block is a selection, then its bytes.
    fn transfers(bus: &mut FakeBus, painter: &mut Painter, colors: Vec<Color>) -> usize {
        bus.transfers = 0;
        painter.paint(bus, 0, colors).unwrap();
        bus.transfers
    }

    #[test]
    fn neighbours_go_in_one_transfer() {
        let (mut bus, mut painter) = two();
        // The colours, then the two registers of the software mode.
        assert_eq!(transfers(&mut bus, &mut painter, vec![RED; 8]), 2 + 4);
        assert_eq!(transfers(&mut bus, &mut painter, vec![Color::BLACK; 8]), 2);
        written(&mut bus, 0x70);
        // What is between two LEDs that changed goes with them, but nothing around them.
        let mut colors = vec![Color::BLACK; 8];
        (colors[2], colors[5]) = (RED, RED);
        assert_eq!(transfers(&mut bus, &mut painter, colors), 2);
        let written = written(&mut bus, 0x70);
        assert_eq!(written.len(), 12);
        assert_eq!((written[0], written[3]), ((0x8106, 255), (0x8109, 0)));
        assert_eq!((written[9], written[11]), ((0x810F, 255), (0x8111, 1)));
    }

    #[test]
    fn a_block_is_never_longer_than_what_was_tried_on_real_memory() {
        let mut bus = FakeBus::default().with(0x70, FakeChip::new(DDR5, 10));
        let mut painter = Painter::new(&controllers(&mut bus).unwrap());
        assert_eq!(transfers(&mut bus, &mut painter, vec![RED; 10]), 4 + 4);
        assert_eq!(written(&mut bus, 0x70).len(), 32);
        // The older chips were never tried with more than one LED.
        let mut bus = FakeBus::default().with(0x70, FakeChip::new("DIMM_LED-0103", 5));
        let mut painter = Painter::new(&controllers(&mut bus).unwrap());
        assert_eq!(transfers(&mut bus, &mut painter, vec![RED; 5]), 10 + 4);
    }

    #[test]
    fn a_module_that_lost_its_colors_gets_them_all_again() {
        for (register, value) in [(0x8020, 0), (0x8100, 9), (0x8102, 9)] {
            let (mut bus, mut painter) = two();
            for module in 0..2 {
                painter.paint(&mut bus, module, vec![RED; 8]).unwrap();
            }
            assert_eq!(painter.check(&mut bus, 0), Ok(true));
            assert_eq!(
                written(&mut bus, 0x70).len(),
                26,
                "nothing but the painting"
            );
            let chip = bus.chips.get_mut(&at(0x70)).unwrap();
            chip.registers.insert(register, value);
            assert_eq!(painter.check(&mut bus, 0), Ok(false), "0x{register:04X}");
            assert_eq!(painter.check(&mut bus, 1), Ok(true));
            painter.paint(&mut bus, 0, vec![RED; 8]).unwrap();
            assert_eq!(written(&mut bus, 0x70).len(), 26);
            assert_eq!(painter.check(&mut bus, 0), Ok(true));
        }
    }

    #[test]
    fn a_module_that_was_never_painted_is_not_asked() {
        let (mut bus, mut painter) = two();
        assert_eq!((painter.check(&mut bus, 0), bus.locks), (Ok(true), 0));
    }

    #[test]
    fn what_a_failure_left_is_sent_again() {
        let (mut bus, mut painter) = two();
        painter.paint(&mut bus, 0, vec![RED; 8]).unwrap();
        bus.failure = Some(BusError::Busy);
        let dark = || vec![Color::BLACK; 8];
        assert_eq!(painter.paint(&mut bus, 0, dark()), Err(BusError::Busy));
        assert_eq!(
            painter.paint(&mut bus, 0, vec![RED; 8]),
            Err(BusError::Busy)
        );
        bus.failure = None;
        written(&mut bus, 0x70);
        painter.paint(&mut bus, 0, vec![RED; 8]).unwrap();
        assert_eq!(written(&mut bus, 0x70).len(), 26);
    }

    #[test]
    fn forgetting_sends_everything_again() {
        let (mut bus, mut painter) = two();
        painter.paint(&mut bus, 1, vec![RED; 8]).unwrap();
        written(&mut bus, 0x72);
        painter.forget();
        painter.paint(&mut bus, 1, vec![RED; 8]).unwrap();
        assert_eq!(written(&mut bus, 0x72).len(), 26);
    }

    #[test]
    fn the_chip_plays_its_own_effect_again_in_the_end() {
        let (mut bus, mut painter) = two();
        painter.paint(&mut bus, 0, vec![RED; 8]).unwrap();
        written(&mut bus, 0x70);
        painter.release(&mut bus).unwrap();
        for address in [0x70, 0x72] {
            assert_eq!(written(&mut bus, address), [(0x8020, 0), (0x80A0, 1)]);
            assert_eq!(bus.chips[&at(address)].register(0x8021), 5);
        }
        // It can start again.
        painter.paint(&mut bus, 0, vec![RED; 8]).unwrap();
        assert_eq!(bus.chips[&at(0x70)].register(0x8020), 1);
    }

    #[test]
    fn one_module_that_is_gone_does_not_keep_the_others() {
        let (mut bus, mut painter) = two();
        for module in 0..2 {
            painter.paint(&mut bus, module, vec![RED; 8]).unwrap();
        }
        bus.chips.remove(&at(0x70));
        assert_eq!(painter.release(&mut bus), Err(BusError::NoDevice));
        assert_eq!(bus.chips[&at(0x72)].register(0x8020), 0);
    }

    #[test]
    fn unknown_controllers_are_left_out() {
        let mut bus = FakeBus::default()
            .with(0x70, FakeChip::new("SOMETHING-ELSE", 8))
            .with(0x71, FakeChip::new(DDR5, 8));
        let painter = Painter::new(&controllers(&mut bus).unwrap());
        assert_eq!(painter.leds(), [8]);
    }

    #[derive(Clone, Debug)]
    enum Act {
        Paint(usize, Vec<[u8; 3]>),
        Check(usize),
        Forget,
        Release,
        Fail(bool),
    }

    fn act() -> impl Strategy<Value = Act> {
        prop_oneof![
            (
                0usize..2,
                proptest::collection::vec(any::<[u8; 3]>(), 0..12)
            )
                .prop_map(|(module, colors)| Act::Paint(module, colors)),
            (0usize..2).prop_map(Act::Check),
            Just(Act::Forget),
            Just(Act::Release),
            any::<bool>().prop_map(Act::Fail),
        ]
    }

    proptest! {
        /// However few LEDs change, the chip shows exactly the last picture.
        #[test]
        fn the_chip_shows_what_was_painted(
            leds in 1u8..=10,
            pictures in proptest::collection::vec(any::<[bool; 10]>(), 1..8),
        ) {
            let mut bus = FakeBus::default().with(0x70, FakeChip::new(DDR5, leds));
            let mut painter = Painter::new(&controllers(&mut bus).unwrap());
            for picture in pictures {
                let colors = picture.map(|on| if on { RED } else { Color::BLACK });
                painter.paint(&mut bus, 0, colors[..leds.into()].to_vec()).unwrap();
                let chip = &bus.chips[&at(0x70)];
                let shown: Vec<_> = (0x8100..).take(3 * usize::from(leds))
                    .map(|register| chip.register(register)).collect();
                let wanted: Vec<_> = colors[..leds.into()].iter()
                    .flat_map(|color| [color.red, color.blue, color.green]).collect();
                prop_assert_eq!(shown, wanted);
            }
        }

        /// Whatever happens, painting only touches the direct colours and never stores anything.
        #[test]
        fn nothing_is_ever_stored(acts in proptest::collection::vec(act(), 0..40)) {
            let (mut bus, mut painter) = two();
            for act in acts {
                let _ = match act {
                    Act::Paint(module, colors) => {
                        let colors = colors.into_iter().map(|[red, green, blue]| Color { red, green, blue });
                        painter.paint(&mut bus, module, colors.collect())
                    }
                    Act::Check(module) => painter.check(&mut bus, module).map(drop),
                    Act::Forget => {
                        painter.forget();
                        Ok(())
                    }
                    Act::Release => painter.release(&mut bus),
                    Act::Fail(fails) => {
                        bus.failure = fails.then_some(BusError::Transfer(1));
                        Ok(())
                    }
                };
            }
            for chip in bus.chips.values() {
                prop_assert_eq!(chip.saves(), 0);
                let harmless = chip.written.iter().all(|&(register, value)| match register {
                    0x8020 => value <= 1,
                    0x80A0 => value == 0x01,
                    _ => (0x8100..0x8118).contains(&register),
                });
                prop_assert!(harmless, "{:?}", chip.written);
            }
        }
    }
}

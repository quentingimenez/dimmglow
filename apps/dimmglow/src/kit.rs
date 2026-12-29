//! What the installed memory allows.

use std::fmt;

use dimmglow_core::smbios::MemoryModule;

/// The kits on which someone saw the lighting change as asked, by part number.
const TESTED: [&str; 1] = ["F5-6000J3038F16G"];

#[derive(Debug, PartialEq, Eq)]
pub enum KitError {
    NoGskill,
    /// Memory that nobody confirmed, by maker and part number.
    Untested(String),
}

impl fmt::Display for KitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoGskill => write!(f, "no G.SKILL memory found, the SMBus was left alone"),
            Self::Untested(memory) => write!(
                f,
                "nobody has confirmed that DimmGlow works with {memory}. \
                 To try it anyway, add --accept-untested"
            ),
        }
    }
}

impl std::error::Error for KitError {}

/// Refuses to touch the bus of a machine without G.SKILL memory.
pub fn require_gskill(modules: &[MemoryModule]) -> Result<(), KitError> {
    if modules.iter().any(MemoryModule::is_gskill) {
        Ok(())
    } else {
        Err(KitError::NoGskill)
    }
}

/// Refuses to change the lighting when some of the memory is not among the `tested` part numbers.
pub fn require_tested(modules: &[MemoryModule]) -> Result<(), KitError> {
    first_untested(modules, &TESTED).map_or(Ok(()), |memory| Err(KitError::Untested(memory)))
}

fn first_untested(modules: &[MemoryModule], tested: &[&str]) -> Option<String> {
    modules
        .iter()
        .find(|module| !(module.is_gskill() && tested.contains(&module.part_number.as_str())))
        .map(|module| format!("{} {}", module.manufacturer, module.part_number))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module(manufacturer: &str, part_number: &str) -> MemoryModule {
        MemoryModule {
            bank: "BANK 0".into(),
            slot: "DIMM 1".into(),
            manufacturer: manufacturer.into(),
            part_number: part_number.into(),
        }
    }

    #[test]
    fn the_bus_is_only_for_gskill_memory() {
        assert_eq!(require_gskill(&[]), Err(KitError::NoGskill));
        assert_eq!(
            require_gskill(&[module("Corsair", "X")]),
            Err(KitError::NoGskill)
        );
        assert_eq!(
            require_gskill(&[module("Corsair", "X"), module("G Skill Intl", "Y")]),
            Ok(())
        );
    }

    #[test]
    fn every_module_has_to_be_tested() {
        let known = module("G Skill Intl", "F5-A");
        let tested = ["F5-A"];
        assert_eq!(
            first_untested(&[known.clone(), known.clone()], &tested),
            None
        );
        let unknown = module("G Skill Intl", "F5-B");
        assert_eq!(
            first_untested(&[known.clone(), unknown], &tested),
            Some("G Skill Intl F5-B".into())
        );
        let other_maker = module("Corsair", "F5-A");
        assert_eq!(
            first_untested(&[known, other_maker], &tested),
            Some("Corsair F5-A".into())
        );
    }

    #[test]
    fn a_confirmed_kit_needs_no_flag() {
        let module = module("G Skill Intl", "F5-6000J3038F16G");
        assert_eq!(require_tested(&[module.clone(), module]), Ok(()));
    }

    #[test]
    fn untested_memory_needs_a_flag() {
        let error = require_tested(&[module("G Skill Intl", "F5-B")]).unwrap_err();
        assert_eq!(
            error.to_string(),
            "nobody has confirmed that DimmGlow works with G Skill Intl F5-B. \
             To try it anyway, add --accept-untested"
        );
        assert_eq!(require_tested(&[]), Ok(()));
        assert!(KitError::NoGskill.to_string().contains("no G.SKILL memory"));
    }
}

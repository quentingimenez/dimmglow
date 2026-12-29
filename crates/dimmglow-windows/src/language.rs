//! The language of the user.

use windows::Win32::Globalization::GetUserDefaultUILanguage;

/// The number that Windows gives to French, whatever the country.
const FRENCH: u16 = 0x0C;

pub fn is_french() -> bool {
    // SAFETY: the function takes nothing and only gives a number.
    is_french_id(unsafe { GetUserDefaultUILanguage() })
}

/// The lower ten bits are the language, the others the country.
fn is_french_id(language: u16) -> bool {
    language & 0x3FF == FRENCH
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn french_is_known_in_every_country() {
        for (name, id) in [("fr-FR", 0x040C), ("fr-CA", 0x0C0C), ("fr-CH", 0x100C)] {
            assert!(is_french_id(id), "{name}");
        }
        for (name, id) in [("en-US", 0x0409), ("de-DE", 0x0407), ("it-IT", 0x0410)] {
            assert!(!is_french_id(id), "{name}");
        }
    }
}

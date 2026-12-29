//! The effects that a lighting controller plays by itself.

use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Color {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl Color {
    pub const BLACK: Self = Self {
        red: 0,
        green: 0,
        blue: 0,
    };
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidColor(String);

impl fmt::Display for InvalidColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` is not a colour such as ff8000", self.0)
    }
}

impl std::error::Error for InvalidColor {}

impl FromStr for Color {
    type Err = InvalidColor;

    /// Reads `rrggbb`, with or without `#` in front.
    fn from_str(text: &str) -> Result<Self, InvalidColor> {
        let digits = text.strip_prefix('#').unwrap_or(text);
        // `from_str_radix` also takes a sign, which is no digit of a colour.
        if digits.len() == 6
            && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
            && let Ok(number) = u32::from_str_radix(digits, 16)
        {
            let [_, red, green, blue] = number.to_be_bytes();
            return Ok(Self { red, green, blue });
        }
        Err(InvalidColor(text.into()))
    }
}

/// An effect, whose number is the one of the mode register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum Mode {
    Off = 0,
    Static = 1,
    Breathing = 2,
    Flashing = 3,
    SpectrumCycle = 4,
    Rainbow = 5,
    SpectrumBreathing = 6,
    ChaseFade = 7,
    SpectrumChaseFade = 8,
    Chase = 9,
    SpectrumChase = 10,
    SpectrumWave = 11,
    RainbowPulseChase = 12,
    RandomFlicker = 13,
    DoubleFade = 14,
}

impl Mode {
    pub const ALL: [Self; 15] = [
        Self::Off,
        Self::Static,
        Self::Breathing,
        Self::Flashing,
        Self::SpectrumCycle,
        Self::Rainbow,
        Self::SpectrumBreathing,
        Self::ChaseFade,
        Self::SpectrumChaseFade,
        Self::Chase,
        Self::SpectrumChase,
        Self::SpectrumWave,
        Self::RainbowPulseChase,
        Self::RandomFlicker,
        Self::DoubleFade,
    ];

    pub fn from_number(number: u8) -> Option<Self> {
        Self::ALL.get(usize::from(number)).copied()
    }

    pub fn number(self) -> u8 {
        self as u8
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Static => "static",
            Self::Breathing => "breathing",
            Self::Flashing => "flashing",
            Self::SpectrumCycle => "spectrum-cycle",
            Self::Rainbow => "rainbow",
            Self::SpectrumBreathing => "spectrum-breathing",
            Self::ChaseFade => "chase-fade",
            Self::SpectrumChaseFade => "spectrum-chase-fade",
            Self::Chase => "chase",
            Self::SpectrumChase => "spectrum-chase",
            Self::SpectrumWave => "spectrum-wave",
            Self::RainbowPulseChase => "rainbow-pulse-chase",
            Self::RandomFlicker => "random-flicker",
            Self::DoubleFade => "double-fade",
        }
    }

    /// Whether the effect shows chosen colours, instead of its own.
    pub fn has_colors(self) -> bool {
        matches!(
            self,
            Self::Static | Self::Breathing | Self::Flashing | Self::ChaseFade | Self::Chase
        )
    }

    pub fn has_direction(self) -> bool {
        matches!(
            self,
            Self::Rainbow
                | Self::ChaseFade
                | Self::SpectrumChaseFade
                | Self::Chase
                | Self::SpectrumChase
                | Self::SpectrumWave
                | Self::RainbowPulseChase
        )
    }

    pub fn has_speed(self) -> bool {
        !matches!(self, Self::Off | Self::Static)
    }
}

/// A speed, whose number is the one of the speed register.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum Speed {
    Fastest = 0,
    Fast = 1,
    #[default]
    Normal = 2,
    Slow = 3,
    Slowest = 4,
}

impl Speed {
    /// From the slowest to the fastest.
    pub const ALL: [Self; 5] = [
        Self::Slowest,
        Self::Slow,
        Self::Normal,
        Self::Fast,
        Self::Fastest,
    ];

    pub fn from_number(number: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|&speed| speed as u8 == number)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectError {
    MissingColor(Mode),
    UnusedColor(Mode),
    UnusedSpeed(Mode),
    UnusedDirection(Mode),
}

impl fmt::Display for EffectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingColor(mode) => {
                write!(f, "`{}` needs a colour, such as ff8000", mode.name())
            }
            Self::UnusedColor(mode) => write!(f, "`{}` chooses its own colours", mode.name()),
            Self::UnusedSpeed(mode) => write!(f, "`{}` has no speed", mode.name()),
            Self::UnusedDirection(mode) => write!(f, "`{}` has no direction", mode.name()),
        }
    }
}

impl std::error::Error for EffectError {}

/// An effect with settings that make sense for it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "Settings")
)]
pub struct Effect {
    mode: Mode,
    speed: Speed,
    reverse: bool,
    /// None, one for all LEDs, or one per LED.
    colors: Vec<Color>,
}

/// An [`Effect`] from another process, before anything is known about it.
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
struct Settings {
    mode: Mode,
    speed: Speed,
    reverse: bool,
    colors: Vec<Color>,
}

#[cfg(feature = "serde")]
impl TryFrom<Settings> for Effect {
    type Error = EffectError;

    fn try_from(settings: Settings) -> Result<Self, EffectError> {
        // An effect without a speed carries the normal one.
        let speed = Some(settings.speed)
            .filter(|&speed| settings.mode.has_speed() || speed != Speed::default());
        Self::new(settings.mode, settings.colors, speed, settings.reverse)
    }
}

impl Effect {
    /// Without a speed, the effect plays at the normal one.
    pub fn new(
        mode: Mode,
        colors: Vec<Color>,
        speed: Option<Speed>,
        reverse: bool,
    ) -> Result<Self, EffectError> {
        if mode.has_colors() && colors.is_empty() {
            return Err(EffectError::MissingColor(mode));
        }
        if !mode.has_colors() && !colors.is_empty() {
            return Err(EffectError::UnusedColor(mode));
        }
        if !mode.has_speed() && speed.is_some() {
            return Err(EffectError::UnusedSpeed(mode));
        }
        if !mode.has_direction() && reverse {
            return Err(EffectError::UnusedDirection(mode));
        }
        Ok(Self {
            mode,
            speed: speed.unwrap_or_default(),
            reverse,
            colors,
        })
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn speed(&self) -> Speed {
        self.speed
    }

    pub fn reverse(&self) -> bool {
        self.reverse
    }

    /// The colour of each of `count` LEDs, or `None` when the effect has another number of them.
    pub fn colors_for(&self, count: u8) -> Option<Vec<Color>> {
        let count = usize::from(count);
        match self.colors[..] {
            [] => Some(Vec::new()),
            [color] => Some(vec![color; count]),
            _ => (self.colors.len() == count).then(|| self.colors.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const RED: Color = Color {
        red: 255,
        green: 0,
        blue: 0,
    };
    const BLUE: Color = Color {
        red: 0,
        green: 0,
        blue: 255,
    };

    #[test]
    fn reads_colors() {
        assert_eq!("ff0000".parse(), Ok(RED));
        assert_eq!("#0000FF".parse(), Ok(BLUE));
        assert_eq!(
            "102030".parse(),
            Ok(Color {
                red: 0x10,
                green: 0x20,
                blue: 0x30
            })
        );
        for wrong in [
            "", "#", "ff000", "ff00000", "+f0000", "gg0000", "##ff0000", "red", "ééé",
        ] {
            assert_eq!(wrong.parse::<Color>(), Err(InvalidColor(wrong.into())));
        }
        assert_eq!(
            InvalidColor("red".into()).to_string(),
            "`red` is not a colour such as ff8000"
        );
    }

    #[test]
    fn modes_go_by_their_number() {
        for (number, mode) in (0..).zip(Mode::ALL) {
            assert_eq!(mode.number(), number);
            assert_eq!(Mode::from_number(number), Some(mode));
        }
        assert_eq!(Mode::from_number(15), None);
        assert_eq!(Mode::Rainbow.number(), 5);
    }

    #[test]
    fn mode_names_are_all_different() {
        let names: std::collections::BTreeSet<_> = Mode::ALL.map(Mode::name).into();
        assert_eq!(names.len(), 15);
        assert!(names.contains("spectrum-wave"));
    }

    #[test]
    fn a_setting_without_a_meaning_is_refused() {
        let new = |mode, colors: &[Color], speed, reverse| {
            Effect::new(mode, colors.to_vec(), speed, reverse).map(|_| ())
        };
        assert_eq!(
            new(Mode::Static, &[], None, false),
            Err(EffectError::MissingColor(Mode::Static))
        );
        assert_eq!(
            new(Mode::Rainbow, &[RED], None, false),
            Err(EffectError::UnusedColor(Mode::Rainbow))
        );
        assert_eq!(
            new(Mode::Static, &[RED], Some(Speed::Fast), false),
            Err(EffectError::UnusedSpeed(Mode::Static))
        );
        assert_eq!(
            new(Mode::Breathing, &[RED], None, true),
            Err(EffectError::UnusedDirection(Mode::Breathing))
        );
        assert_eq!(new(Mode::Off, &[], None, false), Ok(()));
        assert_eq!(new(Mode::Static, &[RED], None, false), Ok(()));
        assert_eq!(new(Mode::Chase, &[RED], Some(Speed::Fast), true), Ok(()));
        assert_eq!(new(Mode::Rainbow, &[], Some(Speed::Slow), true), Ok(()));
    }

    #[test]
    fn keeps_its_settings() {
        let effect = Effect::new(Mode::Rainbow, vec![], Some(Speed::Slowest), true).unwrap();
        assert_eq!(
            (effect.mode(), effect.speed(), effect.reverse()),
            (Mode::Rainbow, Speed::Slowest, true)
        );
        let effect = Effect::new(Mode::Rainbow, vec![], None, false).unwrap();
        assert_eq!((effect.speed(), effect.reverse()), (Speed::Normal, false));
    }

    #[test]
    fn colors_are_for_all_leds_or_for_each() {
        let colors = |list: &[Color], count| {
            Effect::new(Mode::Static, list.to_vec(), None, false)
                .unwrap()
                .colors_for(count)
        };
        assert_eq!(colors(&[RED], 3), Some(vec![RED; 3]));
        assert_eq!(colors(&[RED, BLUE], 2), Some(vec![RED, BLUE]));
        assert_eq!(colors(&[RED, BLUE], 3), None);
        assert_eq!(
            Effect::new(Mode::Off, vec![], None, false)
                .unwrap()
                .colors_for(3),
            Some(vec![])
        );
    }

    #[test]
    fn errors_name_the_effect() {
        assert_eq!(
            EffectError::MissingColor(Mode::Static).to_string(),
            "`static` needs a colour, such as ff8000"
        );
        assert_eq!(
            EffectError::UnusedColor(Mode::Rainbow).to_string(),
            "`rainbow` chooses its own colours"
        );
        assert_eq!(
            EffectError::UnusedSpeed(Mode::Off).to_string(),
            "`off` has no speed"
        );
        assert_eq!(
            EffectError::UnusedDirection(Mode::Off).to_string(),
            "`off` has no direction"
        );
    }

    proptest! {
        #[test]
        fn any_color_survives_a_round_trip(red: u8, green: u8, blue: u8) {
            let color = Color { red, green, blue };
            prop_assert_eq!(format!("{red:02x}{green:02X}{blue:02x}").parse(), Ok(color));
        }

        #[test]
        fn any_text_is_read_without_panic(text: String) {
            let _ = text.parse::<Color>();
        }
    }
}

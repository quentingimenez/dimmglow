//! The words of the window.

use dimmglow_core::effect::{Color, Mode};
use dimmglow_core::live::LiveMode;

use crate::machine::Blocked;
use crate::model::Notice;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    French,
}

impl Language {
    /// From the name that a system gives to a language, such as `fr_FR.UTF-8` or `fr-CA`.
    pub fn from_tag(tag: &str) -> Self {
        match tag.split(['_', '-', '.', '@']).next() {
            Some("fr") => Self::French,
            _ => Self::English,
        }
    }

    /// From the variables of a Unix system: the first one that says something wins.
    pub fn from_variables(variable: impl FnMut(&str) -> Option<String>) -> Self {
        let mut tags = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(variable);
        Self::from_tag(&tags.find(|tag| !tag.is_empty()).unwrap_or_default())
    }

    pub fn texts(self) -> &'static Texts {
        match self {
            Self::English => &ENGLISH,
            Self::French => &FRENCH,
        }
    }
}

pub struct Texts {
    pub explain: &'static str,
    pub color: &'static str,
    pub multicolor: &'static str,
    pub other_color: &'static str,
    /// Names of [`SWATCHES`].
    pub swatches: [&'static str; SWATCHES.len()],
    pub same_color: &'static str,
    pub each_led: &'static str,
    pub paint: &'static str,
    pub brightness: &'static str,
    pub speed: &'static str,
    pub slow: &'static str,
    pub fast: &'static str,
    pub direction: &'static str,
    pub up: &'static str,
    pub down: &'static str,
    pub off: &'static str,
    pub module: &'static str,
    pub all_modules: &'static str,
    pub one_module: &'static str,
    /// After a number.
    pub some_modules: &'static str,
    pub no_module: &'static str,
    pub try_it: &'static str,
    pub save: &'static str,
    pub preview: &'static str,
    pub sending: &'static str,
    pub tried: &'static str,
    pub saved: &'static str,
    pub rival: &'static str,
    pub rival_help: &'static str,
    pub failed: &'static str,
    pub retry: &'static str,
    pub untested: &'static str,
    pub untested_help: &'static str,
    pub try_one: &'static str,
    pub looking: &'static str,
    pub no_driver: &'static str,
    pub no_driver_help: &'static str,
    pub no_driver_note: &'static str,
    pub get_driver: &'static str,
    pub no_rights: &'static str,
    pub no_rights_help: &'static str,
    pub no_gskill: &'static str,
    pub no_gskill_help: &'static str,
    pub no_lighting: &'static str,
    pub no_lighting_help: &'static str,
    pub no_access: &'static str,
    pub look_again: &'static str,
    pub tab_chip: &'static str,
    pub tab_pc: &'static str,
    pub explain_pc: &'static str,
    pub all_live: &'static str,
    pub together: &'static str,
    pub from: &'static str,
    pub to: &'static str,
    pub cold: &'static str,
    pub hot: &'static str,
    /// Before a temperature.
    pub processor: &'static str,
    pub sensitivity: &'static str,
    pub low: &'static str,
    pub high: &'static str,
    pub source: &'static str,
    pub all_sound: &'static str,
    pub silent: &'static str,
    pub closed: &'static str,
    /// After the name of a program.
    pub waiting: &'static str,
    pub audio_note: &'static str,
    pub at_login: &'static str,
    pub start: &'static str,
    pub stop: &'static str,
    pub running: &'static str,
    kind: fn(Mode) -> &'static str,
    live: fn(LiveMode) -> &'static str,
}

/// The colours that are one click away.
pub const SWATCHES: [Color; 7] = [
    rgb(0xFF, 0xFF, 0xFF),
    rgb(0xFF, 0x00, 0x00),
    rgb(0xFF, 0x6A, 0x00),
    rgb(0x00, 0xC8, 0x53),
    rgb(0x00, 0xB8, 0xFF),
    rgb(0x1F, 0x3B, 0xFF),
    rgb(0xA1, 0x00, 0xFF),
];

const fn rgb(red: u8, green: u8, blue: u8) -> Color {
    Color { red, green, blue }
}

impl Texts {
    /// The name of an effect. The multicolour variants have the one of the plain effect.
    pub fn kind(&self, kind: Mode) -> &'static str {
        (self.kind)(kind)
    }

    pub fn live(&self, kind: LiveMode) -> &'static str {
        (self.live)(kind)
    }

    pub fn notice(&self, notice: Notice) -> &'static str {
        match notice {
            Notice::Preview => self.preview,
            Notice::NoModule => self.no_module,
            Notice::Sending => self.sending,
            Notice::Tried => self.tried,
            Notice::Saved => self.saved,
            Notice::Running => self.running,
        }
    }

    /// Which modules the next change is for.
    pub fn picked(&self, picked: usize, all: usize) -> String {
        match picked {
            0 => self.no_module.into(),
            _ if picked == all => self.all_modules.into(),
            1 => self.one_module.into(),
            _ => format!("{picked} {}", self.some_modules),
        }
    }

    /// Why there is nothing to show, then what to do about it.
    pub fn blocked<'a>(&self, blocked: &'a Blocked) -> (&'static str, &'a str) {
        match blocked {
            Blocked::NoDriver => (self.no_driver, self.no_driver_help),
            Blocked::NoRights => (self.no_rights, self.no_rights_help),
            Blocked::NoGskill => (self.no_gskill, self.no_gskill_help),
            Blocked::NoLighting => (self.no_lighting, self.no_lighting_help),
            Blocked::Other(why) => (self.no_access, why),
        }
    }
}

static ENGLISH: Texts = Texts {
    explain: "The memory plays the effect by itself. DimmGlow can be closed.",
    color: "Colour",
    multicolor: "Multicolour",
    other_color: "Other colour",
    swatches: [
        "White",
        "Red",
        "Orange",
        "Green",
        "Light blue",
        "Blue",
        "Purple",
    ],
    same_color: "Same everywhere",
    each_led: "LED by LED",
    paint: "Pick a colour, then click the LEDs.",
    brightness: "Brightness",
    speed: "Speed",
    slow: "Slow",
    fast: "Fast",
    direction: "Direction",
    up: "Upwards",
    down: "Downwards",
    off: "The LEDs stay off, even after the PC has been shut down.",
    module: "Module",
    all_modules: "All the modules change.",
    one_module: "One module changes, the others keep their effect.",
    some_modules: "modules change, the others keep their effect.",
    no_module: "Pick at least one module.",
    try_it: "Try",
    save: "Save",
    preview: "Preview only, the memory has not changed.",
    sending: "Sending to the memory…",
    tried: "On trial: forgotten when the PC is off.",
    saved: "Saved in the memory.",
    rival: "Another program took the lighting back",
    rival_help: "Your setting was overwritten and nothing is saved. Close the other RGB tool, or \
                 remove the memory from it.",
    failed: "The memory did not take the setting",
    retry: "Try again",
    untested: "Nobody has tried this memory yet",
    untested_help: "Start with a trial on one module: it is forgotten when the PC is off.",
    try_one: "Try on one module",
    looking: "Looking for the memory…",
    no_driver: "PawnIO is missing, the driver that gives access to the memory",
    no_driver_help: "Windows does not let a program talk to the memory directly. Install PawnIO, \
                     then come back here.",
    no_driver_note: "Some anti-cheat programs refuse it. A saved effect stays if you remove \
                     PawnIO afterwards.",
    get_driver: "Open the PawnIO website",
    no_rights: "DimmGlow needs administrator rights",
    no_rights_help: "The system only lets an administrator talk to the memory. Check again, or start \
                     DimmGlow again, then accept its request.",
    no_gskill: "There is no G.SKILL memory in this PC",
    no_gskill_help: "DimmGlow only changes the lighting of G.SKILL memory, and left the rest alone.",
    no_lighting: "This memory has no lighting that DimmGlow knows",
    no_lighting_help: "It works with the ENE lighting controllers of G.SKILL memory. If your memory \
                       lights up, tell us on GitHub.",
    no_access: "DimmGlow has no access to the memory",
    look_again: "Check again",
    tab_chip: "On its own",
    tab_pc: "Animated by the PC",
    explain_pc: "DimmGlow stays open without a window and keeps sending colours.",
    all_live: "The effect moves from one module to the next.",
    together: "All the modules react together.",
    from: "From",
    to: "To",
    cold: "Cold, 40 °C",
    hot: "Hot, 85 °C",
    processor: "Processor:",
    sensitivity: "Sensitivity",
    low: "Low",
    high: "High",
    source: "Sound to follow",
    all_sound: "All the sound of the PC",
    silent: "silent",
    closed: "closed",
    waiting: "is closed. The LEDs will light up when it returns.",
    audio_note: "The sound is neither recorded nor sent.",
    at_login: "Start again when I sign in",
    start: "Start",
    stop: "Stop",
    running: "Running. You can close this window.",
    kind: |kind| match kind {
        Mode::Off => "Off",
        Mode::Static => "Static",
        Mode::Breathing | Mode::SpectrumBreathing => "Breathing",
        Mode::Flashing => "Flashing",
        Mode::SpectrumCycle => "Colour cycle",
        Mode::Rainbow => "Rainbow",
        Mode::SpectrumWave => "Wave",
        Mode::Chase | Mode::SpectrumChase => "Chase",
        Mode::ChaseFade | Mode::SpectrumChaseFade => "Fading chase",
        Mode::RainbowPulseChase => "Pulsing rainbow",
        Mode::RandomFlicker => "Flicker",
        Mode::DoubleFade => "Double fade",
    },
    live: |kind| match kind {
        LiveMode::Rainbow => "Continuous rainbow",
        LiveMode::Wave => "Continuous wave",
        LiveMode::Gradient => "Moving gradient",
        LiveMode::Audio => "Sound",
        LiveMode::Temperature => "Temperature",
    },
};

static FRENCH: Texts = Texts {
    explain: "Les barrettes jouent l'effet toutes seules. DimmGlow peut être fermé.",
    color: "Couleur",
    multicolor: "Multicolore",
    other_color: "Autre couleur",
    swatches: [
        "Blanc",
        "Rouge",
        "Orange",
        "Vert",
        "Bleu clair",
        "Bleu",
        "Violet",
    ],
    same_color: "La même partout",
    each_led: "LED par LED",
    paint: "Choisis une couleur, puis clique sur les LED.",
    brightness: "Luminosité",
    speed: "Vitesse",
    slow: "Lente",
    fast: "Rapide",
    direction: "Sens",
    up: "Vers le haut",
    down: "Vers le bas",
    off: "Les LED restent éteintes, même après un arrêt du PC.",
    module: "Barrette",
    all_modules: "Toutes les barrettes changent.",
    one_module: "Une seule barrette change, les autres gardent leur effet.",
    some_modules: "barrettes changent, les autres gardent leur effet.",
    no_module: "Choisis au moins une barrette.",
    try_it: "Essayer",
    save: "Enregistrer",
    preview: "Aperçu seulement, les barrettes n'ont pas changé.",
    sending: "Envoi aux barrettes…",
    tried: "À l'essai : oublié quand le PC est éteint.",
    saved: "Enregistré dans les barrettes.",
    rival: "Un autre programme a repris l'éclairage",
    rival_help: "Ton réglage a été écrasé, rien n'est enregistré. Ferme l'autre outil RGB ou \
                 retire-lui la RAM.",
    failed: "Les barrettes n'ont pas pris le réglage",
    retry: "Réessayer",
    untested: "Personne n'a encore essayé ces barrettes",
    untested_help: "Commence par un essai sur une seule : il s'oublie quand le PC est éteint.",
    try_one: "Essayer sur une seule",
    looking: "Recherche des barrettes…",
    no_driver: "Il manque PawnIO, le pilote qui donne accès aux barrettes",
    no_driver_help: "Windows ne laisse pas un programme parler directement à la mémoire. Installe \
                     PawnIO, puis reviens ici.",
    no_driver_note: "Certains anti-triche le refusent. Un effet enregistré reste en place si tu le \
                     désinstalles ensuite.",
    get_driver: "Ouvrir le site de PawnIO",
    no_rights: "DimmGlow a besoin des droits d'administrateur",
    no_rights_help: "Le système ne laisse que les administrateurs parler à la mémoire. Vérifie à \
                     nouveau, ou relance DimmGlow, puis accepte sa demande.",
    no_gskill: "Il n'y a pas de barrette G.SKILL dans ce PC",
    no_gskill_help: "DimmGlow ne change que l'éclairage des barrettes G.SKILL, et n'a pas touché au \
                     reste.",
    no_lighting: "DimmGlow ne connaît pas l'éclairage de ces barrettes",
    no_lighting_help: "Il fonctionne avec les puces ENE des barrettes G.SKILL. Si les tiennes \
                       s'allument, dis-le-nous sur GitHub.",
    no_access: "DimmGlow n'a pas accès aux barrettes",
    look_again: "Vérifier à nouveau",
    tab_chip: "Autonome",
    tab_pc: "Animé par le PC",
    explain_pc: "DimmGlow reste ouvert sans fenêtre et envoie les couleurs en continu.",
    all_live: "L'effet passe d'une barrette à l'autre.",
    together: "Toutes les barrettes réagissent ensemble.",
    from: "De",
    to: "À",
    cold: "Froid, 40 °C",
    hot: "Chaud, 85 °C",
    processor: "Processeur :",
    sensitivity: "Sensibilité",
    low: "Faible",
    high: "Forte",
    source: "Son à suivre",
    all_sound: "Tout le son du PC",
    silent: "muette",
    closed: "fermée",
    waiting: "est fermée. Les LED s'allumeront à son retour.",
    audio_note: "Le son n'est ni enregistré, ni envoyé.",
    at_login: "Relancer à l'ouverture de session",
    start: "Démarrer",
    stop: "Arrêter",
    running: "En marche. Tu peux fermer cette fenêtre.",
    kind: |kind| match kind {
        Mode::Off => "Éteint",
        Mode::Static => "Fixe",
        Mode::Breathing | Mode::SpectrumBreathing => "Respiration",
        Mode::Flashing => "Clignotement",
        Mode::SpectrumCycle => "Cycle de couleurs",
        Mode::Rainbow => "Arc-en-ciel",
        Mode::SpectrumWave => "Vague",
        Mode::Chase | Mode::SpectrumChase => "Poursuite",
        Mode::ChaseFade | Mode::SpectrumChaseFade => "Poursuite fondue",
        Mode::RainbowPulseChase => "Arc-en-ciel pulsé",
        Mode::RandomFlicker => "Scintillement",
        Mode::DoubleFade => "Double fondu",
    },
    live: |kind| match kind {
        LiveMode::Rainbow => "Arc-en-ciel continu",
        LiveMode::Wave => "Vague continue",
        LiveMode::Gradient => "Dégradé animé",
        LiveMode::Audio => "Son",
        LiveMode::Temperature => "Température",
    },
};

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::model::KINDS;

    #[test]
    fn french_systems_get_french() {
        for french in ["fr", "fr_FR.UTF-8", "fr-CA", "fr_BE@euro"] {
            assert_eq!(Language::from_tag(french), Language::French, "{french}");
        }
        for other in ["", "C", "en_US.UTF-8", "de_DE", "frp", "POSIX"] {
            assert_eq!(Language::from_tag(other), Language::English, "{other}");
        }
        assert_eq!(Language::French.texts().save, "Enregistrer");
        assert_eq!(Language::English.texts().save, "Save");
    }

    #[test]
    fn the_first_variable_that_says_something_wins() {
        let language = |all: Option<&str>, lang: Option<&str>| {
            Language::from_variables(|name| {
                let value = match name {
                    "LC_ALL" => all,
                    "LANG" => lang,
                    _ => None,
                };
                value.map(Into::into)
            })
        };
        assert_eq!(language(None, Some("fr_FR.UTF-8")), Language::French);
        assert_eq!(language(Some(""), Some("fr_FR.UTF-8")), Language::French);
        assert_eq!(language(Some("C"), Some("fr_FR.UTF-8")), Language::English);
        assert_eq!(language(Some("fr"), Some("en_US")), Language::French);
        assert_eq!(language(None, None), Language::English);
    }

    #[test]
    fn every_effect_of_the_list_has_its_own_name() {
        for language in [Language::English, Language::French] {
            let texts = language.texts();
            let names: HashSet<&str> = KINDS.map(|kind| texts.kind(kind)).into();
            assert_eq!(names.len(), KINDS.len());
            let live: HashSet<&str> = LiveMode::ALL.map(|kind| texts.live(kind)).into();
            assert_eq!(live.len(), 5);
            assert!(live.is_disjoint(&names), "both lists name another effect");
        }
    }

    #[test]
    fn tells_which_modules_change() {
        let texts = &ENGLISH;
        assert_eq!(texts.picked(4, 4), "All the modules change.");
        assert_eq!(texts.picked(1, 1), "All the modules change.");
        assert!(texts.picked(1, 4).starts_with("One module changes"));
        assert!(texts.picked(3, 4).starts_with("3 modules change"));
        assert_eq!(texts.picked(0, 4), texts.no_module);
    }

    #[test]
    fn every_situation_has_its_own_words() {
        let notices = [
            Notice::Preview,
            Notice::NoModule,
            Notice::Sending,
            Notice::Tried,
            Notice::Saved,
            Notice::Running,
        ];
        let words: HashSet<&str> = notices.map(|notice| ENGLISH.notice(notice)).into();
        assert_eq!(words.len(), 6);
        let other = Blocked::Other("no luck".into());
        assert_eq!(ENGLISH.blocked(&other), (ENGLISH.no_access, "no luck"));
        let blocked = [
            Blocked::NoDriver,
            Blocked::NoRights,
            Blocked::NoGskill,
            Blocked::NoLighting,
        ];
        let titles: HashSet<&str> = blocked.iter().map(|why| ENGLISH.blocked(why).0).collect();
        assert_eq!(titles.len(), 4);
    }
}

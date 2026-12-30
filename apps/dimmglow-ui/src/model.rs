//! What the window shows, apart from any drawing.

use dimmglow_core::bus::Address;
use dimmglow_core::effect::{Color, Effect, Mode, Speed};
use dimmglow_core::ene::{Controller, Storage};

use dimmglow_live::control::State;

use crate::clock::Clock;
use crate::live::Live;
use crate::machine::{Blocked, Change, Failure, Job, Report};
use crate::preview::{LAG, counts};

/// The seconds between two readings of the steps, and after no module answered.
const PAUSE: f64 = 1.0;
const LONG_PAUSE: f64 = 10.0;

/// The seconds between a click and the start of the effect on the first module, before a change
/// tells the real ones.
const DELAY: f64 = 0.3;

/// The effects of the list. The multicolour ones are a colour of the plain ones there.
pub const KINDS: [Mode; 12] = [
    Mode::Off,
    Mode::Static,
    Mode::Breathing,
    Mode::Flashing,
    Mode::SpectrumCycle,
    Mode::Rainbow,
    Mode::SpectrumWave,
    Mode::Chase,
    Mode::ChaseFade,
    Mode::RainbowPulseChase,
    Mode::RandomFlicker,
    Mode::DoubleFade,
];

/// The multicolour variant of an effect.
pub fn multicolor(kind: Mode) -> Option<Mode> {
    match kind {
        Mode::Breathing => Some(Mode::SpectrumBreathing),
        Mode::Chase => Some(Mode::SpectrumChase),
        Mode::ChaseFade => Some(Mode::SpectrumChaseFade),
        _ => None,
    }
}

/// The settings that the user chose. Each effect finds its own again after another one.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    /// One of [`KINDS`].
    pub kind: Mode,
    pub multicolor: bool,
    pub color: Color,
    /// Whether each LED has its own colour in `painted`, for the static effect.
    pub each_led: bool,
    /// The colours of each module, from its first LED.
    pub painted: Vec<Vec<Color>>,
    /// From 10 to 100.
    pub brightness: u8,
    pub speed: Speed,
    pub reverse: bool,
}

impl Choice {
    fn new() -> Self {
        Self {
            kind: Mode::Rainbow,
            multicolor: false,
            color: Color {
                red: 255,
                green: 0,
                blue: 0,
            },
            each_led: false,
            painted: Vec::new(),
            brightness: 100,
            speed: Speed::Normal,
            reverse: false,
        }
    }

    /// The effect to send, whether the chip knows it by its plain or its multicolour name.
    pub fn mode(&self) -> Mode {
        multicolor(self.kind)
            .filter(|_| self.multicolor)
            .unwrap_or(self.kind)
    }

    pub fn paints(&self) -> bool {
        self.kind == Mode::Static && self.each_led
    }

    /// The effect of a module.
    pub fn effect(&self, module: usize) -> Effect {
        self.effect_of(self.mode(), module)
    }

    /// What `kind` would look like in the list, with the other settings unchanged.
    pub fn sample(&self, kind: Mode) -> Effect {
        let choice = Self {
            kind,
            each_led: false,
            ..self.clone()
        };
        choice.effect(0)
    }

    fn effect_of(&self, mode: Mode, module: usize) -> Effect {
        let colors = match self.painted.get(module) {
            _ if !mode.has_colors() => Vec::new(),
            Some(painted) if self.paints() => painted.clone(),
            _ => vec![self.color],
        };
        Effect::new(
            mode,
            colors.into_iter().map(|color| self.dimmed(color)).collect(),
            mode.has_speed().then_some(self.speed),
            mode.has_direction() && self.reverse,
        )
        .expect("only the settings that the effect has")
    }

    fn dimmed(&self, color: Color) -> Color {
        let dim = |part: u8| {
            let part = (u16::from(part) * u16::from(self.brightness) + 50) / 100;
            u8::try_from(part).unwrap_or(u8::MAX)
        };
        Color {
            red: dim(color.red),
            green: dim(color.green),
            blue: dim(color.blue),
        }
    }

    /// Starts to paint the LEDs one by one, from the colour that all of them have.
    pub fn paint_each(&mut self) {
        for color in self.painted.iter_mut().flatten() {
            *color = self.color;
        }
        self.each_led = true;
    }

    /// Shows what the modules already play.
    fn follow(&mut self, modules: &[Module]) {
        let colors = |module: &Module, mode: Option<Mode>| {
            let effect = module.playing.as_ref()?;
            let wanted = mode.is_none_or(|mode| effect.mode() == mode);
            effect.colors_for(module.leds).filter(|_| wanted)
        };
        let first = |mode| {
            let found = modules.iter().filter_map(|module| colors(module, mode));
            found.flatten().next()
        };
        if let Some(color) = first(Some(Mode::Static)).or(first(None)) {
            self.color = color;
        }
        self.painted = modules
            .iter()
            .map(|module| {
                colors(module, Some(Mode::Static))
                    .unwrap_or_else(|| vec![self.color; module.leds.into()])
            })
            .collect();
        self.each_led = self.painted.iter().flatten().any(|&led| led != self.color);

        if let Some(effect) = modules.iter().find_map(|module| module.playing.as_ref()) {
            let mode = effect.mode();
            let plain = KINDS
                .into_iter()
                .find(|&kind| multicolor(kind) == Some(mode));
            self.kind = plain.unwrap_or(mode);
            self.multicolor = plain.is_some();
            self.reverse = effect.reverse();
            self.speed = effect.speed();
        }
    }
}

/// A memory module whose lighting DimmGlow can change.
#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    pub address: Address,
    pub leds: u8,
    double_fade: bool,
    /// Whether the next change is for it.
    pub picked: bool,
    /// What it plays, as far as DimmGlow knows.
    pub playing: Option<Effect>,
    /// How long it has played that effect, as far as DimmGlow knows.
    clock: Clock,
}

impl Module {
    fn new(controller: Controller, now: f64) -> Self {
        Self {
            address: controller.address,
            leds: controller.leds,
            double_fade: controller.double_fade,
            picked: true,
            playing: controller.effect(),
            clock: Clock::unknown(now),
        }
    }
}

/// The two kinds of effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    /// The memory plays them by itself.
    Chip,
    /// The PC animates them.
    Pc,
}

/// What the line next to the buttons says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    /// The memory does not play what the window shows.
    Preview,
    NoModule,
    Sending,
    Tried,
    Saved,
    /// The PC animates what the window shows.
    Running,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Screen {
    Looking,
    Blocked(Blocked),
    Ready,
}

/// What asks for the attention of the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Alert {
    Untested(String),
    Failed(Failure),
}

/// What tells how long a turn of an effect lasts.
fn pace(effect: &Effect) -> (Mode, Speed) {
    (effect.mode(), effect.speed())
}

#[derive(Debug)]
pub struct Model {
    pub screen: Screen,
    pub modules: Vec<Module>,
    pub choice: Choice,
    pub tab: Tab,
    pub live: Live,
    /// Whether a start or a stop of the effect of the PC is on its way.
    moving: bool,
    /// Why the effect of the PC does not play, when it should.
    live_failure: Option<Failure>,
    untested: Option<String>,
    /// Whether the user went on with untested memory, and it worked.
    accepted: bool,
    failure: Option<Failure>,
    /// What the last change was for, to try it again.
    last: Storage,
    /// The change on its way to the memory.
    sending: Option<Change>,
    /// When it left, and how long the modules take to start.
    sent: f64,
    delay: f64,
    /// What the last change did, until the user chooses something else.
    outcome: Option<Storage>,
    /// Whether an answer to [`Job::Listen`] or [`Job::Watch`] is on its way.
    listening: bool,
    /// When to listen to the modules again.
    next: f64,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            screen: Screen::Looking,
            modules: Vec::new(),
            choice: Choice::new(),
            tab: Tab::Chip,
            live: Live::default(),
            moving: false,
            live_failure: None,
            untested: None,
            accepted: false,
            failure: None,
            last: Storage::Temporary,
            sending: None,
            sent: 0.0,
            delay: DELAY,
            outcome: None,
            listening: false,
            next: 0.0,
        }
    }
}

impl Model {
    pub fn notice(&self) -> Notice {
        match self.outcome {
            _ if self.is_busy() => Notice::Sending,
            _ if self.tab == Tab::Pc && self.live.is_shown() => Notice::Running,
            _ if self.tab == Tab::Pc => Notice::Preview,
            Some(Storage::Temporary) => Notice::Tried,
            Some(Storage::Stored) => Notice::Saved,
            None if self.picked() == 0 => Notice::NoModule,
            None => Notice::Preview,
        }
    }

    pub fn alert(&self) -> Option<Alert> {
        let failure = match self.tab {
            Tab::Chip => &self.failure,
            Tab::Pc => &self.live_failure,
        };
        let failed = failure.clone().map(Alert::Failed);
        failed.or_else(|| self.untested.clone().map(Alert::Untested))
    }

    pub fn picked(&self) -> usize {
        self.modules.iter().filter(|module| module.picked).count()
    }

    /// Whether something is on its way to the memory.
    fn is_busy(&self) -> bool {
        self.sending.is_some() || self.moving
    }

    /// Whether the PC can start an effect.
    pub fn can_play(&self) -> bool {
        self.screen == Screen::Ready && !self.is_busy() && self.untested.is_none()
    }

    pub fn can_stop(&self) -> bool {
        self.screen == Screen::Ready && !self.is_busy() && self.live.is_playing()
    }

    pub fn play(&mut self) -> Option<Job> {
        if !self.can_play() {
            return None;
        }
        self.moving = true;
        self.live_failure = None;
        Some(Job::Play(self.live.wish(self.accepted)))
    }

    pub fn stop(&mut self) -> Option<Job> {
        if !self.can_stop() {
            return None;
        }
        self.moving = true;
        Some(Job::Stop)
    }

    /// Whether the buttons that change the memory work.
    pub fn can_change(&self) -> bool {
        self.screen == Screen::Ready
            && self.picked() > 0
            && !self.is_busy()
            && self.untested.is_none()
    }

    /// The effects that all the picked modules play.
    pub fn kinds(&self) -> impl Iterator<Item = Mode> {
        let mut picked = self.modules.iter().filter(|module| module.picked);
        let double_fade = self.picked() > 0 && picked.all(|module| module.double_fade);
        KINDS
            .into_iter()
            .filter(move |&kind| kind != Mode::DoubleFade || double_fade)
    }

    /// What a module shows in the window: the new effect, or its own one when it keeps it.
    pub fn shown(&self, module: usize) -> Option<Effect> {
        let state = self.modules.get(module)?;
        if state.picked {
            Some(self.choice.effect(module))
        } else {
            state.playing.clone()
        }
    }

    /// How long a module has played what it shows in the window, when it really plays it.
    pub fn played(&self, module: usize, now: f64) -> Option<f64> {
        let state = self.modules.get(module)?;
        let shown = self.shown(module)?;
        // One colour for all the LEDs is the same as that colour for each of them.
        let look = |effect: &Effect| {
            (
                pace(effect),
                effect.reverse(),
                effect.colors_for(state.leds),
            )
        };
        let same = |effect: &Effect| look(effect) == look(&shown);
        self.starting(state.address, now)
            .filter(|(effect, played)| *played >= 0.0 && same(effect))
            .map(|(_, played)| played)
            .or_else(|| {
                let playing = state.playing.as_ref()?;
                same(playing).then(|| state.clock.played(now))
            })
    }

    /// The effect on its way to a module, and for how long it should have played there. The memory
    /// only tells once it is sure that the effect stays.
    fn starting(&self, address: Address, now: f64) -> Option<(&Effect, f64)> {
        let mut effects = self.sending.iter().flat_map(|change| &change.effects);
        let place = effects.clone().position(|(to, _)| *to == address)?;
        let (_, effect) = effects.nth(place)?;
        Some((effect, now - self.sent - self.delay - LAG * place as f64))
    }

    /// Asks from time to time where the modules are in the effects that the window shows, or
    /// whether the PC still animates one.
    pub fn listen(&mut self, now: f64) -> Option<Job> {
        let busy = self.listening || self.is_busy();
        if busy || self.screen != Screen::Ready || now < self.next {
            return None;
        }
        if self.tab == Tab::Pc || self.live.is_playing() {
            self.listening = true;
            return Some(Job::Watch);
        }
        let real = (0..self.modules.len()).filter(|&module| self.played(module, now).is_some());
        let heard: Vec<Address> = real
            .map(|module| &self.modules[module])
            .filter(|module| !module.clock.is_lost())
            .filter(|module| module.playing.as_ref().is_some_and(|e| counts(e.mode())))
            .map(|module| module.address)
            .collect();
        self.listening = !heard.is_empty();
        self.listening.then_some(Job::Listen(heard))
    }

    /// The user chose something else.
    pub fn touch(&mut self) {
        self.outcome = None;
    }

    pub fn toggle(&mut self, module: usize) {
        if let Some(module) = self.modules.get_mut(module) {
            module.picked = !module.picked;
            self.touch();
        }
        self.stay_in_list();
    }

    /// Leaves an effect that one of the picked modules does not play.
    fn stay_in_list(&mut self) {
        if !self.kinds().any(|kind| kind == self.choice.kind) {
            self.choice.kind = Mode::Rainbow;
        }
    }

    /// Gives the chosen colour to an LED.
    pub fn paint(&mut self, module: usize, led: usize) {
        if !self.choice.paints() || !self.modules.get(module).is_some_and(|m| m.picked) {
            return;
        }
        let color = self.choice.color;
        let painted = self.choice.painted.get_mut(module);
        if let Some(led) = painted.and_then(|leds| leds.get_mut(led)) {
            *led = color;
            self.touch();
        }
    }

    pub fn look(&mut self) -> Job {
        self.screen = Screen::Looking;
        Job::Look
    }

    /// The change that the user asks for with a button.
    pub fn change(&mut self, storage: Storage, now: f64) -> Option<Job> {
        self.can_change().then(|| self.send(storage, false, now))
    }

    /// The first change of memory that nobody has tested: one module, and nothing stored.
    pub fn first_trial(&mut self, now: f64) -> Option<Job> {
        if self.untested.is_none() || self.is_busy() {
            return None;
        }
        // The effects of the PC are for all the modules at once.
        self.tab = Tab::Chip;
        for (i, module) in self.modules.iter_mut().enumerate() {
            module.picked = i == 0;
        }
        Some(self.send(Storage::Temporary, true, now))
    }

    /// Asks again for the change that failed.
    pub fn retry(&mut self, now: f64) -> Option<Job> {
        if self.untested.is_some() {
            self.first_trial(now)
        } else if self.tab == Tab::Pc {
            self.play()
        } else {
            self.change(self.last, now)
        }
    }

    fn send(&mut self, storage: Storage, accept_untested: bool, now: f64) -> Job {
        let picked = self.modules.iter().enumerate().filter(|(_, m)| m.picked);
        let change = Change {
            effects: picked
                .map(|(i, module)| (module.address, self.choice.effect(i)))
                .collect(),
            storage,
            accept_untested: accept_untested || self.accepted,
        };
        self.failure = None;
        self.last = storage;
        self.sending = Some(change.clone());
        self.sent = now;
        self.outcome = Some(storage);
        Job::Change(change)
    }

    /// Takes what the PC plays, at the time `since` 1970.
    fn know(&mut self, state: &State, since: f64) {
        self.live.know(state, since);
        if let Some(end) = &state.end {
            self.live_failure = Some(end.clone().into());
        }
    }

    /// Takes what came back from the memory at the time `now` of the window, which is `since`
    /// seconds after 1970.
    pub fn receive(&mut self, report: Report, now: f64, since: f64) {
        if std::mem::take(&mut self.listening) {
            // The answers come in the order of the jobs, so this one is not for the user.
            self.next = match report {
                Report::Heard(steps) if !steps.is_empty() => {
                    self.hear(&steps, now);
                    now + PAUSE
                }
                Report::Heard(_) => now + LONG_PAUSE,
                Report::Live(state) => {
                    self.know(&state, since);
                    now + PAUSE
                }
                // Asking again could show a password prompt that nobody expects.
                _ => f64::INFINITY,
            };
            return;
        }
        match report {
            Report::Found {
                controllers,
                untested,
                live,
            } => {
                // The answer to a stop leaves the choices as they are.
                let stopped = std::mem::take(&mut self.moving);
                self.know(&live, since);
                let before = std::mem::take(&mut self.modules);
                self.modules = controllers
                    .into_iter()
                    .map(|controller| Module::new(controller, now))
                    .collect();
                if stopped {
                    for module in &mut self.modules {
                        let same = before.iter().find(|m| m.address == module.address);
                        module.picked = same.is_none_or(|m| m.picked);
                    }
                } else {
                    self.choice.follow(&self.modules);
                    if self.live.is_playing() || self.live_failure.is_some() {
                        self.tab = Tab::Pc;
                    }
                }
                self.next = now;
                self.untested = untested.filter(|_| !self.accepted);
                self.stay_in_list();
                self.screen = Screen::Ready;
            }
            Report::Blocked(blocked) => {
                self.sending = None;
                self.moving = false;
                self.touch();
                self.screen = Screen::Blocked(blocked);
            }
            Report::Heard(_) | Report::Felt(_) => {}
            Report::Live(state) => {
                self.moving = false;
                self.know(&state, since);
                self.next = now + PAUSE;
                // The chips play nothing by themselves meanwhile.
                for module in &mut self.modules {
                    module.playing = None;
                }
                self.touch();
            }
            Report::Failed(failure) if std::mem::take(&mut self.moving) => {
                self.live_failure = Some(failure);
            }
            Report::Changed(started) => {
                self.live.stopped();
                self.live_failure = None;
                self.time(&started, now);
                self.changed(Some(&started), now);
                self.next = now + PAUSE;
                self.accepted |= self.untested.take().is_some();
            }
            Report::Failed(failure) => {
                self.changed(None, now);
                self.touch();
                self.failure = Some(failure);
            }
        }
    }

    /// The modules are at these steps of their effects.
    fn hear(&mut self, steps: &[(Address, u8)], now: f64) {
        for &(address, step) in steps {
            let Some(i) = self.modules.iter().position(|m| m.address == address) else {
                continue;
            };
            let Some(effect) = self.modules[i].playing.clone() else {
                continue;
            };
            // Nobody knows how many turns came before the window opened, but they are the same for
            // the modules that play the same effect.
            let mut clock = self.modules[i].clock.clone();
            for other in &self.modules {
                if other.playing.as_ref().map(pace) == Some(pace(&effect)) {
                    clock.join(&other.clock, now);
                }
            }
            clock.hear(&effect, now, step);
            self.modules[i].clock = clock;
        }
    }

    /// Notes how long the modules took to start, for the next change.
    fn time(&mut self, started: &[(Address, u32)], now: f64) {
        // Storing an effect may start it a second time.
        let once = self.last == Storage::Temporary;
        if let Some(&(address, played)) = started.first().filter(|_| once)
            && let Some((_, expected)) = self.starting(address, now)
        {
            self.delay = (self.delay + expected - f64::from(played) / 1000.0).max(0.0);
        }
    }

    /// Notes what the modules of the last change play now, and since when: after a failure,
    /// nobody knows.
    fn changed(&mut self, started: Option<&[(Address, u32)]>, now: f64) {
        let sent = self.sending.take().map(|change| change.effects);
        for (address, effect) in sent.into_iter().flatten() {
            for module in &mut self.modules {
                if module.address == address {
                    module.playing = started.is_some().then(|| effect.clone());
                    let mut started = started.unwrap_or_default().iter();
                    let played = started.find(|(started, _)| *started == address);
                    let played = played.map_or(0.0, |&(_, played)| f64::from(played) / 1000.0);
                    module.clock = Clock::new(now, played);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use dimmglow_core::live::LiveMode;
    use dimmglow_live::folder::End;

    use super::*;
    use crate::live::tests::playing;

    const DDR5: &str = "AUDA0-E6K5-0101";
    const RED: Color = color(255, 0, 0);
    const BLUE: Color = color(0, 0, 255);

    const fn color(red: u8, green: u8, blue: u8) -> Color {
        Color { red, green, blue }
    }

    fn at(address: u8) -> Address {
        Address::new(address).unwrap()
    }

    fn controller(address: u8, mode: Mode, colors: Vec<Color>) -> Controller {
        Controller {
            address: at(address),
            name: DDR5.into(),
            leds: 4,
            direct: false,
            mode: mode.number(),
            speed: Speed::Normal as u8,
            direction: 0,
            colors,
            double_fade: false,
        }
    }

    fn with(controllers: Vec<Controller>, untested: Option<&str>) -> Model {
        let mut model = Model::default();
        assert_eq!((model.look(), &model.screen), (Job::Look, &Screen::Looking));
        model.receive(
            Report::Found {
                controllers,
                untested: untested.map(Into::into),
                live: State::default(),
            },
            0.0,
            1000.0,
        );
        assert_eq!(model.screen, Screen::Ready);
        model
    }

    fn two_dark_modules() -> Model {
        let off = |address| controller(address, Mode::Off, vec![Color::BLACK; 4]);
        with(vec![off(0x70), off(0x71)], None)
    }

    fn sent(job: Option<Job>) -> Change {
        match job {
            Some(Job::Change(change)) => change,
            other => panic!("expected a change, got {other:?}"),
        }
    }

    #[test]
    fn opens_on_what_the_memory_plays() {
        let mut playing = controller(0x70, Mode::SpectrumChase, vec![Color::BLACK; 4]);
        playing.speed = Speed::Slowest as u8;
        playing.direction = 1;
        let model = with(vec![playing], None);
        let choice = &model.choice;
        assert_eq!(
            (choice.kind, choice.multicolor, choice.speed, choice.reverse),
            (Mode::Chase, true, Speed::Slowest, true)
        );
        assert_eq!(Some(choice.effect(0)), model.modules[0].playing);
        assert_eq!(two_dark_modules().choice.kind, Mode::Off);
        // Nothing to follow when the colours come from software.
        let mut direct = controller(0x70, Mode::Off, vec![]);
        direct.direct = true;
        assert_eq!(with(vec![direct], None).choice.kind, Mode::Rainbow);
    }

    #[test]
    fn opens_on_the_colors_of_a_static_effect() {
        let same = with(vec![controller(0x70, Mode::Static, vec![BLUE; 4])], None);
        assert_eq!((same.choice.color, same.choice.each_led), (BLUE, false));

        let mixed = vec![RED, BLUE, RED, RED];
        let model = with(
            vec![
                controller(0x70, Mode::Rainbow, vec![Color::BLACK; 4]),
                controller(0x71, Mode::Static, mixed.clone()),
            ],
            None,
        );
        assert!(model.choice.each_led);
        assert_eq!(model.choice.painted, [vec![RED; 4], mixed]);

        let breath = controller(0x70, Mode::Breathing, vec![BLUE; 4]);
        assert_eq!(with(vec![breath], None).choice.color, BLUE);
    }

    #[test]
    fn a_change_is_for_the_picked_modules() {
        let mut model = two_dark_modules();
        model.choice.kind = Mode::Rainbow;
        assert_eq!(model.notice(), Notice::Preview);
        model.toggle(0);
        let change = sent(model.change(Storage::Stored, 0.0));
        let rainbow = Effect::new(Mode::Rainbow, vec![], Some(Speed::Normal), false).unwrap();
        assert_eq!(
            change,
            Change {
                effects: vec![(at(0x71), rainbow.clone())],
                storage: Storage::Stored,
                accept_untested: false,
            }
        );
        assert_eq!(model.notice(), Notice::Sending);
        assert_eq!(
            model.change(Storage::Stored, 0.0),
            None,
            "one change at a time"
        );

        model.receive(Report::Changed(vec![]), 0.0, 1000.0);
        assert_eq!(model.notice(), Notice::Saved);
        assert_eq!(model.modules[1].playing, Some(rainbow.clone()));
        assert_eq!(model.shown(1), Some(rainbow));
        assert_eq!(model.shown(0).unwrap().mode(), Mode::Off);
        assert_eq!(model.shown(2), None);
    }

    #[test]
    fn a_new_choice_is_a_preview_again() {
        let mut model = two_dark_modules();
        model.change(Storage::Temporary, 0.0);
        model.receive(Report::Changed(vec![]), 0.0, 1000.0);
        assert_eq!(model.notice(), Notice::Tried);
        model.touch();
        assert_eq!(model.notice(), Notice::Preview);

        model.change(Storage::Temporary, 0.0);
        model.touch();
        assert_eq!(model.notice(), Notice::Sending);
        model.receive(Report::Changed(vec![]), 0.0, 1000.0);
        assert_eq!(model.notice(), Notice::Preview, "chosen while sending");
    }

    #[test]
    fn nothing_changes_without_a_module() {
        let mut model = two_dark_modules();
        model.toggle(0);
        model.toggle(1);
        assert_eq!((model.picked(), model.notice()), (0, Notice::NoModule));
        assert!(!model.can_change());
        assert_eq!(model.change(Storage::Temporary, 0.0), None);
        model.toggle(1);
        assert_eq!((model.picked(), model.can_change()), (1, true));
    }

    #[test]
    fn another_program_leads_to_a_second_try() {
        let mut model = two_dark_modules();
        model.change(Storage::Stored, 0.0);
        model.receive(Report::Failed(Failure::Rival), 0.0, 1000.0);
        assert_eq!(model.alert(), Some(Alert::Failed(Failure::Rival)));
        assert_eq!(model.notice(), Notice::Preview);
        assert_eq!(model.modules[0].playing, None);
        assert_eq!(sent(model.retry(0.0)).storage, Storage::Stored);
        assert_eq!(model.alert(), None);
    }

    #[test]
    fn untested_memory_starts_with_a_trial_on_one_module() {
        let off = |address| controller(address, Mode::Off, vec![Color::BLACK; 4]);
        let mut model = with(vec![off(0x70), off(0x71)], Some("F5-B"));
        assert_eq!(model.alert(), Some(Alert::Untested("F5-B".into())));
        assert!(!model.can_change());
        assert_eq!(model.change(Storage::Stored, 0.0), None);

        model.first_trial(0.0);
        assert_eq!(model.first_trial(0.0), None, "one change at a time");
        model.receive(Report::Failed(Failure::Rival), 0.0, 1000.0);
        assert_eq!(model.alert(), Some(Alert::Failed(Failure::Rival)));
        let change = sent(model.retry(0.0));
        assert_eq!(
            (change.effects.len(), change.storage, change.accept_untested),
            (1, Storage::Temporary, true)
        );
        model.receive(Report::Changed(vec![]), 0.0, 1000.0);
        assert_eq!(model.alert(), None);
        assert_eq!(model.first_trial(0.0), None);
        model.toggle(1);
        let change = sent(model.change(Storage::Stored, 0.0));
        assert_eq!((change.effects.len(), change.accept_untested), (2, true));

        model.receive(Report::Blocked(Blocked::NoDriver), 0.0, 1000.0);
        model.look();
        model.receive(
            Report::Found {
                controllers: vec![off(0x70)],
                untested: Some("F5-B".into()),
                live: State::default(),
            },
            0.0,
            1000.0,
        );
        assert_eq!(model.alert(), None, "the user already agreed");
    }

    #[test]
    fn a_blocked_window_changes_nothing() {
        let mut model = two_dark_modules();
        model.change(Storage::Temporary, 0.0);
        model.receive(Report::Blocked(Blocked::NoDriver), 0.0, 1000.0);
        assert_eq!(model.screen, Screen::Blocked(Blocked::NoDriver));
        assert_eq!(model.change(Storage::Temporary, 0.0), None);
        assert_ne!(model.notice(), Notice::Sending);
    }

    #[test]
    fn leds_are_painted_one_by_one() {
        let mut model = two_dark_modules();
        model.choice.kind = Mode::Static;
        model.choice.color = RED;
        model.paint(0, 1);
        assert_eq!(model.choice.effect(0).colors_for(4), Some(vec![RED; 4]));

        model.choice.paint_each();
        model.choice.color = BLUE;
        model.toggle(1);
        model.paint(0, 1);
        model.paint(0, 9);
        model.paint(1, 0);
        assert_eq!(
            model.choice.effect(0).colors_for(4),
            Some(vec![RED, BLUE, RED, RED])
        );
        assert_eq!(model.choice.painted[1], [RED; 4], "not picked");
        assert_eq!(
            model.choice.sample(Mode::Static).colors_for(4),
            Some(vec![BLUE; 4])
        );
        model.choice.kind = Mode::Breathing;
        assert_eq!(model.choice.effect(0).colors_for(4), Some(vec![BLUE; 4]));
    }

    #[test]
    fn brightness_dims_the_color_that_is_sent() {
        let mut choice = Choice::new();
        choice.kind = Mode::Static;
        choice.color = color(255, 100, 1);
        for (brightness, dimmed) in [
            (100, color(255, 100, 1)),
            (50, color(128, 50, 1)),
            (10, color(26, 10, 0)),
        ] {
            choice.brightness = brightness;
            assert_eq!(choice.effect(0).colors_for(1), Some(vec![dimmed]));
        }
    }

    #[test]
    fn every_kind_makes_an_effect_with_any_settings() {
        for kind in KINDS {
            for multicolor in [false, true] {
                let mut choice = Choice::new();
                (choice.multicolor, choice.reverse) = (multicolor, true);
                choice.each_led = true;
                choice.speed = Speed::Fast;
                let effect = choice.sample(kind);
                let expected = super::multicolor(kind).filter(|_| multicolor);
                assert_eq!(effect.mode(), expected.unwrap_or(kind));
                assert_eq!(effect.reverse(), kind.has_direction());
                assert_eq!(effect.speed() == Speed::Fast, kind.has_speed());
            }
        }
    }

    #[test]
    fn every_effect_of_the_chip_is_in_the_list() {
        for mode in Mode::ALL {
            let mut kinds = KINDS.into_iter();
            assert!(kinds.any(|kind| kind == mode || multicolor(kind) == Some(mode)));
        }
    }

    #[test]
    fn double_fade_is_for_the_modules_that_play_it() {
        let mut fading = controller(0x70, Mode::DoubleFade, vec![]);
        fading.double_fade = true;
        let plain = controller(0x71, Mode::Off, vec![]);
        let has_it = |model: &Model| model.kinds().any(|kind| kind == Mode::DoubleFade);

        let mut model = with(vec![fading, plain], None);
        assert!(!has_it(&model));
        assert_eq!(
            (model.kinds().count(), model.choice.kind),
            (11, Mode::Rainbow)
        );
        model.toggle(1);
        assert!(has_it(&model));
        model.choice.kind = Mode::DoubleFade;
        model.toggle(1);
        assert_eq!(model.choice.kind, Mode::Rainbow);
        model.toggle(0);
        model.toggle(1);
        assert!(!has_it(&model));
    }

    fn wave() -> Effect {
        Effect::new(Mode::SpectrumWave, vec![], Some(Speed::Fastest), false).unwrap()
    }

    /// Two modules that played the wave when the window opened. A turn has 50 steps of 40 ms.
    fn two_waves() -> Model {
        let wave = |address| {
            let mut playing = controller(address, Mode::SpectrumWave, vec![]);
            playing.speed = Speed::Fastest as u8;
            playing
        };
        with(vec![wave(0x70), wave(0x71)], None)
    }

    fn at_step(model: &Model, module: usize, now: f64, step: f64) -> bool {
        let played = model.played(module, now).unwrap();
        ((played / 0.040).rem_euclid(50.0) - step).abs() < 1.0
    }

    #[test]
    fn listens_to_the_modules_that_really_play_what_is_shown() {
        let mut model = two_waves();
        let both = Some(Job::Listen(vec![at(0x70), at(0x71)]));
        assert_eq!(model.listen(0.0), both);
        assert_eq!(model.listen(5.0), None, "one at a time");
        model.receive(
            Report::Heard(vec![(at(0x70), 10), (at(0x71), 8)]),
            5.0,
            1000.0,
        );
        assert!(at_step(&model, 0, 5.0, 10.0) && at_step(&model, 1, 5.0, 8.0));
        assert_eq!(model.listen(5.9), None);
        assert_eq!(model.listen(6.0), both);
        model.receive(Report::Heard(vec![]), 6.0, 1000.0);
        assert_eq!(model.listen(15.9), None, "no module answered");
        assert_eq!(model.listen(16.0), both);
        model.receive(
            Report::Heard(vec![(at(0x70), 10), (at(0x71), 8)]),
            16.0,
            1000.0,
        );

        // Another choice is a preview, except for the module that keeps its effect.
        model.choice.speed = Speed::Slow;
        assert_eq!((model.listen(20.0), model.played(0, 20.0)), (None, None));
        model.toggle(1);
        assert_eq!(model.listen(20.0), Some(Job::Listen(vec![at(0x71)])));
        assert!(model.played(1, 20.0).is_some());
    }

    #[test]
    fn any_difference_makes_it_a_preview() {
        let mut playing = controller(0x70, Mode::Chase, vec![BLUE; 4]);
        playing.direction = 1;
        let model = || with(vec![playing.clone()], None);
        assert!(model().played(0, 1.0).is_some());
        let changes: [fn(&mut Choice); 5] = [
            |choice| choice.kind = Mode::ChaseFade,
            |choice| choice.multicolor = true,
            |choice| choice.color = RED,
            |choice| choice.speed = Speed::Fast,
            |choice| choice.reverse = false,
        ];
        for (i, change) in changes.into_iter().enumerate() {
            let mut model = model();
            change(&mut model.choice);
            assert_eq!(model.played(0, 1.0), None, "change {i}");
        }
    }

    #[test]
    fn nothing_to_hear_from_an_effect_without_steps() {
        assert_eq!(two_dark_modules().listen(9.0), None);
        let unknown = with(vec![controller(0x70, Mode::Rainbow, vec![])], None);
        let mut unknown = unknown;
        unknown.modules[0].playing = None;
        assert_eq!((unknown.listen(9.0), unknown.played(0, 9.0)), (None, None));
    }

    #[test]
    fn a_silent_module_never_disturbs_the_user() {
        for report in [
            Report::Blocked(Blocked::NoRights),
            Report::Failed(Failure::Rival),
        ] {
            let mut model = two_waves();
            model.listen(0.0).unwrap();
            // The user is faster than the answer.
            let change = model.change(Storage::Temporary, 0.0);
            assert!(change.is_some());
            model.receive(report, 1.0, 1000.0);
            assert_eq!(model.screen, Screen::Ready);
            assert_eq!((model.alert(), model.notice()), (None, Notice::Sending));
            assert_eq!(model.listen(1e6), None);
            // It starts again after a change that worked.
            let started = vec![(at(0x70), 1200), (at(0x71), 1160)];
            model.receive(Report::Changed(started), 10.0, 1000.0);
            assert_eq!(model.notice(), Notice::Tried);
            assert_eq!(model.listen(10.9), None);
            assert!(model.listen(11.0).is_some());
        }
    }

    #[test]
    fn a_module_that_cannot_be_heard_waits_for_a_new_look() {
        let mut model = two_waves();
        model.listen(0.0).unwrap();
        model.receive(Report::Blocked(Blocked::NoRights), 1.0, 1000.0);
        assert_eq!(model.listen(1e6), None);
        model.look();
        assert_eq!(model.listen(1e6), None, "the modules are not known");
        let mut wave = controller(0x70, Mode::SpectrumWave, vec![]);
        wave.speed = Speed::Fastest as u8;
        let found = Report::Found {
            controllers: vec![wave],
            untested: None,
            live: State::default(),
        };
        model.receive(found, 1e6, 1000.0);
        assert!(model.listen(1e6).is_some());
    }

    #[test]
    fn a_change_tells_since_when_the_modules_play() {
        let mut model = two_waves();
        model.choice.kind = Mode::Rainbow;
        model.change(Storage::Temporary, 0.0);
        assert_eq!(model.listen(1.0), None);
        model.choice.kind = Mode::SpectrumWave;
        assert!(model.played(0, 1.0).is_some());
        assert_eq!(model.listen(1.0), None, "not while the effect changes");
        model.choice.kind = Mode::Rainbow;
        model.receive(
            Report::Changed(vec![(at(0x71), 1160), (at(0x70), 1200)]),
            2.0,
            1000.0,
        );
        let played = [0, 1].map(|module| model.played(module, 3.0).unwrap());
        assert!((played[0] - 2.2).abs() < 1e-9 && (played[1] - 2.16).abs() < 1e-9);
    }

    #[test]
    fn modules_that_already_played_are_in_the_same_turn() {
        let near = (0..50).flat_map(|step| [(step, (step + 2) % 50), ((step + 2) % 50, step)]);
        for (first, second) in near {
            let mut model = two_waves();
            model.listen(0.0).unwrap();
            model.receive(
                Report::Heard(vec![(at(0x70), first), (at(0x71), second)]),
                0.5,
                1000.0,
            );
            assert!(at_step(&model, 0, 0.5, f64::from(first) + 0.5));
            assert!(at_step(&model, 1, 0.5, f64::from(second) + 0.5));
            let [a, b] = [0, 1].map(|module| model.played(module, 0.5).unwrap());
            assert!((a - b).abs() < 0.121, "{first} {second}: {a} {b}");
        }
        // After a change, each module keeps the turns that it really played.
        let mut model = two_waves();
        model.listen(0.0).unwrap();
        model.receive(
            Report::Heard(vec![(at(0x70), 0), (at(0x71), 0)]),
            0.0,
            1000.0,
        );
        model.toggle(0);
        model.change(Storage::Temporary, 0.0).unwrap();
        model.receive(Report::Changed(vec![(at(0x71), 0)]), 100.0, 1000.0);
        model.listen(101.0).unwrap();
        model.receive(
            Report::Heard(vec![(at(0x70), 25), (at(0x71), 25)]),
            101.0,
            1000.0,
        );
        assert!(model.played(1, 101.0).unwrap() < 1.1);
        assert_eq!(model.modules[1].playing, Some(wave()));
    }

    #[test]
    fn a_module_that_does_not_count_is_not_asked_again() {
        let mut model = two_waves();
        for now in 0..6 {
            let now = f64::from(now) * 1.1;
            if model.listen(now).is_some() {
                let real = (now / 0.040) as u32 % 50;
                model.receive(
                    Report::Heard(vec![(at(0x70), 200), (at(0x71), real as u8)]),
                    now,
                    1000.0,
                );
            }
        }
        assert_eq!(model.listen(9.0), Some(Job::Listen(vec![at(0x71)])));
    }

    #[test]
    fn the_preview_starts_with_the_modules_and_not_with_their_answer() {
        let mut model = two_dark_modules();
        model.choice.kind = Mode::Rainbow;
        model.change(Storage::Temporary, 10.0).unwrap();
        let near = |played: Option<f64>, seconds: f64| (played.unwrap() - seconds).abs() < 1e-9;
        assert_eq!(model.played(0, 10.29), None, "they have not taken it yet");
        assert!(near(model.played(0, 10.31), 0.01));
        assert_eq!(model.played(1, 10.34), None, "one after the other");
        assert!(near(model.played(1, 10.5), 0.15));
        // Another choice in the meantime is only a preview.
        model.choice.speed = Speed::Slow;
        assert_eq!(model.played(0, 10.5), None);
        model.choice.speed = Speed::Normal;

        // They started 0.5 s after the click: the next change knows.
        let started = vec![(at(0x70), 1000), (at(0x71), 950)];
        model.receive(Report::Changed(started), 11.5, 1000.0);
        assert!(near(model.played(0, 11.5), 1.0));
        model.choice.speed = Speed::Fast;
        model.toggle(0);
        model.change(Storage::Stored, 20.0).unwrap();
        assert_eq!(model.played(1, 20.49), None);
        assert!(near(model.played(1, 20.6), 0.1), "the first of this change");
        // Storing may start the effect again, which tells nothing about the delay.
        model.receive(Report::Changed(vec![(at(0x71), 100)]), 21.6, 1000.0);
        assert!(near(Some(model.delay), 0.5));
    }

    #[test]
    fn the_same_effect_again_goes_on_until_it_starts_again() {
        let mut model = two_waves();
        let before = model.played(0, 5.2).unwrap();
        model.change(Storage::Temporary, 5.0).unwrap();
        assert_eq!(model.played(0, 5.2), Some(before));
        assert!((model.played(0, 5.4).unwrap() - 0.1).abs() < 1e-9);
        model.receive(Report::Failed(Failure::Rival), 6.0, 1000.0);
        assert_eq!(model.played(0, 6.0), None);
    }

    fn found(live: State) -> Report {
        let off = |address| controller(address, Mode::Off, vec![Color::BLACK; 4]);
        Report::Found {
            controllers: vec![off(0x70), off(0x71)],
            untested: None,
            live,
        }
    }

    fn opened(live: State) -> Model {
        let mut model = Model::default();
        model.look();
        model.receive(found(live), 0.0, 1000.0);
        model
    }

    #[test]
    fn opens_on_the_tab_of_what_plays() {
        assert_eq!(opened(State::default()).tab, Tab::Chip);
        let model = opened(playing(LiveMode::Wave));
        assert_eq!((model.tab, model.notice()), (Tab::Pc, Notice::Running));
        let mut ended = playing(LiveMode::Wave);
        (ended.running, ended.end) = (false, Some(End::Rival));
        let model = opened(ended);
        assert_eq!(model.tab, Tab::Pc, "the user learns why it is dark");
        assert_eq!(model.alert(), Some(Alert::Failed(Failure::Rival)));
    }

    #[test]
    fn a_stop_leaves_the_choices_of_the_other_tab() {
        let mut model = opened(playing(LiveMode::Wave));
        model.choice.kind = Mode::Rainbow;
        model.toggle(1);
        assert_eq!(model.stop(), Some(Job::Stop));
        assert_eq!((model.stop(), model.play()), (None, None), "one at a time");
        assert!(!model.can_change());
        model.receive(found(State::default()), 1.0, 1001.0);
        assert_eq!((model.tab, model.notice()), (Tab::Pc, Notice::Preview));
        assert_eq!((model.choice.kind, model.picked()), (Mode::Rainbow, 1));
        assert!(!model.modules[1].picked);
        assert_eq!(
            model.modules[0].playing.as_ref().map(Effect::mode),
            Some(Mode::Off)
        );
        assert_eq!(model.stop(), None, "nothing plays");
        assert!(model.can_play());
    }

    #[test]
    fn the_window_watches_what_the_pc_plays() {
        let mut model = opened(playing(LiveMode::Wave));
        assert_eq!(model.listen(0.0), Some(Job::Watch));
        assert_eq!(model.listen(0.0), None, "one question at a time");
        // A start leaves before the answer to the question.
        model.live.effect.brightness = 50;
        assert!(model.play().is_some());
        model.receive(Report::Live(playing(LiveMode::Wave)), 0.0, 1000.0);
        assert_eq!(model.notice(), Notice::Sending);
        let mut state = playing(LiveMode::Wave);
        state.settings.as_mut().unwrap().effect.brightness = 50;
        model.receive(Report::Live(state.clone()), 0.0, 1000.0);
        assert_eq!(model.notice(), Notice::Running);
        assert_eq!(model.listen(PAUSE / 2.0), None);
        assert_eq!(model.listen(PAUSE), Some(Job::Watch));

        (state.running, state.end) = (false, Some(End::Failed("gone".into())));
        model.receive(Report::Live(state), PAUSE, 1000.0);
        assert_eq!(model.listen(PAUSE * 1.9), None, "a pause after each answer");
        assert_eq!(model.listen(PAUSE * 2.0), Some(Job::Watch));
        model.listening = false;
        assert_eq!(model.notice(), Notice::Preview);
        let failure = Failure::Other("gone".into());
        assert_eq!(model.alert(), Some(Alert::Failed(failure)));
        assert!(matches!(model.retry(PAUSE), Some(Job::Play(_))));
        assert_eq!(model.alert(), None);
    }

    #[test]
    fn it_watches_from_both_tabs() {
        let mut model = opened(playing(LiveMode::Wave));
        model.tab = Tab::Chip;
        assert_eq!(model.listen(0.0), Some(Job::Watch), "it plays");
        let mut model = opened(State::default());
        model.tab = Tab::Pc;
        assert_eq!(
            model.listen(0.0),
            Some(Job::Watch),
            "a command may start it"
        );
    }

    #[test]
    fn the_effects_of_the_pc_and_of_the_chips_replace_each_other() {
        let mut model = opened(State::default());
        model.tab = Tab::Pc;
        assert!(model.play().is_some());
        model.receive(Report::Live(playing(LiveMode::Rainbow)), 0.0, 1000.0);
        assert!(model.modules.iter().all(|module| module.playing.is_none()));

        model.tab = Tab::Chip;
        assert_eq!(model.notice(), Notice::Preview);
        model.change(Storage::Temporary, 0.0);
        assert!(!model.can_play() && !model.can_stop());
        model.receive(Report::Changed(vec![]), 0.0, 1000.0);
        assert!(!model.live.is_playing());
        model.tab = Tab::Pc;
        assert_eq!(model.notice(), Notice::Preview);
    }

    #[test]
    fn untested_memory_starts_with_the_chips() {
        let off = controller(0x70, Mode::Off, vec![Color::BLACK; 4]);
        let mut model = with(vec![off], Some("F5-B"));
        model.tab = Tab::Pc;
        assert_eq!(model.alert(), Some(Alert::Untested("F5-B".into())));
        assert_eq!(model.play(), None);
        assert!(sent(model.first_trial(0.0)).accept_untested);
        assert_eq!(model.tab, Tab::Chip);
        model.receive(Report::Changed(vec![]), 0.0, 1000.0);
        let Some(Job::Play(wish)) = model.play() else {
            panic!("the trial worked")
        };
        assert!(wish.accept_untested);
    }
}

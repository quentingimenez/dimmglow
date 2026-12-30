//! Draws the window, and turns clicks into changes of the [`Model`].

use std::time::Duration;

use dimmglow_core::effect::{Color, Effect, Mode, Speed};
use dimmglow_core::ene::Storage;
use dimmglow_core::live::{LiveEffect, LiveMode, Place, Senses, shade};
use dimmglow_live::control;
use eframe::egui::{
    self, Align, Align2, Button, Color32, CornerRadius, CursorIcon, FontId, Layout, Mesh, Rect,
    Response, RichText, Role, Sense, Shadow, Slider, Stroke, StrokeKind, TextEdit, Ui, UiBuilder,
    Vec2, WidgetInfo, pos2, vec2,
};

use crate::clock::Smooth;
use crate::live::{Live, Sensed, Source};
use crate::look::{METAL, Palette, RADIUS, palette, strong};
use crate::machine::{Blocked, Failure, Job, Report};
use crate::model::{Alert, Model, Screen, Tab, multicolor};
use crate::preview::{self, LAG, Spot};
use crate::text::{SWATCHES, Texts};

/// Where PawnIO comes from.
pub const DRIVER_SITE: &str = "https://pawnio.eu";

/// Time between two pictures of the effects.
const FRAME: Duration = Duration::from_millis(33);

const CASE_WIDTH: f32 = 290.0;
const TABS_HEIGHT: f32 = 46.0;
const FOOT_HEIGHT: f32 = 68.0;
const LIST_WIDTH: f32 = 218.0;
const MARGIN: f32 = 20.0;

/// The LEDs of the picture next to the name of an effect.
const ROW_LEDS: u8 = 8;

/// What the window wants from the rest of the program.
#[derive(Debug, PartialEq)]
pub enum Wish {
    Do(Job),
    Open(&'static str),
}

pub struct View {
    pub model: Model,
    texts: &'static Texts,
    /// The colour field while someone types in it.
    typed: Option<String>,
    /// When the preview of the choice started, or nothing when the next picture starts it.
    started: Option<f64>,
    /// What each module showed in the last picture.
    drawn: Vec<Option<(Effect, Smooth)>>,
}

impl View {
    pub fn new(texts: &'static Texts) -> Self {
        Self {
            model: Model::default(),
            texts,
            typed: None,
            started: None,
            drawn: Vec::new(),
        }
    }

    /// Takes what came back from the memory at the time `now` of the window.
    pub fn receive(&mut self, report: Report, now: f64) {
        self.model.receive(report, now, control::now());
    }

    /// Whether the window needs to know what the PC feels.
    pub fn is_curious(&self) -> bool {
        self.model.screen == Screen::Ready && self.model.tab == Tab::Pc
    }

    pub fn sense(&mut self, sensed: Sensed) {
        self.model.live.sense(sensed, control::now());
    }

    pub fn show(&mut self, ui: &mut Ui) -> Option<Wish> {
        ui.painter()
            .rect_filled(ui.max_rect(), CornerRadius::ZERO, palette(ui).panel);
        match self.model.screen.clone() {
            Screen::Looking => {
                centered(ui, |ui| ui.label(self.texts.looking));
                None
            }
            Screen::Blocked(blocked) => self.blocked(ui, &blocked),
            Screen::Ready => {
                ui.ctx().request_repaint_after(FRAME);
                self.ready(ui)
            }
        }
    }

    fn blocked(&mut self, ui: &mut Ui, blocked: &Blocked) -> Option<Wish> {
        let texts = self.texts;
        let (title, help) = texts.blocked(blocked);
        let mut wish = None;
        centered(ui, |ui| {
            ui.heading(title);
            ui.add_space(8.0);
            ui.label(help);
            let driver = *blocked == Blocked::NoDriver;
            if driver {
                ui.weak(texts.no_driver_note);
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if driver && main_button(ui, texts.get_driver).clicked() {
                    wish = Some(Wish::Open(DRIVER_SITE));
                }
                if ui.button(texts.look_again).clicked() {
                    wish = Some(Wish::Do(self.model.look()));
                }
            });
        });
        wish
    }

    fn ready(&mut self, ui: &mut Ui) -> Option<Wish> {
        let window = ui.max_rect();
        let (case, side) = window.split_left_right_at_x(window.left() + CASE_WIDTH);
        let (tabs, side) = side.split_top_bottom_at_y(side.top() + TABS_HEIGHT);
        let (body, foot) = side.split_top_bottom_at_y(side.bottom() - FOOT_HEIGHT);
        let margin = Vec2::splat(MARGIN);
        self.tabs(&mut part(ui, "tabs", tabs.shrink2(vec2(MARGIN, 0.0))), tabs);
        self.case(&mut part(ui, "case", case), case);

        let chip = self.model.tab == Tab::Chip;
        let before = self.model.choice.clone();
        let mut job = None;
        let mut body = part(ui, "body", body.shrink2(margin));
        if let Some(alert) = self.model.alert() {
            job = self.alert(&mut body, &alert);
            body.add_space(12.0);
        }
        body.weak(if chip {
            self.texts.explain
        } else {
            self.texts.explain_pc
        });
        body.add_space(8.0);
        let left = body.available_rect_before_wrap();
        let (list, options) = left.split_left_right_at_x(left.left() + LIST_WIDTH);
        // The names of the effects line up with the text above.
        let list = list.expand2(vec2(8.0, 0.0));
        let options = options.with_min_x(options.left() + 22.0);
        if chip {
            scroll(&mut part(ui, "list", list), |ui| self.list(ui));
            scroll(&mut part(ui, "options", options), |ui| self.options(ui));
        } else {
            let since = control::now();
            scroll(&mut part(ui, "live list", list), |ui| {
                self.live_list(ui, since)
            });
            scroll(&mut part(ui, "live options", options), |ui| {
                self.live_options(ui, since);
            });
        }
        if self.model.choice != before {
            self.started = None;
            self.model.touch();
        }

        let line = palette(ui).line;
        ui.painter()
            .hline(foot.x_range(), foot.top(), Stroke::new(1.0, line));
        let foot = foot.shrink2(vec2(MARGIN, 0.0));
        let foot = &mut part(ui, "foot", foot);
        let job = job.or(if chip {
            self.foot(foot)
        } else {
            self.live_foot(foot)
        });
        let now = ui.input(|input| input.time);
        job.or_else(|| self.model.listen(now)).map(Wish::Do)
    }

    /// The modules, as they stand in the PC.
    fn case(&mut self, ui: &mut Ui, case: Rect) {
        const STEP: f32 = 58.0;
        let palette = palette(ui);
        ui.painter()
            .rect_filled(case, CornerRadius::ZERO, palette.case);
        let inside = case.shrink2(vec2(MARGIN, 18.0));
        let now = ui.input(|input| input.time);
        let time = now - *self.started.get_or_insert(now);
        let count = self.model.modules.len();
        let live = self.model.tab == Tab::Pc;
        let since = control::now();
        self.drawn.resize(count, None);
        // Eight modules are the most that the bus carries.
        let step = STEP.min(inside.width() / count as f32);
        let left = inside.center().x - step * (count as f32 - 1.0) / 2.0;
        for module in 0..count {
            let x = left + step * module as f32;
            let body = Rect::from_x_y_ranges(
                x - step * 0.31..=x + step * 0.31,
                inside.top()..=inside.bottom() - 96.0,
            );
            // The modules start one after the other, as on the real memory.
            let guess = time - LAG * module as f64;
            let played = self.model.played(module, now).unwrap_or(guess);
            self.follow(module, now, played);
            let leds = self.model.modules[module].leds;
            let colors = (0..leds).map(|led| {
                if live {
                    self.live_color(module, led, leds, since)
                } else {
                    let color = self.color(Spot { module, led, leds });
                    color.unwrap_or(palette.slot)
                }
            });
            let colors: Vec<Color32> = colors.collect();
            self.module(ui, module, body, &colors);
            let pick =
                Rect::from_center_size(pos2(x, body.bottom() + 25.0), vec2(step * 0.76, 30.0));
            if self.pick(ui, module, pick).clicked() {
                self.model.toggle(module);
            }
        }
        let hint = Rect::from_min_max(pos2(inside.left(), inside.bottom() - 44.0), inside.max);
        let mut hint = ui.new_child(
            UiBuilder::new()
                .id_salt("hint")
                .max_rect(hint)
                .layout(Layout::top_down(Align::Center)),
        );
        let text = if live && self.model.live.effect.mode.has_speed() {
            self.texts.all_live.into()
        } else if live {
            self.texts.together.into()
        } else {
            self.texts.picked(self.model.picked(), count)
        };
        hint.label(RichText::new(text).size(13.0).color(palette.case_ink));
    }

    /// Moves the picture of a module to where its effect is.
    fn follow(&mut self, module: usize, now: f64, played: f64) {
        let shown = self.model.shown(module);
        self.drawn[module] = shown.map(|effect| match self.drawn[module].take() {
            Some((old, mut smooth)) if old == effect => {
                smooth.follow(now, played);
                (effect, smooth)
            }
            _ => (effect, Smooth::new(now, played)),
        });
    }

    /// The colour of an LED in the picture of a module.
    fn color(&self, spot: Spot) -> Option<Color32> {
        let (effect, smooth) = self.drawn.get(spot.module)?.as_ref()?;
        let color = |played| color32(preview::led(effect, spot, played));
        let new = color(smooth.played());
        Some(match smooth.leaving() {
            Some((played, left)) => new.lerp_to_gamma(color(played), left as f32),
            None => new,
        })
    }

    /// The same for the effect of the PC, at a time since 1970.
    fn live_color(&self, module: usize, led: u8, leds: u8, since: f64) -> Color32 {
        let live = &self.model.live;
        let place = Place {
            module,
            modules: self.model.modules.len(),
            led,
            leds,
        };
        live_color(&live.effect, place, live.played(since), live.senses())
    }

    fn module(&mut self, ui: &mut Ui, module: usize, body: Rect, colors: &[Color32]) {
        let palette = palette(ui);
        let Some(state) = self.model.modules.get(module) else {
            return;
        };
        let live = self.model.tab == Tab::Pc;
        let (leds, picked) = (state.leds, state.picked || live);
        let paints = !live && picked && self.model.choice.paints();
        let bar = body.shrink2(vec2(6.0, 5.0));

        let painter = ui.painter().clone();
        glow(&painter, bar, colors);
        painter.rect_filled(body, 3, METAL[1]);
        for edge in [body.left(), body.right()] {
            painter.vline(edge, body.y_range(), Stroke::new(2.0, METAL[0]));
        }
        painter.rect_filled(
            body.shrink2(vec2(5.0, 0.0)),
            CornerRadius::ZERO,
            palette.slot,
        );
        if paints {
            let height = bar.height() / f32::from(leds);
            for (led, &color) in colors.iter().enumerate() {
                let top = bar.top() + height * led as f32;
                let rect = Rect::from_min_size(pos2(bar.left(), top), vec2(bar.width(), height));
                self.painted_led(ui, module, led, rect, color);
            }
        } else {
            gradient(&painter, bar, colors, false);
        }
        if !picked {
            painter.rect_filled(body, 3, palette.case.gamma_multiply(0.5));
        }
    }

    fn painted_led(&mut self, ui: &mut Ui, module: usize, led: usize, rect: Rect, color: Color32) {
        let id = ui.scope_id().with(("led", module, led));
        let response = ui
            .interact(rect, id, Sense::click())
            .on_hover_cursor(CursorIcon::Crosshair);
        let name = format!("{} {}, LED {}", self.texts.module, module + 1, led + 1);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
        let rect = rect.with_max_y(rect.bottom() - 1.0);
        ui.painter().rect_filled(rect, CornerRadius::ZERO, color);
        if response.hovered() || response.has_focus() {
            let stroke = Stroke::new(2.0, Color32::WHITE);
            ui.painter()
                .rect_stroke(rect, CornerRadius::ZERO, stroke, StrokeKind::Inside);
        }
        // Dragging over the LEDs paints them too.
        let brush = ui.input(|input| {
            let pointer = &input.pointer;
            pointer.primary_down() && pointer.interact_pos().is_some_and(|at| rect.contains(at))
        });
        if response.clicked() || brush {
            self.model.paint(module, led);
        }
    }

    /// Says whether a module takes the next change.
    fn pick(&self, ui: &mut Ui, module: usize, rect: Rect) -> Response {
        let palette = palette(ui);
        let state = &self.model.modules[module];
        let number = (module + 1).to_string();
        // The effects of the PC go through all the modules.
        let (picked, sense) = match self.model.tab {
            Tab::Chip => (state.picked, Sense::click()),
            Tab::Pc => (true, Sense::hover()),
        };
        let response = ui
            .interact(rect, ui.scope_id().with(("pick", module)), sense)
            .on_hover_text(state.address.to_string());
        let name = format!("{} {number}", self.texts.module);
        response.widget_info(|| {
            WidgetInfo::selected(Role::CheckBox, sense.senses_click(), picked, &name)
        });
        let ink = if picked {
            ui.painter().rect_filled(rect, RADIUS, palette.case_ink);
            palette.case
        } else {
            let stroke = Stroke::new(1.0, palette.case_ink.gamma_multiply(0.5));
            ui.painter()
                .rect_stroke(rect, RADIUS, stroke, StrokeKind::Inside);
            palette.case_ink
        };
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            number,
            strong(15.0),
            ink,
        );
        focus_ring(ui, &response, rect, Color32::WHITE);
        response
    }

    fn list(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let time = ui.input(|input| input.time);
        for kind in self.model.kinds().collect::<Vec<_>>() {
            let sample = self.model.choice.sample(kind);
            let picked = self.model.choice.kind == kind;
            let colors = (0..ROW_LEDS).map(|led| {
                let spot = Spot {
                    module: 0,
                    led,
                    leds: ROW_LEDS,
                };
                color32(preview::led(&sample, spot, time))
            });
            let colors: Vec<Color32> = colors.collect();
            if effect_row(ui, self.texts.kind(kind), &colors, picked).clicked() {
                self.model.choice.kind = kind;
            }
        }
    }

    fn options(&mut self, ui: &mut Ui) {
        let texts = self.texts;
        let kind = self.model.choice.kind;
        ui.spacing_mut().item_spacing.y = 8.0;
        if kind == Mode::Off {
            ui.weak(texts.off);
        }
        if kind.has_colors() {
            title(ui, texts.color);
            self.colors(ui);
            ui.add_space(10.0);
        }
        let choice = &mut self.model.choice;
        if choice.mode().has_colors() {
            let label = title(ui, texts.brightness);
            slider(ui, Slider::new(&mut choice.brightness, 10..=100)).labelled_by(label.id);
            ui.add_space(10.0);
        }
        if kind.has_speed() {
            choice.speed = speed(ui, texts, choice.speed);
        }
        if kind.has_direction() {
            title(ui, texts.direction);
            choice.reverse = pair(ui, choice.reverse, [texts.down, texts.up]);
        }
    }

    fn tabs(&mut self, ui: &mut Ui, place: Rect) {
        let Palette {
            ink, muted, line, ..
        } = *palette(ui);
        let stroke = Stroke::new(1.0, line);
        ui.painter()
            .hline(place.x_range(), place.bottom() - 0.5, stroke);
        let names = [
            (Tab::Chip, self.texts.tab_chip),
            (Tab::Pc, self.texts.tab_pc),
        ];
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            for (tab, name) in names {
                let picked = self.model.tab == tab;
                let text = RichText::new(name).font(strong(15.0));
                let text = text.color(if picked { ink } else { muted });
                let button = Button::new(text)
                    .frame(false)
                    .min_size(vec2(0.0, TABS_HEIGHT));
                let response = ui.add(button);
                response.widget_info(|| WidgetInfo::selected(Role::Tab, true, picked, name));
                let rect = response.rect;
                if picked {
                    let mark =
                        Rect::from_x_y_ranges(rect.x_range(), rect.bottom() - 3.0..=rect.bottom());
                    ui.painter().rect_filled(mark, CornerRadius::ZERO, ink);
                }
                focus_ring(ui, &response, rect.shrink2(vec2(-4.0, 8.0)), ink);
                if response.clicked() {
                    self.model.tab = tab;
                }
            }
        });
    }

    fn live_list(&mut self, ui: &mut Ui, since: f64) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let live = &mut self.model.live;
        for kind in live.kinds() {
            let colors = live_row(live, kind, since);
            let picked = live.effect.mode == kind;
            if effect_row(ui, self.texts.live(kind), &colors, picked).clicked() {
                live.effect.mode = kind;
            }
        }
    }

    fn live_options(&mut self, ui: &mut Ui, since: f64) {
        let texts = self.texts;
        let live = &mut self.model.live;
        let kind = live.effect.mode;
        ui.spacing_mut().item_spacing.y = 8.0;
        if kind.has_colors() {
            title(ui, texts.color);
            // The words stand in the middle of the buttons.
            let height = std::mem::replace(&mut ui.spacing_mut().interact_size.y, 30.0);
            let [first, last] = &mut live.effect.colors;
            if kind == LiveMode::Temperature {
                for (color, name) in [(first, texts.cold), (last, texts.hot)] {
                    ui.horizontal(|ui| {
                        color_button(ui, name, color);
                        ui.label(name);
                    });
                }
                if let Some(degrees) = live.temperature() {
                    let text = format!("{} {} °C", texts.processor, degrees.round());
                    ui.weak(text);
                }
            } else {
                ui.horizontal(|ui| {
                    for (color, name) in [(first, texts.from), (last, texts.to)] {
                        ui.label(name);
                        color_button(ui, name, color);
                    }
                });
            }
            ui.spacing_mut().interact_size.y = height;
            ui.add_space(10.0);
        }
        if kind == LiveMode::Audio {
            title(ui, texts.source);
            for (place, source) in live.sources().into_iter().enumerate() {
                let picked = live.effect.app == source.file;
                if source_row(ui, texts, place, &source, picked).clicked() {
                    live.follow(source.file);
                }
            }
            if live.is_waiting()
                && let Some(source) = live.sources().last()
            {
                ui.weak(format!("{} {}", source.name, texts.waiting));
            }
            ui.add_space(10.0);
            let label = title(ui, texts.sensitivity);
            let sensitivity = &mut live.effect.sensitivity;
            slider(ui, Slider::new(sensitivity, 1..=5)).labelled_by(label.id);
            ends(ui, texts.low, texts.high);
            ui.weak(texts.audio_note);
            ui.add_space(10.0);
        }
        let label = title(ui, texts.brightness);
        let brightness = &mut live.effect.brightness;
        slider(ui, Slider::new(brightness, 10..=100)).labelled_by(label.id);
        ui.add_space(10.0);
        if kind.has_speed() {
            let wanted = speed(ui, texts, live.effect.speed);
            if wanted != live.effect.speed {
                live.set_speed(wanted, since);
            }
        }
        if kind.has_direction() {
            title(ui, texts.direction);
            live.effect.reverse = pair(ui, live.effect.reverse, [texts.down, texts.up]);
            ui.add_space(10.0);
        }
        if live.has_autostart {
            ui.checkbox(&mut live.at_login, texts.at_login);
        }
    }

    fn live_foot(&mut self, ui: &mut Ui) -> Option<Job> {
        let texts = self.texts;
        let mut job = None;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().button_padding = vec2(14.0, 9.0);
            let model = &mut self.model;
            if !model.live.is_shown() {
                ui.add_enabled_ui(model.can_play(), |ui| {
                    if main_button(ui, texts.start).clicked() {
                        job = model.play();
                    }
                });
            }
            if model.live.is_playing() {
                let ink = palette(ui).ink;
                let text = RichText::new(texts.stop).font(strong(15.0));
                let button = Button::new(text).stroke(Stroke::new(1.0, ink));
                if ui.add_enabled(model.can_stop(), button).clicked() {
                    job = model.stop();
                }
            }
            // The box for the next login changes nothing that the memory shows.
            if job.is_none() && model.live.is_misunderstood() {
                job = model.play();
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let notice = texts.notice(model.notice());
                ui.label(RichText::new(notice).size(14.0));
            });
        });
        job
    }

    fn colors(&mut self, ui: &mut Ui) {
        let texts = self.texts;
        let choice = &mut self.model.choice;
        if choice.kind == Mode::Static {
            let each = pair(ui, choice.each_led, [texts.same_color, texts.each_led]);
            match (choice.each_led, each) {
                (false, true) => choice.paint_each(),
                _ => choice.each_led = each,
            }
            ui.add_space(4.0);
        }
        let variant = multicolor(choice.kind).is_some();
        let before = choice.color;
        ui.horizontal(|ui| {
            for (color, name) in SWATCHES.into_iter().zip(texts.swatches) {
                let picked = choice.color == color && !(variant && choice.multicolor);
                if swatch(ui, name, Some(color), picked).clicked() {
                    choice.color = color;
                    choice.multicolor = false;
                    self.typed = None;
                }
            }
            if variant && swatch(ui, texts.multicolor, None, choice.multicolor).clicked() {
                choice.multicolor = true;
            }
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size = vec2(40.0, 30.0);
            let Color { red, green, blue } = choice.color;
            color_button(ui, texts.other_color, &mut choice.color);
            let written = format!("#{red:02x}{green:02x}{blue:02x}");
            let mut text = self.typed.take().unwrap_or(written);
            let field = ui.add(TextEdit::singleline(&mut text).desired_width(80.0));
            field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, texts.other_color));
            if field.changed()
                && let Ok(color) = text.parse()
            {
                choice.color = color;
            }
            // What was typed stays until the field is left, even when it is no colour yet.
            self.typed = field.has_focus().then_some(text);
        });
        if choice.color != before {
            choice.multicolor = false;
        }
        if choice.paints() {
            ui.weak(texts.paint);
        }
    }

    fn alert(&mut self, ui: &mut Ui, alert: &Alert) -> Option<Job> {
        let texts = self.texts;
        let (title, help, action) = match alert {
            Alert::Untested(memory) => {
                let help = format!("{memory}. {}", texts.untested_help);
                (texts.untested, help, texts.try_one)
            }
            Alert::Failed(Failure::Rival) => {
                (texts.rival, texts.rival_help.to_owned(), texts.retry)
            }
            Alert::Failed(Failure::Other(why)) => (texts.failed, why.clone(), texts.retry),
        };
        let mut clicked = false;
        egui::Frame::new()
            .stroke(Stroke::new(2.0, palette(ui).ink))
            .corner_radius(RADIUS)
            .inner_margin(14.0)
            .show(ui, |ui| {
                const BUTTON: f32 = 176.0;
                let words = vec2(ui.available_width() - BUTTON - 16.0, 0.0);
                let words = ui
                    .allocate_ui(words, |ui| {
                        ui.set_min_width(words.x);
                        ui.label(RichText::new(title).font(strong(15.0)));
                        ui.label(RichText::new(help).size(14.0));
                    })
                    .response
                    .rect;
                let button = Rect::from_min_size(
                    pos2(words.right() + 16.0, words.center().y - 16.0),
                    vec2(BUTTON, 32.0),
                );
                let ink = palette(ui).ink;
                let action = RichText::new(action).font(strong(15.0));
                let action = Button::new(action).stroke(Stroke::new(1.0, ink));
                clicked = ui.put(button, action).clicked();
            });
        let now = ui.input(|input| input.time);
        match alert {
            _ if !clicked => None,
            Alert::Untested(_) => self.model.first_trial(now),
            Alert::Failed(_) => self.model.retry(now),
        }
    }

    fn foot(&mut self, ui: &mut Ui) -> Option<Job> {
        let texts = self.texts;
        let now = ui.input(|input| input.time);
        let mut job = None;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let ready = self.model.can_change();
            ui.spacing_mut().button_padding = vec2(14.0, 9.0);
            ui.add_enabled_ui(ready, |ui| {
                if main_button(ui, texts.save).clicked() {
                    job = self.model.change(Storage::Stored, now);
                }
                let ink = palette(ui).ink;
                let text = RichText::new(texts.try_it).font(strong(15.0));
                let button = Button::new(text).stroke(Stroke::new(1.0, ink));
                if ui.add(button).clicked() {
                    job = self.model.change(Storage::Temporary, now);
                }
            });
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let notice = texts.notice(self.model.notice());
                ui.label(RichText::new(notice).size(14.0));
            });
        });
        job
    }
}

/// A part of the window, from its top left corner.
fn part(ui: &mut Ui, name: &str, rect: Rect) -> Ui {
    let layout = Layout::top_down(Align::Min);
    let builder = UiBuilder::new().id_salt(name).max_rect(rect).layout(layout);
    ui.new_child(builder)
}

/// Shows what is too high for the window by scrolling.
fn scroll(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, content);
}

fn centered<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) {
    let window = ui.max_rect();
    let width = (window.width() - 80.0).min(560.0);
    let left = pos2(window.left() + 40.0, window.top() + 56.0);
    let mut inner = part(ui, "page", Rect::from_min_size(left, vec2(width, 400.0)));
    content(&mut inner);
}

fn title(ui: &mut Ui, text: &str) -> Response {
    ui.label(RichText::new(text).font(strong(15.0)))
}

/// The button of what the window is for: ink and paper the other way round.
fn main_button(ui: &mut Ui, text: &str) -> Response {
    let Palette { ink, panel, .. } = *palette(ui);
    let text = RichText::new(text).font(strong(15.0)).color(panel);
    let response = ui.add(Button::new(text).fill(ink).stroke(Stroke::new(1.0, ink)));
    focus_ring(ui, &response, response.rect.expand(3.0), ink);
    response
}

fn slider(ui: &mut Ui, slider: Slider<'_>) -> Response {
    ui.scope(|ui| {
        let ink = palette(ui).ink;
        let visuals = ui.visuals_mut();
        visuals.selection.bg_fill = ink;
        for widget in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
        ] {
            // The handle is a ring that fills itself.
            widget.fg_stroke = Stroke::new(6.0, ink);
        }
        ui.add(slider.show_value(false))
    })
    .inner
}

/// What both ends of the slider above mean.
fn ends(ui: &mut Ui, first: &str, last: &str) {
    ui.allocate_ui(vec2(ui.spacing().slider_width, 18.0), |ui| {
        ui.horizontal(|ui| {
            ui.weak(RichText::new(first).small());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.weak(RichText::new(last).small());
            });
        });
    });
    ui.add_space(10.0);
}

fn speed(ui: &mut Ui, texts: &Texts, speed: Speed) -> Speed {
    let label = title(ui, texts.speed);
    let place = Speed::ALL.iter().position(|&known| known == speed);
    let mut step = place.unwrap_or_default();
    slider(ui, Slider::new(&mut step, 0..=Speed::ALL.len() - 1)).labelled_by(label.id);
    ends(ui, texts.slow, texts.fast);
    Speed::ALL[step]
}

/// Opens a picker of any colour.
fn color_button(ui: &mut Ui, name: &str, color: &mut Color) {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size = vec2(40.0, 30.0);
        let mut parts = [color.red, color.green, color.blue];
        let button = ui.color_edit_button_srgb(&mut parts);
        button.widget_info(|| WidgetInfo::labeled(Role::ColorWell, true, name));
        if button.changed() {
            let [red, green, blue] = parts;
            *color = Color { red, green, blue };
        }
    });
}

/// A sound to follow, with its level now.
fn source_row(ui: &mut Ui, texts: &Texts, place: usize, source: &Source, picked: bool) -> Response {
    /// Below this level nobody hears anything.
    const SILENT: f64 = 0.002;
    const METER: Vec2 = vec2(56.0, 4.0);
    let palette = palette(ui);
    let width = ui.available_width().min(300.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
    let id = ui.scope_id().with(("source", place));
    let response = ui.interact(rect, id, Sense::click());
    let name = match source.file {
        Some(_) => source.name.as_str(),
        None => texts.all_sound,
    };
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, picked, name));
    let ink = if picked {
        ui.painter().rect_filled(rect, RADIUS, palette.ink);
        palette.panel
    } else {
        let fill = if response.hovered() {
            palette.hover
        } else {
            palette.raised
        };
        ui.painter().rect_filled(rect, RADIUS, fill);
        palette.ink
    };
    let inside = rect.shrink2(vec2(10.0, 0.0));
    let painter = ui
        .painter()
        .with_clip_rect(inside.with_max_x(inside.right() - METER.x - 8.0));
    let font = FontId::proportional(14.0);
    painter.text(inside.left_center(), Align2::LEFT_CENTER, name, font, ink);
    let state = match source.level {
        None => Some(texts.closed),
        Some(level) if level < SILENT => Some(texts.silent),
        Some(_) => None,
    };
    let painter = ui.painter();
    if let Some(state) = state {
        let font = FontId::proportional(13.0);
        let ink = ink.gamma_multiply(0.75);
        painter.text(
            inside.right_center(),
            Align2::RIGHT_CENTER,
            state,
            font,
            ink,
        );
    } else {
        let corner = inside.right_center() - vec2(METER.x, METER.y / 2.0);
        let meter = Rect::from_min_size(corner, METER);
        painter.rect_filled(meter, 2, ink.gamma_multiply(0.22));
        let level = source.level.unwrap_or_default() as f32;
        painter.rect_filled(meter.with_max_x(meter.left() + METER.x * level), 2, ink);
    }
    focus_ring(ui, &response, rect, palette.muted);
    response
}

/// The picture next to the name of an effect of the PC: from the bottom of the first module, over
/// all of them when the effect does.
fn live_row(live: &Live, kind: LiveMode, since: f64) -> Vec<Color32> {
    let effect = LiveEffect {
        mode: kind,
        ..live.effect.clone()
    };
    let color = |led: u8| {
        let place = Place {
            module: usize::from(if kind.has_speed() { led / 2 } else { 0 }),
            modules: 4,
            led: ROW_LEDS - 1 - led,
            leds: ROW_LEDS,
        };
        live_color(&effect, place, live.played(since), live.senses())
    };
    (0..ROW_LEDS).map(color).collect()
}

fn live_color(effect: &LiveEffect, place: Place, seconds: f64, senses: &Senses) -> Color32 {
    let shade = shade(effect, place, seconds, senses);
    color32(preview::live(effect.mode, shade))
}

/// Two choices side by side; gives whether the second one is taken.
fn pair(ui: &mut Ui, second: bool, names: [&str; 2]) -> bool {
    let palette = palette(ui);
    let mut taken = second;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (i, name) in names.into_iter().enumerate() {
            let is_second = i == 1;
            let picked = second == is_second;
            let (fill, ink) = if picked {
                (palette.ink, palette.panel)
            } else {
                (palette.raised, palette.ink)
            };
            let radius = if is_second {
                CornerRadius {
                    nw: 0,
                    sw: 0,
                    ..RADIUS
                }
            } else {
                CornerRadius {
                    ne: 0,
                    se: 0,
                    ..RADIUS
                }
            };
            let button = Button::new(RichText::new(name).color(ink))
                .fill(fill)
                .stroke(Stroke::new(1.0, palette.line))
                .corner_radius(radius);
            let response = ui.add(button);
            response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, picked, name));
            focus_ring(ui, &response, response.rect.expand(2.0), palette.ink);
            if response.clicked() {
                taken = is_second;
            }
        }
    });
    taken
}

/// A colour that is one click away, or the multicolour variant without one.
fn swatch(ui: &mut Ui, name: &str, color: Option<Color>, picked: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let response = response.on_hover_text(name);
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, picked, name));
    let ink = palette(ui).ink;
    let painter = ui.painter();
    match color {
        Some(color) => {
            painter.circle_filled(rect.center(), 14.0, color32(color));
        }
        None => wheel(painter, rect.shrink(0.5)),
    }
    painter.circle_stroke(
        rect.center(),
        13.5,
        Stroke::new(1.0, Color32::from_black_alpha(64)),
    );
    if picked || response.has_focus() {
        let width = if response.has_focus() { 3.0 } else { 2.0 };
        painter.circle_stroke(rect.center(), 17.0, Stroke::new(width, ink));
    }
    response
}

/// All the colours, around a circle.
fn wheel(painter: &egui::Painter, rect: Rect) {
    const PARTS: u32 = 36;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.center(), Color32::WHITE);
    for part in 0..=PARTS {
        let turn = part as f32 / PARTS as f32;
        let hue = egui::ecolor::Hsva::new(turn, 1.0, 1.0, 1.0);
        let at = rect.center() + Vec2::angled(turn * std::f32::consts::TAU) * rect.width() / 2.0;
        mesh.colored_vertex(at, hue.into());
        if part > 0 {
            mesh.add_triangle(0, part, part + 1);
        }
    }
    painter.add(mesh);
}

fn effect_row(ui: &mut Ui, name: &str, colors: &[Color32], picked: bool) -> Response {
    let palette = palette(ui);
    let size = vec2(ui.available_width(), 32.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, picked, name));
    let ink = if picked {
        ui.painter().rect_filled(rect, RADIUS, palette.ink);
        palette.panel
    } else {
        if response.hovered() {
            ui.painter().rect_filled(rect, RADIUS, palette.hover);
        }
        palette.ink
    };
    let bar = Rect::from_center_size(pos2(rect.left() + 31.0, rect.center().y), vec2(46.0, 10.0));
    gradient(ui.painter(), bar, colors, true);
    let at = pos2(bar.right() + 10.0, rect.center().y);
    let font = FontId::proportional(15.0);
    ui.painter().text(at, Align2::LEFT_CENTER, name, font, ink);
    focus_ring(ui, &response, rect, palette.muted);
    response
}

/// The light of the LEDs, which mixes between two of them.
fn gradient(painter: &egui::Painter, rect: Rect, colors: &[Color32], horizontal: bool) {
    let (Some(&first), Some(&last)) = (colors.first(), colors.last()) else {
        return;
    };
    let mut mesh = Mesh::default();
    let mut row = |part: f32, color: Color32| {
        let ends = if horizontal {
            let x = rect.left() + rect.width() * part;
            [pos2(x, rect.top()), pos2(x, rect.bottom())]
        } else {
            let y = rect.top() + rect.height() * part;
            [pos2(rect.left(), y), pos2(rect.right(), y)]
        };
        let next = mesh.vertices.len() as u32;
        for end in ends {
            mesh.colored_vertex(end, color);
        }
        if next > 0 {
            mesh.add_triangle(next - 2, next - 1, next);
            mesh.add_triangle(next - 1, next, next + 1);
        }
    };
    row(0.0, first);
    for (i, &color) in colors.iter().enumerate() {
        row((i as f32 + 0.5) / colors.len() as f32, color);
    }
    row(1.0, last);
    painter.add(mesh);
}

/// What the light of a module gives to what is around it.
fn glow(painter: &egui::Painter, bar: Rect, colors: &[Color32]) {
    let count = colors.len().max(1) as f32;
    let mean = |part: fn(&Color32) -> u8| {
        let sum: f32 = colors.iter().map(|color| f32::from(part(color))).sum();
        (sum / count) as u8
    };
    let (red, green, blue) = (mean(Color32::r), mean(Color32::g), mean(Color32::b));
    let strength = f32::from(red.max(green).max(blue)) / 255.0;
    let shadow = Shadow {
        offset: [0, 0],
        blur: (16.0 + 26.0 * strength) as u8,
        spread: 4,
        color: Color32::from_rgb(red, green, blue).gamma_multiply(0.6 * strength),
    };
    painter.add(shadow.as_shape(bar, 2));
}

fn focus_ring(ui: &Ui, response: &Response, rect: Rect, color: Color32) {
    if response.has_focus() {
        ui.painter()
            .rect_stroke(rect, RADIUS, Stroke::new(2.0, color), StrokeKind::Middle);
    }
}

fn color32(color: Color) -> Color32 {
    Color32::from_rgb(color.red, color.green, color.blue)
}

#[cfg(test)]
mod tests {
    use dimmglow_core::bus::Address;
    use dimmglow_core::ene::Controller;
    use dimmglow_live::control::State;
    use eframe::egui::{Key, Theme};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};

    use super::*;
    use crate::live::tests::{playing, sound};
    use crate::look;
    use crate::text::Language;

    struct Desk {
        view: View,
        wishes: Vec<Wish>,
        /// What the PC plays, for the window that asks from time to time.
        live: State,
    }

    type Screen = Harness<'static, Desk>;

    fn screen(report: Report) -> Screen {
        let mut view = View::new(Language::English.texts());
        let live = match &report {
            Report::Found { live, .. } => live.clone(),
            _ => State::default(),
        };
        view.receive(report, 0.0);
        let desk = Desk {
            view,
            wishes: Vec::new(),
            live,
        };
        let mut screen = Harness::builder()
            .with_size(vec2(900.0, 620.0))
            .with_theme(Theme::Light)
            .with_context_setup(|ctx| look::install(ctx, None))
            .build_ui_state(
                |ui, desk: &mut Desk| {
                    // The harness leaves a margin that the real window does not have.
                    let window = ui.ctx().content_rect();
                    let wish = desk.view.show(&mut part(ui, "window", window));
                    if wish == Some(Wish::Do(Job::Watch)) {
                        desk.view.receive(Report::Live(desk.live.clone()), 0.0);
                    } else {
                        desk.wishes.extend(wish);
                    }
                },
                desk,
            );
        screen.run_steps(2);
        screen
    }

    fn found(untested: Option<&str>) -> Report {
        let controller = |address| Controller {
            address: Address::new(address).unwrap(),
            name: "AUDA0-E6K5-0101".into(),
            leds: 8,
            direct: false,
            mode: Mode::Off.number(),
            speed: Speed::Normal as u8,
            direction: 0,
            colors: vec![Color::BLACK; 8],
            double_fade: false,
        };
        Report::Found {
            controllers: vec![controller(0x70), controller(0x71)],
            untested: untested.map(Into::into),
            live: State::default(),
        }
    }

    fn click(screen: &mut Screen, role: Role, name: &str) {
        screen.get_by_role_and_label(role, name).click();
        screen.run_steps(3);
    }

    fn pick(screen: &mut Screen, name: &str) {
        click(screen, Role::RadioButton, name);
    }

    fn sees(screen: &Screen, text: &str) -> bool {
        screen.query_by_label_contains(text).is_some()
    }

    fn model(screen: &Screen) -> &Model {
        &screen.state().view.model
    }

    /// The effect that the last wish sends to each module.
    fn sent(screen: &Screen) -> (Storage, Vec<Effect>) {
        match screen.state().wishes.last() {
            Some(Wish::Do(Job::Change(change))) => {
                let effects = change.effects.iter().map(|(_, effect)| effect.clone());
                (change.storage, effects.collect())
            }
            other => panic!("expected a change, got {other:?}"),
        }
    }

    #[test]
    fn shows_only_the_settings_that_the_effect_has() {
        let mut screen = screen(found(None));
        let texts = Language::English.texts();
        for kind in model(&screen).kinds().collect::<Vec<_>>() {
            pick(&mut screen, texts.kind(kind));
            assert_eq!(model(&screen).choice.kind, kind);
            let chosen = |kind| {
                let row = screen.get_by_role_and_label(Role::RadioButton, texts.kind(kind));
                row.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
            };
            let all = model(&screen).kinds().filter(|&kind| chosen(kind));
            assert_eq!(all.collect::<Vec<_>>(), [kind]);
            let shown = [
                texts.color,
                texts.brightness,
                texts.speed,
                texts.direction,
                texts.off,
            ]
            .map(|title| screen.query_all_by_label(title).next().is_some());
            let expected = [
                kind.has_colors(),
                kind.has_colors(),
                kind.has_speed(),
                kind.has_direction(),
                kind == Mode::Off,
            ];
            assert_eq!(shown, expected, "{}", kind.name());
        }
    }

    #[test]
    fn the_buttons_send_what_is_chosen() {
        let mut screen = screen(found(None));
        pick(&mut screen, "Chase");
        pick(&mut screen, "Blue");
        pick(&mut screen, "Upwards");
        click(&mut screen, Role::Button, "Try");
        let chase = |mode, colors| Effect::new(mode, colors, None, true).unwrap();
        let blue = chase(Mode::Chase, vec!["1f3bff".parse().unwrap()]);
        assert_eq!(sent(&screen), (Storage::Temporary, vec![blue.clone(); 2]));
        assert!(sees(&screen, "Sending"));

        click(&mut screen, Role::Button, "Save");
        assert_eq!(screen.state().wishes.len(), 1, "one change at a time");
        screen
            .state_mut()
            .view
            .receive(Report::Changed(vec![]), 0.0);
        screen.run_steps(2);
        assert!(sees(&screen, "On trial"));

        pick(&mut screen, "Multicolour");
        assert!(sees(&screen, "Preview only"));
        click(&mut screen, Role::Button, "Save");
        let every = chase(Mode::SpectrumChase, vec![]);
        assert_eq!(sent(&screen), (Storage::Stored, vec![every; 2]));

        // A colour of its own ends the multicolour effect.
        pick(&mut screen, "Red");
        assert!(!model(&screen).choice.multicolor);
        pick(&mut screen, "Downwards");
        assert!(!model(&screen).choice.reverse);
    }

    #[test]
    fn a_module_can_be_left_out() {
        let mut screen = screen(found(None));
        pick(&mut screen, "Rainbow");
        assert!(sees(&screen, "All the modules change"));
        click(&mut screen, Role::CheckBox, "Module 1");
        assert!(sees(&screen, "One module changes"));
        click(&mut screen, Role::Button, "Try");
        assert_eq!(sent(&screen).1.len(), 1);
        screen
            .state_mut()
            .view
            .receive(Report::Changed(vec![]), 0.0);
        click(&mut screen, Role::CheckBox, "Module 2");
        click(&mut screen, Role::Button, "Try");
        let changes = screen.state().wishes.iter();
        let changes = changes.filter(|wish| matches!(wish, Wish::Do(Job::Change(_))));
        assert_eq!(changes.count(), 1, "nothing to change");
    }

    #[test]
    fn leds_are_painted_with_the_mouse() {
        let mut screen = screen(found(None));
        pick(&mut screen, "Static");
        assert!(screen.query_by_label("Module 1, LED 1").is_none());
        pick(&mut screen, "Green");
        pick(&mut screen, "LED by LED");
        pick(&mut screen, "Red");
        click(&mut screen, Role::Button, "Module 1, LED 1");
        let green: Color = "00c853".parse().unwrap();
        let painted = |screen: &Screen, module: usize| -> Vec<usize> {
            let leds = model(screen).choice.painted[module].iter().enumerate();
            leds.filter(|(_, led)| **led != green)
                .map(|(i, _)| i)
                .collect()
        };
        assert_eq!(
            (painted(&screen, 0), painted(&screen, 1)),
            (vec![0], vec![])
        );

        // The first LED is at the top, as on the real memory, and dragging paints on the way.
        let at = |name: &str| screen.get_by_label(name).rect();
        let (top, next) = (at("Module 2, LED 1"), at("Module 2, LED 2"));
        assert!(top.top() < next.top());
        screen.drag_at(top.center());
        screen.run_steps(2);
        screen.hover_at(next.center());
        screen.run_steps(2);
        screen.drop_at(next.center());
        screen.run_steps(2);
        assert_eq!(painted(&screen, 1), [0, 1]);

        // The light of each LED fills its place, but for a line, and shows where the mouse is.
        let third = screen.get_by_label("Module 1, LED 3").rect();
        screen.hover_at(third.center());
        screen.run_steps(2);
        let drawn = |screen: &Screen, name: &str| -> Vec<(f32, f32)> {
            let led = screen.get_by_label(name).rect();
            let rects = shapes(screen).filter_map(|shape| match shape {
                egui::Shape::Rect(rect) if led.contains(rect.rect.center()) => Some(rect),
                _ => None,
            });
            let inside = rects.filter(|rect| near(rect.rect.width(), led.width()));
            let line = |rect: &egui::epaint::RectShape| led.bottom() - rect.rect.bottom();
            inside
                .map(|rect| (line(rect).round(), rect.stroke.width))
                .collect()
        };
        assert_eq!(drawn(&screen, "Module 1, LED 2"), [(1.0, 0.0)]);
        assert_eq!(drawn(&screen, "Module 1, LED 3"), [(1.0, 0.0), (1.0, 2.0)]);

        let chosen = |name: &str| {
            let half = screen.get_by_role_and_label(Role::RadioButton, name);
            half.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
        };
        assert!(chosen("LED by LED") && !chosen("Same everywhere"));

        // A module that is left out cannot be painted.
        click(&mut screen, Role::CheckBox, "Module 1");
        assert!(screen.query_by_label("Module 1, LED 1").is_none());

        // The settings and the painting are still there after another look.
        pick(&mut screen, "Same everywhere");
        assert!(!model(&screen).choice.each_led);
    }

    #[test]
    fn a_color_can_be_typed() {
        let mut screen = screen(found(None));
        pick(&mut screen, "Breathing");
        pick(&mut screen, "Multicolour");
        let field = |screen: &Screen| {
            let field = screen.get_by_role_and_label(Role::TextInput, "Other colour");
            field.value().unwrap_or_default()
        };
        click(&mut screen, Role::TextInput, "Other colour");
        screen.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
        screen.run_steps(2);
        let input = screen.get_by_role_and_label(Role::TextInput, "Other colour");
        input.type_text("#1020");
        screen.run_steps(3);
        assert_eq!(field(&screen), "#1020");
        assert!(model(&screen).choice.multicolor, "not a colour yet");
        let input = screen.get_by_role_and_label(Role::TextInput, "Other colour");
        input.type_text("30");
        screen.run_steps(3);
        assert_eq!(model(&screen).choice.color, "102030".parse().unwrap());
        assert!(!model(&screen).choice.multicolor);

        // What is no colour goes away with the focus.
        let input = screen.get_by_role_and_label(Role::TextInput, "Other colour");
        input.type_text("zz");
        screen.run_steps(3);
        assert_eq!(field(&screen), "#102030zz");
        pick(&mut screen, "Static");
        screen.run_steps(2);
        assert_eq!(field(&screen), "#102030");
    }

    #[test]
    fn the_sliders_change_speed_and_brightness() {
        let mut screen = screen(found(None));
        pick(&mut screen, "Breathing");
        let speed = |screen: &Screen| model(screen).choice.speed;
        let slider = |name| (Role::Slider, name);
        let (role, name) = slider("Speed");
        screen
            .get_by_role_and_label(role, name)
            .increment_accesskit();
        screen.run_steps(3);
        assert_eq!(speed(&screen), Speed::Fast);
        screen
            .get_by_role_and_label(role, name)
            .set_value_accesskit(0.0);
        screen.run_steps(3);
        assert_eq!(speed(&screen), Speed::Slowest);
        let fastest = f64::from(Speed::ALL.len() as u8 - 1);
        for value in [fastest, fastest + 1.0] {
            let slider = screen.get_by_role_and_label(role, name);
            slider.set_value_accesskit(value);
            screen.run_steps(3);
            assert_eq!(speed(&screen), Speed::Fastest);
        }
        let (role, name) = slider("Brightness");
        screen
            .get_by_role_and_label(role, name)
            .set_value_accesskit(40.0);
        screen.run_steps(3);
        assert_eq!(model(&screen).choice.brightness, 40);
    }

    #[test]
    fn a_missing_driver_leads_to_its_site() {
        let mut screen = screen(Report::Blocked(Blocked::NoDriver));
        assert!(sees(&screen, "PawnIO is missing") && sees(&screen, "anti-cheat"));
        click(&mut screen, Role::Button, "Open the PawnIO website");
        assert_eq!(screen.state().wishes, [Wish::Open(DRIVER_SITE)]);
        click(&mut screen, Role::Button, "Check again");
        assert_eq!(screen.state().wishes[1], Wish::Do(Job::Look));
        assert!(sees(&screen, "Looking for the memory"));
    }

    #[test]
    fn other_obstacles_do_not_mention_the_driver() {
        let screen = screen(Report::Blocked(Blocked::Other("no luck".into())));
        assert!(sees(&screen, "no luck") && sees(&screen, "Check again"));
        assert!(!sees(&screen, "PawnIO"));
    }

    #[test]
    fn an_alert_leads_to_another_try() {
        let mut screen = screen(found(None));
        assert!(!sees(&screen, "Try again"));
        click(&mut screen, Role::Button, "Save");
        let rival = Report::Failed(Failure::Rival);
        screen.state_mut().view.receive(rival, 0.0);
        screen.run_steps(2);
        assert!(sees(&screen, "Another program took the lighting back"));
        click(&mut screen, Role::Button, "Try again");
        assert_eq!(
            (screen.state().wishes.len(), sent(&screen).0),
            (2, Storage::Stored)
        );

        let other = Report::Failed(Failure::Other("no luck".into()));
        screen.state_mut().view.receive(other, 0.0);
        screen.run_steps(2);
        assert!(sees(&screen, "did not take the setting") && sees(&screen, "no luck"));
    }

    #[test]
    fn untested_memory_starts_with_one_module() {
        let mut screen = screen(found(Some("G Skill Intl F5-B")));
        assert!(sees(&screen, "G Skill Intl F5-B"));
        click(&mut screen, Role::Button, "Save");
        assert_eq!(screen.state().wishes, []);
        click(&mut screen, Role::Button, "Try on one module");
        let (storage, effects) = sent(&screen);
        assert_eq!((storage, effects.len()), (Storage::Temporary, 1));
    }

    #[test]
    fn the_keyboard_reaches_everything() {
        let mut screen = screen(found(None));
        let mut reached = Vec::new();
        for _ in 0..40 {
            screen.key_press(Key::Tab);
            screen.run_steps(2);
            let focused =
                screen.get_all(egui_kittest::kittest::by().predicate(|node| node.is_focused()));
            let names: Vec<_> = focused
                .filter_map(|node| node.accesskit_node().label())
                .collect();
            for name in ["Module 1", "Rainbow", "Save"] {
                if names.iter().any(|label| label == name) {
                    let at = screen.get_by_label(name).rect();
                    let ring = shapes(&screen).any(|shape| match shape {
                        egui::Shape::Rect(rect) => {
                            near(rect.stroke.width, 2.0)
                                && rect.fill == Color32::TRANSPARENT
                                && rect.rect.expand(0.1).contains_rect(at)
                                && at.expand(4.0).contains_rect(rect.rect)
                        }
                        _ => false,
                    });
                    assert!(ring, "nothing shows that the keyboard is on {name}");
                }
            }
            reached.extend(names);
        }
        for name in ["Module 1", "Rainbow", "Off", "Try", "Save"] {
            assert!(
                reached.iter().any(|label| label == name),
                "{name}: {reached:?}"
            );
        }
    }

    #[test]
    fn a_painted_led_shines_where_it_was_painted() {
        let mut screen = screen(found(None));
        pick(&mut screen, "Static");
        pick(&mut screen, "LED by LED");
        pick(&mut screen, "Blue");
        click(&mut screen, Role::Button, "Module 1, LED 1");
        let place = screen.get_by_label("Module 1, LED 1").rect();
        let blue = color32("1f3bff".parse().unwrap());
        let shines = shapes(&screen).any(|shape| match shape {
            egui::Shape::Rect(rect) => rect.fill == blue && place.contains(rect.rect.center()),
            _ => false,
        });
        assert!(shines);
    }

    /// How many corners of the LEDs of this module are drawn with this colour.
    fn lit(screen: &Screen, name: &str, color: Color32) -> usize {
        // The module is above its name.
        let name = screen.get_by_role_and_label(Role::CheckBox, name).rect();
        let vertices = shapes(screen).filter_map(|shape| match shape {
            egui::Shape::Mesh(mesh) => Some(&mesh.vertices),
            _ => None,
        });
        let inside = vertices
            .flatten()
            .filter(|vertex| name.x_range().contains(vertex.pos.x));
        inside.filter(|vertex| vertex.color == color).count()
    }

    #[test]
    fn an_effect_starts_again_when_it_changes() {
        // The rainbow has a pure red at its very start only.
        let starts = |screen: &Screen| lit(screen, "Module 1", Color32::RED) > 0;
        let mut screen = screen(found(None));
        screen.run_steps(50);
        screen
            .get_by_role_and_label(Role::RadioButton, "Rainbow")
            .click();
        while model(&screen).choice.kind != Mode::Rainbow {
            screen.step();
        }
        screen.step();
        assert!(starts(&screen));
        screen.run_steps(3);
        assert!(!starts(&screen));
    }

    /// The seconds of the effect in the picture of the first module, and in the one that leaves.
    fn drawn(screen: &Screen) -> (f64, Option<f64>) {
        let (_, smooth) = screen.state().view.drawn[0].clone().unwrap();
        (smooth.played(), smooth.leaving().map(|(played, _)| played))
    }

    /// Lets the window go on until an old picture leaves, or has left.
    fn wait(screen: &mut Screen, leaving: bool) {
        for _ in 0..300 {
            if drawn(screen).1.is_some() == leaving {
                return;
            }
            screen.step();
        }
        panic!("no old picture leaves: {leaving}");
    }

    #[test]
    fn each_button_starts_the_preview_again() {
        let texts = Language::English.texts();
        for (untested, button) in [
            (None, texts.try_it),
            (None, texts.save),
            (Some("F5-B"), texts.try_one),
        ] {
            let mut screen = screen(found(untested));
            pick(&mut screen, "Rainbow");
            screen.run_steps(100);
            click(&mut screen, Role::Button, button);
            wait(&mut screen, true);
            let (new, _) = drawn(&screen);
            assert!(new < 0.2, "{button}: {new}");
        }
    }

    #[test]
    fn the_answer_of_the_modules_moves_the_preview_without_a_jump() {
        let mut screen = screen(found(None));
        pick(&mut screen, "Rainbow");
        screen.run_steps(50);
        let (before, _) = drawn(&screen);
        click(&mut screen, Role::Button, "Try");
        wait(&mut screen, true);
        let (new, old) = drawn(&screen);
        assert!(new < 0.2 && old.unwrap() > before, "both are mixed: {new}");
        wait(&mut screen, false);

        // The real modules are 0.2 s further.
        let (played, _) = drawn(&screen);
        let millis = ((played + 0.2) * 1000.0) as u32;
        let started = [0x70, 0x71].map(|address| (Address::new(address).unwrap(), millis));
        let now = screen.ctx.input(|input| input.time);
        let report = Report::Changed(started.to_vec());
        screen.state_mut().view.receive(report, now);
        screen.step();
        let (after, old) = drawn(&screen);
        let passed = screen.ctx.input(|input| input.time) - now;
        assert_eq!(old, None);
        assert!((0.0..0.1).contains(&(after - played - passed)), "{after}");
        screen.run_steps(300);
        let passed = screen.ctx.input(|input| input.time) - now;
        let (after, _) = drawn(&screen);
        assert!((after - f64::from(millis) / 1000.0 - passed).abs() < 0.01);
    }

    #[test]
    fn two_pictures_are_mixed() {
        let mut screen = screen(found(None));
        pick(&mut screen, "Rainbow");
        let view = &mut screen.state_mut().view;
        let effect = view.model.choice.effect(0);
        let spot = Spot {
            module: 0,
            led: 0,
            leds: 8,
        };
        let color = |played| color32(preview::led(&effect, spot, played));
        let mut smooth = Smooth::new(0.0, 0.0);
        smooth.follow(0.0, 2.0);
        smooth.follow(0.1, 2.1);
        view.drawn[0] = Some((effect.clone(), smooth));
        let mixed = color(2.1).lerp_to_gamma(color(0.1), 0.75);
        assert_eq!(view.color(spot), Some(mixed));
        assert!(mixed != color(2.1) && mixed != color(0.1));
    }

    #[test]
    fn the_modules_of_a_preview_start_one_after_the_other() {
        let mut screen = screen(found(None));
        pick(&mut screen, "Rainbow");
        let now = screen.ctx.input(|input| input.time);
        let time = now - screen.state().view.started.unwrap();
        let effect = model(&screen).choice.effect(0);
        let first = |time| {
            let spot = Spot {
                module: 0,
                led: 0,
                leds: 8,
            };
            color32(preview::led(&effect, spot, time))
        };
        assert_ne!(first(time), first(time - 0.05));
        assert!(lit(&screen, "Module 1", first(time)) > 0);
        assert!(lit(&screen, "Module 2", first(time - 0.05)) > 0);
    }

    #[test]
    fn a_module_shows_the_step_that_it_is_at() {
        let mut playing = found(None);
        if let Report::Found { controllers, .. } = &mut playing {
            for controller in controllers {
                controller.mode = Mode::Chase.number();
                controller.colors = vec!["ff0000".parse().unwrap(); 8];
            }
        }
        let mut screen = screen(playing);
        let listen = Job::Listen([0x70, 0x71].map(|a| Address::new(a).unwrap()).to_vec());
        assert_eq!(screen.state().wishes, [Wish::Do(listen)]);
        let now = screen.ctx.input(|input| input.time);
        let steps = [(0x70, 0), (0x71, 20)].map(|(a, step)| (Address::new(a).unwrap(), step));
        let view = &mut screen.state_mut().view;
        view.receive(Report::Heard(steps.to_vec()), now);
        screen.run_steps(300);
        let passed = screen.ctx.input(|input| input.time) - now;
        // A turn has 32 steps of 61 ms.
        for (module, step) in [(0, 0.0), (1, 20.0)] {
            let (_, smooth) = screen.state().view.drawn[module].clone().unwrap();
            let far = (smooth.played() - passed) / 0.061 - step;
            assert!((far + 0.5).rem_euclid(32.0) < 1.6, "{module}: {far}");
        }
    }

    #[test]
    fn the_modules_shine_as_the_effect_says() {
        let mut screen = screen(found(None));
        pick(&mut screen, "Static");
        pick(&mut screen, "Green");
        let green = color32("00c853".parse().unwrap());
        // Two corners for each of 8 LEDs, and for both ends.
        assert_eq!(
            [
                lit(&screen, "Module 1", green),
                lit(&screen, "Module 2", green)
            ],
            [20, 20]
        );
        click(&mut screen, Role::CheckBox, "Module 1");
        assert_eq!(
            [
                lit(&screen, "Module 1", green),
                lit(&screen, "Module 2", green)
            ],
            [0, 20]
        );

        // A veil covers the one that is left out, and only that one.
        let veil = look::LIGHT.case.gamma_multiply(0.5);
        let veils: Vec<f32> = shapes(&screen)
            .filter_map(|shape| match shape {
                egui::Shape::Rect(rect) if rect.fill == veil => Some(rect.rect.center().x),
                _ => None,
            })
            .collect();
        let module = screen.get_by_label("Module 1").rect();
        assert!(veils.len() == 1 && near(veils[0], module.center().x));
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.6
    }

    fn modules(count: u8) -> Report {
        let Report::Found { controllers, .. } = found(None) else {
            unreachable!()
        };
        let controllers = (0..count).map(|i| Controller {
            address: Address::new(0x70 + i).unwrap(),
            ..controllers[0].clone()
        });
        Report::Found {
            controllers: controllers.collect(),
            untested: None,
            live: State::default(),
        }
    }

    #[test]
    fn the_modules_stand_in_the_middle_of_their_side() {
        for (count, step) in [(1, 58.0), (2, 58.0), (4, 58.0), (8, 250.0 / 8.0)] {
            let mut screen = screen(modules(count));
            pick(&mut screen, "Static");
            pick(&mut screen, "LED by LED");
            let at = |name: String| screen.get_by_label(&name).rect();
            let case = Rect::from_min_size(pos2(0.0, 0.0), vec2(CASE_WIDTH, 620.0));
            let middle = case.center().x - step * (f32::from(count) - 1.0) / 2.0;
            for module in 0..count {
                let x = middle + step * f32::from(module);
                let pick = at(format!("Module {}", module + 1));
                assert!(near(pick.center().x, x), "{count}: {pick:?}");
                assert!(near(pick.width(), step * 0.76) && near(pick.height(), 30.0));
                assert!(case.contains_rect(pick));
                for led in 1..=8 {
                    let rect = at(format!("Module {}, LED {led}", module + 1));
                    // From 23 down to 501: the module without its two ends.
                    assert!(near(rect.height(), 478.0 / 8.0), "{rect:?}");
                    assert!(near(rect.bottom(), 501.0 - 59.75 * (8.0 - led as f32)));
                    assert!(near(rect.center().x, x) && near(rect.width(), step * 0.62 - 12.0));
                }
                assert!(near(pick.center().y, 531.0), "just below the module");
            }
            let hint = screen.get_by_label_contains("All the modules").rect();
            assert!(
                near(hint.top(), 558.0) && near(hint.center().x, 145.0),
                "{hint:?}"
            );
        }
    }

    #[test]
    fn everything_lines_up() {
        let mut screen = screen(found(None));
        pick(&mut screen, "Rainbow");
        let at = |name: &str| screen.get_by_label(name).rect();
        let margin = CASE_WIDTH + MARGIN;
        let explain = at(Language::English.texts().explain);
        assert!(near(explain.left(), margin) && near(explain.top(), TABS_HEIGHT + MARGIN));
        let row = at("Rainbow");
        assert!(near(row.left(), margin - 8.0) && near(row.width(), LIST_WIDTH + 16.0));
        assert!(near(row.height(), 32.0) && near(at("Wave").top(), row.bottom()));
        assert!(near(at("Speed").left(), margin + LIST_WIDTH + 22.0));
        let (save, trial) = (at("Save"), at("Try"));
        assert!(near(save.right(), 900.0 - MARGIN) && trial.right() < save.left());
        for rect in [save, trial, at(Language::English.texts().preview)] {
            assert!(near(rect.center().y, 620.0 - FOOT_HEIGHT / 2.0), "{rect:?}");
        }
        assert!(near(at("Fast").right(), at("Speed").left() + 268.0));

        // The light of an effect stands before its name.
        let bars: Vec<Rect> = shapes(&screen)
            .filter_map(|shape| match shape {
                egui::Shape::Mesh(mesh) => Some(mesh.calc_bounds()),
                _ => None,
            })
            .collect();
        let bar = Rect::from_center_size(pos2(row.left() + 31.0, row.center().y), vec2(46.0, 10.0));
        let same = |rect: &&Rect| near(rect.min.distance(bar.min), 0.0) && near(rect.width(), 46.0);
        assert!(
            bars.iter()
                .any(|rect| same(&rect) && near(rect.height(), 10.0))
        );
        let name = shapes(&screen).find_map(|shape| match shape {
            egui::Shape::Text(text) if text.galley.text() == "Rainbow" => Some(text.pos.x),
            _ => None,
        });
        assert!(near(name.unwrap(), bar.right() + 10.0), "{name:?}");
    }

    #[test]
    fn a_page_without_modules_stays_readable() {
        let texts = Language::English.texts();
        let heading = |width: f32| {
            let mut screen = screen(Report::Blocked(Blocked::NoDriver));
            screen.set_size(vec2(width, 620.0));
            screen.run_steps(3);
            let rect = screen.get_by_label(texts.no_driver).rect();
            let help = screen.get_by_label(texts.no_driver_help).rect();
            assert!(
                near(rect.left(), 40.0) && near(rect.top(), 56.0),
                "{rect:?}"
            );
            help
        };
        let wide = heading(900.0);
        assert!(wide.right() <= 600.5 && wide.width() > 480.0, "{wide:?}");
        let narrow = heading(400.0);
        assert!(
            narrow.right() <= 360.5 && narrow.width() > 240.0,
            "{narrow:?}"
        );
    }

    #[test]
    fn the_button_of_an_alert_stands_beside_its_words() {
        let screen = screen(found(Some("G Skill Intl F5-B")));
        let button = screen.get_by_label("Try on one module").rect();
        let words = screen.get_by_label_contains("G Skill Intl F5-B").rect();
        let title = screen
            .get_by_label(Language::English.texts().untested)
            .rect();
        assert!(
            near(button.width(), 176.0) && near(button.height(), 32.0),
            "{button:?}"
        );
        // The frame has a margin of 14 and a line of 2.
        assert!(near(button.right(), 900.0 - MARGIN - 16.0), "{button:?}");
        assert!(
            words.right() <= button.left() - 15.0,
            "{words:?} {button:?}"
        );
        let middle = (title.top() + words.bottom()) / 2.0;
        assert!(
            (button.center().y - middle).abs() < 3.0,
            "{middle} {button:?}"
        );
    }

    fn shapes(screen: &Screen) -> impl Iterator<Item = &egui::Shape> {
        screen.output().shapes.iter().map(|shape| &shape.shape)
    }

    /// The circles around the swatch at this place, from the largest: radius and width.
    fn rings(screen: &Screen, name: &str) -> Vec<(f32, f32)> {
        let at = screen.get_by_role_and_label(Role::RadioButton, name).rect();
        let mut rings: Vec<_> = shapes(screen)
            .filter_map(|shape| match shape {
                egui::Shape::Circle(circle) if at.contains(circle.center) => {
                    Some((circle.radius, circle.stroke.width))
                }
                _ => None,
            })
            .collect();
        rings.sort_by(|a, b| b.0.total_cmp(&a.0));
        rings
    }

    #[test]
    fn the_chosen_color_has_a_ring() {
        let mut screen = screen(found(None));
        pick(&mut screen, "Breathing");
        pick(&mut screen, "Red");
        screen.state_mut().view.typed = None;
        assert_eq!(rings(&screen, "Blue"), [(14.0, 0.0), (13.5, 1.0)]);
        assert_eq!(rings(&screen, "Red")[0].0, 17.0);
        assert_eq!(rings(&screen, "Multicolour"), [(13.5, 1.0)]);
        pick(&mut screen, "Multicolour");
        assert_eq!(rings(&screen, "Red")[0].0, 14.0);
        assert_eq!(rings(&screen, "Multicolour")[0].0, 17.0);

        let at = screen.get_by_label("Multicolour").rect();
        let wheel = shapes(&screen).find_map(|shape| match shape {
            egui::Shape::Mesh(mesh) if near(mesh.calc_bounds().center().x, at.center().x) => {
                Some(mesh.clone())
            }
            _ => None,
        });
        let wheel = wheel.unwrap();
        assert!(wheel.is_valid());
        assert_eq!((wheel.vertices.len(), wheel.indices.len()), (38, 36 * 3));
        // Red on the right, then green and blue a third of a turn further.
        for (vertex, angle, color) in [
            (1, 0.0, Color32::RED),
            (13, 120.0, Color32::GREEN),
            (25, 240.0, Color32::BLUE),
            (37, 360.0, Color32::RED),
        ] {
            let vertex = wheel.vertices[vertex];
            let expected = at.center() + Vec2::angled(f32::to_radians(angle)) * 13.5;
            assert!(vertex.pos.distance(expected) < 0.1, "{angle}: {vertex:?}");
            assert_eq!(vertex.color, color);
        }
        for (part, triangle) in wheel.indices.chunks(3).enumerate() {
            let part = part as u32;
            assert_eq!(triangle, [0, part + 1, part + 2]);
        }
    }

    #[test]
    fn two_choices_look_like_one_button() {
        let mut screen = screen(found(None));
        pick(&mut screen, "Rainbow");
        let half = |name: &str| {
            let at = screen.get_by_role_and_label(Role::RadioButton, name).rect();
            let radius = shapes(&screen).find_map(|shape| match shape {
                egui::Shape::Rect(rect) if at.contains(rect.rect.center()) => {
                    Some(rect.corner_radius)
                }
                _ => None,
            });
            (at, radius.unwrap())
        };
        let ((down, left), (up, right)) = (half("Downwards"), half("Upwards"));
        assert!(near(down.right(), up.left()));
        // Round outside, square where they meet.
        assert_eq!(
            [left.nw, left.sw, left.ne, left.se],
            [RADIUS.nw, RADIUS.sw, 0, 0]
        );
        assert_eq!(
            [right.ne, right.se, right.nw, right.sw],
            [RADIUS.ne, RADIUS.se, 0, 0]
        );
    }

    #[test]
    fn a_module_lights_what_is_around_it() {
        let ctx = egui::Context::default();
        let bar = Rect::from_min_size(pos2(10.0, 20.0), vec2(20.0, 80.0));
        let halo = |colors: &[Color32]| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                glow(ui.painter(), bar, colors);
            });
            output.textures_delta.clear();
            match output.shapes.pop().map(|shape| shape.shape) {
                Some(egui::Shape::Rect(rect)) => (rect.rect, rect.blur_width, rect.fill),
                other => panic!("{other:?}"),
            }
        };
        let (rect, blur, fill) = halo(&[Color32::RED, Color32::BLACK]);
        assert_eq!((rect, blur), (bar.expand(4.0), 28.0));
        // Half of the light, at 0.6 times that half.
        let half = Color32::from_rgb(127, 0, 0).gamma_multiply(0.6 * 127.0 / 255.0);
        assert_eq!(fill, half);
        let (_, blur, fill) = halo(&[Color32::WHITE; 8]);
        assert_eq!((blur, fill), (42.0, Color32::WHITE.gamma_multiply(0.6)));
        assert_eq!(halo(&[Color32::BLACK; 8]).2, Color32::TRANSPARENT);
        assert_eq!(halo(&[]).2, Color32::TRANSPARENT);
    }

    #[test]
    fn the_light_mixes_between_two_leds_in_order() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(40.0, 80.0));
        let colors = [Color32::RED, Color32::GREEN];
        for (horizontal, expected) in [
            (false, [20.0, 40.0, 80.0, 100.0]),
            (true, [10.0, 20.0, 40.0, 50.0]),
        ] {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                gradient(ui.painter(), rect, &colors, horizontal);
                gradient(ui.painter(), rect, &[], horizontal);
            });
            output.textures_delta.clear();
            let shape = output.shapes.pop().unwrap().shape;
            let egui::Shape::Mesh(mesh) = shape else {
                panic!("not a mesh")
            };
            let rows: Vec<(f32, Color32)> = mesh
                .vertices
                .chunks(2)
                .map(|ends| {
                    let along = if horizontal {
                        ends[0].pos.x
                    } else {
                        ends[0].pos.y
                    };
                    (along, ends[0].color)
                })
                .collect();
            let shades = [Color32::RED, Color32::RED, Color32::GREEN, Color32::GREEN];
            let expected: Vec<_> = expected.into_iter().zip(shades).collect();
            assert_eq!(rows, expected);
            // Three bands of two triangles, each from one row to the next.
            let bands = [0, 2, 4].map(|row| [row, row + 1, row + 2, row + 1, row + 2, row + 3]);
            assert_eq!(mesh.indices, bands.concat());
            assert!(mesh.is_valid());
            assert_eq!(mesh.calc_bounds(), rect);
        }
    }

    /// The window on its second tab, with everything that a system can offer.
    fn live_screen(state: State) -> Screen {
        let Report::Found { controllers, .. } = found(None) else {
            unreachable!()
        };
        let mut screen = screen(Report::Found {
            controllers,
            untested: None,
            live: state,
        });
        let live = &mut screen.state_mut().view.model.live;
        (live.has_sound, live.has_autostart) = (true, true);
        live.at_login |= !live.is_playing();
        click(&mut screen, Role::Tab, "Animated by the PC");
        screen
    }

    fn answer(screen: &mut Screen, report: Report) {
        let desk = screen.state_mut();
        if let Report::Live(live) | Report::Found { live, .. } = &report {
            desk.live = live.clone();
        }
        desk.view.receive(report, 0.0);
        screen.run_steps(2);
    }

    /// What the last wish asks the PC to play.
    fn played(screen: &Screen) -> control::Wish {
        match screen.state().wishes.last() {
            Some(Wish::Do(Job::Play(wish))) => wish.clone(),
            other => panic!("expected an effect, got {other:?}"),
        }
    }

    #[test]
    fn the_second_tab_shows_only_the_settings_that_the_effect_has() {
        let mut screen = live_screen(State::default());
        let texts = Language::English.texts();
        assert!(sees(&screen, texts.explain_pc) && sees(&screen, texts.all_live));
        assert!(!sees(&screen, texts.explain));
        for kind in LiveMode::ALL {
            pick(&mut screen, texts.live(kind));
            assert_eq!(model(&screen).live.effect.mode, kind);
            let chosen = LiveMode::ALL.map(|kind| {
                let row = screen.get_by_role_and_label(Role::RadioButton, texts.live(kind));
                row.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
            });
            assert_eq!(chosen, LiveMode::ALL.map(|other| other == kind));
            assert_eq!(sees(&screen, texts.all_live), kind.has_speed());
            assert_eq!(sees(&screen, texts.together), !kind.has_speed());
            let shown = [
                texts.color,
                texts.brightness,
                texts.speed,
                texts.direction,
                texts.source,
                texts.sensitivity,
                texts.cold,
                texts.from,
                texts.at_login,
            ]
            .map(|title| screen.query_all_by_label(title).next().is_some());
            let sound = kind == LiveMode::Audio;
            let expected = [
                kind.has_colors(),
                true,
                kind.has_speed(),
                kind.has_direction(),
                sound,
                sound,
                kind == LiveMode::Temperature,
                sound || kind == LiveMode::Gradient,
                true,
            ];
            assert_eq!(shown, expected, "{}", kind.name());
        }
        click(&mut screen, Role::Tab, "On its own");
        assert!(sees(&screen, texts.explain) && !sees(&screen, texts.explain_pc));
    }

    #[test]
    fn a_system_only_shows_what_it_can_do() {
        let mut screen = live_screen(State::default());
        let texts = Language::English.texts();
        let live = &mut screen.state_mut().view.model.live;
        (live.has_sound, live.has_autostart) = (false, false);
        screen.run_steps(2);
        let sound = texts.live(LiveMode::Audio);
        let row = screen.query_by_role_and_label(Role::RadioButton, sound);
        assert!(row.is_none() && !sees(&screen, texts.at_login));
    }

    #[test]
    fn the_pc_starts_and_stops_what_is_chosen() {
        let mut screen = live_screen(State::default());
        pick(&mut screen, "Continuous wave");
        pick(&mut screen, "Downwards");
        click(&mut screen, Role::CheckBox, "Start again when I sign in");
        assert!(sees(&screen, "Preview only"));
        assert!(
            screen
                .query_by_role_and_label(Role::Button, "Stop")
                .is_none()
        );
        click(&mut screen, Role::Button, "Start");
        let wish = played(&screen);
        assert_eq!(wish.effect, LiveEffect::new(LiveMode::Wave));
        assert!(!wish.at_login && !wish.accept_untested);
        assert!(sees(&screen, "Sending"));
        click(&mut screen, Role::Button, "Start");
        assert_eq!(screen.state().wishes.len(), 1, "one change at a time");

        answer(&mut screen, Report::Live(playing(LiveMode::Wave)));
        assert!(sees(&screen, "Running"));
        assert!(
            screen
                .query_by_role_and_label(Role::Button, "Start")
                .is_none()
        );
        // Another choice can replace it, or it can stop.
        pick(&mut screen, "Upwards");
        assert!(sees(&screen, "Preview only"));
        assert!(
            screen
                .query_by_role_and_label(Role::Button, "Start")
                .is_some()
        );
        click(&mut screen, Role::Button, "Stop");
        assert_eq!(screen.state().wishes.last(), Some(&Wish::Do(Job::Stop)));
        answer(&mut screen, found(None));
        assert_eq!(model(&screen).tab, Tab::Pc);
        assert!(
            screen
                .query_by_role_and_label(Role::Button, "Stop")
                .is_none()
        );
    }

    #[test]
    fn the_box_of_the_login_works_while_the_effect_plays() {
        let mut screen = live_screen(playing(LiveMode::Wave));
        assert!(screen.state().wishes.is_empty());
        click(&mut screen, Role::CheckBox, "Start again when I sign in");
        assert!(played(&screen).at_login);
        let mut state = playing(LiveMode::Wave);
        state.settings.as_mut().unwrap().at_login = true;
        answer(&mut screen, Report::Live(state));
        screen.run_steps(3);
        assert_eq!(screen.state().wishes.len(), 1);
    }

    #[test]
    fn a_program_to_follow_is_picked_in_a_list() {
        let mut screen = live_screen(State::default());
        pick(&mut screen, "Sound");
        let sense = |screen: &mut Screen, sensed: Sensed, now| {
            screen.state_mut().view.model.live.sense(sensed, now);
            screen.run_steps(2);
        };
        sense(
            &mut screen,
            sound(0.5, &[("Game", 0.5), ("Voice", 0.0)]),
            10.0,
        );
        pick(&mut screen, "Game");
        let app = |screen: &Screen| model(screen).live.effect.app.clone();
        assert_eq!(app(&screen), Some("game.exe".into()));
        assert!(!sees(&screen, "is closed"));
        for tenth in 101..120 {
            let voice = sound(0.0, &[("Voice", 0.0)]);
            sense(&mut screen, voice, f64::from(tenth) / 10.0);
        }
        assert!(sees(&screen, "Game is closed"));
        pick(&mut screen, "All the sound of the PC");
        assert_eq!(app(&screen), None);
        assert!(!sees(&screen, "is closed"));
    }

    #[test]
    fn a_new_speed_leaves_the_preview_of_the_pc_where_it_is() {
        let mut screen = live_screen(State::default());
        let live = &mut screen.state_mut().view.model.live;
        let turn = |live: &crate::live::Live, now| {
            live.played(now) * dimmglow_core::live::pace(live.effect.speed)
        };
        let now = control::now() + 100.0;
        let before = turn(live, now);
        live.set_speed(Speed::Slowest, now);
        assert!((turn(live, now) - before).abs() < 1e-6);
        let label = Language::English.texts().speed;
        let row = screen.get_by_role_and_label(Role::Slider, label);
        row.focus();
        screen.run_steps(2);
        screen.key_press(Key::ArrowRight);
        screen.run_steps(2);
        assert_eq!(model(&screen).live.effect.speed, Speed::Slow);
    }

    #[test]
    fn words_stand_in_the_middle_of_their_colors() {
        let mut screen = live_screen(State::default());
        pick(&mut screen, "Moving gradient");
        for name in ["From", "To"] {
            let middle = |role| screen.get_by_role_and_label(role, name).rect().center().y;
            assert!(near(middle(Role::Label), middle(Role::ColorWell)), "{name}");
        }
    }

    #[test]
    fn the_temperature_is_told() {
        let mut screen = live_screen(State::default());
        pick(&mut screen, "Temperature");
        assert!(!sees(&screen, "Processor"));
        let sensed = Sensed {
            temperature: Some(51.6),
            ..Sensed::default()
        };
        screen.state_mut().view.model.live.sense(sensed, 10.0);
        screen.run_steps(2);
        assert!(sees(&screen, "Processor: 52 °C"));
    }

    #[test]
    fn the_modules_shine_as_the_pc_says() {
        let mut screen = live_screen(State::default());
        pick(&mut screen, "Temperature");
        let live = &mut screen.state_mut().view.model.live;
        let blue = live.effect.colors[0];
        // Below the cold end, all the LEDs have the first colour.
        live.sense(
            Sensed {
                temperature: Some(20.0),
                ..Sensed::default()
            },
            10.0,
        );
        screen.run_steps(2);
        for name in ["Module 1", "Module 2"] {
            assert!(lit(&screen, name, color32(blue)) > 0, "{name}");
        }
        // They all take part, so nobody can leave one out.
        screen
            .get_by_role_and_label(Role::CheckBox, "Module 1")
            .click();
        screen.run_steps(2);
        assert!(model(&screen).modules[0].picked);
    }

    #[test]
    fn a_failure_of_the_pc_can_be_tried_again() {
        let mut screen = live_screen(State::default());
        click(&mut screen, Role::Button, "Start");
        answer(&mut screen, Report::Failed(Failure::Rival));
        assert!(sees(&screen, Language::English.texts().rival));
        click(&mut screen, Role::Button, "Try again");
        assert_eq!(screen.state().wishes.len(), 2);
        played(&screen);
    }

    /// The filled rectangles with this colour.
    fn filled(screen: &Screen, color: Color32) -> Vec<Rect> {
        let rects = shapes(screen).filter_map(|shape| match shape {
            egui::Shape::Rect(shape) if shape.fill == color => Some(shape.rect),
            _ => None,
        });
        rects.collect()
    }

    #[test]
    fn a_line_marks_the_open_tab() {
        let mut screen = screen(found(None));
        let ink = look::LIGHT.ink;
        for name in ["Animated by the PC", "On its own"] {
            click(&mut screen, Role::Tab, name);
            let tab = screen.get_by_role_and_label(Role::Tab, name).rect();
            let marks = filled(&screen, ink).into_iter();
            let marks: Vec<Rect> = marks.filter(|mark| near(mark.height(), 3.0)).collect();
            assert_eq!(marks.len(), 1, "{name}");
            assert!(near(marks[0].left(), tab.left()) && near(marks[0].right(), tab.right()));
            assert!(near(marks[0].bottom(), TABS_HEIGHT), "{marks:?}");
        }
        let line = shapes(&screen).any(|shape| match shape {
            egui::Shape::LineSegment { points, .. } => {
                // Inside the row of the tabs, where nothing covers it.
                points[0].y < TABS_HEIGHT
                    && near(points[0].y, TABS_HEIGHT)
                    && near(points[0].x, CASE_WIDTH)
                    && near(points[1].x, 900.0)
            }
            _ => false,
        });
        assert!(line, "the tabs stand on a line");
    }

    #[test]
    fn the_picture_of_an_effect_goes_over_the_modules() {
        let mut live = Live::default();
        live.sense(sound(0.5, &[]), 10.0);
        let since = 1234.5;
        for kind in [LiveMode::Rainbow, LiveMode::Wave, LiveMode::Gradient] {
            let places = [
                (0, 7),
                (0, 6),
                (1, 5),
                (1, 4),
                (2, 3),
                (2, 2),
                (3, 1),
                (3, 0),
            ];
            let effect = LiveEffect {
                mode: kind,
                ..live.effect.clone()
            };
            let expected = places.map(|(module, led)| {
                let place = Place {
                    module,
                    modules: 4,
                    led,
                    leds: 8,
                };
                live_color(&effect, place, live.played(since), live.senses())
            });
            assert_eq!(live_row(&live, kind, since), expected, "{}", kind.name());
        }
        // The sound rises from the left to the right.
        let sound = live_row(&live, LiveMode::Audio, since);
        assert_eq!(sound[0], color32(live.effect.colors[0]));
        assert_eq!(sound[7], Color32::BLACK);
    }

    #[test]
    fn a_meter_shows_how_loud_a_program_is() {
        let mut screen = live_screen(State::default());
        pick(&mut screen, "Sound");
        let live = &mut screen.state_mut().view.model.live;
        live.sense(sound(0.75, &[("Game", 0.5), ("Voice", 0.001)]), 10.0);
        screen.run_steps(2);
        let meters = |screen: &Screen, name: &str, color: Color32| {
            let row = screen.get_by_role_and_label(Role::RadioButton, name).rect();
            let rects = filled(screen, color).into_iter();
            let inside = rects.filter(|rect| row.contains_rect(*rect) && near(rect.height(), 4.0));
            let widths = inside.map(|rect| {
                assert!(near(rect.left(), row.right() - 66.0), "{rect:?} in {row:?}");
                assert!(near(rect.center().y, row.center().y), "{rect:?} in {row:?}");
                rect.width()
            });
            let widths: Vec<f32> = widths.collect();
            widths
        };
        let palette = &look::LIGHT;
        let all = "All the sound of the PC";
        // The picked row has the colours the other way round.
        assert_eq!(meters(&screen, all, palette.panel), [42.0]);
        assert_eq!(meters(&screen, "Game", palette.ink), [28.0]);
        assert!(
            meters(&screen, "Voice", palette.ink).is_empty(),
            "nobody hears it"
        );
        let rows = [all, "Game", "Voice"].map(|name| {
            let row = screen.get_by_role_and_label(Role::RadioButton, name);
            row.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
        });
        assert_eq!(rows, [true, false, false]);

        // A long name ends before the meter.
        let row = screen
            .get_by_role_and_label(Role::RadioButton, "Game")
            .rect();
        let clips = screen
            .output()
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Game" => Some(shape.clip_rect),
                _ => None,
            });
        let ends: Vec<f32> = clips.map(|clip| clip.right()).collect();
        assert_eq!(ends.len(), 1);
        assert!(near(ends[0], row.right() - 74.0), "{ends:?} in {row:?}");
    }
}

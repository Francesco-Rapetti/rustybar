//! Widgets: each one keeps its own state, updates it from events, timers and background work,
//! and describes itself as nodes for the bar and, optionally, for a popup.

use std::any::Any;
use std::collections::HashMap;

use crate::config::Options;
use crate::display::DisplayInfo;
use crate::fit::Form;
use crate::runtime::{self, Timer};
use crate::theme::Theme;
use crate::gfx::Weight;
use crate::ui::{Action, Align, Justify, Kind, Node, Trace};

pub mod aerospace;
pub mod apple;
pub mod audio;
pub mod battery;
pub mod call;
pub mod claude;
pub mod clock;
pub mod deck;
pub mod devices;
pub mod docker;
pub mod events;
pub mod fn_keys;
pub mod front_app;
pub mod gauge;
pub mod guitarpro;
pub mod halo;
pub mod hid;
pub mod home;
pub mod meet;
pub mod network;
pub mod notifications;
pub mod now_playing;
pub mod sessions;
pub mod system;
pub mod nc;
pub mod tg;
pub mod vscode;
pub mod wa;
pub mod whatsapp;

/// Something that happened outside the widget.
#[derive(Clone, Debug)]
pub enum Event {
    Wake,
    ScreensChanged,
    /// `rustybar msg trigger <name> [key=value…]`, or a widget's own trigger.
    Trigger { name: String, args: HashMap<String, String> },
    PopupOpened,
    PopupClosed,
    /// The pill grew down with its peek under the mouse (see `Widget::peek`), or by itself with
    /// its notice (see `Widget::notice`), and went back.
    PeekOpened,
    PeekClosed,
}

/// How far an island with a line along its bottom goes below the notch: the line, and a point of
/// black over it (see `Rx::island_line`).
pub const UNDER_NOTCH: f64 = 3.0;

/// The room of a widget that may draw itself as an extension of the notch: one of the center
/// group, on a screen with a notch (see `Rx::island`). Or as the island that hangs in the middle of
/// the bar of a screen without one: there the same things are side by side in a black capsule.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Island {
    /// How wide the notch is, and how tall the island: the notch, or the bar if it's lower.
    pub notch: f64,
    pub height: f64,
    /// The curves at the top, and the round corners at the bottom.
    pub ear: f64,
    pub radius: f64,
    /// How many points wider than its least each side of it may be: the room the bar has left
    /// there. 0 when the bar measures the least it takes.
    pub left: f64,
    pub right: f64,
    /// It hangs in the bar, on a screen without a notch: `notch` and `ear` are 0, and it's round at
    /// the top too. All the room beside it is in `left`.
    pub floating: bool,
}

impl Island {
    /// How big the picture or the icon at its left end is, and the sign of what plays at its right
    /// one: as far from its top as from its bottom.
    pub fn art(&self) -> f64 {
        (self.height - if self.floating { 10.0 } else { 12.0 }).clamp(12.0, 28.0)
    }

    /// How far from its right end a text stops: farther from a round one.
    pub fn text_end(&self, inset: f64) -> f64 {
        if self.floating { inset.max(12.0) } else { inset }
    }
}

/// What a widget needs to draw itself.
pub struct Rx<'a> {
    pub name: &'a str,
    pub theme: &'a Theme,
    pub display: &'a DisplayInfo,
    /// Draw the short form: icons, short times. When the full one doesn't leave room between the
    /// left and right sides of the bar (see `fit`), or the config asks for it.
    pub compact: bool,
    /// Leave out what the bar can do without, for the widgets of `slim_first`: the first thing to
    /// go when there's no room, before any widget turns compact; so also when compact.
    pub slim: bool,
    pub popup_open: bool,
    /// How much wider than this form the widget may be: the room the bar has left beside it, for
    /// the widgets of the center group (0 for the others). Text cut to fit can take it.
    pub spare: f64,
    /// On a screen with a notch, for the first widget of the center group (and `fn_keys`, when
    /// none of them does): it may draw itself as an extension of the notch, with `island`, and the
    /// bar puts it around the notch. Its peek, popup and notice then grow out of it, on the
    /// notch's black. On a screen without one too, unless `displays.island` is off: the island
    /// hangs in the middle of the bar then (see `Island::floating`).
    pub island: Option<Island>,
    /// The bar of this screen has an island (see `island`), which is drawn before its sides: what
    /// the island shows needn't show again beside it (`fn_keys`).
    pub notch_island: bool,
}

impl<'a> Rx<'a> {
    pub fn new(name: &'a str, theme: &'a Theme, display: &'a DisplayInfo, form: Form, popup_open: bool) -> Self {
        let compact = form == Form::Compact;
        Rx { name, theme, display, compact, slim: compact || form == Form::Slim, popup_open, spare: 0.0, island: None, notch_island: false }
    }

    /// The widget as an extension of the notch, with `left` beside it on the left and `right` on
    /// the right (see `island`): black, as tall as the notch, round at the bottom and curving into
    /// the edge of the screen at the top; or, on a screen without one, a black capsule with both.
    /// A pill with both, when there's no island.
    pub fn island(&self, left: Vec<Node>, right: Vec<Node>) -> Node {
        let Some(i) = self.island else {
            let mut children = left;
            children.extend(right);
            return self.pill(children);
        };
        Node::row(vec![Node::row(left).key("left"), Node::default().width(i.notch).key("notch"), Node::row(right).key("right")])
            .key(self.name)
            .height(i.height)
            .padding(0.0, i.ear, 0.0, i.ear)
            .background(crate::gfx::Rgba(0.0, 0.0, 0.0, 1.0))
            .radius(i.radius)
            .notch(i.ear, i.floating)
    }

    /// `island` (see `island`) with `line` along its bottom. The notch has no pixels: a line at the
    /// bottom of an island as tall as it shows in a screenshot, but on the screen only beside the
    /// notch. So the island goes a little below it, for the line to pass under; what's in it stays
    /// where it is. One that hangs in the bar has it along its own bottom, as a pill.
    pub fn island_line(&self, island: Node, line: Trace) -> Node {
        let Some(i) = self.island.filter(|i| !i.floating) else { return island.trace(line) };
        let height = self.display.notch_height.max(i.height) + UNDER_NOTCH;
        let mut node = island.height(height).trace(line);
        node.style.padding[2] = height - i.height;
        node
    }

    /// An action sent back to this widget with `name`.
    pub fn action(&self, name: &str) -> Action {
        Action::Widget { widget: self.name.to_string(), name: name.to_string() }
    }

    pub fn toggle_popup(&self) -> Action {
        Action::Popup { widget: self.name.to_string() }
    }

    /// The rounded background of a component in the bar.
    pub fn pill(&self, children: Vec<Node>) -> Node {
        let t = self.theme;
        let pill = Node::row(children)
            .key(self.name)
            .height(t.pill_height)
            .padding(0.0, t.pill_padding, 0.0, t.pill_padding)
            .gap(6.0)
            .radius(t.pill_radius);
        if !t.glass {
            pill.background(t.base).border(t.pill_border, t.surface)
        } else if let Some(veil) = t.pill_veil() {
            pill.glass().background(veil)
        } else {
            pill.glass()
        }
    }

    /// The usual popup: a column with the popup's padding and a minimum width.
    pub fn popup(&self, min_width: f64, children: Vec<Node>) -> Node {
        Node::column(children).padding(8.0, 8.0, 8.0, 8.0).gap(2.0).min_width(min_width)
    }

    /// A popup row that does something: the hover highlight comes with the click.
    pub fn row_button(&self, left: Vec<Node>, right: Vec<Node>, action: Action) -> Node {
        let mut children = left;
        children.push(Node::spacer());
        children.extend(right);
        Node::row(children).gap(8.0).pad(4.0, 8.0).height(26.0).radius(self.theme.row_radius).click(action)
    }

    /// A slider at `value` (0..1) with its percentage inside; `action` gets the value where it's
    /// released.
    pub fn slider(&self, value: f64, action: Action) -> Node {
        let t = self.theme;
        Node::new(Kind::Slider { value, color: t.primary, track: t.surface, font: Some(t.font_with(Weight::Bold, 11.0)), labels: vec![] }).click(action)
    }

    /// A slider that stops at `labels`, at `step`, with its label inside; `action` gets the value
    /// of the step where it's released (`step / (n - 1)`), none to show it disabled.
    pub fn steps(&self, labels: Vec<String>, step: usize, action: Option<Action>) -> Node {
        let t = self.theme;
        let value = if labels.len() < 2 { 0.0 } else { step.min(labels.len() - 1) as f64 / (labels.len() - 1) as f64 };
        let color = if action.is_some() { t.primary } else { t.overlay };
        let slider = Node::new(Kind::Slider { value, color, track: t.surface, font: Some(t.font_with(Weight::Bold, 11.0)), labels });
        match action {
            Some(a) => slider.click(a),
            None => slider,
        }
    }

    pub fn section(&self, title: &str, right: Option<Node>) -> Node {
        let t = self.theme;
        let mut row = vec![Node::text(title, t.font(), t.text), Node::spacer()];
        if let Some(r) = right {
            row.push(r);
        }
        Node::row(row).padding(8.0, 8.0, 4.0, 8.0).align(Align::Center)
    }

    /// A row that shows `children` under it only while `open`, with a chevron that points down
    /// then: the widget keeps `open` and flips it on `action`. A column, with the gap to set.
    pub fn disclosure(&self, title: &str, open: bool, action: Action, children: Vec<Node>) -> Node {
        let t = self.theme;
        let chevron = Node::row(vec![Node::symbol(if open { "chevron.down" } else { "chevron.right" }, 10.0, Weight::Bold, t.subtext).key("symbol")])
            .width(14.0)
            .justify(Justify::Center)
            .key("chevron");
        let mut column = vec![self.row_button(vec![Node::text(title, t.font(), t.text).key("title")], vec![chevron], action).key("header")];
        if open {
            column.extend(children);
        }
        Node::column(column).gap(2.0)
    }

    pub fn detail(&self, text: &str) -> Node {
        Node::text(text, self.theme.small_font(), self.theme.subtext).key(format!("d-{text}")).padding(0.0, 8.0, 2.0, 8.0)
    }

    pub fn divider(&self) -> Node {
        Node::default().height(1.0).background(self.theme.surface).padding(0.0, 0.0, 0.0, 0.0)
    }
}

/// What a widget can do while it handles something. Changes to the app (popups, renders) are
/// collected and applied after the widget returns.
pub struct Cx<'a> {
    pub name: &'a str,
    pub generation: u64,
    pub popup_open: bool,
    /// The pill is grown with its peek, on some screen.
    pub peek_open: bool,
    pub(crate) timers: &'a mut Vec<Timer>,
    pub(crate) effects: Vec<Effect>,
}

pub enum Effect {
    Redraw,
    ClosePopup,
    TogglePopup,
    Notice,
    Focus,
    Grab(bool),
    Open,
}

/// A key pressed while a widget has the keyboard (see `Cx::grab_keys`).
#[derive(Clone, Debug, PartialEq)]
pub struct KeyPress {
    /// The virtual key code, and what the key types on the current layout (with Shift if down).
    pub code: u16,
    pub text: String,
    pub shift: bool,
    /// Held down: the key repeating.
    pub repeat: bool,
}

impl KeyPress {
    pub const ESCAPE: u16 = 0x35;
    pub const RETURN: u16 = 0x24;
    pub const ENTER: u16 = 0x4C;
    pub const TAB: u16 = 0x30;
    pub const LEFT: u16 = 0x7B;
    pub const RIGHT: u16 = 0x7C;
    pub const DOWN: u16 = 0x7D;
    pub const UP: u16 = 0x7E;

    /// The digit of the number row (or of the keypad) as 1–9, then 10 for 0: the same keys
    /// whatever the layout (on a French one they type `&é"'(` without Shift).
    pub fn digit(&self) -> Option<usize> {
        const ROW: [u16; 10] = [18, 19, 20, 21, 23, 22, 26, 28, 25, 29];
        const PAD: [u16; 10] = [83, 84, 85, 86, 87, 88, 89, 91, 92, 82];
        ROW.iter().position(|c| *c == self.code).or_else(|| PAD.iter().position(|c| *c == self.code)).map(|i| i + 1)
    }
}

impl Cx<'_> {
    /// Draw the widget again (bar and popup) at the end of this run loop pass.
    pub fn redraw(&mut self) {
        self.effects.push(Effect::Redraw);
    }

    pub fn close_popup(&mut self) {
        self.effects.push(Effect::ClosePopup);
    }

    /// Opens this widget's popup on the screen under the mouse, or closes it: for a widget with
    /// more than one pill, whose click picks what the popup shows first.
    pub fn toggle_popup(&mut self) {
        self.effects.push(Effect::TogglePopup);
    }

    /// Shows the widget's notice for a moment (see `Widget::notice`), if nothing else of it is
    /// open: in its island, in its pill, or in the island of another widget that shows it.
    pub fn notice(&mut self) {
        self.effects.push(Effect::Notice);
    }

    /// Gives the keyboard back to the text field of this widget's popup (see `Kind::Input`),
    /// after something took it: sending through another app, which comes to the front.
    pub fn focus_input(&mut self) {
        self.effects.push(Effect::Focus);
    }

    /// Takes the keyboard, or gives it back: while it has it, the widget gets every key typed
    /// without ⌘ or ⌃ (see `Widget::key`) instead of the app in front, whichever it is. Through
    /// the compose key's event tap: false (and nothing taken) when that isn't running.
    pub fn grab_keys(&mut self, on: bool) {
        self.effects.push(Effect::Grab(on));
    }

    /// Opens this widget's popup, if it isn't open: on the screen under the mouse where the
    /// widget is the island, or has a pill; else on the first where it is.
    pub fn open_popup(&mut self) {
        self.effects.push(Effect::Open);
    }

    /// Calls `f` on this widget every `secs` seconds, until a reload.
    pub fn every<W: Widget>(&mut self, secs: f64, f: impl Fn(&mut W, &mut Cx) + 'static) {
        let (name, generation) = (self.name.to_string(), self.generation);
        self.timers.push(Timer::every(secs, move |app| app.with_widget::<W>(&name, generation, |w, cx| f(w, cx))));
    }

    /// Calls `f` on this widget once, after `secs` seconds.
    pub fn after<W: Widget>(&mut self, secs: f64, f: impl FnOnce(&mut W, &mut Cx) + 'static) {
        let (name, generation) = (self.name.to_string(), self.generation);
        runtime::after(secs, move |app| app.with_widget::<W>(&name, generation, f));
    }

    /// Runs `work` on a background thread and gives its result to `done` on this widget, on the
    /// main thread. Results that arrive after a reload are dropped.
    pub fn background<W: Widget, T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&mut W, T, &mut Cx) + Send + 'static,
    ) {
        let (name, generation) = (self.name.to_string(), self.generation);
        runtime::spawn(&format!("{name}-work"), move || {
            let result = work();
            runtime::post(move |app| app.with_widget::<W>(&name, generation, move |w, cx| done(w, result, cx)));
        });
    }

    /// A handle that background threads use to reach this widget.
    pub fn handle<W: Widget>(&self) -> Handle<W> {
        Handle { name: self.name.to_string(), generation: self.generation, _w: std::marker::PhantomData }
    }
}

/// Sends closures to a widget from any thread. Stale after a reload: then they're dropped.
pub struct Handle<W> {
    name: String,
    generation: u64,
    _w: std::marker::PhantomData<fn() -> W>,
}

impl<W> Clone for Handle<W> {
    fn clone(&self) -> Self {
        Handle { name: self.name.clone(), generation: self.generation, _w: std::marker::PhantomData }
    }
}

impl<W: Widget> Handle<W> {
    pub fn send(&self, f: impl FnOnce(&mut W, &mut Cx) + Send + 'static) {
        let (name, generation) = (self.name.clone(), self.generation);
        runtime::post(move |app| app.with_widget::<W>(&name, generation, f));
    }

    /// False once the widget is gone (a reload or quit): long-running threads stop then.
    pub fn alive(&self) -> bool {
        crate::app::current_gen() == self.generation
    }
}

pub trait Widget: Any {
    /// Sets up listeners, timers and threads. Called once, after creation.
    fn start(&mut self, _cx: &mut Cx) {}

    /// The widget in the bar on this display, or None to hide it there.
    fn bar(&self, rx: &Rx) -> Option<Node>;

    /// The contents of the popup, if the widget has one.
    fn popup(&self, _rx: &Rx) -> Option<Node> {
        None
    }

    /// What shows under the pill while the mouse rests on it, if anything: the pill grows down
    /// to show it (and sideways, to its width), its top staying as it is in the bar. Quick
    /// controls; the popup is still a click away, on that top.
    fn peek(&self, _rx: &Rx) -> Option<Node> {
        None
    }

    /// What shows for a moment under the widget, grown down by itself as with its peek, when it
    /// calls `Cx::notice`: something new (the next track, a message). `rx.island` says whether
    /// it's an island there, on the notch's black, or a pill.
    fn notice(&self, _rx: &Rx) -> Option<Node> {
        None
    }

    /// For a widget drawn as several pills: the key of the one its notice grows from, among the
    /// children of its node in the bar. None, and all of it grows as one.
    fn notice_part(&self, _rx: &Rx) -> Option<String> {
        None
    }

    /// False until the first data arrives: the bar shows the last known state, dimmed, or a
    /// skeleton.
    fn ready(&self) -> bool {
        true
    }

    fn action(&mut self, _name: &str, _value: Option<f64>, _cx: &mut Cx) {}

    /// The text typed in the field of the popup named `name` (see `Kind::Input`), at each
    /// change; `submit`, with Return.
    fn input(&mut self, _name: &str, _text: &str, _submit: bool, _cx: &mut Cx) {}

    /// A key pressed while the widget has the keyboard (see `Cx::grab_keys`).
    fn key(&mut self, _key: &KeyPress, _cx: &mut Cx) {}

    fn event(&mut self, _event: &Event, _cx: &mut Cx) {}

    fn as_any(&mut self) -> &mut dyn Any;
}

/// The kinds `create` knows, in the order of the settings window's sidebar.
pub const KINDS: &[&str] = &["apple", "aerospace", "front_app", "now_playing", "deck", "home", "system", "docker", "claude", "audio", "network", "battery", "devices", "fn_keys", "whatsapp", "telegram", "slack", "teams", "halo", "events", "clock", "notifications"];

/// The name among `known` that `name` is most likely a typo of: at most two letters off.
pub fn closest<'a>(name: &str, known: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    // Levenshtein, one row at a time
    let distance = |a: &str, b: &str| {
        let b: Vec<char> = b.chars().collect();
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, ca) in a.chars().enumerate() {
            let mut prev = row[0];
            row[0] = i + 1;
            for (j, cb) in b.iter().enumerate() {
                let next = (row[j + 1] + 1).min(row[j] + 1).min(prev + usize::from(ca != *cb));
                prev = row[j + 1];
                row[j + 1] = next;
            }
        }
        row[b.len()]
    };
    let name = name.to_lowercase();
    known.into_iter().map(|k| (distance(&name, &k.to_lowercase()), k)).filter(|(d, _)| *d <= 2).min_by_key(|(d, _)| *d).map(|(_, k)| k)
}

/// Creates the widget of kind `kind` (the name in `[layout]`, or its `type`).
pub fn create(kind: &str, options: &Options) -> Option<Box<dyn Widget>> {
    Some(match kind {
        "audio" => Box::new(audio::Audio::new(options)),
        "network" => Box::new(network::Network::new(options)),
        "notifications" => Box::new(notifications::Notifications::new(options)),
        "clock" => Box::new(clock::Clock::new(options)),
        "docker" => Box::new(docker::Docker::new(options)),
        "events" => Box::new(events::Events::new(options)),
        "front_app" => Box::new(front_app::FrontApp::default()),
        "now_playing" => Box::new(now_playing::NowPlaying::new(options)),
        "home" => Box::new(home::Home::new(options)),
        "apple" => Box::new(apple::Apple::new(options)),
        "aerospace" => Box::new(aerospace::Aerospace::new(options)),
        "battery" => Box::new(battery::Battery::default()),
        "devices" => Box::new(devices::Devices::new(options)),
        "fn_keys" => Box::new(fn_keys::FnKeys::new(options)),
        "claude" => Box::new(claude::Claude::new(options)),
        "system" => Box::new(system::System::new(options)),
        "whatsapp" => Box::new(whatsapp::WhatsApp::new(options, whatsapp::Service::WhatsApp)),
        "telegram" => Box::new(whatsapp::WhatsApp::new(options, whatsapp::Service::Telegram)),
        "slack" => Box::new(whatsapp::WhatsApp::new(options, whatsapp::Service::Slack)),
        "teams" => Box::new(whatsapp::WhatsApp::new(options, whatsapp::Service::Teams)),
        "deck" => Box::new(deck::Deck::new(options)),
        "halo" => Box::new(halo::Halo::new(options)),
        _ => return None,
    })
}

/// Implements `as_any` for a widget type.
#[macro_export]
macro_rules! any_widget {
    () => {
        fn as_any(&mut self) -> &mut dyn std::any::Any {
            self
        }
    };
}

/// The names of `[layout]` that the bar skips: neither a kind (themselves, or by their `type`) nor
/// one of `lua`. Each with the name it's most likely a typo of.
pub fn unknown(config: &crate::config::Config, lua: &[String]) -> Vec<(String, Option<String>)> {
    let kind = |name: &str| config.widgets.get(name).and_then(|w| w.get("type")).and_then(|t| t.as_str()).unwrap_or(name).to_string();
    let valid = |name: &str| lua.iter().any(|n| n == name) || KINDS.contains(&kind(name).as_str());
    let known: Vec<&str> = KINDS.iter().copied().chain(config.widgets.keys().map(String::as_str).filter(|n| valid(n))).chain(lua.iter().map(String::as_str)).collect();
    let l = &config.layout;
    l.left.iter().chain(&l.center).chain(&l.right).filter(|n| !valid(n)).map(|n| (n.clone(), closest(n, known.iter().copied()).map(String::from))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typos() {
        assert_eq!(closest("notification", KINDS.iter().copied()), Some("notifications"));
        assert_eq!(closest("Clock", KINDS.iter().copied()), Some("clock"));
        assert_eq!(closest("weather", KINDS.iter().copied()), None);
        let mut config = crate::config::Config::default();
        config.layout.right = vec!["clock".into(), "notification".into(), "clock_utc".into(), "weather".into()];
        config.widgets.insert("clock_utc".into(), toml::toml! { type = "clock" });
        assert_eq!(unknown(&config, &["weather".into()]), vec![("notification".into(), Some("notifications".into()))]);
    }
}

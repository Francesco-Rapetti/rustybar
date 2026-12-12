//! `deck`: the Stream Deck's profiles for VS Code and Guitar Pro in the island of the notch, for
//! when the Stream Deck isn't there (with the MacBook alone). As the user chose from the mockups:
//!
//! - at rest, while one of the two apps is in front, the island's wings say how it is: VS Code's
//!   branch, ahead and behind, problems and unsaved files; the score and the track of Guitar Pro,
//!   loop, metronome and count-in, and whether it plays;
//! - under the mouse the island grows with the five commands used most and the first dial;
//! - a click opens the whole deck: the pages of the profile, their keys, the dials;
//! - a compose sequence (`vsc` and `gp` by default, `compose` in the options) opens it from the
//!   keyboard, whichever app is in front: then the keys go to the deck alone (`Cx::grab_keys`), 1–9
//!   and 0 press the keys of the page, ⇥ (⇧⇥) changes page, ↑ ↓ pick a dial, ← → turn it, ↩
//!   pushes it, esc closes; 30 s without a key, a click elsewhere or another app in front close it.
//!
//! VS Code through the bridge of the Galleon Dev Deck extension and shortcuts (see `vscode`),
//! Guitar Pro through its menus and window with Accessibility (see `guitarpro`). It shows only as
//! the island (and, from the keyboard on a screen without a notch, as a pill for its popup), and
//! not while a Stream Deck is plugged in (`with_stream_deck`): `now_playing`, first in the center
//! group, leaves it the island then, but not during a call. Put it right after `now_playing`.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSRunningApplication, NSWorkspace, NSWorkspaceApplicationKey, NSWorkspaceDidActivateApplicationNotification};
use objc2_foundation::{NSNotification, NSObjectProtocol};
use serde::Deserialize;

use super::guitarpro::{self, Job, Reply};
use super::vscode;
use super::{Cx, Event, Island, KeyPress, Rx, Widget};
use crate::config::Options;
use crate::gfx::{Rgba, Weight};
use crate::i18n::t;
use crate::theme::Theme;
use crate::ui::{Align, Justify, Kind, Node};

/// One of the apps the deck has a profile for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum App {
    Code,
    Gp,
}

impl App {
    const ALL: [App; 2] = [App::Code, App::Gp];

    /// Its name in the options and in the actions.
    fn key(self) -> &'static str {
        match self {
            App::Code => "vscode",
            App::Gp => "guitarpro",
        }
    }

    fn parse(name: &str) -> Option<App> {
        match name.trim().to_lowercase().replace([' ', '-', '_'], "").as_str() {
            "vscode" | "code" => Some(App::Code),
            "guitarpro" | "gp" => Some(App::Gp),
            _ => None,
        }
    }

    fn of_bundle(bundle: &str) -> Option<App> {
        if vscode::BUNDLES.contains(&bundle) {
            Some(App::Code)
        } else if bundle == guitarpro::BUNDLE {
            Some(App::Gp)
        } else {
            None
        }
    }

    fn name(self) -> &'static str {
        match self {
            App::Code => "VS Code",
            App::Gp => "Guitar Pro",
        }
    }

    /// The pages of its profile, by name; the last is the list of projects or scores.
    fn pages(self) -> [&'static str; 4] {
        match self {
            App::Code => [t("Home", "Home"), "Debug", "Editor", t("Progetti", "Projects")],
            App::Gp => [t("Pratica", "Practice"), t("Scrittura", "Writing"), t("Effetti", "Effects"), t("Recenti", "Recent")],
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// The Stream Deck's makers: Elgato (any Stream Deck), and Corsair for the Galleon 100 SD's.
const STREAM_DECK_VENDORS: [u16; 2] = [0x0FD9, 0x1B1C];
const GALLEON: i64 = 0x2B18;

/// A plain key of VS Code's profile: a shortcut, as the Stream Deck sends it.
struct Shortcut {
    id: &'static str,
    label: (&'static str, &'static str),
    symbol: &'static str,
    code: u16,
    flags: u64,
}

const fn shortcut(id: &'static str, label: (&'static str, &'static str), symbol: &'static str, code: u16, flags: u64) -> Shortcut {
    Shortcut { id, label, symbol, code, flags }
}

use crate::compose::{ALT, COMMAND, CONTROL, FN, SHIFT};
const HYPER: u64 = COMMAND | CONTROL | ALT;

/// Debug, then Editor (the Neo's page): as the profile has them, the user's own bindings among
/// them (⌘⌃⌥F11, F13, F14).
const DEBUG: [Shortcut; 6] = [
    shortcut("continue", ("Avvia", "Continue"), "play.fill", 96, FN),
    shortcut("over", ("Sopra", "Step over"), "arrow.turn.down.right", 109, FN),
    shortcut("into", ("Dentro", "Step into"), "arrow.down.to.line", 103, FN | HYPER),
    shortcut("out", ("Fuori", "Step out"), "arrow.up.to.line", 103, FN | SHIFT),
    shortcut("stop", ("Ferma", "Stop"), "stop.fill", 96, FN | SHIFT),
    shortcut("breakpoint", ("Breakpoint", "Breakpoint"), "circle.fill", 101, FN),
];
const EDITOR: [Shortcut; 6] = [
    shortcut("explorer", ("Esplora", "Explorer"), "doc.on.doc", 14, COMMAND | SHIFT),
    shortcut("search", ("Cerca", "Search"), "magnifyingglass", 3, COMMAND | SHIFT),
    shortcut("scm", ("Git", "Git"), "arrow.triangle.branch", 5, CONTROL | SHIFT),
    shortcut("panel", ("Pannello", "Panel"), "rectangle.bottomthird.inset.filled", 38, COMMAND),
    shortcut("back", ("Indietro", "Back"), "chevron.backward", 105, FN | HYPER),
    shortcut("forward", ("Avanti", "Forward"), "chevron.forward", 107, FN | HYPER),
];

fn shortcut_of(id: &str) -> Option<&'static Shortcut> {
    DEBUG.iter().chain(EDITOR.iter()).find(|s| s.id == id)
}

/// VS Code's dials: a command each way and one pushed (all of them among those the bridge allows).
struct CodeDial {
    label: (&'static str, &'static str),
    left: (&'static str, i32),
    right: (&'static str, i32),
    push: &'static str,
}

const CODE_DIALS: [CodeDial; 4] = [
    CodeDial { label: ("Problemi", "Problems"), left: ("editor.action.marker.prevInFiles", 0), right: ("editor.action.marker.nextInFiles", 0), push: "workbench.actions.view.problems" },
    CodeDial { label: ("Git", "Git"), left: ("galleonDeck.gitStep", -1), right: ("galleonDeck.gitStep", 1), push: "workbench.view.scm" },
    CodeDial { label: ("Terminale", "Terminal"), left: ("workbench.action.terminal.focusPrevious", 0), right: ("workbench.action.terminal.focusNext", 0), push: "workbench.action.terminal.toggleTerminal" },
    CodeDial { label: ("Editor", "Editor"), left: ("workbench.action.previousEditor", 0), right: ("workbench.action.nextEditor", 0), push: "workbench.action.quickOpen" },
];

/// Guitar Pro's pages, as the profile has them (the fourth is the list of recent scores).
const GP_PAGES: [&[&str]; 3] = [
    &["play", "start", "loop", "metronome", "halfSpeed", "guitars", "multitrack", "countin", "first", "last"],
    &["quarter", "eighth", "sixteenth", "dot", "triplet", "rest", "tie", "undo", "redo", "save"],
    &["bend", "hammer", "slide", "palmMute", "vibrato", "deadNote", "harmonic", "letRing", "insertBar", "deleteBeat"],
];
/// The commands of the peek, and what the island reads at rest.
const GP_QUICK: [&str; 5] = ["play", "start", "loop", "metronome", "halfSpeed"];
const GP_REST: [&str; 4] = ["play", "loop", "metronome", "countin"];

/// Keys and dials, as the popup draws them.
const KEY: f64 = 64.0;
const GAP: f64 = 8.0;
const COLUMNS: usize = 5;
const WIDTH: f64 = KEY * COLUMNS as f64 + GAP * (COLUMNS - 1) as f64;
const PEEK_KEY: f64 = 42.0;
/// From the keyboard: closed after this long without a key.
const IDLE: f64 = 30.0;

/// What a key shows.
enum Face {
    /// The image of a key of the extension, its own background and text.
    Image(String),
    /// One of Guitar Pro's icons (see `icon`), or an SF Symbol, with the label under it.
    Icon(String),
    Symbol(&'static str),
    Blank,
}

/// A key of a page: what it shows and what a press does (`do:<id>`).
struct Key {
    id: String,
    face: Face,
    label: String,
    on: bool,
    enabled: bool,
    /// What it started goes on: a press stops it.
    running: bool,
    /// The icon's color, when it says something (problems).
    color: Option<Rgba>,
}

impl Key {
    fn new(id: impl Into<String>, face: Face, label: impl Into<String>) -> Key {
        Key { id: id.into(), face, label: label.into(), on: false, enabled: true, running: false, color: None }
    }
}

/// A dial: its name, what it shows, and how far along when it says that.
struct Dial {
    label: String,
    value: String,
    progress: Option<f64>,
}

thread_local! {
    /// The generation of the deck that wants the island now (see `holds_notch`), or 0.
    static HOLDS: Cell<u64> = const { Cell::new(0) };
    /// What goes on in an app behind, for the music's island (see `island_mark`), with the
    /// generation of the deck that says it.
    static MARK: RefCell<Option<(u64, Mark)>> = const { RefCell::new(None) };
    /// Guitar Pro's icons written to the cache in this process.
    static WRITTEN: RefCell<HashSet<&'static str>> = RefCell::new(HashSet::new());
}

/// The deck shows its app in the island: `now_playing` leaves it the notch, unless a call goes on.
pub fn holds_notch() -> bool {
    let g = HOLDS.get();
    g != 0 && g == crate::app::current_gen()
}

/// What an app does behind the others, as the bar shows it: a task that goes on, a score that
/// plays, or how a task ended (for `DONE` seconds).
#[derive(Clone, Debug, PartialEq)]
enum Sign {
    Busy,
    Plays,
    Ended(String),
}

#[derive(Clone, Debug, PartialEq)]
struct Mark {
    bundle: String,
    accent: Rgba,
    sign: Sign,
}

/// How long the end of a task shows.
const DONE: f64 = 6.0;

/// What goes on in VS Code or Guitar Pro while neither has the notch, for the right wing of the
/// music's island: the app's icon in a ring that turns, beside the bars of a score that plays, or
/// with how a task ended.
pub fn island_mark(th: &Theme) -> Option<Node> {
    MARK.with_borrow(|m| m.as_ref().filter(|(g, _)| *g == crate::app::current_gen()).map(|(_, mark)| mark_node(th, mark, 20.0)))
}

/// The app's icon, `size` round: in a ring that turns while it's busy, else with what it does
/// beside it.
fn mark_node(th: &Theme, mark: &Mark, size: f64) -> Node {
    let icon = Node::app_icon(mark.bundle.clone(), (size * 0.62).round()).key("icon");
    let ringed = |ring: Node| Node::row(vec![icon.clone()]).size(size, size).justify(Justify::Center).align(Align::Center).push(ring.size(size, size).at(0.0, 0.0).key("ring")).key("deck-mark");
    match &mark.sign {
        Sign::Busy => ringed(Node::new(Kind::Spinner { color: mark.accent })),
        Sign::Plays => Node::row(vec![icon.clone(), Node::new(Kind::Bars { color: mark.accent }).size(11.0, 9.0).key("bars")]).gap(3.0).align(Align::Center).key("deck-mark"),
        Sign::Ended(result) => Node::row(vec![icon.clone(), ended_symbol(th, result, 11.0)]).gap(3.0).align(Align::Center).key("deck-mark"),
    }
}

/// ✓ in green, ✕ in red, or – for one stopped.
fn ended_symbol(th: &Theme, result: &str, size: f64) -> Node {
    let (symbol, color) = match result {
        "success" => ("checkmark.circle.fill", th.green),
        "canceled" => ("minus.circle.fill", th.overlay),
        _ => ("xmark.circle.fill", th.red),
    };
    Node::symbol(symbol, size, Weight::Bold, color).key("ended")
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Mock {
    /// The app in front: `vscode`, `guitarpro`, or none.
    front: String,
    stream_deck: bool,
    vscode: vscode::State,
    projects: Vec<vscode::Project>,
    guitarpro: guitarpro::State,
    scores: Vec<guitarpro::Score>,
}

pub struct Deck {
    apps: Vec<App>,
    with_stream_deck: bool,
    hover: bool,
    /// The compose sequence that opens each app's deck from the keyboard.
    sequences: Vec<(App, String)>,
    mock: bool,
    /// The app in front, if it's one of ours, and its bundle (for its icon).
    front: Option<App>,
    front_bundle: String,
    /// Opened from the keyboard, for this app: the keys go to the deck.
    keyboard: Option<App>,
    stream_deck: bool,
    /// A screen has a notch: the deck has somewhere to show without the keyboard.
    notch: bool,
    /// The page shown and the dial picked from the keyboard, for each app.
    page: [usize; 2],
    dial: [usize; 2],
    code: Option<vscode::State>,
    projects: Vec<vscode::Project>,
    gp: guitarpro::State,
    scores: Vec<guitarpro::Score>,
    /// A press that didn't go, for a few seconds.
    note: Option<(String, f64)>,
    /// A task of VS Code that ended, its name and result, until when it shows.
    done: Option<(String, String, f64)>,
    jobs: Option<Sender<Job>>,
    watch: Option<super::wa::Watch>,
    devices: Option<super::hid::Watch>,
    activations: Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    /// Counts the chains of Guitar Pro's reads, and of the waits for a key: an older one stops.
    reads: u64,
    idle: u64,
}

impl Deck {
    pub fn new(options: &Options) -> Deck {
        let mut apps: Vec<App> = options.strings("apps").iter().filter_map(|a| App::parse(a)).collect();
        if options.0.get("apps").is_none() {
            apps = App::ALL.to_vec();
        }
        let table = options.0.get("compose").and_then(|c| c.as_table());
        let sequences = App::ALL
            .iter()
            .filter(|a| apps.contains(a))
            .filter_map(|&a| {
                let keys = match table.and_then(|t| t.get(a.key())) {
                    Some(v) => v.as_str().unwrap_or_default().to_string(),
                    None => if a == App::Code { "vsc" } else { "gp" }.to_string(),
                };
                (!keys.is_empty()).then_some((a, keys))
            })
            .collect();
        let mock = crate::mock::load::<Mock>("deck");
        let mut deck = Deck {
            apps,
            with_stream_deck: options.bool("with_stream_deck").unwrap_or(false),
            hover: options.bool("hover").unwrap_or(true),
            sequences,
            mock: mock.is_some(),
            front: None,
            front_bundle: String::new(),
            keyboard: None,
            stream_deck: false,
            notch: false,
            page: [0; 2],
            dial: [0; 2],
            code: None,
            projects: Vec::new(),
            gp: guitarpro::State::default(),
            scores: Vec::new(),
            note: None,
            done: None,
            jobs: None,
            watch: None,
            devices: None,
            activations: None,
            reads: 0,
            idle: 0,
        };
        if let Some(m) = mock {
            let dir = std::env::var_os("RUSTYBAR_MOCK").map(PathBuf::from).unwrap_or_default();
            let mut code = m.vscode;
            for slot in code.slots.iter_mut().flatten().chain(code.fixed.values_mut()) {
                slot.image = slot.image.take().map(|p| dir.join(p).to_string_lossy().into_owned());
            }
            deck.code = Some(code);
            deck.projects = m.projects;
            deck.gp = m.guitarpro;
            deck.scores = m.scores;
            deck.stream_deck = m.stream_deck;
            deck.set_front(App::parse(&m.front));
        }
        deck
    }

    fn set_front(&mut self, app: Option<App>) {
        self.front = app.filter(|a| self.apps.contains(a));
        self.front_bundle = match self.front {
            Some(App::Gp) => guitarpro::BUNDLE.to_string(),
            Some(App::Code) if !self.front_bundle.is_empty() && App::of_bundle(&self.front_bundle) == Some(App::Code) => self.front_bundle.clone(),
            Some(App::Code) => vscode::BUNDLES[0].to_string(),
            None => String::new(),
        };
    }

    /// The app whose deck shows: the one opened from the keyboard, else the one in front, else
    /// one that does something behind.
    fn shown(&self) -> Option<App> {
        self.keyboard.or(self.front.filter(|_| self.allowed())).or_else(|| self.behind())
    }

    /// Whether it has the notch, with its app's whole state: opened from the keyboard, or its app
    /// in front with no Stream Deck there.
    fn visible(&self) -> bool {
        self.keyboard.is_some() || (self.front.is_some() && self.allowed())
    }

    /// No Stream Deck says it all already.
    fn allowed(&self) -> bool {
        self.with_stream_deck || !self.stream_deck
    }

    /// What `app` does now that the bar shows with the app behind too: VS Code's tasks (a press of
    /// the extension's keys that goes on, an npm script, a debug session); Guitar Pro's score,
    /// while it plays.
    fn busy(&self, app: App) -> Vec<String> {
        match app {
            App::Code => self.live_code().map(|s| s.tasks().into_iter().map(|t| t.label).collect()).unwrap_or_default(),
            App::Gp if self.gp.running && self.gp.playing() => {
                let score = self.gp.score();
                vec![if score.is_empty() { "Guitar Pro".into() } else { score }]
            }
            App::Gp => Vec::new(),
        }
    }

    /// A task of `app` that just ended: its name and how.
    fn ended(&self, app: App) -> Option<(&str, &str)> {
        self.done.as_ref().filter(|(_, _, until)| app == App::Code && crate::time::now() < *until).map(|(label, result, _)| (label.as_str(), result.as_str()))
    }

    /// The sign of what `app` does, if it does anything: a task that just ended first, for its
    /// moment, even while others go on (a typecheck that fails beside a dev server).
    fn sign(&self, app: App) -> Option<Sign> {
        if let Some((_, result)) = self.ended(app) {
            Some(Sign::Ended(result.to_string()))
        } else if !self.busy(app).is_empty() {
            Some(if app == App::Gp { Sign::Plays } else { Sign::Busy })
        } else {
            None
        }
    }

    /// The first of our apps that does something, or ended a task a moment ago.
    fn behind(&self) -> Option<App> {
        if !self.allowed() {
            return None;
        }
        self.apps.iter().copied().find(|&a| self.sign(a).is_some())
    }

    /// The app's color: the blue of VS Code's palette (the extension's keys), Guitar Pro's.
    fn accent(&self, app: App, fallback: Rgba) -> Rgba {
        match app {
            App::Code => self.code.as_ref().and_then(|s| s.palette.as_ref()).and_then(|p| Rgba::parse(&p.blue)).unwrap_or(fallback),
            App::Gp => Rgba::parse("#2f86eb").unwrap_or(fallback),
        }
    }

    /// Tells `now_playing` whether the deck wants the island, and what an app does behind it
    /// otherwise, and draws the bar again.
    fn publish(&self, cx: &mut Cx) {
        HOLDS.set(if self.visible() { cx.generation } else { 0 });
        let mark = self.behind().filter(|_| !self.visible()).and_then(|app| {
            let sign = self.sign(app)?;
            Some(Mark { bundle: self.front_bundle_of(app), accent: self.accent(app, Rgba::parse("#0a84ff").unwrap_or(Rgba::TRANSPARENT)), sign })
        });
        MARK.set(mark.map(|m| (cx.generation, m)));
        cx.redraw();
    }

    // ---- what's in front, and the Stream Deck ------------------------------------------------------

    fn follow_apps(&mut self, cx: &mut Cx) {
        let ws = NSWorkspace::sharedWorkspace();
        if let Some(app) = ws.frontmostApplication() {
            self.front_bundle = app.bundleIdentifier().map(|b| b.to_string()).unwrap_or_default();
            self.set_front(App::of_bundle(&self.front_bundle));
        }
        let handle = cx.handle::<Deck>();
        let block = RcBlock::new(move |n: NonNull<NSNotification>| {
            let n = unsafe { n.as_ref() };
            let app = n.userInfo().and_then(|info| info.objectForKey(unsafe { NSWorkspaceApplicationKey })).and_then(|o| o.downcast::<NSRunningApplication>().ok());
            if let Some(app) = app {
                let bundle = app.bundleIdentifier().map(|b| b.to_string()).unwrap_or_default();
                handle.send(move |w, cx| w.activated(bundle, cx));
            }
        });
        self.activations = Some(unsafe { ws.notificationCenter().addObserverForName_object_queue_usingBlock(Some(NSWorkspaceDidActivateApplicationNotification), None, None, &block) });
    }

    fn activated(&mut self, bundle: String, cx: &mut Cx) {
        let before = self.front;
        self.front_bundle = bundle;
        self.set_front(App::of_bundle(&self.front_bundle));
        // From the keyboard for one app, and now another is in front: the user went elsewhere
        if let Some(k) = self.keyboard
            && self.front != Some(k)
            && !self.front_bundle.is_empty()
        {
            self.leave(cx);
            cx.close_popup();
        }
        if self.front != before {
            self.publish(cx);
            if self.front == Some(App::Gp) {
                self.gp_start(cx);
            }
        }
    }

    /// A Stream Deck is plugged in: an Elgato one, or the keys of a Galleon 100 SD.
    fn detect(&mut self, cx: &mut Cx) {
        let found = crate::iokit::services(c"IOHIDDevice").iter().any(|d| match d.number("VendorID") {
            Some(0x0FD9) => d.string("Product").is_some_and(|p| p.contains("Stream Deck")),
            Some(0x1B1C) => d.number("ProductID") == Some(GALLEON),
            _ => false,
        });
        if found != self.stream_deck {
            crate::log(&format!("deck: Stream Deck {}", if found { "plugged in" } else { "gone" }));
            self.stream_deck = found;
            self.publish(cx);
        }
    }

    fn screens(&mut self) {
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            self.notch = crate::display::displays(mtm, 0.0).iter().any(|d| d.notch.is_some());
        }
    }

    // ---- VS Code ---------------------------------------------------------------------------------

    fn watch_code(&mut self, cx: &mut Cx) {
        let dir = vscode::dir();
        let cache = crate::config::home().join("Library/Caches/rustybar/deck");
        let kept = Arc::new(Mutex::new(HashSet::<PathBuf>::new()));
        let read = {
            let (dir, cache, kept) = (dir.clone(), cache.clone(), kept.clone());
            move || {
                let mut kept = kept.lock().unwrap_or_else(|e| e.into_inner());
                vscode::read(&dir, &cache, &mut kept)
            }
        };
        let handle = cx.handle::<Deck>();
        let again = read.clone();
        self.watch = super::wa::watch_files(&dir, ["state.json", "state.json-none"], move || {
            let state = again();
            handle.send(move |w, cx| w.code_state(state, cx));
        });
        cx.background::<Deck, _>(read, |w, state, cx| w.code_state(state, cx));
    }

    fn code_state(&mut self, state: Option<vscode::State>, cx: &mut Cx) {
        if state == self.code {
            return;
        }
        // A task that was going on and isn't any more, with its outcome just written: how it
        // ended shows for a moment (a script run in a terminal, or a debug session, has none)
        let before = self.live_code().map(|s| s.tasks()).unwrap_or_default();
        let after = state.as_ref().filter(|s| s.live()).map(|s| s.tasks()).unwrap_or_default();
        let fresh = |o: &&vscode::Outcome| {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0);
            (now - o.ts).abs() < 60_000.0 || self.mock
        };
        if let Some(o) = state.as_ref().and_then(|s| s.outcome.as_ref()).filter(fresh)
            && let Some(task) = before.iter().find(|t| t.id == o.id && !after.iter().any(|a| a.id == t.id))
        {
            self.done = Some((task.label.clone(), o.result.clone(), crate::time::now() + DONE));
            cx.after::<Deck>(DONE + 0.05, |w, cx| w.publish(cx));
        }
        self.code = state;
        self.publish(cx);
    }

    fn live_code(&self) -> Option<&vscode::State> {
        self.code.as_ref().filter(|s| s.live())
    }

    /// The bridge's owner window, for a command; nothing with the made-up data.
    fn owner(&self) -> Option<String> {
        if self.mock {
            return None;
        }
        self.live_code().map(|s| s.owner.clone())
    }

    fn load_projects(&mut self, cx: &mut Cx) {
        if self.mock {
            return;
        }
        cx.background::<Deck, _>(|| vscode::recent(10), |w, list, cx| {
            if list != w.projects {
                w.projects = list;
                cx.redraw();
            }
        });
    }

    // ---- Guitar Pro ------------------------------------------------------------------------------

    fn start_gp(&mut self, cx: &mut Cx) {
        let (alive, reply) = (cx.handle::<Deck>(), cx.handle::<Deck>());
        self.jobs = Some(guitarpro::start(move || alive.alive(), move |r| reply.send(move |w, cx| w.gp_reply(r, cx))));
    }

    fn gp_reply(&mut self, reply: Reply, cx: &mut Cx) {
        match reply {
            Reply::State(state) => {
                if state != self.gp {
                    self.gp = state;
                    self.publish(cx);
                }
            }
            Reply::Failed(e) => self.say(e, cx),
        }
    }

    fn say(&mut self, note: String, cx: &mut Cx) {
        crate::log(&format!("deck: {note}"));
        self.note = Some((note, crate::time::now()));
        cx.after::<Deck>(4.0, |_, cx| cx.redraw());
        cx.redraw();
    }

    fn job(&self, job: Job) {
        if let Some(tx) = &self.jobs {
            let _ = tx.send(job);
        }
    }

    /// Reads Guitar Pro now: what the island shows, or, open, what the deck shows too.
    fn gp_read(&self, open: bool) {
        if self.mock {
            return;
        }
        let mut ids: Vec<&'static str> = GP_REST.to_vec();
        if open {
            let page = GP_PAGES.get(self.page[App::Gp.index()]).copied().unwrap_or(&[]);
            let dials = guitarpro::DIALS.iter().map(|d| d.push);
            for id in page.iter().chain(GP_QUICK.iter()).copied().chain(dials) {
                if let Some(d) = guitarpro::find(id)
                    && !ids.contains(&d.id)
                {
                    ids.push(d.id);
                }
            }
        }
        self.job(Job::Read { ids, full: open });
    }

    /// Reads Guitar Pro while its deck shows, from now on: every 1.5 s at rest, 0.5 s open. It
    /// has no events for its menus.
    fn gp_start(&mut self, cx: &mut Cx) {
        self.reads += 1;
        let serial = self.reads;
        self.gp_tick(serial, cx);
    }

    fn gp_tick(&mut self, serial: u64, cx: &mut Cx) {
        if serial != self.reads || !self.gp_wanted() {
            return;
        }
        let open = cx.popup_open || cx.peek_open;
        self.gp_read(open);
        cx.after::<Deck>(if open { 0.5 } else { 1.5 }, move |w, cx| w.gp_tick(serial, cx));
    }

    /// Guitar Pro is read while its deck shows (in a notch, or from the keyboard), and behind
    /// the other apps as long as it plays, to know when it stops.
    fn gp_wanted(&self) -> bool {
        let deck = self.shown() == Some(App::Gp) && self.visible() && (self.notch || self.keyboard.is_some());
        let plays = self.allowed() && self.gp.running && self.gp.playing();
        !self.mock && (deck || plays)
    }

    fn load_scores(&mut self, cx: &mut Cx) {
        if self.mock {
            return;
        }
        cx.background::<Deck, _>(|| guitarpro::scores(10), |w, list, cx| {
            if list != w.scores {
                w.scores = list;
                cx.redraw();
            }
        });
    }

    /// `msg trigger deck task=… end=… result=… playing=…`, on the made-up data.
    fn pretend(&mut self, args: &std::collections::HashMap<String, String>, cx: &mut Cx) {
        if let Some(mut state) = self.code.clone() {
            let slot = |state: &mut vscode::State, id: &str, status: &str| {
                let mut found = false;
                for s in state.slots.iter_mut().flatten().chain(state.fixed.values_mut()).filter(|s| s.id == id) {
                    s.status = status.into();
                    found = true;
                }
                found
            };
            match args.get("task").map(String::as_str) {
                Some("none") => {
                    state.running.clear();
                    for s in state.slots.iter_mut().flatten().chain(state.fixed.values_mut()) {
                        s.status = "idle".into();
                    }
                }
                Some(id) if !slot(&mut state, id, "running") && !state.running.iter().any(|r| r == id) => state.running.push(id.into()),
                _ => {}
            }
            if let Some(id) = args.get("end") {
                let key = if slot(&mut state, id, "idle") { id.clone() } else { vscode::script_key(id) };
                state.running.retain(|r| r != id);
                let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0);
                state.outcome = Some(vscode::Outcome { id: key, result: args.get("result").cloned().unwrap_or_else(|| "success".into()), ts });
            }
            self.code_state(Some(state), cx);
        }
        if let Some(on) = args.get("playing") {
            let title = if on == "1" { "Pausa" } else { "Play" };
            if let Some(item) = self.gp.items.get_mut("play") {
                item.2 = title.into();
            }
            self.publish(cx);
        }
    }

    // ---- what a key does --------------------------------------------------------------------------

    fn press(&mut self, id: &str, cx: &mut Cx) {
        let Some(app) = self.shown() else { return };
        let (verb, arg) = id.split_once(':').unwrap_or((id, ""));
        match verb {
            "page" => {
                if let Ok(n) = arg.parse::<usize>() {
                    self.go(app, n, cx);
                }
            }
            "slot" => {
                let cancel = self.code.as_ref().and_then(|s| s.slot(arg)).is_some_and(|s| s.running());
                if let Some(owner) = self.owner() {
                    vscode::slot(&owner, arg, cancel);
                }
            }
            "hk" => {
                if let Some(s) = shortcut_of(arg)
                    && !self.mock
                    && !vscode::press(s.code, s.flags)
                {
                    self.say(t("VS Code non è aperto", "VS Code isn't open").into(), cx);
                }
            }
            "project" => {
                if let Some(p) = arg.parse::<usize>().ok().and_then(|i| self.projects.get(i)) {
                    if !self.mock {
                        vscode::open(p);
                    }
                    self.leave(cx);
                    cx.close_popup();
                }
            }
            "gp" => match arg {
                "recent" => self.go(app, 3, cx),
                "halfSpeed" => self.gp_job(Job::Speed, cx),
                "guitars" => self.gp_job(Job::Guitars, cx),
                _ => {
                    if let Some(d) = guitarpro::find(arg) {
                        self.gp_job(Job::Press(d.id), cx);
                    }
                }
            },
            "score" => {
                if let Some(s) = arg.parse::<usize>().ok().and_then(|i| self.scores.get(i)) {
                    if !self.mock {
                        guitarpro::open(&s.path);
                    }
                    self.leave(cx);
                    cx.close_popup();
                }
            }
            "show" => {
                if !self.mock {
                    match app {
                        App::Code => vscode::show(),
                        App::Gp => crate::runtime::open_app(guitarpro::BUNDLE),
                    }
                }
            }
            "ax" => crate::runtime::open("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"),
            _ => {}
        }
        cx.redraw();
    }

    fn gp_job(&mut self, job: Job, cx: &mut Cx) {
        if self.mock {
            return;
        }
        self.job(job);
        // Guitar Pro ticks the item a moment later
        cx.after::<Deck>(0.15, |w, cx| w.gp_read(cx.popup_open || cx.peek_open));
    }

    /// Turns or pushes dial `i` of the app shown.
    fn turn(&mut self, i: usize, which: &str, cx: &mut Cx) {
        let Some(app) = self.shown() else { return };
        match app {
            App::Code => {
                let Some(d) = CODE_DIALS.get(i) else { return };
                let Some(owner) = self.owner() else { return };
                let step = |(command, dir): (&'static str, i32)| (command, if dir == 0 { serde_json::Value::Null } else { serde_json::json!([dir]) });
                let (command, args) = match which {
                    "left" => step(d.left),
                    "right" => step(d.right),
                    _ => (d.push, serde_json::Value::Null),
                };
                vscode::command(&owner, command, args, 1);
                // Quick open waits for what's typed, in VS Code
                if command == "workbench.action.quickOpen" {
                    self.leave(cx);
                    cx.close_popup();
                }
            }
            App::Gp => {
                let Some(d) = guitarpro::DIALS.get(i) else { return };
                let id = match which {
                    "left" => d.left,
                    "right" => d.right,
                    _ => d.push,
                };
                self.gp_job(Job::Press(id), cx);
            }
        }
    }

    /// Page `n` of `app`: the list of projects or scores read again on the way.
    fn go(&mut self, app: App, n: usize, cx: &mut Cx) {
        self.page[app.index()] = n.min(3);
        if n == 3 {
            match app {
                App::Code => self.load_projects(cx),
                App::Gp => self.load_scores(cx),
            }
        }
        if app == App::Gp {
            self.gp_read(true);
        }
        cx.redraw();
    }

    // ---- from the keyboard ------------------------------------------------------------------------

    /// The deck of `app` from the keyboard (its compose sequence): open, taking the keys; again,
    /// closed.
    fn keyboard(&mut self, app: App, cx: &mut Cx) {
        if !self.apps.contains(&app) {
            return;
        }
        if self.keyboard == Some(app) && cx.popup_open {
            self.leave(cx);
            cx.close_popup();
            return;
        }
        self.keyboard = Some(app);
        self.dial[app.index()] = self.dial[app.index()].min(self.dials(app).len().saturating_sub(1));
        self.publish(cx);
        cx.grab_keys(true);
        cx.open_popup();
        self.touch(cx);
        match app {
            App::Code => self.load_projects(cx),
            App::Gp => {
                self.load_scores(cx);
                self.gp_start(cx);
            }
        }
    }

    /// The keys back to the apps.
    fn leave(&mut self, cx: &mut Cx) {
        if self.keyboard.take().is_some() {
            cx.grab_keys(false);
            self.publish(cx);
        }
    }

    /// A key came: the wait for the next starts again.
    fn touch(&mut self, cx: &mut Cx) {
        self.idle += 1;
        let serial = self.idle;
        cx.after::<Deck>(IDLE, move |w, cx| {
            if w.idle == serial && w.keyboard.is_some() {
                w.leave(cx);
                cx.close_popup();
            }
        });
    }

    fn typed(&mut self, key: &KeyPress, cx: &mut Cx) {
        let Some(app) = self.keyboard else { return };
        self.touch(cx);
        let i = app.index();
        let dials = self.dials(app).len();
        match key.code {
            KeyPress::ESCAPE => {
                self.leave(cx);
                cx.close_popup();
            }
            KeyPress::TAB if !key.repeat => {
                let n = app.pages().len();
                let page = if key.shift { (self.page[i] + n - 1) % n } else { (self.page[i] + 1) % n };
                self.go(app, page, cx);
            }
            KeyPress::UP | KeyPress::DOWN if dials > 0 => {
                // Every dial in turn, as they read (left to right, then down): ← → turn them, so
                // up and down are all there is to reach one, also those on the right of a grid
                let step = if key.code == KeyPress::UP { -1 } else { 1 };
                self.dial[i] = (self.dial[i] as isize + step).rem_euclid(dials as isize) as usize;
            }
            KeyPress::LEFT => self.turn(self.dial[i], "left", cx),
            KeyPress::RIGHT => self.turn(self.dial[i], "right", cx),
            KeyPress::RETURN | KeyPress::ENTER if !key.repeat => self.turn(self.dial[i], "push", cx),
            _ => {
                if let Some(n) = key.digit().filter(|_| !key.repeat) {
                    let keys = self.keys(app);
                    if let Some(k) = keys.get(n - 1).filter(|k| k.enabled && !k.id.is_empty()) {
                        let id = k.id.clone();
                        self.press(&id, cx);
                    }
                }
            }
        }
        cx.redraw();
    }

    // ---- the keys and the dials -------------------------------------------------------------------

    /// The keys of the page shown of `app`, at most ten.
    fn keys(&self, app: App) -> Vec<Key> {
        let page = self.page[app.index()];
        match app {
            App::Code => self.code_keys(page),
            App::Gp => self.gp_keys(page),
        }
    }

    fn code_keys(&self, page: usize) -> Vec<Key> {
        let Some(s) = self.code.as_ref() else { return Vec::new() };
        let projects = || Key::new("page:3", Face::Symbol("folder.fill"), t("Progetti", "Projects"));
        let short = |sc: &Shortcut| Key::new(format!("hk:{}", sc.id), Face::Symbol(sc.symbol), t(sc.label.0, sc.label.1));
        match page {
            0 => s
                .keys()
                .into_iter()
                .map(|slot| match slot {
                    Some(slot) => {
                        let face = slot.image.clone().map(Face::Image).unwrap_or(Face::Blank);
                        let mut k = Key::new(format!("slot:{}", slot.id), face, slot.id.clone());
                        k.running = slot.running();
                        k
                    }
                    None => Key { enabled: false, ..Key::new("", Face::Blank, "") },
                })
                .collect(),
            1 => {
                let live = s.debug.count > 0;
                let mut keys: Vec<Key> = DEBUG
                    .iter()
                    .map(|sc| {
                        let mut k = short(sc);
                        match sc.id {
                            "continue" if !live => k.label = t("Avvia", "Start").into(),
                            "continue" if s.debug.paused => k.label = t("Continua", "Continue").into(),
                            "continue" => k.on = true,
                            "breakpoint" => k.color = Rgba::parse("#f38ba8"),
                            "over" | "into" | "out" | "stop" => k.enabled = live,
                            _ => {}
                        }
                        k
                    })
                    .collect();
                keys.push(projects());
                if let Some(align) = s.fixed.get("align") {
                    let face = align.image.clone().map(Face::Image).unwrap_or(Face::Blank);
                    keys.push(Key { running: align.running(), ..Key::new("slot:align", face, "align") });
                }
                keys
            }
            2 => {
                let mut keys: Vec<Key> = EDITOR.iter().map(short).collect();
                keys.push(projects());
                keys
            }
            _ => self
                .projects
                .iter()
                .enumerate()
                .map(|(i, p)| Key { on: p.name == s.folder || p.name == s.workspace, ..Key::new(format!("project:{i}"), Face::Symbol("folder.fill"), p.name.clone()) })
                .collect(),
        }
    }

    fn gp_keys(&self, page: usize) -> Vec<Key> {
        let problem = self.gp.problem().is_some();
        match GP_PAGES.get(page) {
            Some(ids) => ids.iter().filter_map(|id| guitarpro::find(id)).map(|d| self.gp_key(d, problem)).collect(),
            None => {
                let score = self.gp.score();
                self.scores.iter().enumerate().map(|(i, s)| Key { on: s.name == score, ..Key::new(format!("score:{i}"), icon("file").map(Face::Icon).unwrap_or(Face::Symbol("doc.fill")), s.name.clone()) }).collect()
            }
        }
    }

    fn gp_key(&self, d: &'static guitarpro::Def, problem: bool) -> Key {
        let (enabled, on) = self.gp.item(d.id);
        let playing = d.id == "play" && self.gp.playing();
        let name = if playing { "pause" } else { d.icon };
        let face = icon(name).map(Face::Icon).unwrap_or(Face::Blank);
        Key { on: !problem && (playing || (d.toggle && on)), enabled: problem || enabled || d.id == "recent", ..Key::new(format!("gp:{}", d.id), face, d.label()) }
    }

    /// The five keys of the peek.
    fn quick(&self, app: App, th: &Theme) -> Vec<Key> {
        match app {
            App::Code => {
                let Some(s) = self.code.as_ref() else { return Vec::new() };
                let g = s.git.clone().unwrap_or_default();
                let p = &s.problems;
                let problems = match (p.e, p.w) {
                    (0, 0) => ("checkmark.circle", th.green),
                    (0, _) => ("exclamationmark.triangle.fill", th.yellow),
                    _ => ("xmark.octagon.fill", th.red),
                };
                vec![
                    Key { color: (g.changes > 0).then_some(th.peach), ..Key::new("slot:git", Face::Symbol("arrow.triangle.branch"), "Git") },
                    Key { color: (g.ahead + g.behind > 0).then_some(th.primary), running: s.slot("sync").is_some_and(|s| s.running()), ..Key::new("slot:sync", Face::Symbol("arrow.triangle.2.circlepath"), "Sync") },
                    Key { color: Some(problems.1), ..Key::new("slot:problems", Face::Symbol(problems.0), t("Problemi", "Problems")) },
                    Key { color: (s.unsaved > 0).then_some(th.peach), ..Key::new("slot:unsaved", Face::Symbol("square.and.arrow.down"), t("Salva", "Save")) },
                    Key::new("slot:terminal", Face::Symbol("apple.terminal"), t("Terminale", "Terminal")),
                ]
            }
            App::Gp => {
                let problem = self.gp.problem().is_some();
                GP_QUICK.iter().filter_map(|id| guitarpro::find(id)).map(|d| self.gp_key(d, problem)).collect()
            }
        }
    }

    fn dials(&self, app: App) -> Vec<Dial> {
        match app {
            App::Code => {
                let Some(s) = self.code.as_ref() else { return Vec::new() };
                let p = &s.problems;
                let problems = match (p.e, p.w) {
                    (0, 0) => t("nessuno", "none").to_string(),
                    (e, w) => [(e, "✕"), (w, "⚠")].iter().filter(|(n, _)| *n > 0).map(|(n, sign)| format!("{n} {sign}")).collect::<Vec<_>>().join("  "),
                };
                let git = match &s.git {
                    Some(g) => {
                        let mut v = g.branch.clone();
                        if g.ahead > 0 {
                            v.push_str(&format!(" ↑{}", g.ahead));
                        }
                        if g.behind > 0 {
                            v.push_str(&format!(" ↓{}", g.behind));
                        }
                        v
                    }
                    None => t("nessun repo", "no repo").into(),
                };
                let term = &s.terminals;
                let terminal = if term.count == 0 { t("nessuno", "none").to_string() } else { format!("{}/{} {}", term.index + 1, term.count, term.name) };
                let e = &s.editor;
                let editor = if e.file.is_empty() { t("nessun file", "no file").to_string() } else { e.file.clone() };
                let at = (e.tabs > 0 && e.index >= 0).then(|| (e.index + 1) as f64 / e.tabs as f64);
                let values = [(problems, None), (git, None), (terminal, None), (editor, at)];
                CODE_DIALS.iter().zip(values).map(|(d, (value, progress))| Dial { label: t(d.label.0, d.label.1).into(), value, progress }).collect()
            }
            App::Gp => {
                let state = if self.gp.playing() { t("▶ in riproduzione", "▶ playing") } else { t("fermo", "stopped") };
                let values = [state.to_string(), if self.gp.item("loop").1 { "Loop".into() } else { "—".into() }, self.gp.track()];
                guitarpro::DIALS.iter().zip(values).map(|(d, value)| Dial { label: t(d.label.0, d.label.1).into(), value, progress: None }).collect()
            }
        }
    }

    // ---- drawing ----------------------------------------------------------------------------------

    /// The notch's black, in the app's accent; out of an island (a pill, from the keyboard), the
    /// theme's colors.
    fn theme(&self, rx: &Rx, app: App) -> Theme {
        let accent = match app {
            App::Code => self.code.as_ref().and_then(|s| s.palette.as_ref()).and_then(|p| Rgba::parse(&p.blue)).unwrap_or(rx.theme.primary),
            App::Gp => Rgba::parse("#2f86eb").unwrap_or(rx.theme.primary),
        };
        match rx.island {
            Some(_) => rx.theme.notch(Some((accent, crate::ui::ink(accent)))),
            None => rx.theme.clone(),
        }
    }

    /// The island at rest: the app's icon and its state either side of the notch.
    fn island(&self, rx: &Rx, island: Island, app: App) -> Node {
        let theme = self.theme(rx, app);
        let rx = &Rx { theme: &theme, ..*rx };
        let th = rx.theme;
        let size = (island.height - 12.0).clamp(12.0, 28.0);
        let inset = ((island.height - size) / 2.0).round();
        let mut left = vec![Node::app_icon(self.front_bundle_of(app), size).key("icon")];
        let mut right = super::fn_keys::island_mark(th).into_iter().chain(super::whatsapp::island_mark(th)).chain(super::halo::island_mark(th)).collect::<Vec<_>>();
        // Its app behind, doing something: the island says only that
        let behind = !self.visible();
        let (main, more) = if behind { self.busy_texts(app) } else { self.rest_texts(app) };
        if !rx.compact {
            let font = th.font();
            let width = |text: &str| crate::gfx::measure_text(text, &font).width.ceil();
            let (whole, extra) = (width(&main), if more.is_empty() { 0.0 } else { width(&more) });
            let mut room = island.left.max(0.0);
            let least = whole.min(40.0);
            let grown = (whole - least).clamp(0.0, room);
            room -= grown;
            left.push(Node::text(&main, font.clone(), th.text).max_width(least + grown).key("main"));
            if extra > 0.0 && room - 8.0 >= extra.min(40.0) {
                left.push(Node::text(&more, font, th.subtext).max_width(extra.min(room - 8.0)).key("more"));
            }
        }
        if behind {
            right.extend(self.task_sign(th, app, 16.0));
        } else {
            right.extend(self.task_sign(th, app, 13.0).map(|sign| self.with_task(th, app, sign, rx.compact)));
            right.extend(self.rest_signs(th, app, rx.compact));
            // The other app, if it does something too
            let other = if app == App::Code { App::Gp } else { App::Code };
            if self.apps.contains(&other)
                && let Some(sign) = self.sign(other)
            {
                right.push(mark_node(th, &Mark { bundle: self.front_bundle_of(other), accent: self.accent(other, th.primary), sign }, 20.0));
            }
        }
        right.extend(super::now_playing::island_mark());
        let left = Node::row(left).gap(8.0).align(Align::Center).height(island.height).padding(0.0, 8.0, 0.0, inset).key("wing");
        let right = Node::row(right).gap(6.0).align(Align::Center).height(island.height).padding(0.0, inset + 2.0, 0.0, 8.0).key("wing");
        rx.island(vec![left], vec![right]).click(rx.toggle_popup()).hover(Rgba::TRANSPARENT)
    }

    fn front_bundle_of(&self, app: App) -> String {
        if App::of_bundle(&self.front_bundle) == Some(app) {
            return self.front_bundle.clone();
        }
        match app {
            App::Code => vscode::BUNDLES[0].into(),
            App::Gp => guitarpro::BUNDLE.into(),
        }
    }

    /// What `app` does, `size` big: a ring that turns while a task goes on, bars while a score
    /// plays, ✓ ✕ – for a moment when a task ended.
    fn task_sign(&self, th: &Theme, app: App, size: f64) -> Option<Node> {
        let accent = self.accent(app, th.primary);
        Some(match self.sign(app)? {
            Sign::Busy => Node::new(Kind::Spinner { color: accent }).size(size, size).key("spinner"),
            Sign::Plays => Node::new(Kind::Bars { color: accent }).size((size * 0.8).round(), (size * 0.7).round()).key("bars"),
            Sign::Ended(result) => ended_symbol(th, &result, size * 0.8),
        })
    }

    /// The sign with what goes on beside it, with the app in front: its name, cut short.
    fn with_task(&self, th: &Theme, app: App, sign: Node, compact: bool) -> Node {
        let (main, more) = self.busy_texts(app);
        let mut row = vec![sign];
        if !compact && !main.is_empty() && app == App::Code {
            row.push(Node::text(format!("{main}{}", if more.is_empty() { String::new() } else { format!(" {more}") }), th.font_with(Weight::Medium, 12.0), th.subtext).max_width(90.0).key("task"));
        }
        Node::row(row).gap(4.0).align(Align::Center).key("tasks")
    }

    /// Left of the notch with the app behind: what just ended, as `sign`, or what goes on (`+2`
    /// for two more).
    fn busy_texts(&self, app: App) -> (String, String) {
        if let Some((label, _)) = self.ended(app) {
            return (label.to_string(), String::new());
        }
        let busy = self.busy(app);
        match busy.first() {
            Some(first) => (first.clone(), if busy.len() > 1 { format!("+{}", busy.len() - 1) } else { String::new() }),
            None => Default::default(),
        }
    }

    /// Left of the notch: the branch and how far from upstream; the score and the track.
    fn rest_texts(&self, app: App) -> (String, String) {
        match app {
            App::Code => match self.live_code() {
                Some(s) => match &s.git {
                    Some(g) => {
                        let mut more = Vec::new();
                        if g.ahead > 0 {
                            more.push(format!("↑{}", g.ahead));
                        }
                        if g.behind > 0 {
                            more.push(format!("↓{}", g.behind));
                        }
                        (g.branch.clone(), more.join(" "))
                    }
                    None => (s.workspace.clone(), String::new()),
                },
                None => ("VS Code".into(), String::new()),
            },
            App::Gp => match self.gp.problem() {
                Some(p) => (p.into(), String::new()),
                None => {
                    let score = self.gp.score();
                    (if score.is_empty() { "Guitar Pro".into() } else { score }, self.gp.track())
                }
            },
        }
    }

    /// Right of the notch: problems, unsaved files and debug; loop, metronome, count-in and play.
    fn rest_signs(&self, th: &Theme, app: App, compact: bool) -> Vec<Node> {
        let small = th.font_with(Weight::Semibold, 12.0);
        let mut signs = Vec::new();
        match app {
            App::Code => {
                let Some(s) = self.live_code() else { return signs };
                let count = |symbol: &str, n: u32, color: Rgba, key: &str| {
                    Node::row(vec![Node::symbol(symbol, 11.0, Weight::Bold, color).key("symbol"), Node::text(n.to_string(), small.clone(), color).key("n")]).gap(3.0).align(Align::Center).key(key.to_string())
                };
                if s.debug.count > 0 && !compact {
                    signs.push(Node::symbol("ladybug.fill", 12.0, Weight::Bold, th.red).key("debug"));
                }
                if s.problems.e > 0 {
                    signs.push(count("xmark.octagon.fill", s.problems.e, th.red, "errors"));
                }
                if s.problems.w > 0 && (!compact || s.problems.e == 0) {
                    signs.push(count("exclamationmark.triangle.fill", s.problems.w, th.yellow, "warnings"));
                }
                if s.problems.e + s.problems.w == 0 {
                    signs.push(Node::symbol("checkmark", 11.0, Weight::Bold, th.green).key("clean"));
                }
                if s.unsaved > 0 && !compact {
                    signs.push(count("circle.fill", s.unsaved, th.subtext, "unsaved"));
                }
            }
            App::Gp => {
                if self.gp.problem().is_some() {
                    signs.push(Node::symbol("exclamationmark.circle.fill", 12.0, Weight::Bold, th.yellow).key("problem"));
                    return signs;
                }
                if !compact {
                    for (id, letter) in [("loop", "L"), ("metronome", "M"), ("countin", "C")] {
                        let on = self.gp.item(id).1;
                        signs.push(Node::text(letter, th.font_with(Weight::Bold, 12.0), if on { th.primary } else { th.overlay }).key(id));
                    }
                }
                let playing = self.gp.playing();
                signs.push(Node::symbol(if playing { "play.fill" } else { "pause.fill" }, 11.0, Weight::Bold, if playing { th.green } else { th.subtext }).key("state"));
            }
        }
        signs
    }

    /// A key of the deck, `side` square: its image, or its icon and label on a tile; lit when on,
    /// dimmed when it can't be pressed now, ringed while what it started runs. `cap`: the key
    /// that presses it, from the keyboard.
    fn key_node(&self, rx: &Rx, k: &Key, side: f64, cap: Option<&str>, round: bool) -> Node {
        let th = rx.theme;
        let radius = if round { side / 2.0 } else { 12.0 };
        let tile = if k.on { th.primary } else if k.enabled { th.surface } else { th.surface.faded(0.4) };
        let fg = if k.on { th.on_primary } else if k.enabled { k.color.unwrap_or(th.text) } else { th.overlay };
        let icon_size = if round { 18.0 } else { 26.0 };
        let mut node = match &k.face {
            Face::Image(path) => Node::row(vec![Node::image(path, side, side, None).key("image")]).clip(),
            Face::Blank => Node::default().background(th.surface.faded(0.3)),
            face => {
                let glyph = match face {
                    Face::Icon(path) => Node::image(path, icon_size, icon_size, Some(fg)).key("icon"),
                    Face::Symbol(name) => Node::symbol(*name, if round { 16.0 } else { 20.0 }, Weight::Semibold, fg).key("icon"),
                    _ => unreachable!(),
                };
                let mut children = vec![glyph];
                if !round {
                    let color = if k.on { th.on_primary } else if k.enabled { th.subtext } else { th.overlay };
                    children.push(Node::text(&k.label, th.font_with(Weight::Medium, 10.0), color).max_width(side - 6.0).key("label"));
                }
                Node::column(children).gap(5.0).align(Align::Center).justify(Justify::Center).background(tile)
            }
        };
        node = node.size(side, side).radius(radius).key(format!("k-{}", k.id));
        if k.running {
            node = node.border(2.0, th.primary);
        }
        if k.enabled && !k.id.is_empty() {
            node = node.click(rx.action(&format!("do:{}", k.id))).hover(if k.on { th.primary.mix(th.on_primary, 0.18) } else { th.surface.mix(th.text, 0.12) });
        }
        // The key that presses it on its corner, half out of it: the extension's images have
        // their icon and title in the top left
        match cap {
            Some(cap) => {
                let tag = Node::row(vec![Node::text(cap, th.font_with(Weight::Bold, 9.0), th.on_primary).key("t")])
                    .size(14.0, 14.0)
                    .justify(Justify::Center)
                    .align(Align::Center)
                    .radius(7.0)
                    .background(th.primary)
                    .at(-6.0, -6.0)
                    .key("cap");
                Node::column(vec![node]).size(side, side).push(tag).key(format!("c-{}", k.id))
            }
            None => node,
        }
    }

    /// The pages as tabs, the one shown lit.
    fn tabs(&self, rx: &Rx, app: App) -> Node {
        let th = rx.theme;
        let page = self.page[app.index()];
        let mut tabs: Vec<Node> = app
            .pages()
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let on = i == page;
                let tab = Node::row(vec![Node::text(*name, th.font_with(if on { Weight::Semibold } else { Weight::Regular }, 12.0), if on { th.text } else { th.subtext }).key("t")])
                    .padding(3.0, 9.0, 3.0, 9.0)
                    .radius(10.0)
                    .click(rx.action(&format!("do:page:{i}")))
                    .hover(th.surface)
                    .key(format!("tab{i}"));
                if on { tab.background(th.surface) } else { tab }
            })
            .collect();
        tabs.push(Node::spacer());
        if self.keyboard == Some(app) {
            tabs.push(Node::text("⇥", th.small_font(), th.overlay).key("tab-key"));
        }
        Node::row(tabs).gap(2.0).align(Align::Center).key("tabs")
    }

    fn dial_node(&self, rx: &Rx, i: usize, d: &Dial, selected: bool) -> Node {
        let th = rx.theme;
        let arrow = |symbol: &str, which: &str| {
            Node::row(vec![Node::symbol(symbol, 11.0, Weight::Bold, th.subtext).key("s")])
                .size(22.0, 44.0)
                .justify(Justify::Center)
                .align(Align::Center)
                .radius(8.0)
                .click(rx.action(&format!("dial:{i}:{which}")))
                .hover(th.surface.mix(th.text, 0.12))
                .key(which.to_string())
        };
        let mut middle = vec![
            Node::text(&d.label, th.font_with(Weight::Medium, 10.0), th.subtext).key("label"),
            Node::text(&d.value, th.font_with(Weight::Semibold, 12.0), th.text).max_width(200.0).key("value"),
        ];
        if let Some(p) = d.progress {
            middle.push(Node::new(Kind::Progress { value: p.clamp(0.0, 1.0), color: th.primary, track: th.base.faded(0.6) }).height(3.0).width(60.0).key("progress"));
        }
        let middle = Node::column(middle).gap(2.0).align(Align::Center).justify(Justify::Center).grow().height(44.0).radius(8.0).click(rx.action(&format!("dial:{i}:push"))).hover(th.surface.mix(th.text, 0.12)).key("push");
        let node = Node::row(vec![arrow("chevron.left", "left"), middle, arrow("chevron.right", "right")]).height(44.0).radius(10.0).background(th.surface.faded(0.6)).key(format!("dial{i}"));
        if selected { node.border(1.5, th.primary) } else { node }
    }

    /// What's wrong for the deck to work, with what to do about it.
    fn problem_row(&self, rx: &Rx, app: App) -> Option<Node> {
        let th = rx.theme;
        let (text, button, action) = match app {
            App::Code if self.live_code().is_none() => match self.code {
                None => (t("Serve l'estensione Galleon Dev Deck in VS Code", "Needs the Galleon Dev Deck extension in VS Code"), t("Apri VS Code", "Open VS Code"), "do:show"),
                Some(_) => (t("Nessuna finestra di VS Code", "No VS Code window"), t("Apri VS Code", "Open VS Code"), "do:show"),
            },
            App::Gp => match self.gp.problem() {
                Some(_) if !self.gp.running => (t("Guitar Pro è chiuso", "Guitar Pro isn't open"), t("Apri Guitar Pro", "Open Guitar Pro"), "do:show"),
                Some(_) => (t("RustyBar non ha il permesso Accessibilità", "RustyBar lacks the Accessibility permission"), t("Impostazioni", "Settings"), "do:ax"),
                None => return None,
            },
            _ => return None,
        };
        Some(
            Node::row(vec![
                Node::symbol("exclamationmark.circle.fill", 13.0, Weight::Bold, th.yellow).key("s"),
                Node::text(text, th.small_font(), th.text).max_width(WIDTH - 130.0).key("t"),
                Node::spacer(),
                Node::row(vec![Node::text(button, th.font_with(Weight::Semibold, 11.0), th.on_primary).key("t")]).padding(3.0, 9.0, 3.0, 9.0).radius(10.0).background(th.primary).click(rx.action(action)).hover(th.primary.mix(th.on_primary, 0.18)).key("b"),
            ])
            .gap(6.0)
            .align(Align::Center)
            .key("problem"),
        )
    }

    fn deck(&self, rx: &Rx, app: App) -> Node {
        let th = rx.theme;
        let keyboard = self.keyboard == Some(app) && (self.mock || crate::compose::grabs());
        let mut rows = vec![self.tabs(rx, app)];
        rows.extend(self.problem_row(rx, app));
        let keys = self.keys(app);
        const CAPS: [&str; 10] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];
        let mut cells: Vec<Node> = keys.iter().take(10).enumerate().map(|(n, k)| self.key_node(rx, k, KEY, (keyboard && k.enabled && !k.id.is_empty()).then(|| CAPS[n]), false)).collect();
        if cells.is_empty() {
            let empty = match (app, self.page[app.index()]) {
                (App::Code, 3) => t("Nessun progetto recente", "No recent projects"),
                (App::Gp, 3) => t("Nessuno spartito recente", "No recent scores"),
                _ => t("Niente da mostrare", "Nothing to show"),
            };
            cells.push(Node::row(vec![Node::text(empty, th.small_font(), th.subtext).key("t")]).height(KEY).justify(Justify::Center).align(Align::Center).key("empty"));
            rows.push(Node::column(cells).key("keys"));
        } else {
            // Ten places always: the dials don't move from a page to another
            while cells.len() < COLUMNS * 2 {
                cells.push(Node::default().size(KEY, KEY).key(format!("pad{}", cells.len())));
            }
            rows.push(Node::row(cells).columns(COLUMNS).gap(GAP).width(WIDTH).key("keys"));
        }
        let dials = self.dials(app);
        if !dials.is_empty() {
            let selected = keyboard.then(|| self.dial[app.index()]);
            let nodes: Vec<Node> = dials.iter().enumerate().map(|(i, d)| self.dial_node(rx, i, d, selected == Some(i))).collect();
            rows.push(Node::row(nodes).columns(dial_columns(dials.len())).gap(GAP).width(WIDTH).key("dials"));
        }
        if let Some((note, at)) = &self.note
            && crate::time::now() - at < 4.0
        {
            rows.push(Node::text(note, th.small_font(), th.yellow).max_width(WIDTH).key("note"));
        }
        if keyboard {
            let legend = t("1–0 tasti · ⇥ pagina · ↑↓ manopola · ←→ gira · ↩ premi · esc", "1–0 keys · ⇥ page · ↑↓ dial · ←→ turn · ↩ push · esc");
            rows.push(Node::row(vec![Node::text(legend, th.font_with(Weight::Regular, 10.0), th.subtext).key("t")]).justify(Justify::Center).key("legend"));
        }
        Node::column(rows).gap(10.0).padding(6.0, 14.0, 14.0, 14.0).min_width(WIDTH + 28.0).key(format!("deck-{}", app.key()))
    }
}

fn dial_columns(n: usize) -> usize {
    if n == 4 { 2 } else { n.clamp(1, 3) }
}

impl Widget for Deck {
    fn start(&mut self, cx: &mut Cx) {
        let commands = self
            .sequences
            .iter()
            .map(|(app, keys)| crate::compose::Command { keys: keys.clone(), label: format!("{} {}", t("deck di", "deck of"), app.name()), widget: String::new(), action: format!("keyboard:{}", app.key()) })
            .collect();
        crate::compose::commands(cx.generation, cx.name, commands);
        if !self.mock {
            self.follow_apps(cx);
            let handle = cx.handle::<Deck>();
            self.devices = super::hid::Watch::of(&STREAM_DECK_VENDORS, move || handle.send(|w, cx| w.detect(cx)));
            self.detect(cx);
            self.screens();
            if self.apps.contains(&App::Code) {
                self.watch_code(cx);
            }
            if self.apps.contains(&App::Gp) {
                self.start_gp(cx);
            }
        }
        self.publish(cx);
        if self.front == Some(App::Gp) {
            self.gp_start(cx);
        }
    }

    fn bar(&self, rx: &Rx) -> Option<Node> {
        let app = self.shown()?;
        match rx.island {
            // Halo's intercom has the notch for the moment it rings (see `halo`)
            Some(_) if super::halo::holds_notch() => None,
            Some(island) => Some(self.island(rx, island, app)),
            // On a screen without a notch, a pill: from the keyboard, for the popup to come from,
            // and while an app does something, with what
            None if rx.display.notch.is_none() => {
                let app = self.keyboard.or_else(|| self.behind())?;
                let th = rx.theme;
                let (main, more) = if self.keyboard.is_some() { (app.name().to_string(), String::new()) } else { self.busy_texts(app) };
                let mut children = vec![Node::app_icon(self.front_bundle_of(app), (th.pill_height - 10.0).max(12.0)).key("icon")];
                if !rx.compact {
                    children.push(Node::text(&main, th.font(), th.text).max_width(160.0).key("name"));
                    if !more.is_empty() {
                        children.push(Node::text(&more, th.font(), th.subtext).key("more"));
                    }
                }
                children.extend(self.task_sign(th, app, 13.0));
                Some(rx.pill(children).click(rx.toggle_popup()))
            }
            None => None,
        }
    }

    /// Under the mouse: the five commands used most, and the first dial.
    fn peek(&self, rx: &Rx) -> Option<Node> {
        if !self.hover || self.keyboard.is_some() {
            return None;
        }
        let app = self.shown()?;
        rx.island?;
        let theme = self.theme(rx, app);
        let rx = &Rx { theme: &theme, ..*rx };
        let th = rx.theme;
        let keys: Vec<Node> = self.quick(app, th).iter().map(|k| self.key_node(rx, k, PEEK_KEY, None, true)).collect();
        let mut rows = vec![Node::row(keys).justify(Justify::Between).width(WIDTH - 60.0).key("quick")];
        rows.extend(self.problem_row(rx, app));
        // The first dial, as a line: what it shows, how far along, and ‹ › to turn it
        let dial = match app {
            App::Code => 3,
            App::Gp => 0,
        };
        if let Some(d) = self.dials(app).into_iter().nth(dial) {
            let arrow = |symbol: &str, which: &str| {
                Node::row(vec![Node::symbol(symbol, 10.0, Weight::Bold, th.subtext).key("s")])
                    .size(24.0, 20.0)
                    .justify(Justify::Center)
                    .align(Align::Center)
                    .radius(6.0)
                    .click(rx.action(&format!("dial:{dial}:{which}")))
                    .hover(th.surface)
                    .key(which.to_string())
            };
            let line = Node::row(vec![
                Node::text(&d.label, th.small_font(), th.subtext).key("label"),
                Node::text(&d.value, th.small_font(), th.text).max_width(WIDTH - 160.0).key("value"),
                Node::spacer(),
                arrow("chevron.left", "left"),
                arrow("chevron.right", "right"),
            ])
            .gap(6.0)
            .align(Align::Center)
            .key("dial");
            let mut scrub = vec![line];
            if let Some(p) = d.progress {
                scrub.push(Node::new(Kind::Progress { value: p.clamp(0.0, 1.0), color: th.primary, track: th.surface }).height(4.0).key("progress"));
            }
            rows.push(Node::column(scrub).gap(4.0).key("scrub"));
        }
        Some(Node::column(rows).gap(10.0).padding(6.0, 16.0, 14.0, 16.0).min_width(WIDTH - 28.0))
    }

    fn popup(&self, rx: &Rx) -> Option<Node> {
        let app = self.shown()?;
        let theme = self.theme(rx, app);
        let rx = &Rx { theme: &theme, ..*rx };
        // The island's popup is as wide as the island at least: the deck keeps its own width in the
        // middle of it (a grid's cells take all the width they're given)
        Some(Node::column(vec![self.deck(rx, app)]).align(Align::Center))
    }

    /// A message that just came, for the chats' widgets, while the deck is the island.
    fn notice(&self, rx: &Rx) -> Option<Node> {
        rx.island.and_then(|_| super::whatsapp::guest_notice(rx))
    }

    fn action(&mut self, name: &str, _value: Option<f64>, cx: &mut Cx) {
        if self.keyboard.is_some() {
            self.touch(cx);
        }
        let (verb, arg) = name.split_once(':').unwrap_or((name, ""));
        match verb {
            "do" => self.press(arg, cx),
            "dial" => {
                if let Some((i, which)) = arg.split_once(':')
                    && let Ok(i) = i.parse()
                {
                    if let Some(app) = self.keyboard {
                        self.dial[app.index()] = i;
                    }
                    self.turn(i, which, cx);
                    cx.redraw();
                }
            }
            "keyboard" => {
                if let Some(app) = App::parse(arg) {
                    self.keyboard(app, cx);
                }
            }
            _ => {}
        }
    }

    fn key(&mut self, key: &KeyPress, cx: &mut Cx) {
        self.typed(key, cx);
    }

    fn event(&mut self, event: &Event, cx: &mut Cx) {
        match event {
            Event::PopupOpened | Event::PeekOpened => {
                match self.shown() {
                    Some(App::Gp) => {
                        self.gp_start(cx);
                        if self.page[App::Gp.index()] == 3 {
                            self.load_scores(cx);
                        }
                    }
                    Some(App::Code) if self.page[App::Code.index()] == 3 => self.load_projects(cx),
                    _ => {}
                }
                cx.redraw();
            }
            Event::PopupClosed => {
                self.leave(cx);
                self.note = None;
            }
            Event::Wake if !self.mock => self.detect(cx),
            Event::ScreensChanged => {
                let before = self.notch;
                self.screens();
                if self.notch && !before {
                    self.gp_start(cx);
                }
            }
            // `rustybar msg trigger deck [app=vscode|guitarpro|none] [keyboard=1] [page=N] [key=K]
            // [stream_deck=0|1]`: for the made-up data, and to try it without a keyboard
            Event::Trigger { name, args } if name == "deck" => {
                // The app in front, with the made-up data; else only which deck `keyboard` opens
                if let Some(app) = args.get("app").filter(|_| self.mock) {
                    self.set_front(App::parse(app));
                    self.publish(cx);
                }
                if let Some(on) = args.get("stream_deck").filter(|_| self.mock) {
                    self.stream_deck = on == "1";
                    self.publish(cx);
                }
                if let Some(app) = self.shown()
                    && let Some(page) = args.get("page").and_then(|p| p.parse::<usize>().ok())
                {
                    self.go(app, page, cx);
                }
                if args.get("keyboard").is_some_and(|k| k == "1") {
                    let app = args.get("app").and_then(|a| App::parse(a)).or(self.front).or(self.apps.first().copied());
                    if let Some(app) = app {
                        self.keyboard(app, cx);
                    }
                }
                if let Some(k) = args.get("key").and_then(|k| key_named(k)) {
                    self.typed(&k, cx);
                }
                // With the made-up data, what goes on: `task=<key of the extension, or a script's
                // name>` starts one (`none`: none), `end=<the same> result=success|error|canceled`
                // ends it as the extension does, `playing=1|0` for Guitar Pro
                if self.mock {
                    self.pretend(args, cx);
                }
            }
            _ => {}
        }
    }

    crate::any_widget!();
}

impl Drop for Deck {
    fn drop(&mut self) {
        if let Some(o) = self.activations.take() {
            unsafe { NSWorkspace::sharedWorkspace().notificationCenter().removeObserver(o.as_ref()) };
        }
    }
}

/// A key by name, for `msg trigger deck key=…`: `1`…`0`, `tab`, `shift-tab`, `up`, `down`,
/// `left`, `right`, `return`, `esc`.
fn key_named(name: &str) -> Option<KeyPress> {
    const ROW: [u16; 10] = [18, 19, 20, 21, 23, 22, 26, 28, 25, 29];
    let key = |code: u16, shift: bool| Some(KeyPress { code, text: String::new(), shift, repeat: false });
    match name {
        "tab" => key(KeyPress::TAB, false),
        "shift-tab" => key(KeyPress::TAB, true),
        "up" => key(KeyPress::UP, false),
        "down" => key(KeyPress::DOWN, false),
        "left" => key(KeyPress::LEFT, false),
        "right" => key(KeyPress::RIGHT, false),
        "return" | "enter" => key(KeyPress::RETURN, false),
        "esc" | "escape" => key(KeyPress::ESCAPE, false),
        d if d.len() == 1 => {
            let n = d.parse::<usize>().ok()?;
            key(ROW[(n + 9) % 10], false)
        }
        _ => None,
    }
}

// ---- Guitar Pro's icons ---------------------------------------------------------------------------

/// A part of an icon on a 24-unit grid, as the plugin draws them: a stroke (path, width), a fill,
/// text (text, size, baseline, weight), a circle (center, radius, filled) and an ellipse turned
/// by -22° (center, radii, filled).
enum P {
    S(&'static str, f64),
    F(&'static str),
    T(&'static str, f64, f64, u16),
    C(f64, f64, f64, bool),
    E(f64, f64, f64, f64, bool),
}

const HEAD: P = P::E(9.2, 18.0, 3.9, 2.7, true);
const STEM: P = P::S("M12.6 17.4V3.5", 1.8);
const FLAG1: P = P::S("M12.6 3.5c0 2.6 5.2 3.4 5.2 7.4", 1.8);
const FLAG2: P = P::S("M12.6 7.5c0 2.6 5.2 3.4 5.2 7.4", 1.8);

const ICONS: &[(&str, &[P])] = &[
    ("play", &[P::F("M7.5 4.8v14.4L19.2 12z")]),
    ("pause", &[P::F("M6.5 5h4v14h-4z"), P::F("M13.5 5h4v14h-4z")]),
    ("restart", &[P::F("M4.5 5h2.6v14H4.5z"), P::F("M9.5 4.8v14.4L20.5 12z")]),
    ("loop", &[P::S("M17 2.5l3.5 3.5-3.5 3.5", 2.0), P::S("M3.5 11v-1a4 4 0 0 1 4-4h13", 2.0), P::S("M7 21.5L3.5 18 7 14.5", 2.0), P::S("M20.5 13v1a4 4 0 0 1-4 4h-13", 2.0)]),
    ("metronome", &[P::S("M7 21h10L13.8 3.5h-3.6z", 2.0), P::S("M12 17l4.6-8.2", 2.0), P::C(16.2, 9.6, 1.6, true), P::S("M5 21h14", 2.0)]),
    ("countin", &[P::T("1·2·3", 8.2, 15.0, 700)]),
    ("first", &[P::F("M5 5h2.6v14H5z"), P::F("M19.5 4.8v14.4L9 12z")]),
    ("last", &[P::F("M16.4 5H19v14h-2.6z"), P::F("M4.5 4.8v14.4L15 12z")]),
    ("barPrev", &[P::F("M12 5.5v13L3 12z"), P::F("M21 5.5v13L12 12z")]),
    ("barNext", &[P::F("M12 5.5v13l9-6.5z"), P::F("M3 5.5v13l9-6.5z")]),
    ("secPrev", &[P::S("M14.5 21V3.5", 2.0), P::F("M14.5 3.5h6.5l-1.8 3.2 1.8 3.2h-6.5z"), P::S("M10.5 14H3", 2.0), P::S("M6.2 10.8L3 14l3.2 3.2", 2.0)]),
    ("secNext", &[P::S("M9.5 21V3.5", 2.0), P::F("M9.5 3.5H3l1.8 3.2L3 9.9h6.5z"), P::S("M13.5 14H21", 2.0), P::S("M17.8 10.8L21 14l-3.2 3.2", 2.0)]),
    ("trackPrev", &[P::S("M3 7h9", 2.0), P::S("M3 12h9", 2.0), P::S("M3 17h9", 2.0), P::S("M18 19.5V5", 2.0), P::S("M14.5 8.5L18 5l3.5 3.5", 2.0)]),
    ("trackNext", &[P::S("M3 7h9", 2.0), P::S("M3 12h9", 2.0), P::S("M3 17h9", 2.0), P::S("M18 4.5V19", 2.0), P::S("M14.5 15.5L18 19l3.5-3.5", 2.0)]),
    ("multitrack", &[P::S("M3 5.5h18", 2.0), P::S("M3 10h18", 2.0), P::S("M3 14.5h18", 2.0), P::S("M3 19h18", 2.0)]),
    ("guitars", &[P::S("M2.5 6h9", 2.0), P::S("M2.5 12h9", 2.0), P::S("M2.5 18h9", 2.0), P::F("M17.6 6.2c2.9 0 4.9 1.2 4.9 3.4 0 2.7-2.5 5.8-4.9 7.6-2.4-1.8-4.9-4.9-4.9-7.6 0-2.2 2-3.4 4.9-3.4z")]),
    ("slow", &[P::S("M3.5 18a8.5 8.5 0 0 1 17 0", 2.0), P::S("M12 18V10.5", 2.4), P::C(12.0, 18.0, 1.9, true), P::S("M3.5 18h2", 2.0), P::S("M18.5 18h2", 2.0)]),
    ("fretboard", &[P::S("M2 8h20v8H2z", 2.0), P::S("M7.5 8v8", 2.0), P::S("M12.5 8v8", 2.0), P::S("M17.5 8v8", 2.0), P::S("M2 10.7h20", 0.7), P::S("M2 13.3h20", 0.7), P::C(10.0, 12.0, 1.4, true)]),
    ("piano", &[P::S("M3 5h18v14H3z", 2.0), P::S("M7.5 13v6", 2.0), P::S("M12 13v6", 2.0), P::S("M16.5 13v6", 2.0), P::F("M6 5h3v8H6z"), P::F("M10.5 5h3v8h-3z"), P::F("M15 5h3v8h-3z")]),
    ("zoomIn", &[P::C(10.5, 10.5, 6.5, false), P::S("M20.5 20.5l-5.4-5.4", 2.0), P::S("M10.5 7.5v6", 2.0), P::S("M7.5 10.5h6", 2.0)]),
    ("zoomOut", &[P::C(10.5, 10.5, 6.5, false), P::S("M20.5 20.5l-5.4-5.4", 2.0), P::S("M7.5 10.5h6", 2.0)]),
    ("undo", &[P::S("M9 14L4 9l5-5", 2.0), P::S("M4 9h10.5a5.5 5.5 0 0 1 0 11H11", 2.0)]),
    ("redo", &[P::S("M15 14l5-5-5-5", 2.0), P::S("M20 9H9.5a5.5 5.5 0 0 0 0 11H13", 2.0)]),
    ("save", &[P::S("M5 3h11l3 3v15H5z", 2.0), P::S("M8 3v5h7V3", 2.0), P::S("M8 21v-7h8v7", 2.0)]),
    ("insertBar", &[P::S("M4 4v16", 2.0), P::S("M20 4v16", 2.0), P::S("M12 8v8", 2.0), P::S("M8 12h8", 2.0)]),
    ("deleteBeat", &[P::S("M4 4v16", 2.0), P::S("M20 4v16", 2.0), P::S("M9 9l6 6", 2.0), P::S("M15 9l-6 6", 2.0)]),
    ("n4", &[HEAD, STEM]),
    ("n8", &[HEAD, STEM, FLAG1]),
    ("n16", &[HEAD, STEM, FLAG1, FLAG2]),
    ("dot", &[HEAD, STEM, P::C(18.0, 17.6, 1.7, true)]),
    ("triplet", &[P::S("M3.5 10V6.5h6", 2.0), P::S("M14.5 6.5h6V10", 2.0), P::T("3", 10.0, 10.5, 700), HEAD, P::S("M12.6 17.4V12", 1.8)]),
    ("rest", &[P::S("M9.5 3.5l4.5 5-3.4 4.2 4.4 5.3c-2.6-1.3-5.6-.8-4.3 2.8", 2.2)]),
    ("tie", &[P::E(4.5, 10.0, 2.6, 1.9, true), P::E(19.5, 10.0, 2.6, 1.9, true), P::S("M4.5 14c3.8 4.6 11.2 4.6 15 0", 2.0)]),
    ("bend", &[P::S("M3.5 20.5c9 0 11-6 11-15.5", 2.0), P::S("M10.8 8.6l3.7-3.6 3.7 3.6", 2.0)]),
    ("hammer", &[P::S("M5 11c3-5 11-5 14 0", 2.0), P::T("H", 10.5, 21.5, 700)]),
    ("slide", &[P::E(5.0, 18.0, 2.6, 1.9, true), P::E(19.0, 6.0, 2.6, 1.9, true), P::S("M7 16L17 8", 2.0)]),
    ("palmMute", &[P::T("P.M.", 9.5, 16.0, 700)]),
    ("vibrato", &[P::S("M2 12c1.5-3.2 3.5-3.2 5 0s3.5 3.2 5 0 3.5-3.2 5 0 3.5 3.2 5 0", 2.2)]),
    ("deadNote", &[P::S("M6 6l12 12", 2.6), P::S("M18 6L6 18", 2.6)]),
    ("letRing", &[P::T("let ring", 5.6, 12.0, 600), P::S("M3 17h4", 2.0), P::S("M10 17h4", 2.0), P::S("M17 17h4", 2.0)]),
    ("harmonic", &[P::S("M12 3.5l7 8.5-7 8.5-7-8.5z", 2.0)]),
    ("recent", &[P::S("M3.5 12a8.5 8.5 0 1 0 2.6-6.1", 2.0), P::S("M3.5 4.5v4.6h4.6", 2.0), P::S("M12 7.5V12l3.2 2", 2.0)]),
    ("file", &[P::S("M6 2.5h8l4.5 4.5v14.5H6z", 1.8), P::S("M14 2.5V7h4.5", 1.8)]),
];

#[cfg(test)]
pub fn icon_known(name: &str) -> bool {
    ICONS.iter().any(|(n, _)| *n == name)
}

/// The SVG of an icon, in black (it's tinted when drawn).
fn icon_svg(parts: &[P]) -> String {
    const INK: &str = "#000";
    let mut out = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24">"#);
    for p in parts {
        out.push_str(&match p {
            P::S(d, w) => format!(r#"<path d="{d}" fill="none" stroke="{INK}" stroke-width="{w}" stroke-linecap="round" stroke-linejoin="round"/>"#),
            P::F(d) => format!(r#"<path d="{d}" fill="{INK}"/>"#),
            P::T(text, size, y, weight) => format!(r#"<text x="12" y="{y}" font-family="SF Pro Text, -apple-system, Helvetica Neue, Helvetica, Arial, sans-serif" font-size="{size}" font-weight="{weight}" fill="{INK}" text-anchor="middle">{text}</text>"#),
            P::C(cx, cy, r, true) => format!(r#"<circle cx="{cx}" cy="{cy}" r="{r}" fill="{INK}"/>"#),
            P::C(cx, cy, r, false) => format!(r#"<circle cx="{cx}" cy="{cy}" r="{r}" fill="none" stroke="{INK}" stroke-width="2"/>"#),
            P::E(cx, cy, rx, ry, fill) => {
                let paint = if *fill { format!(r#"fill="{INK}""#) } else { format!(r#"fill="none" stroke="{INK}" stroke-width="1.8""#) };
                format!(r#"<ellipse cx="{cx}" cy="{cy}" rx="{rx}" ry="{ry}" transform="rotate(-22 {cx} {cy})" {paint}/>"#)
            }
        });
    }
    out.push_str("</svg>");
    out
}

/// The file of Guitar Pro's icon `name`, written to the cache the first time it's asked for in
/// this process. Its name has a hash of its drawing: an image is drawn once for its path.
fn icon(name: &str) -> Option<String> {
    let (key, parts) = ICONS.iter().find(|(n, _)| *n == name)?;
    let svg = icon_svg(parts);
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    svg.hash(&mut hasher);
    let dir = crate::config::home().join("Library/Caches/rustybar/deck-icons");
    let path = dir.join(format!("{key}-{:08x}.svg", hasher.finish() as u32));
    let fresh = WRITTEN.with_borrow_mut(|w| w.insert(*key));
    if fresh && !path.exists() {
        let _ = std::fs::create_dir_all(&dir);
        if std::fs::write(&path, svg).is_err() {
            return None;
        }
    }
    Some(path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck(apps: &[&str], compose: Option<&str>) -> Deck {
        let mut options = toml::Table::new();
        options.insert("apps".into(), toml::Value::Array(apps.iter().map(|a| toml::Value::String(a.to_string())).collect()));
        if let Some(c) = compose {
            options.insert("compose".into(), c.parse::<toml::Table>().unwrap().into());
        }
        Deck::new(&Options(options))
    }

    #[test]
    fn options() {
        let d = deck(&["vscode", "guitarpro"], None);
        assert_eq!(d.sequences, vec![(App::Code, "vsc".to_string()), (App::Gp, "gp".to_string())]);
        let d = deck(&["Guitar Pro"], Some("guitarpro = \"gpr\"\nvscode = \"x\""));
        assert_eq!(d.apps, vec![App::Gp]);
        assert_eq!(d.sequences, vec![(App::Gp, "gpr".to_string())]);
        let d = deck(&["vscode"], Some("vscode = \"\""));
        assert!(d.sequences.is_empty(), "an empty sequence: none");
    }

    #[test]
    fn shown_and_visible() {
        let mut d = deck(&["vscode"], None);
        assert_eq!(d.shown(), None);
        d.set_front(Some(App::Gp));
        assert_eq!(d.shown(), None, "not one of its apps");
        d.set_front(Some(App::Code));
        assert!(d.visible());
        d.stream_deck = true;
        assert!(!d.visible(), "the Stream Deck is there");
        d.keyboard = Some(App::Code);
        assert!(d.visible(), "asked from the keyboard");
        d.with_stream_deck = true;
        d.keyboard = None;
        assert!(d.visible());
    }

    #[test]
    fn keys_from_the_keyboard() {
        assert_eq!(key_named("1").and_then(|k| k.digit()), Some(1));
        assert_eq!(key_named("0").and_then(|k| k.digit()), Some(10));
        assert_eq!(key_named("9").and_then(|k| k.digit()), Some(9));
        assert_eq!(key_named("shift-tab").map(|k| (k.code, k.shift)), Some((KeyPress::TAB, true)));
        assert_eq!(dial_columns(4), 2);
        assert_eq!(dial_columns(3), 3);
    }

    #[test]
    fn pages_have_at_most_ten_keys() {
        let mut d = deck(&["vscode", "guitarpro"], None);
        d.code = Some(vscode::State { active: true, owner: "a".into(), ..vscode::State::default() });
        for app in App::ALL {
            for page in 0..4 {
                d.page[app.index()] = page;
                assert!(d.keys(app).len() <= 10, "{app:?} {page}");
            }
        }
        assert!(GP_PAGES.iter().flat_map(|p| p.iter()).all(|id| guitarpro::find(id).is_some()));
        assert!(GP_QUICK.iter().chain(GP_REST.iter()).all(|id| guitarpro::find(id).is_some()));
    }

    #[test]
    fn icons_draw() {
        for (name, parts) in ICONS {
            let svg = icon_svg(parts);
            assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"), "{name}");
        }
    }
}

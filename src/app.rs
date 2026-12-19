//! The app state: config, widgets, one bar per screen and the popup. It lives on the main thread;
//! everything reaches it through `with`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAnimationContext, NSApplication, NSApplicationDidChangeScreenParametersNotification,
    NSEvent, NSEventMask, NSPopUpMenuWindowLevel, NSStatusWindowLevel,
    NSSystemColorsDidChangeNotification, NSWorkspace, NSWorkspaceDidWakeNotification,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGDisplayBounds;
use objc2_foundation::{
    NSKeyValueObservingOptions, NSNotification, NSNotificationCenter, NSNumber, NSObjectNSKeyValueObserverRegistration,
    NSObjectProtocol, NSString, ns_string,
};
use objc2_quartz_core::{CAMediaTiming, CASpringAnimation};

use crate::cache::Cache;
use crate::config::{self, Config, Options};
use crate::display::{self, DisplayInfo};
use crate::fit::{self, Form, Room};
use crate::gfx::Weight;
use crate::menucover::{self, Cover};
use crate::runtime::{self, Timer};
use crate::surface::{Backdrop, Mouse, SurfaceId, Window};
use crate::theme::Theme;
use crate::gfx::Rgba;
use crate::ui::{Action, Align, HitKind, Kind, Layout, Node, Notch, Surface};
use crate::widgets::{self, Cx, Effect, Event, Island, Rx, Widget};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Center,
    Right,
}

pub struct Slot {
    pub name: String,
    pub side: Side,
    pub widget: Box<dyn Widget>,
    pub timers: Vec<Timer>,
    /// A panic or a Lua error: the widget shows it instead of itself.
    pub failed: Option<String>,
}

pub struct Bar {
    pub display: DisplayInfo,
    pub window: Window,
    pub surface: Surface,
    /// The frame of each widget's pill, in bar coordinates.
    pub items: HashMap<String, CGRect>,
    /// How far the sides gave way at the last render, for the next (see `fit`).
    pub fit: Vec<fit::Given>,
    /// The form each widget took at the last render.
    pub forms: HashMap<String, Form>,
    /// On a screen with a notch, where the center group went at the last render: beside the left
    /// or the right side, in its own form or compact; none when it had no room.
    pub center: Option<(Side, Form)>,
    /// On a screen without one, the side the center group leaned against at the last render, off
    /// the middle to leave the other side room; none in the middle.
    lean: Option<Side>,
    /// The room the center group had beside it at the last render (see `spare`).
    pub spare: f64,
    /// Whether the center group, or the island, was compact at the last render, to give the sides
    /// room (see `bar_tree`).
    center_compact: bool,
    /// What it drew at the last render, for a peek to start from the pill as it is.
    tree: Node,
    /// The pill hidden under a peek, as it would show.
    peek_pill: Option<Node>,
    /// The widget drawn as an extension of the notch, or as the island in the middle of the bar of
    /// a screen without one, where it went at the last render.
    pub island: Option<IslandPlace>,
    /// The room it had beside it on each side at the last render (see `steady_spare`).
    island_spare: [f64; 2],
}

/// Where the bar put the widget drawn as an extension of the notch (see `Rx::island`).
#[derive(Clone, Debug)]
pub struct IslandPlace {
    pub widget: String,
    /// Its body, from the outer end of its left side to that of its right one, without the curves
    /// at the top, in bar coordinates.
    x0: f64,
    x1: f64,
    /// The middle of the notch; of the island itself, when it hangs in the bar.
    middle: f64,
    /// What it was drawn with.
    room: Island,
}

pub struct Popup {
    pub widget: String,
    pub display: u32,
    /// Its window; none for an island's, which is the island grown (see `Peek`).
    view: Option<(Window, Surface)>,
    pub anchor: CGRect,
    pub side: Side,
    /// The tip of what the mouse rests on (see `Node::tip`), shown once it has rested a moment.
    tip: Option<Tip>,
}

struct Tip {
    /// The node it's of, and what it says.
    path: String,
    text: String,
    shown: bool,
}

/// How long the mouse rests on a node before its tip shows, and how wide a tip gets before it
/// goes on another line.
/// How far the mouse goes before a press on a node that slides is a drag.
const SLIDE_START: f64 = 3.0;

/// A press on a node with `on_slide`.
struct Sliding {
    action: Action,
    value: f64,
    /// Where the press was, and how wide the node is: the value goes with the mouse from there.
    x: f64,
    width: f64,
    moved: bool,
}

const TIP_DELAY: f64 = 0.6;
const TIP_WIDTH: f64 = 240.0;

/// How far an island grew (see `Rx::island`): with its peek under the mouse, into its popup on a
/// click, or with its notice by itself. A pill's peek is always the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Peek,
    Popup,
    Notice,
}

/// A widget's pill grown down under the mouse, with what its `peek` shows: a window of its own
/// over the pill, at the popups' level, that starts as the pill and grows, while the pill in the
/// bar hides under it. Going back, it shrinks to the pill, the pill in the bar shows again under
/// it, and then it goes.
pub struct Peek {
    pub widget: String,
    pub display: u32,
    window: Window,
    surface: Surface,
    /// Grown, or growing; false while it goes back.
    open: bool,
    /// The pill in the bar is hidden under it (from the next render of the bar, for a new one);
    /// false once it's handed back to the pill, just before it goes.
    hides_pill: bool,
    /// Its window, at the size it has grown (Cocoa coordinates).
    frame: CGRect,
    /// Counts its openings and closings: what was set up for an older one doesn't apply.
    serial: u64,
    /// The mouse is out of it, and it goes back in a moment unless the mouse comes back.
    leaving: bool,
    /// Its glass has the grown size, from before it grows: the glass takes a new size a few
    /// frames after the layers, so the card grows inside it instead of ahead of it. Going back,
    /// it shrinks behind the card.
    grown_glass: bool,
    stage: Stage,
    /// An island's: then its window has room for all it grows to (see `island_room`), and what
    /// the mouse is on is its shape, `shape` (window coordinates, top-left origin). The rest is the
    /// bar's, as the window is over it from its top, at `room` (bar coordinates).
    island: bool,
    shape: CGRect,
    room: CGRect,
}

impl Peek {
    /// What the mouse is on when it's on the peek, in screen coordinates (Cocoa).
    fn on_screen(&self) -> CGRect {
        if !self.island {
            return self.frame;
        }
        let (f, s) = (self.frame, self.shape);
        CGRect::new(CGPoint::new(f.origin.x + s.origin.x, f.origin.y + f.size.height - s.origin.y - s.size.height), s.size)
    }
}

/// What may come next in a sequence of the compose key (see `compose::hints_panel`): a window as
/// a popup's, for as long as the hints show, over the text cursor of the app in front when that
/// says where it is (see `caret`), else under the left end of the bar, on the screen that has the
/// keyboard. The mouse goes through it; a click drops the sequence anyway.
struct Hints {
    display: u32,
    window: Window,
    surface: Surface,
    /// By the text cursor: over it, or under it; where it was first put it stays, as far as it
    /// fits, while the keys change its size.
    over: Option<bool>,
}

/// How long the mouse rests on a pill before it grows, so that one crossed on the way somewhere
/// else stays as it is; and how long it may be out of the grown one before it goes back.
const PEEK_DELAY: f64 = 0.1;
const PEEK_LEAVE: f64 = 0.2;
/// The time the layers take to move and resize (see `Surface::render`).
const PEEK_ANIMATION: f64 = 0.32;

/// An island's curves at the top, and its round corners at the bottom: at rest, as the notch's,
/// grown and as a popup.
const ISLAND_EAR: f64 = 6.0;
const ISLAND_RADIUS: f64 = 10.0;
const ISLAND_PEEK_RADIUS: f64 = 20.0;
const ISLAND_POPUP_RADIUS: f64 = 24.0;
/// The island that hangs in the bar of a screen without a notch: how much taller than the pills
/// it is, half of it at each side; and how far what it shows at rest goes from its edge as it
/// grows, at the sides and from the top, so as to stay clear of its rounder corners.
const FLOATING_TALLER: f64 = 4.0;
const FLOATING_SIDE: f64 = 9.0;
const FLOATING_TOP: f64 = 6.0;
/// The springs (stiffness, damping) it grows and goes back with: growing, a little past its size
/// and back, as the Dynamic Island; going back, without, as smaller than at rest would cut it.
const GROW: (f64, f64) = (320.0, 26.0);
const SHRINK: (f64, f64) = (360.0, 36.0);
/// How far past its size the spring may take an island growing, at most.
const OVERSHOOT: f64 = 16.0;
/// How long a notice shows.
const NOTICE: f64 = 3.0;
const BLACK: Rgba = Rgba(0.0, 0.0, 0.0, 1.0);

pub struct App {
    pub mtm: MainThreadMarker,
    pub config: Config,
    pub theme: Theme,
    /// A config or script error, shown at the start of the bar until fixed.
    pub error: Option<String>,
    pub slots: Vec<Slot>,
    pub bars: Vec<Bar>,
    pub popup: Option<Popup>,
    pub peek: Option<Peek>,
    hints: Option<Hints>,
    /// The widget that has the keyboard (see `Cx::grab_keys`).
    grab: Option<String>,
    /// The pill under the mouse in a bar: its display and its widget.
    hovered_pill: Option<(u32, String)>,
    /// Counts the mouse's comings and goings on the pills: a pending grow for an older one
    /// doesn't happen.
    peek_ticket: u64,
    /// The same for its goings out of the peek and back in: a pending shrink doesn't happen.
    leave_ticket: u64,
    /// The same for the tips of the popup: one the mouse left doesn't show.
    tip_ticket: u64,
    /// The next render of the bars isn't animated: a pill hides under a peek, or shows again
    /// under one going away, at once.
    instant: bool,
    pub cache: Cache,
    pub lua: Option<crate::lua::Host>,
    generation: u64,
    dirty: bool,
    flush_queued: bool,
    pressed: Option<(SurfaceId, String)>,
    /// A press on a node that a drag slides (see `Node::on_slide`): where it began, the value
    /// there, and whether the mouse has moved far enough to be a drag and not a click.
    sliding: Option<Sliding>,
    edge_requested: Option<String>,
    /// While a bar is drawn: it has an island (see `Rx::notch_island`).
    beside_island: bool,
    observers: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    /// Watches the app's appearance, which follows macOS between light and dark.
    appearance: Option<Retained<AppearanceObserver>>,
    monitor: Option<Retained<AnyObject>>,
    watcher: Option<notify::RecommendedWatcher>,
    closing: Vec<Window>,
    /// The text field over the popup, while it draws one (see `Kind::Input`).
    field: Option<crate::input::Field>,
    /// The widget and the name its text goes to.
    field_target: Option<(String, String)>,
    started: Instant,
    first_frame_logged: bool,
}

static GEN: AtomicU64 = AtomicU64::new(1);

define_class!(
    /// Told by key-value observing when the app's appearance changes: macOS went light or dark.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    pub struct AppearanceObserver;

    impl AppearanceObserver {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe_value(&self, _key: Option<&NSString>, _object: Option<&AnyObject>, _change: Option<&AnyObject>, _context: *mut std::ffi::c_void) {
            with(|app| app.retheme());
        }
    }
);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

pub fn current_gen() -> u64 {
    GEN.load(Ordering::Relaxed)
}

/// Runs `f` with the app. Called from inside another `with` (an AppKit callback that fired while
/// the app was busy), it runs right after instead. A panic is logged, not fatal.
pub fn with(f: impl FnOnce(&mut App) + 'static) {
    APP.with(|cell| match cell.try_borrow_mut() {
        Ok(mut guard) => {
            let Some(app) = guard.as_mut() else { return };
            if catch_unwind(AssertUnwindSafe(|| f(app))).is_err() {
                crate::log("panic in a handler");
            }
            if app.dirty {
                app.queue_flush();
            }
        }
        Err(_) => runtime::after(0.0, f),
    });
}

/// The text of the popup's field changed, or Return was pressed in it (see `Kind::Input`).
pub fn typed(text: String, submit: bool) {
    with(move |app| {
        let Some(field) = app.field.as_mut() else { return };
        field.typed(&text);
        let Some((widget, name)) = app.field_target.clone() else { return };
        app.with_slot(&widget, |w, cx| w.input(&name, &text, submit, cx));
        app.dirty = true;
    });
}

pub fn mouse(id: SurfaceId, kind: Mouse, p: CGPoint) {
    with(move |app| app.on_mouse(id, kind, p));
}

pub fn start(mtm: MainThreadMarker) {
    let started = Instant::now();
    // The dictation key, if a bar that crashed kept it (see `keymap`)
    crate::keymap::tidy();
    let (config, error) = match config::load() {
        Ok(c) => (c, None),
        Err(e) => (Config::default(), Some(e)),
    };
    let theme = Theme::from_config(&config.theme);
    let app = App {
        mtm,
        theme,
        config,
        error,
        slots: Vec::new(),
        bars: Vec::new(),
        popup: None,
        peek: None,
        hints: None,
        grab: None,
        hovered_pill: None,
        peek_ticket: 0,
        leave_ticket: 0,
        tip_ticket: 0,
        instant: false,
        cache: Cache::load(),
        lua: None,
        generation: current_gen(),
        dirty: true,
        flush_queued: false,
        pressed: None,
        sliding: None,
        edge_requested: None,
        beside_island: false,
        observers: Vec::new(),
        appearance: None,
        monitor: None,
        watcher: None,
        closing: Vec::new(),
        field: None,
        field_target: None,
        started,
        first_frame_logged: false,
    };
    APP.with(|cell| *cell.borrow_mut() = Some(app));
    with(|app| {
        // The bars first, drawn from the cache, so they show before any widget starts
        app.reconcile_displays();
        app.render();
        app.create_widgets();
        app.observe();
        app.watch_config();
        crate::ipc::serve();
        crate::compose::apply(&app.config.compose);
        menucover::watch();
    });
}

impl App {
    fn animations(&self) -> bool {
        self.theme.animations && !NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    }

    fn create_widgets(&mut self) {
        self.slots.clear();
        display::set_islands(self.config.displays.island);
        let lua = crate::lua::Host::load(&self.config, &self.theme);
        let (host, lua_widgets, lua_error) = match lua {
            Ok((host, widgets)) => (Some(host), widgets, None),
            Err(e) => (None, Vec::new(), Some(e)),
        };
        self.lua = host;
        crate::lua::set_current(self.lua.clone());
        if let Some(e) = lua_error {
            self.error = Some(e);
        }
        let layout = self.config.layout.clone();
        // What each name of the layout is, to know which apps have a widget already
        let layout_kinds: Vec<String> = layout.left.iter().chain(&layout.center).chain(&layout.right).map(|n| self.config.widgets.get(n).and_then(|w| w.get("type")).and_then(|t| t.as_str()).unwrap_or(n).to_string()).collect();
        for (side, names) in [(Side::Left, &layout.left), (Side::Center, &layout.center), (Side::Right, &layout.right)] {
            for name in names {
                let mut options = Options(self.config.widgets.get(name).cloned().unwrap_or_default());
                let kind = options.str("type").unwrap_or(name).to_string();
                // Each app of `notifications` is a widget of its own before it, which shows what
                // the app notifies; one that already has its widget in the layout isn't twice
                if kind == "notifications" && !lua_widgets.contains(name) {
                    let mut own = Vec::new();
                    for bundle in options.strings("apps").iter().filter_map(|entry| widgets::whatsapp::bundle_of(entry)) {
                        if !own.contains(&bundle) && !layout_kinds.iter().any(|k| widgets::whatsapp::bundle_of_kind(k) == Some(bundle.as_str())) {
                            let Some((name, widget)) = widgets::whatsapp::for_app(&bundle, &Options(self.config.widgets.get("apps").cloned().unwrap_or_default())) else { continue };
                            self.slots.push(Slot { name, side, widget: Box::new(widget), timers: Vec::new(), failed: None });
                        }
                        own.push(bundle);
                    }
                    options.0.insert(widgets::notifications::OWN.into(), toml::Value::Array(own.into_iter().map(toml::Value::String).collect()));
                }
                let widget: Option<Box<dyn Widget>> = if lua_widgets.contains(name) {
                    Some(Box::new(crate::lua::LuaWidget::new(name)))
                } else {
                    widgets::create(&kind, &options)
                };
                match widget {
                    Some(widget) => self.slots.push(Slot {
                        name: name.clone(),
                        side,
                        widget,
                        timers: Vec::new(),
                        failed: None,
                    }),
                    None => {
                        let hint = widgets::closest(name, widgets::KINDS.iter().copied().chain(lua_widgets.iter().map(String::as_str)));
                        crate::log(&format!("unknown widget {name} (type {kind}){}", hint.map(|h| format!(": did you mean {h}?")).unwrap_or_default()));
                    }
                }
            }
        }
        let names: Vec<String> = self.slots.iter().map(|s| s.name.clone()).collect();
        for name in names {
            self.with_slot(&name, |w, cx| w.start(cx));
        }
        self.dirty = true;
    }

    /// Re-reads the config and starts the widgets again. The bars stay; the popup closes.
    pub fn reload(&mut self) {
        match config::load() {
            Ok(c) => {
                self.config = c;
                self.error = None;
            }
            Err(e) => {
                self.error = Some(e);
                self.dirty = true;
                return;
            }
        }
        self.theme = Theme::from_config(&self.config.theme);
        self.close_popup();
        self.drop_peek();
        self.hints = None;
        self.grab = None;
        self.generation = GEN.fetch_add(1, Ordering::Relaxed) + 1;
        self.slots.clear();
        crate::gfx::trim_cache(0);
        for bar in &mut self.bars {
            bar.surface.highlight = self.theme.highlight;
            bar.fit.clear();
            bar.center_compact = false;
        }
        self.reconcile_displays();
        self.create_widgets();
        crate::compose::apply(&self.config.compose);
        crate::log("reloaded");
    }

    /// The theme again, with the widgets running: macOS changed between light and dark, or its
    /// accent, which the macOS palette follows.
    fn retheme(&mut self) {
        let theme = Theme::from_config(&self.config.theme);
        if theme.palette == self.theme.palette {
            return;
        }
        self.theme = theme;
        for bar in &mut self.bars {
            bar.surface.highlight = self.theme.highlight;
        }
        if let Some((_, surface)) = self.popup.as_mut().and_then(|p| p.view.as_mut()) {
            surface.highlight = self.theme.highlight;
            surface.glass_fill = Some(self.theme.surface);
        }
        if let Some(peek) = self.peek.as_mut().filter(|p| !p.island) {
            peek.surface.highlight = self.theme.highlight;
        }
        if let Some(lua) = &self.lua {
            lua.retheme(&self.theme);
        }
        self.dirty = true;
    }

    // ---- widgets -------------------------------------------------------------------------------

    pub fn with_widget<W: Widget>(&mut self, name: &str, generation: u64, f: impl FnOnce(&mut W, &mut Cx)) {
        if generation != self.generation {
            return;
        }
        self.with_slot(name, |w, cx| {
            if let Some(w) = w.as_any().downcast_mut::<W>() {
                f(w, cx)
            }
        });
    }

    pub fn with_slot(&mut self, name: &str, f: impl FnOnce(&mut dyn Widget, &mut Cx)) {
        let Some(i) = self.slots.iter().position(|s| s.name == name) else { return };
        let popup_open = self.popup.as_ref().is_some_and(|p| p.widget == name);
        let peek_open = self.peek.as_ref().is_some_and(|p| p.widget == name && p.open);
        let slot = &mut self.slots[i];
        let mut cx = Cx {
            name: &slot.name,
            generation: self.generation,
            popup_open,
            peek_open,
            timers: &mut slot.timers,
            effects: Vec::new(),
        };
        let widget = &mut *slot.widget;
        let result = catch_unwind(AssertUnwindSafe(|| f(widget, &mut cx)));
        let effects = std::mem::take(&mut cx.effects);
        let name = name.to_string();
        if result.is_err() {
            slot.failed = Some(format!("crashed: see {}", crate::service::log_path().display()));
            crate::log(&format!("widget {name} panicked"));
            self.dirty = true;
        }
        self.apply(&name, effects);
    }

    fn apply(&mut self, widget: &str, effects: Vec<Effect>) {
        for e in effects {
            match e {
                Effect::Redraw => self.dirty = true,
                Effect::ClosePopup => self.close_popup(),
                Effect::TogglePopup => {
                    let display = self.mouse_display();
                    self.toggle_popup(widget, display);
                }
                // Once the bar is drawn as it is now: what asks for it may be what puts the widget
                // in the bar (the first unread message), and the widget asks to be drawn after it
                // asks this
                Effect::Notice => {
                    let widget = widget.to_string();
                    runtime::after(0.05, move |app| app.notice(&widget));
                }
                Effect::Focus => {
                    if self.popup.as_ref().is_some_and(|p| p.widget == widget)
                        && let Some(field) = &self.field
                    {
                        field.focus();
                    }
                }
                Effect::Grab(on) => {
                    if on {
                        self.grab = crate::compose::grab(true).then(|| widget.to_string());
                    } else if self.grab.as_deref() == Some(widget) {
                        self.grab = None;
                        crate::compose::grab(false);
                    }
                }
                // Once the bar is drawn with what the widget changed: it may be what makes it the
                // island
                Effect::Open => {
                    let widget = widget.to_string();
                    runtime::after(0.0, move |app| {
                        if app.dirty {
                            app.render();
                        }
                        if app.popup.as_ref().is_some_and(|p| p.widget == widget) {
                            return;
                        }
                        if let Some(display) = app.shown_on(&widget) {
                            app.open_popup(&widget, display);
                        }
                    });
                }
            }
        }
    }

    /// A key typed while a widget has the keyboard (see `Cx::grab_keys`), from the compose key's
    /// event tap.
    pub fn pressed(&mut self, key: crate::widgets::KeyPress) {
        let Some(widget) = self.grab.clone() else {
            // Taken back already: the tap lets the next keys go
            crate::compose::grab(false);
            return;
        };
        self.with_slot(&widget, |w, cx| w.key(&key, cx));
        self.dirty = true;
    }

    /// The screen to open `widget`'s popup on: the one under the mouse if it's the island or has
    /// a pill there, else the first where it does.
    fn shown_on(&self, widget: &str) -> Option<u32> {
        let shows = |b: &&Bar| b.island.as_ref().is_some_and(|i| i.widget == widget) || b.items.contains_key(widget);
        let mouse = self.mouse_display();
        self.bars.iter().filter(shows).find(|b| b.display.id == mouse).or_else(|| self.bars.iter().find(shows)).map(|b| b.display.id)
    }

    pub fn broadcast(&mut self, event: &Event) {
        let names: Vec<String> = self.slots.iter().map(|s| s.name.clone()).collect();
        for name in names {
            let ev = event.clone();
            self.with_slot(&name, move |w, cx| w.event(&ev, cx));
        }
    }

    pub fn dispatch(&mut self, action: Action, value: Option<f64>, display: Option<u32>) {
        if std::env::var_os("RUSTYBAR_DEBUG").is_some() {
            crate::log(&format!("action {action:?} {value:?}"));
        }
        match action {
            Action::Widget { widget, name } => {
                self.with_slot(&widget, |w, cx| w.action(&name, value, cx));
                self.dirty = true;
            }
            Action::Lua { widget, index } => {
                if let Some(lua) = &self.lua
                    && let Err(e) = lua.call_action(&widget, index, value) {
                        self.set_failed(&widget, e);
                    }
                self.dirty = true;
            }
            Action::Popup { widget } => {
                let display = display.unwrap_or_else(|| self.mouse_display());
                self.toggle_popup(&widget, display);
            }
            Action::Shell(cmd) => runtime::shell(&cmd),
            Action::Open(target) => runtime::open(&target),
        }
    }

    pub fn set_failed(&mut self, widget: &str, error: String) {
        crate::log(&format!("{widget}: {error}"));
        if let Some(s) = self.slots.iter_mut().find(|s| s.name == widget) {
            s.failed = Some(error);
        }
        self.dirty = true;
    }

    // ---- rendering -----------------------------------------------------------------------------

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    fn queue_flush(&mut self) {
        if self.flush_queued {
            return;
        }
        self.flush_queued = true;
        runtime::after(0.0, |app| {
            app.flush_queued = false;
            if app.dirty {
                app.render();
            }
        });
    }

    /// The form the config gives a widget on `d`, whether or not there's room.
    fn config_form(&self, name: &str, d: &DisplayInfo) -> Form {
        let displays = &self.config.displays;
        if d.notch.is_some() && displays.hide_on_notch.iter().any(|n| n == name) {
            Form::Hidden
        } else if (d.notch.is_some() && displays.compact_on_notch) || displays.always_compact.iter().any(|n| n == name) {
            Form::Compact
        } else {
            Form::Full
        }
    }

    /// The node of a widget in the bar of `d`: its own, its last known one (dimmed) until it's
    /// ready, a skeleton the very first time, or its error.
    fn item(&mut self, i: usize, d: &DisplayInfo, form: Form) -> Option<Node> {
        self.item_wider(i, d, form, 0.0, None)
    }

    /// `item`, `spare` points wider at most (see `Rx::spare`), or as an island in `island` (see
    /// `Rx::island`). The cache keeps only the node as wide as its form, the one the bar measures
    /// at start, and of the islands the one in the bar of a screen without a notch.
    fn item_wider(&mut self, i: usize, d: &DisplayInfo, form: Form, spare: f64, island: Option<Island>) -> Option<Node> {
        let popup_open = self.popup.as_ref().is_some_and(|p| p.widget == self.slots[i].name);
        let slot = &self.slots[i];
        let mut rx = Rx::new(&slot.name, &self.theme, d, form, popup_open);
        rx.spare = spare;
        rx.island = island;
        rx.notch_island = self.beside_island;
        if let Some(err) = &slot.failed {
            return Some(error_pill(&rx, err));
        }
        let variant = match form {
            Form::Slim => "slim",
            Form::Compact => "compact",
            _ => "full",
        };
        let hangs = island.is_some_and(|i| i.floating);
        if !slot.widget.ready() {
            // As an island, only one that was one
            if hangs {
                return self.cache.get(&slot.name, "island").map(|node| node.clone().opacity(0.55));
            }
            return Some(match self.cache.get(&slot.name, variant) {
                Some(node) => node.clone().opacity(0.55),
                None => skeleton_pill(&rx),
            });
        }
        let widget = &slot.widget;
        match catch_unwind(AssertUnwindSafe(|| widget.bar(&rx))) {
            Ok(Some(mut node)) => {
                node.key = Some(slot.name.clone());
                let name = slot.name.clone();
                if spare == 0.0 && island.is_none() {
                    self.cache.put(&name, variant, &node);
                } else if hangs && form != Form::Compact && is_island(&node) && island.is_some_and(|i| i.left == 0.0) {
                    self.cache.put(&name, "island", &node);
                }
                Some(node)
            }
            Ok(None) => None,
            Err(_) => {
                let name = self.slots[i].name.clone();
                self.set_failed(&name, "crashed while drawing".into());
                None
            }
        }
    }

    /// The bar of `self.bars[b]`: the left side at the left edge, the right one at the right edge,
    /// the center one in the middle, with the widgets of the left and right sides in the form that
    /// keeps them apart (see `fit`). The sides share the room the center group leaves them: when
    /// one needs more than its half and the other leaves it, the group moves aside, no further
    /// than it must (see `center_x`). Those that aren't in the bar are in the popup of a `⋯` pill, at
    /// the inner end of their side. On a screen with a notch the middle is the notch's: the center
    /// group goes beside it, at the inner end of the left side if that has room for it, else of the
    /// right one, else in its compact form the same way, else nowhere (see `place_center`). The
    /// room left beside the center group, there or in the middle, goes to the text it had to cut
    /// (see `widen`). The first widget of the center group may draw itself as an extension of the
    /// notch there (see `Rx::island`), or with none of them `fn_keys` for its mark: then it goes
    /// around the notch, the sides make room for the least it takes, and it takes what they leave
    /// beside it. On a screen without a notch the first that draws itself as one is the island
    /// that hangs in the bar (see `Island::floating`), as one of the center group: where the group
    /// goes, as wide as the room it gets. What's between the sides, the
    /// island or the group in the middle, is the first to give way: compact, and no wider, when
    /// that keeps a widget of the sides in a bigger form; when they give way all the same, it
    /// keeps its own form and takes the room they leave.
    fn bar_tree(&mut self, b: usize) -> Node {
        let d = self.bars[b].display.clone();
        let height = self.config.bar.height;
        let width = d.frame.size.width;
        let margin = self.config.bar.margin;
        let gap = self.theme.item_gap;
        let layout = Layout { scale: d.scale };
        let mut forms: HashMap<String, Form> = HashMap::new();
        let mut centered: Vec<(usize, Form)> = (0..self.slots.len())
            .filter(|&i| self.slots[i].side == Side::Center)
            .map(|i| (i, self.config_form(&self.slots[i].name, &d)))
            .filter(|(_, form)| *form != Form::Hidden)
            .collect();
        // The island, at the least it takes
        let island_room = match d.notch {
            Some((l, r)) => Some(Island {
                notch: r - l,
                height: d.notch_height.min(height).max(1.0),
                ear: ISLAND_EAR,
                radius: ISLAND_RADIUS,
                ..Island::default()
            }),
            None => self.config.displays.island.then(|| floating_island(height, self.theme.pill_height)),
        };
        let mut island: Option<(usize, Form, Node)> = None;
        if let Some(room) = island_room {
            // The first of the center group that draws itself as one: one with nothing to show
            // (no music) leaves the notch to the next (the unread chats). With none of them,
            // `fn_keys` for its mark in the notch, wherever it is in the layout
            let last = widgets::fn_keys::island_widget().and_then(|name| self.slots.iter().position(|s| s.name == name));
            // (without a notch it has its other marks, with no island)
            let own = last.filter(|_| d.notch.is_some()).map(|i| (i, self.config_form(&self.slots[i].name, &d))).filter(|(_, form)| *form != Form::Hidden);
            let first = centered.iter().copied().filter(|(i, _)| Some(*i) != last);
            for (i, form) in first.chain(own).collect::<Vec<_>>() {
                if let Some(node) = self.item_wider(i, &d, form, 0.0, Some(room)).filter(is_island) {
                    island = Some((i, form, node));
                    break;
                }
            }
        }
        // The sides are drawn knowing of the island (see `Rx::notch_island`)
        self.beside_island = island.is_some();
        // Without a notch it's one of the center group; around one, on its own
        let floating = if d.notch.is_none() { island.take().map(|(i, ..)| i) } else { None };
        // The widget that is the island isn't in its side of the bar too
        let island_slot = island.as_ref().map(|(i, ..)| *i);
        centered.retain(|(i, _)| Some(*i) != island_slot);
        let least = island.as_ref().map(|(_, _, n)| wings(&layout, n));
        // The tab at the left edge of the screen while F1, F2… are standard keys (see `fn_keys`),
        // unless the island says it: the left side starts after it
        let edge = widgets::fn_keys::mark(widgets::fn_keys::Mark::Edge, self.beside_island);
        let left_margin = if edge.is_some() { margin.max(widgets::fn_keys::EDGE_WIDTH + gap) } else { margin };
        let draw_center = |app: &mut App, compact: bool| -> Vec<Node> {
            centered
                .iter()
                .filter_map(|&(i, form)| {
                    let form = if compact { Form::Compact } else { form };
                    match floating {
                        Some(f) if f == i => app.item_wider(i, &d, form, 0.0, island_room),
                        // What it last drew may be a sign in the island by now: not before it knows
                        Some(_) if !app.slots[i].widget.ready() && app.slots[i].failed.is_none() => None,
                        _ => app.item(i, &d, form),
                    }
                })
                .collect()
        };
        let width_of = |nodes: &[Node]| nodes.iter().map(|n| layout.intrinsic(n, None).0).sum::<f64>() + gap * nodes.len().saturating_sub(1) as f64;
        let mut center = draw_center(self, false);
        let center_w = width_of(&center);

        // The room of the sides: up to the notch and the island's wings, with a gap; or all the bar
        // between the margins but the center group and a gap beside it, which they share: the group
        // leaves the middle for the side that needs the room, when the other one doesn't
        let room_of = |center_w: f64, wings: Option<(f64, f64)>| match d.notch {
            Some((l, r)) => {
                let (il, ir) = wings.unwrap_or_default();
                Room::Split { left: l - il - left_margin - gap, right: width - margin - r - ir - gap }
            }
            None => Room::Shared(width - margin - left_margin - gap - if center_w > 0.0 { center_w + gap } else { 0.0 }),
        };
        let room = room_of(center_w, least);
        // The compact form of what's between the sides, when it leaves them more room: the
        // island's, or the group's in the middle. With the room the sides have then, and which of
        // them it leaves more to (see below)
        let mut compact_island = None;
        let mut compact_center = None;
        let mut smaller: Option<(Room, [bool; 2])> = None;
        if let Some(&(i, form, _)) = island.as_ref()
            && form != Form::Compact
            && let Some(node) = self.item_wider(i, &d, Form::Compact, 0.0, island_room).filter(is_island)
        {
            let ((l, r), (cl, cr)) = (least.unwrap_or_default(), wings(&layout, &node));
            if cl < l || cr < r {
                smaller = Some((room_of(center_w, Some((cl, cr))), [cl < l, cr < r]));
                compact_island = Some(((cl, cr), node));
            }
        } else if d.notch.is_none() && centered.iter().any(|(_, form)| *form != Form::Compact) {
            let nodes = draw_center(self, true);
            let w = width_of(&nodes);
            if w < center_w {
                smaller = Some((room_of(w, None), [true, true]));
                compact_center = Some(nodes);
            }
        }

        let mut slots = Vec::new();
        let mut items = Vec::new();
        for left in [true, false] {
            let side = if left { Side::Left } else { Side::Right };
            let of_side: Vec<usize> = (0..self.slots.len()).filter(|&i| self.slots[i].side == side && Some(i) != island_slot).collect();
            for (k, &i) in of_side.iter().enumerate() {
                let rank = if left { k } else { of_side.len() - 1 - k };
                let slim = self.config.displays.slim_first.iter().position(|n| *n == self.slots[i].name).filter(|_| self.slots[i].failed.is_none());
                let keep = self.config.displays.keep.iter().any(|n| *n == self.slots[i].name);
                items.push(fit::Item { left, rank, form: self.config_form(&self.slots[i].name, &d), slim, keep });
                slots.push(i);
            }
        }
        let error = self.error.clone().map(|e| config_error_pill(&self.theme, &e));
        let error_w = error.as_ref().map(|n| layout.intrinsic(n, None).0);
        let more = [Side::Left, Side::Right].map(|side| self.more_pill(side, &d));
        let more_w = layout.intrinsic(&more[0], None).0;

        // Each widget is drawn in a form only when the fit needs to know how wide it is then
        let mut drawn = vec![[None, None, None]; slots.len()];
        let mut draw = |app: &mut App, k: usize, form: Form| -> Option<(f64, Node)> {
            drawn[k][form as usize]
                .get_or_insert_with(|| app.item(slots[k], &d, form).map(|n| (layout.intrinsic(&n, None).0, n)))
                .clone()
        };
        let prev = std::mem::take(&mut self.bars[b].fit);
        let was_compact = self.bars[b].center_compact;
        let mut measure = |forms: &[Form]| {
            let mut sides = [(0.0, 0usize), (0.0, 0usize)];
            if let Some(w) = error_w {
                sides[0] = (w, 1);
            }
            let mut hidden = [false, false];
            for (k, form) in forms.iter().enumerate() {
                let s = !items[k].left as usize;
                if *form == Form::Hidden {
                    hidden[s] = true;
                } else if let Some((w, _)) = draw(self, k, *form) {
                    sides[s].0 += w;
                    sides[s].1 += 1;
                }
            }
            for s in 0..2 {
                if hidden[s] {
                    sides[s].0 += more_w;
                    sides[s].1 += 1;
                }
            }
            let side = |(w, n): (f64, usize)| w + gap * n.saturating_sub(1) as f64;
            (side(sides[0]), side(sides[1]))
        };
        // What's between the sides is the first to give way: compact when that keeps a widget of a
        // side it leaves more room to in a bigger form. When they give way all the same, it keeps
        // its own form and takes the room they leave. Back to its own form only with room to
        // spare: measured then as if it were wider by that
        let mut fitted = fit::fit(&items, room, &prev, &mut measure);
        let mut compact = false;
        if let Some((smaller, more)) = smaller {
            let own = match (was_compact, room) {
                (true, Room::Split { left, right }) => fit::fit(&items, Room::Split { left: left - fit::SLACK, right: right - fit::SLACK }, &prev, &mut measure).0,
                (true, Room::Shared(w)) => fit::fit(&items, Room::Shared(w - fit::SLACK), &prev, &mut measure).0,
                _ => fitted.0.clone(),
            };
            let small = fit::fit(&items, smaller, &prev, &mut measure);
            // A lane for each side beside the notch, one for both without it
            if (0..small.0.len()).any(|s| more[s] && small.0[s] < own[s]) {
                compact = true;
                fitted = small;
            }
        }
        let room = match smaller {
            Some((smaller, _)) if compact => smaller,
            _ => room,
        };
        let (levels, chosen) = fitted;
        self.bars[b].center_compact = compact;

        let mut groups = [Vec::new(), Vec::new()];
        groups[0].extend(error);
        for (k, form) in chosen.iter().enumerate() {
            forms.insert(self.slots[slots[k]].name.clone(), *form);
            if *form != Form::Hidden
                && let Some((_, node)) = draw(self, k, *form)
            {
                groups[!items[k].left as usize].push(node);
            }
        }
        let [more_left, more_right] = more;
        if (0..items.len()).any(|k| items[k].left && chosen[k] == Form::Hidden) {
            groups[0].push(more_left);
        }
        if (0..items.len()).any(|k| !items[k].left && chosen[k] == Form::Hidden) {
            groups[1].insert(0, more_right);
        }

        // Beside the notch, the center group takes what room the sides leave. Then, there or in
        // the middle, what's left beside it goes to the text it had to cut (see `Rx::spare`)
        let mut center_form = |name: &str, form: Form| forms.insert(name.to_string(), form);
        let used = groups.each_ref().map(|g| width_of(g));
        // Without a notch, the room the sides leave the center group between them
        let between = [left_margin + if used[0] > 0.0 { used[0] + gap } else { 0.0 }, width - margin - if used[1] > 0.0 { used[1] + gap } else { 0.0 }];
        // The island takes the room the sides leave beside it, unless compact; the rest of the
        // group what it leaves
        let mut island_node = None;
        self.bars[b].island = None;
        let room = match (room, island, island_room, d.notch) {
            (Room::Split { left, right }, Some((i, form, least_node)), Some(at), Some((nl, nr))) => {
                let (form, node, (l0, r0), spare) = match compact_island.filter(|_| compact) {
                    Some((wings, node)) => (Form::Compact, node, wings, [0.0; 2]),
                    None => {
                        let prev = self.bars[b].island_spare;
                        let spare = [steady_spare(prev[0], left - used[0]), steady_spare(prev[1], right - used[1])];
                        let node = match spare[0] >= 1.0 || spare[1] >= 1.0 {
                            true => self.item_wider(i, &d, form, 0.0, Some(Island { left: spare[0], right: spare[1], ..at })).filter(is_island).unwrap_or(least_node),
                            false => least_node,
                        };
                        (form, node, least.unwrap_or_default(), spare)
                    }
                };
                self.bars[b].island_spare = spare;
                let room = Island { left: spare[0], right: spare[1], ..at };
                let (il, ir) = wings(&layout, &node);
                let name = self.slots[i].name.clone();
                center_form(&name, form);
                self.bars[b].island = Some(IslandPlace { widget: name, x0: nl - il + room.ear, x1: nr + ir - room.ear, middle: (nl + nr) / 2.0, room });
                island_node = Some((nl - il, node));
                Room::Split { left: left - (il - l0), right: right - (ir - r0) }
            }
            (room, ..) => room,
        };
        if d.notch.is_some() && !center.is_empty() {
            let Room::Split { left, right } = room else { unreachable!("a notch splits the bar") };
            let prev = self.bars[b].center;
            // The compact form is drawn only when the group's own doesn't fit on either side
            let mut compact = None;
            let mut placed = place_center(used, [left, right], center_w, None, gap, prev);
            if placed.is_none() && !centered.iter().all(|(_, f)| *f == Form::Compact) {
                let nodes = draw_center(self, true);
                placed = place_center(used, [left, right], center_w, Some(width_of(&nodes)), gap, prev);
                compact = Some(nodes);
            }
            self.bars[b].center = placed;
            let nodes = match placed {
                Some((side, form)) => {
                    let nodes = if form == Form::Compact { compact.unwrap_or_default() } else { std::mem::take(&mut center) };
                    let s = (side == Side::Right) as usize;
                    let spare = [left, right][s] - used[s] - if used[s] > 0.0 { gap } else { 0.0 } - width_of(&nodes);
                    self.widen(b, &centered, nodes, form == Form::Compact, spare, None)
                }
                None => Vec::new(),
            };
            for &(i, form) in &centered {
                let form = match placed {
                    Some((_, Form::Compact)) => Form::Compact,
                    Some(_) => form,
                    None => Form::Hidden,
                };
                center_form(&self.slots[i].name, form);
            }
            center.clear();
            match placed {
                Some((Side::Left, _)) => groups[0].extend(nodes),
                Some(_) => drop(groups[1].splice(0..0, nodes)),
                None => {}
            }
        } else {
            self.bars[b].center = None;
            for &(i, form) in &centered {
                center_form(&self.slots[i].name, if compact { Form::Compact } else { form });
            }
            match compact_center.filter(|_| compact) {
                // Compact, it takes no more room
                Some(nodes) => {
                    center = nodes;
                    self.bars[b].spare = 0.0;
                }
                // All the room between the sides: it stays in the middle as long as it can
                None if !center.is_empty() => {
                    let spare = between[1] - between[0] - center_w;
                    center = self.widen(b, &centered, center, false, spare, floating.zip(island_room));
                }
                None => {}
            }
        }
        // Where it is comes with the layout (see `render`)
        if let (Some(i), Some(room)) = (floating, island_room) {
            let left = if compact { 0.0 } else { self.bars[b].spare };
            self.bars[b].island = Some(IslandPlace { widget: self.slots[i].name.clone(), x0: 0.0, x1: 0.0, middle: 0.0, room: Island { left, ..room } });
        }
        // A pill grown under the mouse is in its own window: here it keeps its place, unseen
        self.bars[b].peek_pill = None;
        if let Some(peek) = self.peek.as_ref().filter(|p| p.hides_pill && p.display == d.id) {
            // Of several pills, only the one that grew
            let part = self.growing_part(&peek.widget, d.id, peek.stage);
            for node in groups.iter_mut().flatten().chain(center.iter_mut()).chain(island_node.iter_mut().map(|(_, n)| n)) {
                if node.key.as_deref() == Some(peek.widget.as_str()) {
                    self.bars[b].peek_pill = Some(node.clone());
                    match part.as_deref().and_then(|key| node.children.iter_mut().find(|c| c.key.as_deref() == Some(key))) {
                        Some(pill) => pill.style.opacity = 0.0,
                        None => node.style.opacity = 0.0,
                    }
                }
            }
        }
        // One layer whichever widget it is, as around the notch (see below)
        for node in center.iter_mut().filter(|n| is_island(n)) {
            node.layer = Some("shape".into());
        }
        let center = Node::row(center).key("center");
        self.bars[b].fit = levels;
        self.bars[b].forms = forms;

        let [left, right] = groups;
        let mut root = Node::default().size(width, height).key("bar");
        for (side, group) in [(Side::Left, Node::row(left).key("left")), (Side::Center, center), (Side::Right, Node::row(right).key("right"))] {
            let group = group.gap(gap);
            let (w, h) = layout.intrinsic(&group, None);
            let x = match side {
                Side::Left => left_margin,
                Side::Center => {
                    let (x, middle) = (center_x(width, between, w), ((width - w) / 2.0).round());
                    // Left of the middle, it leans against the right side
                    self.bars[b].lean = (x != middle).then_some(if x < middle { Side::Right } else { Side::Left });
                    x
                }
                Side::Right => width - margin - w,
            };
            root.children.push(group.at(x, ((height - h) / 2.0).round()));
        }
        // Against the top of the bar, around the notch. One layer whichever widget it is: when
        // another takes it (the app in front changes), the black goes from one's size to the
        // other's, what they both show (fn, the music) moves across, and the rest fades
        if let Some((x, mut node)) = island_node {
            node.layer = Some("shape".into());
            root.children.push(Node::row(vec![node]).key("island").at(x, 0.0));
        }
        // Its round end out of the edge, as tall as the pills
        if let Some(action) = edge {
            let h = self.theme.pill_height;
            let tab = widgets::fn_keys::edge_tab(&self.theme, h, action);
            let x = -tab.style.padding[3];
            root.children.push(Node::row(vec![tab]).key("edge").at(x, ((height - h) / 2.0).round()));
        }
        // The tab of the compose key while a sequence waits for its keys (see `compose`), there
        // too: over that of `fn_keys`, or over the margin, so that nothing in the bar moves
        if crate::compose::mark() {
            let h = self.theme.pill_height;
            let tab = crate::compose::edge_tab(&self.theme, h);
            let x = -tab.style.padding[3];
            root.children.push(Node::row(vec![tab]).key("compose").at(x, ((height - h) / 2.0).round()));
        }
        self.beside_island = false;
        root
    }

    /// The center group of `self.bars[b]` drawn again with `spare` points more room, which each of
    /// its widgets takes in turn as far as it needs it (see `Rx::spare`). The room follows a side
    /// that grows at once, one that shrinks only past a few points: a pill beside the group that
    /// changes by a point or two (`system`'s digits) doesn't make it change too. `island` is the
    /// one of them that hangs in the bar, with the room it's drawn in.
    fn widen(&mut self, b: usize, centered: &[(usize, Form)], nodes: Vec<Node>, compact: bool, spare: f64, island: Option<(usize, Island)>) -> Vec<Node> {
        let d = self.bars[b].display.clone();
        let layout = Layout { scale: d.scale };
        let mut spare = steady_spare(self.bars[b].spare, spare);
        self.bars[b].spare = spare;
        let mut wide = Vec::with_capacity(nodes.len());
        for node in nodes {
            let slot = centered.iter().find(|(i, _)| node.key.as_deref() == Some(self.slots[*i].name.as_str())).copied();
            let drawn = match slot {
                Some((i, form)) if spare >= 1.0 => match island.filter(|(slot, _)| *slot == i) {
                    Some((_, room)) => self.item_wider(i, &d, form, 0.0, Some(Island { left: spare, ..room })).filter(is_island),
                    None => self.item_wider(i, &d, if compact { Form::Compact } else { form }, spare, None),
                },
                _ => None,
            };
            match drawn {
                Some(w) => {
                    spare -= (layout.intrinsic(&w, None).0 - layout.intrinsic(&node, None).0).max(0.0);
                    wide.push(w);
                }
                None => wide.push(node),
            }
        }
        wide
    }

    fn more_pill(&self, side: Side, d: &DisplayInfo) -> Node {
        let name = more_name(side);
        let popup_open = self.popup.as_ref().is_some_and(|p| p.widget == name);
        let rx = Rx::new(name, &self.theme, d, Form::Full, popup_open);
        rx.pill(vec![Node::symbol("ellipsis", self.theme.icon_size, Weight::Semibold, self.theme.text)]).click(rx.toggle_popup())
    }

    pub fn render(&mut self) {
        self.dirty = false;
        if let Some(lua) = &self.lua {
            lua.begin_frame();
        }
        let animate = self.animations();
        for b in 0..self.bars.len() {
            let d = self.bars[b].display.clone();
            let mut tree = self.bar_tree(b);
            tree.normalize();
            let laid = Layout { scale: d.scale }.run(&tree, Some(d.frame.size.width));
            // An island that grew here and is another widget's now goes with its window in this render
            // (see below): the one in its place shows at once, not through a fade from nothing
            let replaced = self.peek.as_ref().is_some_and(|p| p.island && p.hides_pill && p.display == d.id) && self.bars[b].peek_pill.is_none();
            let bar = &mut self.bars[b];
            bar.surface.animate = animate && self.first_frame_logged && !self.instant && !replaced;
            bar.surface.motion = animate;
            bar.surface.render(&tree, &laid);
            bar.window.set_dark(self.theme.glass_dark);
            bar.window.set_glass(&bar.surface.glass, self.theme.clear_glass, bar.surface.animate);
            // Where each widget's pill is, for its popup
            bar.items.clear();
            for (group, gl) in tree.children.iter().zip(&laid.children) {
                for (item, il) in group.children.iter().zip(&gl.children) {
                    if let Some(k) = &item.key {
                        let r = CGRect::new(CGPoint::new(gl.x + il.x, gl.y + il.y), CGSize::new(il.w, il.h));
                        bar.items.insert(k.clone(), r);
                    }
                }
            }
            // The island that hangs in the bar is where the layout put it
            if let Some(place) = bar.island.as_mut().filter(|p| p.room.floating)
                && let Some(r) = bar.items.get(&place.widget)
            {
                (place.x0, place.x1) = (r.origin.x, r.origin.x + r.size.width);
                place.middle = (place.x0 + place.x1) / 2.0;
            }
            // The popups of the widgets in a `⋯` popup open from the `⋯` pill; a center one with
            // no room beside the notch is in none
            for slot in &self.slots {
                if slot.side != Side::Center
                    && bar.forms.get(&slot.name) == Some(&Form::Hidden)
                    && let Some(r) = bar.items.get(more_name(slot.side)).copied()
                {
                    bar.items.insert(slot.name.clone(), r);
                }
            }
            bar.tree = tree;
        }
        // A `⋯` popup goes when its widgets are back in the bar
        if !self.render_popup(animate) && self.popup.as_ref().is_some_and(|p| more_side(&p.widget).is_some()) {
            self.close_popup();
        }
        self.instant = false;
        // A peek goes with its pill, or with what it showed
        if self.peek.is_some() && !self.render_peek(animate) {
            self.drop_peek();
        }
        self.render_hints(animate);
        self.sync_field();
        crate::gfx::trim_cache(256);
        if !self.first_frame_logged && !self.bars.is_empty() {
            self.first_frame_logged = true;
            crate::log(&format!("first frame in {} ms", self.started.elapsed().as_millis()));
        }
        self.cache.save_soon();
    }

    // ---- displays ------------------------------------------------------------------------------

    /// The level of a screen's bar, with the menu bar's windows as `covers` has them.
    fn bar_level(&self, d: &DisplayInfo, covers: &[Cover]) -> isize {
        // Notification Center's banners are at 21 (23 since macOS 27, which draws them below the
        // bar's row), just above the Dock's level (20; its constant is deprecated): there the bar
        // stays above every window and under the banners
        const DOCK_LEVEL: isize = 20;
        let level = if self.config.bar.topmost { NSStatusWindowLevel } else { DOCK_LEVEL };
        let mut row = CGDisplayBounds(d.id);
        row.origin.y += self.config.bar.offset;
        row.size.height = self.config.bar.height;
        menucover::level_over(covers, row, level)
    }

    /// Puts every bar, and a pill grown from one, at its level: over the window that takes the
    /// mouse in the menu bar's row while the menu bar is hidden, and under the menu bar once it
    /// slides in (see `menucover`).
    pub fn follow_cover(&mut self) {
        self.set_levels(&menucover::read());
    }

    fn set_levels(&mut self, covers: &[Cover]) {
        for bar in &self.bars {
            let level = self.bar_level(&bar.display, covers);
            if bar.window.panel.level() == level {
                continue;
            }
            bar.window.panel.setLevel(level);
            // After the bar, so that it stays over it
            if let Some(peek) = self.peek.as_ref().filter(|p| p.display == bar.display.id) {
                peek.window.panel.setLevel(level);
            }
        }
    }

    /// The window of a screen's bar: as tall as the bar, and with a notch at least as an island
    /// that goes below it (see `Rx::island_line`).
    fn bar_frame(&self, d: &DisplayInfo) -> CGRect {
        let h = match d.notch {
            Some(_) => self.config.bar.height.max(d.notch_height + widgets::UNDER_NOTCH),
            None => self.config.bar.height,
        };
        let f = d.frame;
        CGRect::new(
            CGPoint::new(f.origin.x, f.origin.y + f.size.height - h - self.config.bar.offset),
            CGSize::new(f.size.width, h),
        )
    }

    /// Makes sure every screen has its bar, at the right place, and no bar is left without one.
    pub fn reconcile_displays(&mut self) -> bool {
        let displays = display::displays(self.mtm, self.config.displays.large_width);
        let mut changed = false;
        self.bars.retain(|b| {
            let keep = displays.iter().any(|d| d.id == b.display.id);
            changed |= !keep;
            keep
        });
        let covers = menucover::read();
        for d in displays {
            let frame = self.bar_frame(&d);
            match self.bars.iter_mut().find(|b| b.display.id == d.id) {
                Some(bar) => {
                    if bar.display != d || bar.window.panel.frame() != frame || !bar.window.panel.isVisible() {
                        bar.surface.set_scale(d.scale);
                        bar.window.set_frame(frame);
                        bar.window.show();
                        bar.display = d;
                        changed = true;
                    }
                }
                None => {
                    let mut surface = Surface::new(d.scale, self.theme.highlight);
                    surface.animate = false;
                    let level = self.bar_level(&d, &covers);
                    let window = Window::new(self.mtm, SurfaceId::Bar(d.id), frame, level, &surface.root, Backdrop::None, 0.0);
                    window.show();
                    self.bars.push(Bar { display: d, window, surface, items: HashMap::new(), fit: Vec::new(), forms: HashMap::new(), center: None, lean: None, spare: 0.0, center_compact: false, tree: Node::default(), peek_pill: None, island: None, island_spare: [0.0; 2] });
                    changed = true;
                }
            }
        }
        self.set_levels(&covers);
        if changed {
            self.dirty = true;
        }
        changed
    }

    fn observe(&mut self) {
        let center = NSNotificationCenter::defaultCenter();
        let screens = RcBlock::new(|_: NonNull<NSNotification>| {
            // Screens come and go in bursts: settle first
            runtime::after(0.4, |app| app.screens_changed());
        });
        let o = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSApplicationDidChangeScreenParametersNotification),
                None,
                None,
                &screens,
            )
        };
        self.observers.push(o);

        let ws_center = NSWorkspace::sharedWorkspace().notificationCenter();
        let wake = RcBlock::new(|_: NonNull<NSNotification>| {
            with(|app| {
                app.broadcast(&Event::Wake);
                // After a wake the screens come back one at a time: check them for a while
                for i in 1..=10 {
                    runtime::after(2.0 * i as f64, |app| {
                        if app.reconcile_displays() {
                            app.broadcast(&Event::ScreensChanged);
                        }
                    });
                }
            });
        });
        let o = unsafe { ws_center.addObserverForName_object_queue_usingBlock(Some(NSWorkspaceDidWakeNotification), None, None, &wake) };
        self.observers.push(o);

        // The macOS palette follows light and dark mode, and the accent color
        let observer: Retained<AppearanceObserver> = unsafe { msg_send![AppearanceObserver::alloc(self.mtm), init] };
        unsafe {
            NSApplication::sharedApplication(self.mtm).addObserver_forKeyPath_options_context(
                &observer,
                ns_string!("effectiveAppearance"),
                NSKeyValueObservingOptions::New,
                std::ptr::null_mut(),
            )
        };
        self.appearance = Some(observer);
        let colors = RcBlock::new(|_: NonNull<NSNotification>| with(|app| app.retheme()));
        let o = unsafe { center.addObserverForName_object_queue_usingBlock(Some(NSSystemColorsDidChangeNotification), None, None, &colors) };
        self.observers.push(o);

        // A click anywhere else closes the popup
        let block = RcBlock::new(|_: NonNull<NSEvent>| with(|app| app.close_popup()));
        self.monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
            NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown,
            &block,
        );
    }

    fn screens_changed(&mut self) {
        self.close_popup();
        self.drop_peek();
        if self.reconcile_displays() {
            self.broadcast(&Event::ScreensChanged);
        }
    }

    fn watch_config(&mut self) {
        use notify::{RecursiveMode, Watcher};
        let pending = Rc::new(());
        let _ = pending;
        let watcher = notify::recommended_watcher(|res: notify::Result<notify::Event>| {
            let Ok(ev) = res else { return };
            let relevant = ev.paths.iter().any(|p| {
                matches!(p.extension().and_then(|e| e.to_str()), Some("toml") | Some("lua"))
            });
            if relevant && !matches!(ev.kind, notify::EventKind::Access(_)) {
                runtime::post(|app| app.schedule_reload());
            }
        });
        match watcher {
            Ok(mut w) => {
                if w.watch(&config::config_dir(), RecursiveMode::Recursive).is_ok() {
                    self.watcher = Some(w);
                }
            }
            Err(e) => crate::log(&format!("can't watch the config: {e}")),
        }
    }

    fn schedule_reload(&mut self) {
        // Editors save in several steps: reload once, after the last
        static TICKET: AtomicU64 = AtomicU64::new(0);
        let ticket = TICKET.fetch_add(1, Ordering::Relaxed) + 1;
        runtime::after(0.3, move |app| {
            if TICKET.load(Ordering::Relaxed) == ticket {
                app.reload();
            }
        });
    }

    // ---- mouse ---------------------------------------------------------------------------------

    fn surface_mut(&mut self, id: SurfaceId) -> Option<&mut Surface> {
        match id {
            SurfaceId::Bar(d) => self.bars.iter_mut().find(|b| b.display.id == d).map(|b| &mut b.surface),
            SurfaceId::Popup => self.popup.as_mut().and_then(|p| p.view.as_mut()).map(|(_, s)| s),
            SurfaceId::Peek => self.peek.as_mut().map(|p| &mut p.surface),
            SurfaceId::Hints => self.hints.as_mut().map(|h| &mut h.surface),
        }
    }

    fn mouse_display(&self) -> u32 {
        let p = NSEvent::mouseLocation();
        self.bars
            .iter()
            .find(|b| {
                let f = b.display.frame;
                p.x >= f.origin.x && p.x < f.origin.x + f.size.width && p.y >= f.origin.y && p.y <= f.origin.y + f.size.height
            })
            .or(self.bars.first())
            .map(|b| b.display.id)
            .unwrap_or(0)
    }

    fn on_mouse(&mut self, id: SurfaceId, kind: Mouse, p: CGPoint) {
        if std::env::var_os("RUSTYBAR_DEBUG").is_some() && !matches!(kind, Mouse::Moved) {
            crate::log(&format!("mouse {kind:?} on {id:?} at {:.0},{:.0}", p.x, p.y));
        }
        let display = match id {
            SurfaceId::Bar(d) => Some(d),
            SurfaceId::Popup => self.popup.as_ref().map(|p| p.display),
            SurfaceId::Peek => self.peek.as_ref().map(|p| p.display),
            SurfaceId::Hints => self.hints.as_ref().map(|h| h.display),
        };
        // An island's window is as wide as the bar, over it: outside its shape the mouse is on the
        // bar, at the same coordinates, or below it. A click below closes its popup
        if let SurfaceId::Peek = id
            && let Some(peek) = self.peek.as_mut().filter(|p| p.island && p.surface.dragging.is_none())
            && (!crate::ui::contains(peek.shape, p) || matches!(kind, Mouse::Exited))
        {
            peek.surface.set_hover(None, None);
            peek.surface.set_slider_hover(None);
            let (d, popup) = (peek.display, peek.stage == Stage::Popup && peek.open);
            let on_bar = CGPoint::new(p.x + peek.room.origin.x, p.y);
            match kind {
                Mouse::Down if popup && p.y >= self.config.bar.height => self.close_popup(),
                _ if p.y < self.config.bar.height || matches!(kind, Mouse::Exited) => self.on_mouse(SurfaceId::Bar(d), kind, on_bar),
                Mouse::Moved => self.on_mouse(SurfaceId::Bar(d), Mouse::Exited, on_bar),
                _ => {}
            }
            return;
        }
        match (id, kind) {
            (SurfaceId::Bar(d), Mouse::Moved) => self.bar_hover(d, Some(p)),
            (SurfaceId::Bar(d), Mouse::Exited) => self.bar_hover(d, None),
            // Back in it in time: it stays. On a notice, the mouse wants the peek
            (SurfaceId::Peek, Mouse::Moved) => {
                self.leave_ticket += 1;
                let notice = self.peek.as_mut().map(|peek| {
                    peek.leaving = false;
                    (peek.open && peek.stage == Stage::Notice).then(|| (peek.widget.clone(), peek.display))
                });
                if let Some(Some((widget, d))) = notice {
                    self.grow(&widget, d, Stage::Peek);
                }
            }
            (SurfaceId::Peek, Mouse::Exited) => self.left_peek(),
            _ => {}
        }
        let Some(surface) = self.surface_mut(id) else { return };
        // What a press lands on, topmost first, and whether it has an action
        if std::env::var_os("RUSTYBAR_DEBUG").is_some() && matches!(kind, Mouse::Down) {
            for h in surface.hits.iter().rev().filter(|h| crate::ui::contains(h.rect, p)) {
                let action = if h.action.is_some() { "" } else { ", no action" };
                crate::log(&format!("  on {:?} {}{action}", h.kind, h.path));
            }
        }
        match kind {
            Mouse::Moved => {
                if surface.dragging.is_none() {
                    // One that asks for no highlight is as if the mouse were on nothing
                    // and one that leaves it to what's under it isn't there
                    let lit = surface.hits.iter().rev().find(|h| h.kind == HitKind::Click && !h.hover_below && crate::ui::contains(h.rect, p));
                    let hit = lit.and_then(|h| Some((h.path.clone(), h.hover?)));
                    match hit {
                        Some((path, hover)) => surface.set_hover(Some(path), Some(hover)),
                        None => surface.set_hover(None, None),
                    }
                    let slider = surface.hit(p, &[HitKind::Slider]).map(|h| h.path.clone());
                    surface.set_slider_hover(slider);
                    // The tip of the topmost node under the mouse, if it has one
                    let tip = surface.hit(p, &[HitKind::Click, HitKind::Slider, HitKind::Tip]).and_then(|h| Some((h.path.clone(), h.tip.clone()?)));
                    self.hover_tip(id, tip);
                }
            }
            Mouse::Exited => {
                surface.set_hover(None, None);
                surface.set_slider_hover(None);
                self.hide_tip(false);
            }
            Mouse::Down => {
                // A click is past the tip: it doesn't come back until the mouse is on something else
                self.hide_tip(true);
                let Some(surface) = self.surface_mut(id) else { return };
                if let Some(h) = surface.hit(p, &[HitKind::Slider]).cloned() {
                    let v = crate::ui::slider_value(h.rect, p.x);
                    surface.drag_slider(&h.path, v);
                } else if let Some(h) = surface.hit(p, &[HitKind::Click]).cloned() {
                    surface.press(&h.path);
                    self.sliding = h.slide.map(|(action, value)| Sliding { action, value, x: p.x, width: h.rect.size.width.max(1.0), moved: false });
                    self.pressed = Some((id, h.path));
                } else if matches!(id, SurfaceId::Bar(_)) {
                    self.close_popup();
                }
            }
            Mouse::Dragged => {
                if let Some(sl) = &mut self.sliding {
                    // A few points of a shaky click aren't a drag
                    sl.moved |= (p.x - sl.x).abs() > SLIDE_START;
                    if sl.moved {
                        let (action, v) = (sl.action.clone(), (sl.value + (p.x - sl.x) / sl.width).clamp(0.0, 1.0));
                        self.pressed = None;
                        self.dispatch(action, Some(v), display);
                    }
                    return;
                }
                let Some(surface) = self.surface_mut(id) else { return };
                if let Some((path, _)) = surface.dragging.clone()
                    && let Some(h) = surface.hits.iter().find(|h| h.path == path).cloned() {
                        let v = crate::ui::slider_value(h.rect, p.x);
                        surface.drag_slider(&path, v);
                    }
            }
            Mouse::Up => {
                if let Some((path, v)) = surface.dragging.take() {
                    let action = surface.hits.iter().find(|h| h.path == path).and_then(|h| h.action.clone());
                    self.dirty = true;
                    if let Some(a) = action {
                        self.dispatch(a, Some(v), display);
                    }
                    return;
                }
                let pressed = self.pressed.take();
                // What was dragged has been told as it went: no click
                if self.sliding.take().is_some_and(|s| s.moved) {
                    return;
                }
                let Some(surface) = self.surface_mut(id) else { return };
                let hit = surface.hit(p, &[HitKind::Click]).cloned();
                if let (Some((pid, ppath)), Some(h)) = (pressed, hit)
                    && pid == id && ppath == h.path
                        && let Some(a) = h.action {
                            self.dispatch(a, None, display);
                        }
            }
            Mouse::RightDown => {}
            Mouse::Scroll { dy, ended } => {
                self.hide_tip(false);
                let Some(surface) = self.surface_mut(id) else { return };
                let Some(h) = surface.hit(p, &[HitKind::Scroll]).cloned() else { return };
                let edge = surface.scroll_by(&h.path, dy, true);
                if ended {
                    surface.settle(&h.path);
                    self.dirty = true;
                }
                match (edge, &h.action) {
                    (Some(which), Some(Action::Widget { widget, name: _ })) => {
                        let key = format!("{}:{which}", h.path);
                        if self.edge_requested.as_deref() != Some(&key) {
                            self.edge_requested = Some(key);
                            let (widget, which) = (widget.clone(), which.to_string());
                            self.with_slot(&widget, |w, cx| w.action(&which, None, cx));
                            self.dirty = true;
                        }
                    }
                    (None, _) => self.edge_requested = None,
                    _ => {}
                }
            }
        }
    }

    // ---- popup ---------------------------------------------------------------------------------

    fn toggle_popup(&mut self, widget: &str, display: u32) {
        if self.popup.as_ref().is_some_and(|p| p.widget == widget) {
            self.close_popup();
        } else {
            self.open_popup(widget, display);
        }
    }

    pub fn open_popup(&mut self, widget: &str, display: u32) {
        self.close_popup();
        // An island's popup is the island grown further, from where it is
        if self.bars.iter().find(|b| b.display.id == display).and_then(|b| b.island.as_ref()).is_some_and(|i| i.widget == widget) {
            self.popup = Some(Popup { widget: widget.to_string(), display, view: None, anchor: CGRect::ZERO, side: Side::Center, tip: None });
            self.with_slot(widget, |w, cx| w.event(&Event::PopupOpened, cx));
            self.grow(widget, display, Stage::Popup);
            if !self.peek.as_ref().is_some_and(|p| p.widget == widget && p.open && p.stage == Stage::Popup) {
                self.popup = None;
                self.with_slot(widget, |w, cx| w.event(&Event::PopupClosed, cx));
            }
            self.dirty = true;
            return;
        }
        // The popup has all the peek had: the pill goes back, under it
        if self.peek.as_ref().is_some_and(|p| p.widget == widget) {
            self.collapse_peek();
        }
        let side = match more_side(widget) {
            Some(side) => side,
            None => match self.slots.iter().find(|s| s.name == widget) {
                Some(slot) => slot.side,
                None => return,
            },
        };
        let Some(bar) = self.bars.iter().find(|b| b.display.id == display).or(self.bars.first()) else { return };
        // One with no pill there, as the island shows it (see `Rx::notch_island`): from the
        // island's right wing, where its sign is
        let wing = bar.island.as_ref().and_then(|i| bar.items.get(&i.widget).map(|r| CGRect::new(CGPoint::new(i.middle, r.origin.y), CGSize::new(i.x1 - i.middle, r.size.height))));
        let (item, side) = match (bar.items.get(widget).copied(), wing) {
            (Some(item), _) => (item, side),
            (None, Some(wing)) => (wing, Side::Center),
            (None, None) => return,
        };
        let d = bar.display.clone();
        let bar_frame = bar.window.panel.frame();
        // The pill in screen coordinates (Cocoa: y up)
        let anchor = CGRect::new(
            CGPoint::new(bar_frame.origin.x + item.origin.x, bar_frame.origin.y + bar_frame.size.height - item.origin.y - item.size.height),
            item.size,
        );
        let t = &self.theme;
        let backdrop = self.popup_backdrop();
        let mut surface = Surface::new(d.scale, t.highlight);
        surface.animate = false;
        // The pills of a `⋯` popup are on its glass already
        surface.glass_fill = Some(t.surface);
        let frame = CGRect::new(anchor.origin, CGSize::new(10.0, 10.0));
        let level = NSPopUpMenuWindowLevel;
        let mut window = Window::new(self.mtm, SurfaceId::Popup, frame, level, &surface.root, backdrop, t.popup_radius);
        window.set_dark(t.glass_dark);
        window.panel.setAlphaValue(0.0);
        self.popup = Some(Popup { widget: widget.to_string(), display: d.id, view: Some((window, surface)), anchor, side, tip: None });
        let name = widget.to_string();
        self.with_slot(&name, |w, cx| w.event(&Event::PopupOpened, cx));
        if !self.render_popup(false) {
            self.popup = None;
            return;
        }
        let Some((window, surface)) = self.popup.as_ref().and_then(|p| p.view.as_ref()) else { return };
        window.show();
        let animate = self.animations();
        let panel = window.panel.clone();
        let fade = RcBlock::new(move |ctx: NonNull<NSAnimationContext>| {
            unsafe { ctx.as_ref() }.setDuration(if animate { 0.16 } else { 0.0 });
            panel.animator().setAlphaValue(1.0);
        });
        NSAnimationContext::runAnimationGroup(&fade);
        if animate {
            let root = &surface.root;
            for (key, from) in [("transform.scale", 0.96), ("transform.translation.y", -8.0)] {
                let anim = CASpringAnimation::animationWithKeyPath(Some(&objc2_foundation::NSString::from_str(key)));
                anim.setStiffness(380.0);
                anim.setDamping(26.0);
                unsafe {
                    anim.setFromValue(Some(&NSNumber::new_f64(from)));
                    anim.setToValue(Some(&NSNumber::new_f64(if key == "transform.scale" { 1.0 } else { 0.0 })));
                }
                anim.setDuration(anim.settlingDuration());
                root.addAnimation_forKey(&anim, Some(&objc2_foundation::NSString::from_str(key)));
            }
        }
        surface.root.setOpacity(1.0);
        self.dirty = true;
        self.sync_field();
    }

    /// What a popup's window has behind it: the theme's glass, a blur or nothing.
    fn popup_backdrop(&self) -> Backdrop {
        let t = &self.theme;
        if t.glass {
            Backdrop::Glass
        } else if t.popup_blur {
            Backdrop::Blur
        } else {
            Backdrop::None
        }
    }

    /// `content` as a popup's window shows it: on the theme's `base` with the border, or on its
    /// glass with the veil.
    fn popup_shell(&self, content: Node, key: &str) -> Node {
        let t = &self.theme;
        let alpha = if t.popup_blur { t.popup_opacity } else { 1.0 };
        let tree = Node::column(vec![content]).key(key).radius(t.popup_radius);
        if !t.glass {
            tree.background(t.base.faded(alpha)).border(t.popup_border, t.surface)
        } else if let Some(veil) = t.popup_veil() {
            tree.background(veil)
        } else {
            tree
        }
    }

    /// Draws the popup and fits its window to it. False if the widget has no popup, or a `⋯` pill
    /// no widgets.
    fn render_popup(&mut self, animate: bool) -> bool {
        let Some(popup) = &self.popup else { return false };
        // An island's is its peek's
        if popup.view.is_none() {
            return true;
        }
        let (name, anchor, side) = (popup.widget.clone(), popup.anchor, popup.side);
        let Some(bar) = self.bars.iter().find(|b| b.display.id == popup.display) else { return false };
        let d = bar.display.clone();
        let content = if more_side(&name).is_some() {
            // The widgets of this side that aren't in the bar, in their full form: there's room
            let hidden: Vec<usize> = (0..self.slots.len())
                .filter(|&i| self.slots[i].side == side && bar.forms.get(&self.slots[i].name) == Some(&Form::Hidden))
                .collect();
            let items: Vec<Node> = hidden.into_iter().filter_map(|i| self.item(i, &d, Form::Full)).collect();
            let align = if side == Side::Left { Align::Start } else { Align::End };
            (!items.is_empty()).then(|| Node::column(items).padding(8.0, 8.0, 8.0, 8.0).gap(self.theme.item_gap).align(align))
        } else {
            let Some(slot) = self.slots.iter().find(|s| s.name == name) else { return false };
            // As the widget is in the bar
            let form = bar.forms.get(&name).copied().unwrap_or_else(|| self.config_form(&name, &d));
            let rx = Rx::new(&slot.name, &self.theme, &d, form, true);
            match &slot.failed {
                Some(err) => Some(rx.popup(260.0, vec![rx.section("Error", None), rx.detail(err)])),
                None => {
                    let widget = &slot.widget;
                    catch_unwind(AssertUnwindSafe(|| widget.popup(&rx))).ok().flatten()
                }
            }
        };
        let Some(content) = content else { return false };
        let mut tree = self.popup_shell(content, "popup");
        tree.normalize();
        let layout = Layout { scale: d.scale };
        let (mut w, mut h) = layout.intrinsic(&tree, None);
        // Never taller than the screen below the bar
        let max_h = (anchor.origin.y - d.frame.origin.y - 8.0).max(100.0);
        h = h.min(max_h);
        w = w.ceil();
        // The tip over the rest, under the node it's of where it was last drawn
        if let Some(popup) = &self.popup
            && let (Some(tip), Some((_, surface))) = (popup.tip.as_ref().filter(|t| t.shown), &popup.view)
            && let Some(hit) = surface.hits.iter().find(|h| h.path == tip.path)
        {
            tree.children.push(tip_node(&self.theme, &layout, &tip.text, hit.rect, w, h));
        }
        let laid = layout.place(&tree, 0.0, 0.0, w, h);
        let gap = self.config.bar.popup_gap;
        let margin = self.config.bar.margin;
        let a = anchor;
        let x = match side {
            Side::Left => a.origin.x,
            Side::Right => a.origin.x + a.size.width - w,
            Side::Center => a.origin.x + (a.size.width - w) / 2.0,
        };
        let min_x = d.frame.origin.x + margin;
        let max_x = d.frame.origin.x + d.frame.size.width - margin - w;
        let x = x.clamp(min_x, max_x.max(min_x));
        let top = a.origin.y - gap;
        let frame = CGRect::new(CGPoint::new(x, top - h), CGSize::new(w, h));
        let Some((window, surface)) = self.popup.as_mut().and_then(|p| p.view.as_mut()) else { return false };
        window.set_frame(frame);
        window.set_corner_radius(self.theme.popup_radius);
        surface.animate = animate;
        surface.motion = animate;
        surface.render(&tree, &laid);
        true
    }

    /// The mouse is on `hit` (its path and tip) in surface `id`, or on nothing with a tip: after a
    /// moment its tip shows; from one shown to the next at once, as macOS's do.
    fn hover_tip(&mut self, id: SurfaceId, hit: Option<(String, String)>) {
        let Some(popup) = self.popup.as_mut().filter(|p| id == SurfaceId::Popup && p.view.is_some()) else { return };
        if let (Some(tip), Some((path, text))) = (&popup.tip, &hit)
            && tip.path == *path
        {
            // The same node: a text that changed shows as it is now
            if tip.text != *text && tip.shown {
                popup.tip = Some(Tip { path: path.clone(), text: text.clone(), shown: true });
                let animate = self.animations();
                self.render_popup(animate);
            }
            return;
        }
        let shown = popup.tip.take().is_some_and(|t| t.shown);
        self.tip_ticket += 1;
        let Some((path, text)) = hit else {
            if shown {
                let animate = self.animations();
                self.render_popup(animate);
            }
            return;
        };
        popup.tip = Some(Tip { path, text, shown });
        if shown {
            let animate = self.animations();
            self.render_popup(animate);
            return;
        }
        let ticket = self.tip_ticket;
        runtime::after(TIP_DELAY, move |app| {
            if app.tip_ticket != ticket {
                return;
            }
            let Some(tip) = app.popup.as_mut().and_then(|p| p.tip.as_mut()) else { return };
            tip.shown = true;
            let animate = app.animations();
            app.render_popup(animate);
        });
    }

    /// The tip goes; `clicked`, it stays away while the mouse stays on its node.
    fn hide_tip(&mut self, clicked: bool) {
        self.tip_ticket += 1;
        let Some(popup) = self.popup.as_mut() else { return };
        let shown = popup.tip.as_ref().is_some_and(|t| t.shown);
        if clicked {
            if let Some(t) = &mut popup.tip {
                t.shown = false;
            }
        } else {
            popup.tip = None;
        }
        if shown {
            let animate = self.animations();
            self.render_popup(animate);
        }
    }

    /// Puts the text field over the popup where it draws one (see `Kind::Input`), in its own
    /// window or in its island grown; takes it away when it draws none.
    fn sync_field(&mut self) {
        let found = match &self.popup {
            Some(Popup { view: Some((window, surface)), .. }) => surface.inputs.first().map(|i| (window.panel.clone(), i.clone())),
            Some(Popup { view: None, .. }) => self.peek.as_ref().filter(|p| p.open && p.stage == Stage::Popup).and_then(|p| p.surface.inputs.first().map(|i| (p.window.panel.clone(), i.clone()))),
            None => None,
        };
        let Some((panel, input)) = found else {
            self.field = None;
            self.field_target = None;
            return;
        };
        let (wf, r) = (panel.frame(), input.rect);
        let frame = CGRect::new(CGPoint::new(wf.origin.x + r.origin.x, wf.origin.y + wf.size.height - r.origin.y - r.size.height), r.size);
        if !self.field.as_ref().is_some_and(|f| f.over(&panel)) {
            self.field = None;
            self.field = Some(crate::input::Field::new(self.mtm, &panel, frame));
        }
        self.field_target = match &input.node.on_click {
            Some(Action::Widget { widget, name }) => Some((widget.clone(), name.clone())),
            _ => None,
        };
        if let Some(field) = self.field.as_mut() {
            field.place(frame, &input);
        }
    }

    pub fn close_popup(&mut self) {
        let Some(popup) = self.popup.take() else { return };
        self.field = None;
        let name = popup.widget.clone();
        self.with_slot(&name, |w, cx| w.event(&Event::PopupClosed, cx));
        // An island's goes back to its peek if the mouse is on it, else to the island
        let Some((window, _)) = popup.view else {
            if self.mouse_in_peek() {
                self.grow(&name, popup.display, Stage::Peek);
            } else {
                self.collapse_peek();
            }
            self.dirty = true;
            return;
        };
        let animate = self.animations();
        let panel = window.panel.clone();
        let fade = RcBlock::new(move |ctx: NonNull<NSAnimationContext>| {
            unsafe { ctx.as_ref() }.setDuration(if animate { 0.12 } else { 0.0 });
            panel.animator().setAlphaValue(0.0);
        });
        NSAnimationContext::runAnimationGroup(&fade);
        self.closing.push(window);
        runtime::after(0.2, |app| {
            if !app.closing.is_empty() {
                app.closing.remove(0);
            }
            // What the popup drew is off screen now: its bitmaps go, and so do the pages malloc
            // keeps after a free, or they would count in the footprint until something reused them
            if app.popup.is_none() && app.closing.is_empty() {
                crate::gfx::trim_cache(0);
                release_memory();
            }
        });
        self.dirty = true;
    }

    // ---- the hints of the compose key ----------------------------------------------------------

    /// Shows what may come next in the sequence that waits (see `compose::suggested`), fits its
    /// window to it, and takes it away when there's nothing to show any more. Where the eyes are:
    /// over the text cursor, from its left, or under it with no room over it; and when the app
    /// doesn't say where that is, or there's no room by it, under the left end of the bar of the
    /// screen with the keyboard. Its size changes with the keys from the edge by the cursor, or
    /// by the bar, so that what stays from a key to the next stays where it is.
    fn render_hints(&mut self, animate: bool) {
        let Some((hints, spot)) = crate::compose::suggested() else {
            self.close_hints(animate);
            return;
        };
        let mut tree = self.popup_shell(crate::compose::hints_panel(&self.theme, &hints), "hints");
        tree.normalize();
        let (margin, gap) = (self.config.bar.margin, self.config.bar.popup_gap);
        let measure = |d: &DisplayInfo| {
            let (w, h) = Layout { scale: d.scale }.intrinsic(&tree, None);
            CGSize::new(w.ceil(), h.ceil())
        };
        // Accessibility counts from the top of the main display, Cocoa from its bottom
        let main = self.bars.iter().map(|b| b.display.frame).find(|f| f.origin.x == 0.0 && f.origin.y == 0.0).map(|f| f.size.height);
        let mut placed = None;
        if let (Some(spot), Some(main)) = (spot, main) {
            let r = spot.rect;
            // The first key of the hints over the cursor; a field's edge and the window's together
            let inset = if spot.cursor { crate::compose::HINT_EDGE } else { 0.0 };
            let by = CGRect::new(CGPoint::new(r.origin.x - inset, main - r.origin.y - r.size.height), r.size);
            let middle = CGPoint::new(r.origin.x, by.origin.y + r.size.height / 2.0);
            if let Some(bar) = self.bars.iter().find(|b| in_frame(b.display.frame, middle)) {
                // What the display has under its bar
                let f = bar.display.frame;
                let top = bar.window.panel.frame().origin.y - gap;
                let room = CGRect::new(CGPoint::new(f.origin.x + margin, f.origin.y + margin), CGSize::new(f.size.width - 2.0 * margin, top - f.origin.y - margin));
                let size = measure(&bar.display);
                let prefer = self.hints.as_ref().and_then(|v| v.over);
                placed = beside(by, size, room, prefer).map(|(origin, over)| (bar.display.clone(), CGRect::new(origin, size), Some(over)));
            }
        }
        if placed.is_none() {
            let focused = display::focused(self.mtm);
            let Some(bar) = self.bars.iter().find(|b| Some(b.display.id) == focused).or(self.bars.first()) else { return };
            let size = measure(&bar.display);
            let below = bar.window.panel.frame().origin.y - gap;
            let origin = CGPoint::new(bar.display.frame.origin.x + margin, below - size.height);
            placed = Some((bar.display.clone(), CGRect::new(origin, size), None));
        }
        let Some((d, frame, over)) = placed else { return };
        let laid = Layout { scale: d.scale }.place(&tree, 0.0, 0.0, frame.size.width, frame.size.height);
        if self.hints.as_ref().is_some_and(|v| v.display != d.id) {
            self.hints = None;
        }
        let new = self.hints.is_none();
        if new {
            let mut surface = Surface::new(d.scale, self.theme.highlight);
            surface.animate = false;
            let mut window = Window::new(self.mtm, SurfaceId::Hints, frame, NSPopUpMenuWindowLevel, &surface.root, self.popup_backdrop(), self.theme.popup_radius);
            window.set_dark(self.theme.glass_dark);
            window.set_ignores_mouse(true);
            window.panel.setAlphaValue(0.0);
            self.hints = Some(Hints { display: d.id, window, surface, over });
        }
        let Some(view) = self.hints.as_mut() else { return };
        view.over = over;
        view.window.set_frame(frame);
        view.window.set_corner_radius(self.theme.popup_radius);
        view.surface.render(&tree, &laid);
        if new {
            view.window.show();
            let panel = view.window.panel.clone();
            let fade = RcBlock::new(move |ctx: NonNull<NSAnimationContext>| {
                unsafe { ctx.as_ref() }.setDuration(if animate { 0.12 } else { 0.0 });
                panel.animator().setAlphaValue(1.0);
            });
            NSAnimationContext::runAnimationGroup(&fade);
        }
    }

    fn close_hints(&mut self, animate: bool) {
        let Some(view) = self.hints.take() else { return };
        let panel = view.window.panel.clone();
        let fade = RcBlock::new(move |ctx: NonNull<NSAnimationContext>| {
            unsafe { ctx.as_ref() }.setDuration(if animate { 0.1 } else { 0.0 });
            panel.animator().setAlphaValue(0.0);
        });
        NSAnimationContext::runAnimationGroup(&fade);
        self.closing.push(view.window);
        runtime::after(0.2, |app| {
            if !app.closing.is_empty() {
                app.closing.remove(0);
            }
            // As after a popup: what it drew, and the pages malloc keeps
            if app.popup.is_none() && app.hints.is_none() && app.closing.is_empty() {
                crate::gfx::trim_cache(0);
                release_memory();
            }
        });
    }

    // ---- peek ----------------------------------------------------------------------------------

    /// The mouse moved on the bar of `display` to `p`, or left it (none). A pill whose widget has
    /// a peek grows once the mouse has rested on it a moment, or at once when it's going back; a
    /// grown one the mouse isn't on goes back in a moment (see `left_peek`), so that a mouse that
    /// slips out of it over the bar and back finds it as it was. An island's popup and notice
    /// don't go with the mouse.
    fn bar_hover(&mut self, display: u32, p: Option<CGPoint>) {
        // The bar under a grown pill doesn't count
        if self.mouse_in_peek() {
            return;
        }
        if self.peek.as_ref().is_some_and(|peek| peek.open && !peek.leaving && peek.stage == Stage::Peek) {
            self.left_peek();
        }
        let pill = p.and_then(|p| {
            let bar = self.bars.iter().find(|b| b.display.id == display)?;
            let slot = self.slots.iter().find(|s| {
                bar.forms.get(&s.name).is_some_and(|f| *f != Form::Hidden) && bar.items.get(&s.name).is_some_and(|r| crate::ui::contains(*r, p))
            })?;
            Some((display, slot.name.clone()))
        });
        if pill == self.hovered_pill {
            return;
        }
        self.hovered_pill = pill.clone();
        self.peek_ticket += 1;
        let Some((display, name)) = pill else { return };
        // Back on one going back, or on a notice: the mouse wants it
        if self.peek.as_ref().is_some_and(|peek| peek.widget == name && peek.display == display && (!peek.open || peek.stage == Stage::Notice)) {
            self.open_peek(&name, display);
            return;
        }
        let ticket = self.peek_ticket;
        runtime::after(PEEK_DELAY, move |app| {
            if app.peek_ticket == ticket {
                app.open_peek(&name, display);
            }
        });
    }

    /// The mouse left the grown pill: it goes back, unless the mouse is in it again in a moment,
    /// or drags a slider of it, or it's grown into its popup meanwhile.
    fn left_peek(&mut self) {
        self.leave_ticket += 1;
        let ticket = self.leave_ticket;
        if let Some(peek) = &mut self.peek {
            peek.leaving = true;
        }
        runtime::after(PEEK_LEAVE, move |app| {
            if app.leave_ticket != ticket {
                return;
            }
            let Some(peek) = &mut app.peek else { return };
            peek.leaving = false;
            if peek.stage == Stage::Peek && peek.surface.dragging.is_none() && !app.mouse_in_peek() {
                app.collapse_peek();
            }
        });
    }

    /// The mouse is on the grown pill.
    fn mouse_in_peek(&self) -> bool {
        self.peek.as_ref().is_some_and(|p| p.open && crate::ui::contains(p.on_screen(), NSEvent::mouseLocation()))
    }

    /// `rustybar msg peek <widget>`: grows its pill on the screen of the mouse, or brings it back.
    /// One grown this way stays until the mouse leaves it, or moves on the bar.
    pub fn toggle_peek(&mut self, widget: &str) {
        if self.popup.as_ref().is_some_and(|p| p.widget == widget && p.view.is_none()) {
            self.close_popup();
        } else if self.peek.as_ref().is_some_and(|p| p.widget == widget && p.open) {
            self.collapse_peek();
        } else {
            let display = self.mouse_display();
            self.open_peek(widget, display);
        }
    }

    /// Grows the pill of `widget` on `display` with its peek (see `grow`).
    fn open_peek(&mut self, widget: &str, display: u32) {
        self.grow(widget, display, Stage::Peek);
    }

    /// Grows the pill of `widget` on `display` to `stage`, if it has something to show there:
    /// drawn first as the pill is, at once, then grown at the next render, animated, while the
    /// pill in the bar hides under it. One on its way back, or grown to another stage, grows from
    /// where it is. Only an island has a popup and a notice to grow to; a peek waits while its
    /// popup is open.
    fn grow(&mut self, widget: &str, display: u32, stage: Stage) {
        if stage != Stage::Popup && self.popup.as_ref().is_some_and(|p| p.widget == widget) {
            return;
        }
        // One shrinking grows again from where it is; one already handed back to the pill (see
        // `collapse_peek`) starts again, as a new one
        if let Some(peek) = &mut self.peek
            && peek.widget == widget
            && peek.display == display
            && peek.hides_pill
        {
            if !peek.open || peek.stage != stage {
                let opened = !peek.open;
                peek.open = true;
                peek.stage = stage;
                peek.leaving = false;
                peek.grown_glass = true;
                peek.serial += 1;
                peek.window.set_ignores_mouse(false);
                self.hovered_pill = None;
                self.dirty = true;
                if opened {
                    self.with_slot(widget, |w, cx| w.event(&Event::PeekOpened, cx));
                }
            }
            return;
        }
        let place = self.bars.iter().find(|b| b.display.id == display).and_then(|b| b.island.as_ref()).filter(|i| i.widget == widget);
        let (island, floating) = (place.is_some(), place.is_some_and(|i| i.room.floating));
        // A pill's popup is a window of its own
        if !island && stage == Stage::Popup {
            return;
        }
        // Another pill's peek gives way only to one with something to show
        if self.peek_tree(widget, display, Some(stage), stage, None).is_none() {
            return;
        }
        let Some((_, frame, shape, room)) = self.peek_tree(widget, display, None, stage, None) else { return };
        self.drop_peek();
        let Some(bar) = self.bars.iter_mut().find(|b| b.display.id == display) else { return };
        // Over the bar, wherever that is now (see `follow_cover`)
        let level = bar.window.panel.level();
        // The bar's highlight goes with its pill: the peek has its own, on the notch's black for
        // an island
        bar.surface.set_hover(None, None);
        let highlight = if island { Rgba(1.0, 1.0, 1.0, 0.12) } else { self.theme.highlight };
        let mut surface = Surface::new(bar.display.scale, highlight);
        surface.animate = false;
        surface.spring_frames = floating;
        let window = Window::new(self.mtm, SurfaceId::Peek, frame, level, &surface.root, Backdrop::None, 0.0);
        self.peek = Some(Peek {
            widget: widget.to_string(),
            display,
            window,
            surface,
            open: false,
            hides_pill: true,
            frame,
            serial: 0,
            leaving: false,
            grown_glass: true,
            stage,
            island,
            shape,
            room,
        });
        if !self.render_peek(false) {
            self.peek = None;
            return;
        }
        let Some(peek) = &mut self.peek else { return };
        peek.window.show();
        peek.open = true;
        self.instant = true;
        self.hovered_pill = None;
        self.dirty = true;
        // The top under the mouse has the highlight the pill had. Not with the mouse off an
        // island (a `msg peek`), which would be the mouse leaving it
        let m = NSEvent::mouseLocation();
        if stage == Stage::Peek && (!island || self.mouse_in_peek()) {
            self.on_mouse(SurfaceId::Peek, Mouse::Moved, CGPoint::new(m.x - frame.origin.x, frame.origin.y + frame.size.height - m.y));
        }
        self.with_slot(widget, |w, cx| w.event(&Event::PeekOpened, cx));
    }

    /// The grown pill shrinks back to the pill; then the pill in the bar shows again under it,
    /// and then it goes. The mouse goes through it meanwhile. An island's popup goes with it.
    fn collapse_peek(&mut self) {
        let animate = self.animations();
        let Some(peek) = &mut self.peek else { return };
        if !peek.open {
            return;
        }
        peek.open = false;
        peek.grown_glass = false;
        peek.serial += 1;
        peek.window.set_ignores_mouse(true);
        peek.surface.set_hover(None, None);
        peek.surface.set_slider_hover(None);
        let (widget, serial) = (peek.widget.clone(), peek.serial);
        let wait = match (animate, peek.island) {
            (false, _) => 0.0,
            (true, true) => crate::ui::settling(SHRINK.0, SHRINK.1),
            (true, false) => PEEK_ANIMATION + 0.02,
        };
        self.dirty = true;
        if self.popup.as_ref().is_some_and(|p| p.widget == widget && p.view.is_none()) {
            self.popup = None;
            self.with_slot(&widget, |w, cx| w.event(&Event::PopupClosed, cx));
        }
        self.with_slot(&widget, |w, cx| w.event(&Event::PeekClosed, cx));
        runtime::after(wait, move |app| {
            let Some(peek) = app.peek.as_mut().filter(|p| !p.open && p.serial == serial) else { return };
            // The pill shows and the peek hides in the same render, so in the same frame (see
            // `render_peek`): never a frame without either, nor with both, as two glasses one
            // over the other have a brighter rim. Its window goes once that's on screen.
            peek.hides_pill = false;
            app.instant = true;
            app.dirty = true;
            runtime::after(0.1, move |app| {
                if app.peek.as_ref().is_some_and(|p| !p.open && p.serial == serial) {
                    app.peek = None;
                    // As after a popup (see `close_popup`)
                    if app.popup.is_none() && app.closing.is_empty() {
                        crate::gfx::trim_cache(0);
                        release_memory();
                    }
                }
            });
        });
    }

    /// The peek goes at once, without shrinking first: a reload, a change of screens, another
    /// pill's, or nothing to show anymore. An island's popup goes with it.
    fn drop_peek(&mut self) {
        let Some(peek) = self.peek.take() else { return };
        if peek.hides_pill {
            self.instant = true;
            self.dirty = true;
        }
        if self.popup.as_ref().is_some_and(|p| p.widget == peek.widget && p.view.is_none()) {
            self.popup = None;
            self.with_slot(&peek.widget, |w, cx| w.event(&Event::PopupClosed, cx));
        }
        if peek.open {
            self.with_slot(&peek.widget, |w, cx| w.event(&Event::PeekClosed, cx));
        }
    }

    /// Shows the notice of `widget` for a moment (see `Widget::notice`): its island grows by
    /// itself, or its pill, on the screen of the mouse if it's there, and goes back. Not while
    /// anything else of it is open, nor with the mouse on it.
    pub fn notice(&mut self, widget: &str) {
        if self.popup.as_ref().is_some_and(|p| p.widget == widget) || self.peek.as_ref().is_some_and(|p| p.widget == widget && p.open) {
            return;
        }
        // Where it's the island, or a pill in the bar (which grows down as with its peek), on the
        // screen of the mouse first
        let mouse = self.mouse_display();
        let shows = |b: &Bar| b.island.as_ref().is_some_and(|i| i.widget == widget) || (b.items.contains_key(widget) && b.forms.get(widget).is_some_and(|f| *f != Form::Hidden));
        let mut displays: Vec<u32> = self.bars.iter().filter(|b| shows(b)).map(|b| b.display.id).collect();
        displays.sort_by_key(|d| *d != mouse);
        let Some(&display) = displays.first() else {
            // In no bar itself: the island of another widget shows it, if that widget has it in
            // its own notice (`now_playing` has `whatsapp`'s)
            if let Some(host) = self.bars.iter().find_map(|b| b.island.as_ref().map(|i| i.widget.clone())).filter(|h| h != widget) {
                self.notice(&host);
            }
            return;
        };
        if self.hovered_pill.as_ref().is_some_and(|(d, w)| *d == display && w == widget) {
            return;
        }
        self.grow(widget, display, Stage::Notice);
        let Some(serial) = self.peek.as_ref().filter(|p| p.widget == widget && p.open && p.stage == Stage::Notice).map(|p| p.serial) else { return };
        runtime::after(NOTICE, move |app| {
            if app.peek.as_ref().is_some_and(|p| p.open && p.stage == Stage::Notice && p.serial == serial) {
                app.collapse_peek();
            }
        });
    }

    /// Draws the peek as it is now, grown or going back, and fits its window to it. False when
    /// it has nothing to show anymore.
    fn render_peek(&mut self, animate: bool) -> bool {
        let Some(peek) = &self.peek else { return false };
        // An island's window keeps its room: it may still be shrinking inside
        let room = peek.island.then_some(peek.room);
        let Some((mut tree, frame, shape, room)) = self.peek_tree(&peek.widget, peek.display, peek.open.then_some(peek.stage), peek.stage, room) else { return false };
        // Handed back to the pill in the bar, which shows in this same render: hidden at once,
        // and its glass taken away, as a glass at alpha 0 still shows for a few frames
        let handed_back = !peek.open && !peek.hides_pill;
        if handed_back && let Some(card) = tree.children.first_mut() {
            card.style.opacity = 0.0;
            card.style.glass = false;
        }
        let animate = animate && !handed_back;
        let scale = self.bars.iter().find(|b| b.display.id == peek.display).map_or(2.0, |b| b.display.scale);
        let laid = Layout { scale }.place(&tree, 0.0, 0.0, frame.size.width, frame.size.height);
        let t = &self.theme;
        let Some(peek) = self.peek.as_mut() else { return false };
        if peek.frame != frame {
            peek.window.set_frame(frame);
            peek.frame = frame;
        }
        peek.shape = shape;
        peek.room = room;
        peek.surface.animate = animate;
        peek.surface.motion = animate;
        peek.surface.spring = peek.island.then_some(if peek.open { GROW } else { SHRINK });
        peek.surface.render(&tree, &laid);
        peek.window.set_dark(t.glass_dark);
        let mut glass = peek.surface.glass.clone();
        if peek.grown_glass {
            for g in &mut glass {
                g.rect = CGRect::new(CGPoint::new(0.0, 0.0), frame.size);
            }
        }
        peek.window.set_glass(&glass, t.clear_glass, animate && !peek.grown_glass);
        true
    }

    /// The peek of `widget` on `display` grown to `grown` (as the pill it starts from with none),
    /// the frame of its window (Cocoa coordinates), what in it is the peek (see `Peek::shape`) and
    /// where the window is over the bar (see `Peek::room`). An island's, in `room` if it has one
    /// already, or a pill's.
    fn peek_tree(&self, widget: &str, display: u32, grown: Option<Stage>, stage: Stage, room: Option<CGRect>) -> Option<(Node, CGRect, CGRect, CGRect)> {
        let bar = self.bars.iter().find(|b| b.display.id == display)?;
        if bar.island.as_ref().is_some_and(|i| i.widget == widget) {
            return self.island_tree(widget, display, grown, room);
        }
        // A pill's window is as big as what it grows to at `stage`, grown or not
        let (tree, frame) = self.pill_tree(widget, display, stage, grown.is_some())?;
        Some((tree, frame, CGRect::new(CGPoint::new(0.0, 0.0), frame.size), CGRect::ZERO))
    }

    /// The key of the pill of `widget` that grows at `stage` on `display`, when it's drawn there
    /// as several and says which (see `Widget::notice_part`).
    fn growing_part(&self, widget: &str, display: u32, stage: Stage) -> Option<String> {
        if stage != Stage::Notice {
            return None;
        }
        let bar = self.bars.iter().find(|b| b.display.id == display)?;
        let form = bar.forms.get(widget).copied().filter(|f| *f != Form::Hidden)?;
        let slot = self.slots.iter().find(|s| s.name == widget && s.failed.is_none())?;
        let rx = Rx::new(&slot.name, &self.theme, &bar.display, form, false);
        catch_unwind(AssertUnwindSafe(|| slot.widget.notice_part(&rx))).ok().flatten()
    }

    /// The pill as the bar has it, the island, or none if it isn't in the bar.
    fn drawn(bar: &Bar, widget: &str) -> Option<Node> {
        bar.peek_pill
            .clone()
            .filter(|n| n.key.as_deref() == Some(widget))
            .or_else(|| bar.tree.children.iter().flat_map(|g| &g.children).find(|n| n.key.as_deref() == Some(widget)).cloned())
    }

    /// The peek of a pill, `widget` on `display`, and the frame of its window (Cocoa
    /// coordinates): the pill as the bar has it, where it is, grown down when `open` to what the
    /// widget's `peek` shows, and wider if that is, as its popup lines up (see `side` below). The
    /// pill's look (glass, background, border) goes to a card that grows and clips what's in
    /// it; its content stays where it is. The window has the grown size from the start, so that
    /// only the layers and the glass move. None when the widget has nothing to show, or its pill
    /// isn't in the bar.
    fn pill_tree(&self, widget: &str, display: u32, stage: Stage, open: bool) -> Option<(Node, CGRect)> {
        let bar = self.bars.iter().find(|b| b.display.id == display)?;
        let form = bar.forms.get(widget).copied().filter(|f| *f != Form::Hidden)?;
        let item = bar.items.get(widget).copied()?;
        let pill = Self::drawn(bar, widget)?;
        let slot = self.slots.iter().find(|s| s.name == widget && s.failed.is_none())?;
        if !slot.widget.ready() {
            return None;
        }
        let d = &bar.display;
        let t = &self.theme;
        // One pill of several: that one alone, where it is in the widget's node
        let (mut pill, mut item) = (pill, item);
        if let Some(key) = self.growing_part(widget, display, stage)
            && let Some(n) = pill.children.iter().position(|c| c.key.as_deref() == Some(key.as_str()))
            && let Some(at) = (Layout { scale: d.scale }).place(&pill, 0.0, 0.0, item.size.width, item.size.height).children.get(n)
        {
            item = CGRect::new(CGPoint::new(item.origin.x + at.x, item.origin.y + at.y), CGSize::new(at.w, at.h));
            pill = pill.children.swap_remove(n);
        }
        let rx = Rx::new(&slot.name, t, d, form, false);
        // Under the mouse its peek; by itself, for a moment, its notice. Its popup is a window
        // of its own
        let content = catch_unwind(AssertUnwindSafe(|| match stage {
            Stage::Peek => slot.widget.peek(&rx),
            Stage::Notice => slot.widget.notice(&rx),
            Stage::Popup => None,
        }));
        let mut content = content.ok().flatten()?;
        content.normalize();
        // As its popup does; the center group beside the notch is at the inner end of a side, and
        // grows into the room it found there, not over that side's pills; the same off the middle
        let side = match (slot.side, bar.center, bar.lean) {
            (Side::Center, Some((side, _)), _) | (Side::Center, None, Some(side)) => side,
            (side, ..) => side,
        };

        let layout = Layout { scale: d.scale };
        let (pill_w, pill_h) = (item.size.width, item.size.height);
        let (content_w, content_h) = layout.intrinsic(&content, None);
        let (w, h) = (pill_w.max(content_w).ceil(), (pill_h + content_h).ceil());
        let bar_frame = bar.window.panel.frame();
        let pill_x = bar_frame.origin.x + item.origin.x;
        let top = bar_frame.origin.y + bar_frame.size.height - item.origin.y;
        let x = match side {
            Side::Left => pill_x,
            Side::Right => pill_x + pill_w - w,
            Side::Center => pill_x + ((pill_w - w) / 2.0).round(),
        };
        let margin = self.config.bar.margin;
        let (min_x, max_x) = (d.frame.origin.x + margin, d.frame.origin.x + d.frame.size.width - margin - w);
        let x = x.clamp(min_x, max_x.max(min_x));
        let frame = CGRect::new(CGPoint::new(x, top - h), CGSize::new(w, h));
        let px = pill_x - x;

        let mut look = pill.style.clone();
        // One drawn without a pill of its own (a dot) grows into one: the card has the pill's look
        // from the start, as its glass can't come later
        if !look.glass && look.background.is_none() {
            let own = rx.pill(Vec::new()).style;
            (look.glass, look.background, look.border) = (own.glass, own.background, own.border);
        }
        let mut row = pill;
        row.key = Some("pill".into());
        row.style.glass = false;
        row.style.background = None;
        row.style.border = None;
        row.style.opacity = 1.0;
        row.style.width = Some(pill_w);
        row.style.height = Some(pill_h);
        // A line along the bottom of the pill would cross the card grown: it fades as it grows
        if open {
            row.style.trace = None;
        }
        let (card_x, card_w, card_h) = if open { (0.0, w, h) } else { (px, pill_w, pill_h) };
        let mut card = Node::default().key("card").size(card_w, card_h).at(card_x, 0.0).radius(look.radius).opacity(look.opacity).clip();
        // Grown, it stays the pill it was: the same glass and veil
        card.style.glass = look.glass;
        card.style.border = look.border;
        card.style.background = look.background;
        card.children.push(row.at(px - card_x, 0.0));
        if open {
            content.key = Some("peek".into());
            content.style.width = Some(w);
            card.children.push(content.at(0.0, pill_h));
        }
        let mut tree = Node::default().key("peek").size(w, h).push(card);
        tree.normalize();
        Some((tree, frame))
    }

    /// How far the island of `widget` on `display` reaches grown to `grown` (as it is in the bar
    /// with none): its body from `x0` to `x1` (bar coordinates, without the curves at the top) and
    /// `h` high, and what the widget shows there (its peek, popup or notice), centered on the
    /// notch under the island. One that hangs in the bar grows around its middle, or away from the
    /// side it leans against, as a pill there. None when the widget has nothing to show there, or
    /// isn't an island.
    fn island_stage(&self, widget: &str, display: u32, grown: Option<Stage>) -> Option<(f64, f64, f64, Option<Node>)> {
        let bar = self.bars.iter().find(|b| b.display.id == display)?;
        let place = bar.island.as_ref().filter(|i| i.widget == widget)?;
        let item = bar.items.get(widget).copied()?;
        let slot = self.slots.iter().find(|s| s.name == widget && s.failed.is_none())?;
        if !slot.widget.ready() {
            return None;
        }
        let d = &bar.display;
        let form = bar.forms.get(widget).copied().unwrap_or(Form::Full);
        let mut rx = Rx::new(&slot.name, &self.theme, d, form, grown == Some(Stage::Popup));
        rx.island = Some(place.room);
        let (mut x0, mut x1, mut h) = (place.x0, place.x1, item.size.height);
        let Some(stage) = grown else { return Some((x0, x1, h, None)) };
        let w = &slot.widget;
        let content = catch_unwind(AssertUnwindSafe(|| match stage {
            Stage::Peek => w.peek(&rx),
            Stage::Popup => w.popup(&rx),
            Stage::Notice => w.notice(&rx),
        }));
        let mut content = content.ok().flatten()?;
        content.normalize();
        let (cw, ch) = Layout { scale: d.scale }.intrinsic(&content, None);
        let (ear, margin) = (place.room.ear, self.config.bar.margin);
        if place.room.floating {
            let w = cw.max(x1 - x0 + 2.0 * FLOATING_SIDE).ceil();
            let x = grown_x(x0, x1, w, bar.lean).clamp(margin, (d.frame.size.width - margin - w).max(margin));
            return Some((x, x + w, h + FLOATING_TOP + ch.ceil(), Some(content)));
        }
        let half = (cw / 2.0).ceil();
        x0 = x0.min(place.middle - half).max(margin + ear);
        x1 = x1.max(place.middle + half).min(d.frame.size.width - margin - ear);
        h += ch.ceil();
        Some((x0, x1, h, Some(content)))
    }

    /// Where an island's window goes over the bar (bar coordinates) to have room for its shape
    /// from `x0` to `x1`, down to `h`, and for the spring to take it a little past that.
    fn island_reach(bar: &Bar, ear: f64, x0: f64, x1: f64, h: f64) -> CGRect {
        let (left, right) = ((x0 - ear - OVERSHOOT).max(0.0).floor(), (x1 + ear + OVERSHOOT).min(bar.display.frame.size.width).ceil());
        CGRect::new(CGPoint::new(left, 0.0), CGSize::new(right - left, (h + OVERSHOOT).max(bar.window.panel.frame().size.height).ceil()))
    }

    /// The window of the island of `widget` on `display`: room for all it grows to, its peek, its
    /// popup and its notice, from the start. A window that resizes shows its layers as they end
    /// up at once, without the spring.
    fn island_room(&self, widget: &str, display: u32) -> Option<CGRect> {
        let bar = self.bars.iter().find(|b| b.display.id == display)?;
        let ear = bar.island.as_ref()?.room.ear;
        let top = bar.items.get(widget)?.origin.y;
        [None, Some(Stage::Peek), Some(Stage::Popup), Some(Stage::Notice)]
            .into_iter()
            .filter_map(|stage| self.island_stage(widget, display, stage))
            .map(|(x0, x1, h, _)| Self::island_reach(bar, ear, x0, x1, top + h))
            .reduce(union)
    }

    /// The island of `widget` on `display` grown to `grown`, or at rest, in its window: over the
    /// bar from its top, at `room` if it has one already (see `island_room`), wider or taller if
    /// it needs more. In it the notch's shape: at rest the island's; grown, down to what the
    /// widget shows there, and over all of the island, round at the bottom. What the island shows
    /// stays where it is in the bar and what's under it shows as the shape grows, which is all
    /// that moves. One that hangs in the bar is the same from its own top, and as wide at rest as
    /// what it shows, with no notch to keep it apart: so what's at its ends goes with them as it
    /// grows. The window's frame (Cocoa coordinates), the shape in it (top-left origin) and
    /// its room come with it. None when the widget has nothing to show there, or isn't an island.
    fn island_tree(&self, widget: &str, display: u32, grown: Option<Stage>, room: Option<CGRect>) -> Option<(Node, CGRect, CGRect, CGRect)> {
        let bar = self.bars.iter().find(|b| b.display.id == display)?;
        let place = bar.island.as_ref().filter(|i| i.widget == widget)?;
        let item = bar.items.get(widget).copied()?;
        let node = Self::drawn(bar, widget)?;
        let (x0, x1, h, content) = self.island_stage(widget, display, grown)?;
        let ear = place.room.ear;
        let y = item.origin.y;
        let reach = Self::island_reach(bar, ear, x0, x1, y + h);
        let room = union(room.or_else(|| self.island_room(widget, display)).unwrap_or(reach), reach);
        let bar_frame = bar.window.panel.frame();
        let top = bar_frame.origin.y + bar_frame.size.height;
        let frame = CGRect::new(CGPoint::new(bar_frame.origin.x + room.origin.x, top - room.size.height), room.size);

        let radius = match grown {
            None => place.room.radius,
            Some(Stage::Popup) => ISLAND_POPUP_RADIUS,
            Some(_) => ISLAND_PEEK_RADIUS,
        };
        // In bar coordinates, as wide as the bar, where the window shows a part of it
        let width = bar.display.frame.size.width;
        let floating = place.room.floating;
        let mut shape = Node::default().key("island").size(width, room.size.height - y).at(-room.origin.x, y).background(BLACK).radius(radius);
        shape.style.notch = Some(Notch { ear, area: Some([x0 - ear, x1 - x0 + 2.0 * ear, h]), round: floating });
        let mut top = node;
        top.key = Some("top".into());
        top.layer = None;
        // A line along the bottom of the island would cross the shape grown, as a pill's: it fades
        // as it grows. At rest it's where the bar has it, past the curves this one doesn't have
        if grown.is_some() {
            top.style.trace = None;
        }
        top.style.radius += ear;
        top.style.notch = None;
        top.style.background = None;
        top.style.opacity = 1.0;
        top.style.width = Some(item.size.width);
        top.style.height = Some(item.size.height);
        let mut under = item.size.height;
        if floating && grown.is_some() {
            let w = x1 - x0 - 2.0 * FLOATING_SIDE;
            if let Some(between) = top.children.iter_mut().find(|c| c.key.as_deref() == Some("notch")) {
                between.style.width = Some((w - item.size.width).max(0.0));
            }
            top.style.width = Some(w);
            shape.children.push(top.at(x0 + FLOATING_SIDE, FLOATING_TOP));
            under += FLOATING_TOP;
        } else {
            shape.children.push(top.at(item.origin.x, 0.0));
        }
        // One key for what every stage shows, so that what two of them have in common (the
        // progress, the controls) moves from one to the other instead of fading
        if let Some(mut c) = content {
            c.key = Some("stage".into());
            c.style.width = Some(x1 - x0);
            shape.children.push(c.at(x0, under));
        }
        let mut tree = Node::default().key("peek").size(room.size.width, room.size.height).push(shape);
        tree.normalize();
        let on = CGRect::new(CGPoint::new(x0 - ear - room.origin.x, y), CGSize::new(x1 - x0 + 2.0 * ear, h));
        Some((tree, frame, on, room))
    }

    /// The process is about to end: the last state on disk, and the widgets dropped now, in order,
    /// rather than with the thread locals after exit, when what their drops use may be gone (a
    /// hot key's registry). Their helpers end, and `fn_keys` puts back the mode switched by hand.
    pub fn stop(&mut self) {
        self.cache.save();
        self.slots.clear();
    }

    pub fn quit(&mut self) {
        self.cache.save();
        objc2_app_kit::NSApplication::sharedApplication(self.mtm).terminate(None);
    }

    /// For `rustybar msg query`: the widgets and their state.
    pub fn describe(&self) -> String {
        let mut out = String::new();
        for s in &self.slots {
            let side = match s.side {
                Side::Left => "left",
                Side::Center => "center",
                Side::Right => "right",
            };
            let state = match (&s.failed, s.widget.ready()) {
                (Some(e), _) => format!("error: {e}"),
                (None, true) => "ready".into(),
                (None, false) => "loading".into(),
            };
            out.push_str(&format!("{:<16} {:<7} {}\n", s.name, side, state));
        }
        // Where each pill is on screen, top-left origin like CGEvent, for scripts and tests
        let main_h = self.bars.iter().find(|b| b.display.frame.origin.x == 0.0 && b.display.frame.origin.y == 0.0).map(|b| b.display.frame.size.height).unwrap_or(0.0);
        for b in &self.bars {
            let f = b.window.panel.frame();
            let mut items: Vec<_> = b.items.iter().collect();
            items.sort_by(|a, b| a.1.origin.x.total_cmp(&b.1.origin.x));
            for (k, r) in items {
                let x = f.origin.x + r.origin.x;
                let y = main_h - (f.origin.y + f.size.height) + r.origin.y;
                out.push_str(&format!("  {:<14} {:<16} {:.0},{:.0} {:.0}x{:.0}\n", b.display.name, k, x, y, r.size.width, r.size.height));
            }
            // The widgets that gave way, so that the sides don't overlap
            for (form, label) in [(Form::Slim, "slim"), (Form::Compact, "compact"), (Form::Hidden, "in ⋯")] {
                let names: Vec<&str> = self
                    .slots
                    .iter()
                    .filter(|s| b.forms.get(&s.name) == Some(&form) && !(form == Form::Hidden && s.side == Side::Center))
                    .map(|s| s.name.as_str())
                    .collect();
                if !names.is_empty() {
                    out.push_str(&format!("  {:<14} {:<16} {}\n", b.display.name, label, names.join(", ")));
                }
            }
            // Beside the notch, where the center group went
            if b.display.notch.is_some() && self.slots.iter().any(|s| s.side == Side::Center && b.forms.contains_key(&s.name)) {
                let place = match b.center {
                    Some((Side::Left, _)) => "on the left",
                    Some(_) => "on the right",
                    None => "hidden",
                };
                out.push_str(&format!("  {:<14} {:<16} {}\n", b.display.name, "center", place));
            }
            if let Some(i) = b.island.as_ref().filter(|i| i.room.floating) {
                out.push_str(&format!("  {:<14} {:<16} {} ({:.0} pt, in the bar)\n", b.display.name, "island", i.widget, i.x1 - i.x0));
            }
            // The widget drawn as an extension of the notch, and its wings
            if let (Some(i), Some((nl, nr))) = (&b.island, b.display.notch) {
                let (left, right) = (nl - i.x0 + i.room.ear, i.x1 + i.room.ear - nr);
                out.push_str(&format!("  {:<14} {:<16} {} ({left:.0} + {right:.0} pt beside the notch)\n", b.display.name, "island", i.widget));
            }
        }
        if let Some(p) = &self.peek {
            let stage = match (p.open, p.stage) {
                (false, _) => "going back",
                (true, Stage::Peek) => "grown",
                (true, Stage::Popup) => "grown into its popup",
                (true, Stage::Notice) => "grown with its notice",
            };
            out.push_str(&format!("peek: {} ({stage})\n", p.widget));
        }
        out.push_str(&format!("displays: {}\n", self.bars.iter().map(|b| format!("{} ({}x{}{})", b.display.name, b.display.frame.size.width, b.display.frame.size.height, if b.display.notch.is_some() { ", notch" } else { "" })).collect::<Vec<_>>().join(", ")));
        out
    }
}

/// The room of the island that hangs in a bar `bar` high, with pills `pill` high: a little taller
/// than they are, its ends half circles.
fn floating_island(bar: f64, pill: f64) -> Island {
    let height = (pill + FLOATING_TALLER).min(bar).max(1.0);
    Island { height, radius: height / 2.0, floating: true, ..Island::default() }
}

/// Where the island that hangs in the bar from `x0` to `x1` starts when it grows `w` wide: around
/// its middle, or with the end that's against a side's pills where it is, not over them.
fn grown_x(x0: f64, x1: f64, w: f64, lean: Option<Side>) -> f64 {
    match lean {
        Some(Side::Right) => x1 - w,
        Some(_) => x0,
        None => ((x0 + x1 - w) / 2.0).round(),
    }
}

/// The `⋯` pills: in place of the widgets of their side the bar has no room for, which are in their
/// popups. Not names a widget of `[layout]` would have.
const MORE_LEFT: &str = "⋯left";
const MORE_RIGHT: &str = "⋯right";

/// Where the center group goes on a screen with a notch: at the inner end of the left side, if it
/// fits there beside that side's widgets (`used`, in `room`), else of the right one; else the same
/// in its compact form (`compact_w`, none when it has no other); else nowhere. A better place than
/// the last one (`prev`) needs some room to spare, so that the group doesn't go back and forth when
/// its width or the sides' changes a little (a title, a number).
fn place_center(used: [f64; 2], room: [f64; 2], full_w: f64, compact_w: Option<f64>, gap: f64, prev: Option<(Side, Form)>) -> Option<(Side, Form)> {
    let mut places = vec![(Side::Left, Form::Full, full_w), (Side::Right, Form::Full, full_w)];
    if let Some(w) = compact_w {
        places.extend([(Side::Left, Form::Compact, w), (Side::Right, Form::Compact, w)]);
    }
    let last = prev.and_then(|p| places.iter().position(|&(side, form, _)| (side, form) == p)).unwrap_or(places.len());
    places
        .iter()
        .enumerate()
        .find(|&(k, &(side, _, w))| {
            let s = (side == Side::Right) as usize;
            let need = used[s] + if used[s] > 0.0 { gap } else { 0.0 } + w;
            need <= room[s] - if k < last { fit::SLACK } else { 0.0 }
        })
        .map(|(_, &(side, form, _))| (side, form))
}

/// Where the center group, `w` wide, goes on a screen without a notch, in the room the sides leave
/// it (`between`): in the middle, or as near to it as they let it.
fn center_x(width: f64, between: [f64; 2], w: f64) -> f64 {
    ((width - w) / 2.0).round().min((between[1] - w).floor()).max(between[0].ceil())
}

/// A tip under the node at `of` in a popup `w` × `h`, over it if there's no room below; on more
/// lines when long, and never out of the popup.
/// `p` is on the screen `frame`.
fn in_frame(frame: CGRect, p: CGPoint) -> bool {
    p.x >= frame.origin.x && p.x < frame.origin.x + frame.size.width && p.y >= frame.origin.y && p.y < frame.origin.y + frame.size.height
}

/// Where a window of `size` goes by `spot`, a text cursor or a field (all in Cocoa coordinates,
/// y up): over it, from its left edge, as far left as it must be to stay in `room`; under it with
/// no room over it, or when `prefer` says it was under it already and it still fits there (true:
/// over). True if over. Nowhere with no room on either side.
fn beside(spot: CGRect, size: CGSize, room: CGRect, prefer: Option<bool>) -> Option<(CGPoint, bool)> {
    const GAP: f64 = 6.0;
    let x = spot.origin.x.clamp(room.origin.x, (room.origin.x + room.size.width - size.width).max(room.origin.x)).round();
    let over = (spot.origin.y + spot.size.height + GAP).round();
    let under = (spot.origin.y - GAP - size.height).round();
    let fits = |side: bool| if side { over + size.height <= room.origin.y + room.size.height } else { under >= room.origin.y };
    let first = prefer.unwrap_or(true);
    let side = [first, !first].into_iter().find(|side| fits(*side))?;
    Some((CGPoint::new(x, if side { over } else { under }), side))
}

fn tip_node(t: &Theme, layout: &Layout, text: &str, of: CGRect, w: f64, h: f64) -> Node {
    let font = t.font_with(Weight::Medium, t.small_size);
    let width = TIP_WIDTH.min(w - 28.0);
    let lines: Vec<Node> = crate::ui::wrap(text, &font, width).into_iter().map(|line| Node::text(line, font.clone(), t.text)).collect();
    let mut node = Node::column(lines).gap(1.0).align(Align::Start).padding(4.0, 8.0, 4.0, 8.0).radius(6.0).background(t.base).border(1.0, t.overlay.faded(0.5)).key("tip");
    node.normalize();
    let (tw, th) = layout.intrinsic(&node, None);
    let x = (of.origin.x + (of.size.width - tw) / 2.0).clamp(6.0, (w - tw - 6.0).max(6.0));
    let below = of.origin.y + of.size.height + 4.0;
    let y = if below + th <= h - 4.0 { below } else { (of.origin.y - th - 4.0).max(4.0) };
    node.at(x.round(), y.round())
}

/// The smallest rectangle with both.
fn union(a: CGRect, b: CGRect) -> CGRect {
    let (x0, y0) = (a.origin.x.min(b.origin.x), a.origin.y.min(b.origin.y));
    let (x1, y1) = ((a.origin.x + a.size.width).max(b.origin.x + b.size.width), (a.origin.y + a.size.height).max(b.origin.y + b.size.height));
    CGRect::new(CGPoint::new(x0, y0), CGSize::new(x1 - x0, y1 - y0))
}

/// A node drawn as an island (see `Rx::island`).
fn is_island(node: &Node) -> bool {
    node.style.notch.is_some() && node.children.iter().any(|c| c.key.as_deref() == Some("notch"))
}

/// How far an island goes out of the notch on the left and on the right, its curves included.
fn wings(layout: &Layout, node: &Node) -> (f64, f64) {
    let side = |key: &str| node.children.iter().find(|c| c.key.as_deref() == Some(key)).map_or(0.0, |c| layout.intrinsic(c, None).0);
    let ear = node.style.notch.map_or(0.0, |n| n.ear);
    (ear + side("left"), ear + side("right"))
}

/// The room beside the center group (see `App::widen`): `spare` when it's less than at the last
/// render (`prev`) or more by a few points, else `prev`.
fn steady_spare(prev: f64, spare: f64) -> f64 {
    const STEADY: f64 = 8.0;
    if (prev..prev + STEADY).contains(&spare) { prev } else { spare.max(0.0).floor() }
}

fn more_name(side: Side) -> &'static str {
    if side == Side::Left { MORE_LEFT } else { MORE_RIGHT }
}

fn more_side(name: &str) -> Option<Side> {
    match name {
        MORE_LEFT => Some(Side::Left),
        MORE_RIGHT => Some(Side::Right),
        _ => None,
    }
}

fn skeleton_pill(rx: &Rx) -> Node {
    let t = rx.theme;
    rx.pill(vec![Node::new(Kind::Skeleton).size(44.0, 10.0).radius(5.0).background(t.surface)])
}

fn error_pill(rx: &Rx, err: &str) -> Node {
    let t = rx.theme;
    let _ = err;
    rx.pill(vec![
        Node::symbol("exclamationmark.triangle.fill", t.icon_size, Weight::Semibold, t.red),
        Node::text(rx.name, t.font(), t.red),
    ])
    .click(rx.toggle_popup())
}

fn config_error_pill(t: &Theme, err: &str) -> Node {
    Node::row(vec![
        Node::symbol("exclamationmark.triangle.fill", t.icon_size, Weight::Semibold, t.base),
        Node::text(err, t.font(), t.base).max_width(600.0),
    ])
    .key("config-error")
    .height(t.pill_height)
    .padding(0.0, t.pill_padding, 0.0, t.pill_padding)
    .gap(6.0)
    .background(t.red)
    .radius(t.pill_radius)
    .click(Action::Open(config::config_path().display().to_string()))
}

/// Gives the free pages of every malloc zone back to macOS.
fn release_memory() {
    unsafe extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut libc::c_void, goal: usize) -> usize;
    }
    // A null zone is all of them, and a goal of 0 as much as they can
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
}

#[allow(dead_code)]
fn _strings() -> &'static objc2_foundation::NSString {
    ns_string!("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_room_beside_the_center_takes_a_side_that_shrinks_a_little_only_later() {
        // A side that grows takes the room at once, even by a point
        assert_eq!(steady_spare(100.0, 98.6), 98.0);
        // One that shrinks back a little leaves it as it was, until it's a few points
        assert_eq!(steady_spare(98.0, 100.0), 98.0);
        assert_eq!(steady_spare(98.0, 112.0), 112.0);
        // None at all, never less
        assert_eq!(steady_spare(0.0, -20.0), 0.0);
    }

    #[test]
    fn the_island_in_the_bar_is_a_capsule_a_little_taller_than_the_pills() {
        let i = floating_island(40.0, 28.0);
        assert!(i.floating);
        assert_eq!((i.height, i.radius, i.notch, i.ear), (32.0, 16.0, 0.0, 0.0));
        assert_eq!(i.art(), 22.0);
        // Never taller than the bar
        assert_eq!(floating_island(30.0, 28.0).height, 30.0);
    }

    #[test]
    fn the_island_in_the_bar_grows_away_from_the_pills_beside_it() {
        assert_eq!(grown_x(900.0, 1020.0, 300.0, None), 810.0);
        assert_eq!(grown_x(900.0, 1020.0, 300.0, Some(Side::Right)), 720.0);
        assert_eq!(grown_x(900.0, 1020.0, 300.0, Some(Side::Left)), 900.0);
    }

    #[test]
    fn the_hints_go_over_the_cursor_or_under_it_or_nowhere() {
        let rect = |x: f64, y: f64, w: f64, h: f64| CGRect::new(CGPoint::new(x, y), CGSize::new(w, h));
        let room = rect(8.0, 8.0, 2544.0, 1380.0);
        let size = CGSize::new(500.0, 179.0);
        // Over it, from its left
        assert_eq!(beside(rect(1000.0, 500.0, 0.0, 19.0), size, room, None), Some((CGPoint::new(1000.0, 525.0), true)));
        // Near the right edge of the screen: as far left as it takes
        assert_eq!(beside(rect(2400.0, 500.0, 0.0, 19.0), size, room, None), Some((CGPoint::new(2052.0, 525.0), true)));
        // Near the top: under it
        assert_eq!(beside(rect(1000.0, 1300.0, 0.0, 19.0), size, room, None), Some((CGPoint::new(1000.0, 1115.0), false)));
        // Shorter after a key, it would fit over the cursor: it stays under it, where it was
        let short = CGSize::new(309.0, 60.0);
        assert_eq!(beside(rect(1000.0, 1300.0, 0.0, 19.0), short, room, None).map(|(_, over)| over), Some(true));
        assert_eq!(beside(rect(1000.0, 1300.0, 0.0, 19.0), short, room, Some(false)), Some((CGPoint::new(1000.0, 1234.0), false)));
        // Back to a size that doesn't fit where it was: the other side
        assert_eq!(beside(rect(1000.0, 100.0, 0.0, 19.0), size, room, Some(false)).map(|(_, over)| over), Some(true));
        // A screen with room for it on neither side
        assert_eq!(beside(rect(100.0, 150.0, 0.0, 19.0), size, rect(8.0, 8.0, 800.0, 300.0), None), None);
    }

    #[test]
    fn the_center_goes_left_then_right_then_compact_then_nowhere() {
        // 100 wide, 60 compact, with a gap of 8, beside sides of 300 and 200; from hidden, so with
        // room to spare
        let place = |room: [f64; 2]| place_center([300.0, 200.0], room.map(|r| r + fit::SLACK), 100.0, Some(60.0), 8.0, None);
        assert_eq!(place([408.0, 308.0]), Some((Side::Left, Form::Full)));
        assert_eq!(place([407.0, 308.0]), Some((Side::Right, Form::Full)));
        assert_eq!(place([407.0, 307.0]), Some((Side::Left, Form::Compact)));
        assert_eq!(place([367.0, 268.0]), Some((Side::Right, Form::Compact)));
        assert_eq!(place([367.0, 267.0]), None);
        // An empty side has no gap to leave
        assert_eq!(place_center([0.0, 0.0], [100.0, 0.0], 100.0, None, 8.0, Some((Side::Left, Form::Full))), Some((Side::Left, Form::Full)));
    }

    #[test]
    fn the_center_leaves_the_middle_only_for_a_side_that_needs_it() {
        // 200 wide on a bar 1000 wide: in the middle while the sides leave it there
        assert_eq!(center_x(1000.0, [100.0, 900.0], 200.0), 400.0);
        assert_eq!(center_x(1000.0, [400.0, 600.0], 200.0), 400.0);
        // A wide right side pushes it left, a wide left one right, as far as they need
        assert_eq!(center_x(1000.0, [100.0, 550.5], 200.0), 350.0);
        assert_eq!(center_x(1000.0, [520.2, 900.0], 200.0), 521.0);
        // No room: clear of the left side at least
        assert_eq!(center_x(1000.0, [500.0, 600.0], 200.0), 500.0);
    }

    #[test]
    fn the_center_moves_back_only_with_room_to_spare() {
        let place = |left: f64, prev| place_center([300.0, 0.0], [left, 400.0], 100.0, None, 8.0, prev);
        // On the right since the left had no room: it stays there with just enough on the left
        assert_eq!(place(410.0, Some((Side::Right, Form::Full))), Some((Side::Right, Form::Full)));
        assert_eq!(place(408.0 + fit::SLACK, Some((Side::Right, Form::Full))), Some((Side::Left, Form::Full)));
        // On the left, it stays while it fits at all
        assert_eq!(place(408.0, Some((Side::Left, Form::Full))), Some((Side::Left, Form::Full)));
        // Hidden: back only with room to spare too
        let hidden = |left: f64| place_center([300.0, 300.0], [left, 400.0], 100.0, None, 8.0, None);
        assert_eq!(hidden(410.0), None);
        assert_eq!(hidden(408.0 + fit::SLACK), Some((Side::Left, Form::Full)));
    }
}

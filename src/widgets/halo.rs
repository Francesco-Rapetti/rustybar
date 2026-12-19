//! `halo`: what Halo, the app of the house, has going on live, in the notch or in a pill in the
//! middle of a screen without one. Halo is sandboxed, so it can't run `rustybar msg` nor reach the
//! socket: it posts its state as a distributed notification (`FROM_HALO`), the JSON in the
//! notification's object (a sandboxed app's `userInfo` is dropped), and the buttons go back the
//! same way (`TO_HALO`). Halo describes each thing (a symbol, a label, a time, a line, a picture,
//! buttons) and the bar draws it in its own style, so the bar knows nothing of the house.
//!
//! As the user chose from the mockups:
//!
//! - at rest the first thing, the most urgent, as an island: left of the notch its symbol and
//!   label, right of it its time and `+1` for the others, and a line along the bottom as long as
//!   how far it has got; the same in a pill without a notch;
//! - while something plays, the music keeps the notch and Halo's first thing is a mark in its
//!   island; an urgent one (the intercom ringing, the door open) takes the notch instead, and the
//!   music is a mark in Halo's island (see `holds_notch`), as with `deck`;
//! - a thing that is `open` (the intercom ringing) opens the popup by itself, with its picture and
//!   buttons, until it isn't anymore;
//! - under the mouse a row for each thing, with its time, its line and its first button; a click
//!   opens the whole card of one, the others in rows under it, and Open Halo;
//! - something that just ended grows the island (or the pill) for a moment, with a summary.
//!
//! Put it after `now_playing` and `deck` in the center group.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::{AnyThread, MainThreadMarker};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSRunningApplication, NSWorkspace, NSWorkspaceApplicationKey, NSWorkspaceDidTerminateApplicationNotification};
use objc2_foundation::{NSData, NSDataBase64DecodingOptions, NSDistributedNotificationCenter, NSNotification, NSObjectProtocol, NSString};
use serde::Deserialize;

use super::{Cx, Event, Island, Rx, Widget};
use crate::config::Options;
use crate::gfx::{Rgba, Weight};
use crate::i18n::t;
use crate::runtime::Listener;
use crate::theme::Theme;
use crate::time;
use crate::ui::{Action, Align, Along, Justify, Kind, Node, Trace, wrap};

/// Halo's state, posted by Halo each time it changes and when the bar says hello.
pub const FROM_HALO: &str = "com.francescorapetti.halo.live";
/// What the bar tells Halo: hello, bye, and the buttons pressed.
pub const TO_HALO: &str = "io.github.francesco-rapetti.rustybar.halo";
/// Halo's bundle: when it quits (or a test build, `com.francescorapetti.halo.<something>`), what it
/// showed goes.
const HALO_BUNDLE: &str = "com.francescorapetti.halo";
/// The version of the format the bar reads.
const VERSION: u32 = 1;

/// How wide the popup and the peek are, on the island and under a pill.
const WIDTH: f64 = 340.0;
/// The tallest a print's model or the robot's map gets in the card (the intercom's photo is not limited).
const PREVIEW: f64 = 170.0;
/// How long a notice can still show in another widget's island after it came.
const FRESH: f64 = 4.0;

/// Halo's state, as it posts it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct State {
    pub version: u32,
    /// The account's color, `#rrggbb`: the accent of what Halo shows.
    pub accent: String,
    /// The most urgent first.
    pub items: Vec<Item>,
    /// Something that just happened: a new `id` grows the island for a moment.
    pub notice: Option<Notice>,
    /// Halo doesn't know yet whether a bar shows it (it started after the bar's hello): the bar
    /// answers with a hello.
    pub ask: bool,
}

/// One thing going on.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Item {
    pub id: String,
    /// Takes the notch from the music and the deck.
    pub urgent: bool,
    /// Opens the popup by itself, with this card, as long as it's true.
    pub open: bool,
    /// An SF Symbol, and its color: `accent` (the default), `yellow`, `green`, `red`, `peach`,
    /// `subtext`.
    pub symbol: String,
    pub tint: String,
    /// In the bar and in the rows: "Citofono", "Supporto cuffie".
    pub label: String,
    /// The card's title, the label without one: "Suonano al citofono".
    pub title: String,
    /// Over the title, small: "Citofono · Ingresso".
    pub caption: String,
    /// Under the title; `{time}` becomes the time as the bar shows it: "Suona da {time}".
    pub text: String,
    /// The time without `since` or `until`: "1 h 12", "45%", "12/40".
    pub short: String,
    /// The time counts up from this (ms since 1970): "0:12".
    pub since: Option<f64>,
    /// The time counts down to this (ms): "0:09"; with `from`, the line goes with it.
    pub until: Option<f64>,
    pub from: Option<f64>,
    /// How far it has got, 0..1: the line.
    pub progress: Option<f64>,
    pub paused: bool,
    pub done: bool,
    /// A picture, base64 (JPEG or PNG): the photo of the intercom, as wide as the card.
    pub photo: String,
    /// The model being printed, the map of the robot.
    pub preview: String,
    pub buttons: Vec<Button>,
    /// Made-up data only: files instead of `photo` and `preview`.
    pub photo_file: String,
    pub preview_file: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub struct Button {
    /// Sent back to Halo as it is.
    pub action: String,
    pub label: String,
    pub symbol: String,
    /// `primary` (the accent), `plain`, `red`, `green`; `small`, a small one over the others (the intercom's Silence).
    pub style: String,
    pub enabled: bool,
}

impl Default for Button {
    fn default() -> Self {
        Button { action: String::new(), label: String::new(), symbol: String::new(), style: String::new(), enabled: true }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Notice {
    pub id: String,
    pub symbol: String,
    pub tint: String,
    pub title: String,
    pub text: String,
}

/// What the island of another widget shows of Halo (see `island_mark`, `guest_notice`), with the
/// generation of the widget that says it.
#[derive(Clone, Default)]
struct Shared {
    generation: u64,
    holds: bool,
    accent: Option<Rgba>,
    first: Option<Item>,
    more: usize,
    notice: Option<(Notice, f64)>,
}

thread_local! {
    static SHARED: RefCell<Shared> = RefCell::new(Shared::default());
}

fn shared() -> Option<Shared> {
    SHARED.with_borrow(|s| (s.generation == crate::app::current_gen()).then(|| s.clone()))
}

/// Halo has something urgent (the intercom): `now_playing` and `deck` leave it the notch.
pub fn holds_notch() -> bool {
    shared().is_some_and(|s| s.holds)
}

/// Halo's first thing in the island of another widget, right of the notch: its symbol and its
/// time; a click opens Halo's popup.
pub fn island_mark(th: &Theme) -> Option<Node> {
    let s = shared().filter(|s| !s.holds)?;
    let item = s.first?;
    let accent = s.accent.unwrap_or(th.primary);
    let mut row = vec![Node::symbol(&item.symbol, 12.0, Weight::Semibold, tint(th, accent, &item.tint)).key("symbol")];
    let time = clock(&item, time::now());
    if !time.is_empty() {
        row.push(Node::text(time, th.font_with(Weight::Semibold, 12.0), th.text).key("time"));
    }
    if s.more > 0 {
        row.push(Node::text(format!("+{}", s.more), th.font_with(Weight::Bold, 10.0), th.subtext).key("more"));
    }
    Some(Node::row(row).key("halo-mark").gap(4.0).align(Align::Center).padding(1.0, 4.0, 1.0, 4.0).radius(6.0).click(Action::Popup { widget: "halo".into() }).hover(th.highlight))
}

/// What just ended, for the island of another widget to grow with, while Halo has no island of
/// its own there.
pub fn guest_notice(rx: &Rx) -> Option<Node> {
    let s = shared()?;
    let (notice, at) = s.notice?;
    if time::now() - at > FRESH {
        return None;
    }
    let accent = s.accent.unwrap_or(rx.theme.primary);
    let theme = rx.theme.notch(Some((accent, crate::ui::ink(accent))));
    Some(notice_node(&theme, accent, &notice).padding(4.0, 14.0, 12.0, 14.0).min_width(WIDTH))
}

/// The color of a thing's symbol.
fn tint(th: &Theme, accent: Rgba, name: &str) -> Rgba {
    match name {
        "yellow" => th.yellow,
        "green" => th.green,
        "red" => th.red,
        "peach" => th.peach,
        "subtext" => th.subtext,
        _ => accent,
    }
}

/// The time of a thing as the bar shows it: counting up from `since`, down to `until`, or its
/// `short` text.
fn clock(item: &Item, now: f64) -> String {
    let secs = match (item.since, item.until) {
        (Some(since), _) => now - since / 1000.0,
        (None, Some(until)) => until / 1000.0 - now,
        _ => return item.short.clone(),
    };
    let s = secs.max(0.0).floor() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// How far a thing has got, for its line: its `progress`, or what's left of a countdown.
fn fraction(item: &Item, now: f64) -> Option<f64> {
    if item.done {
        return None;
    }
    if let Some(p) = item.progress {
        return Some(p.clamp(0.0, 1.0));
    }
    let (from, until) = (item.from?, item.until?);
    (until > from).then(|| ((until / 1000.0 - now) / ((until - from) / 1000.0)).clamp(0.0, 1.0))
}

/// The text with `{time}` filled in.
fn fill(text: &str, item: &Item, now: f64) -> String {
    if text.contains("{time}") { text.replace("{time}", &clock(item, now)) } else { text.to_string() }
}

/// The symbol and the two lines of a notice.
fn notice_node(th: &Theme, accent: Rgba, n: &Notice) -> Node {
    let mut lines = vec![Node::text(&n.title, th.font_with(Weight::Semibold, th.font_size + 1.0), th.text).max_width(WIDTH - 70.0).key("title")];
    if !n.text.is_empty() {
        lines.push(Node::text(&n.text, th.font(), th.subtext).max_width(WIDTH - 70.0).key("text"));
    }
    Node::row(vec![
        Node::row(vec![Node::symbol(&n.symbol, 18.0, Weight::Semibold, tint(th, accent, &n.tint)).key("s")]).size(34.0, 34.0).justify(Justify::Center).align(Align::Center).key("symbol"),
        Node::column(lines).gap(1.0).key("lines"),
    ])
    .gap(10.0)
    .align(Align::Center)
    .key(format!("notice:{}", n.id))
}

/// Writes a base64 picture to the cache, once, and gives its path.
fn picture(dir: &std::path::Path, base64: &str) -> Option<String> {
    // FNV-1a of the text: the same picture has the same file
    let hash = base64.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    let path = dir.join(format!("{hash:016x}.img"));
    if !path.exists() {
        let data = NSData::initWithBase64EncodedString_options(NSData::alloc(), &NSString::from_str(base64), NSDataBase64DecodingOptions::IgnoreUnknownCharacters)?;
        let _ = std::fs::create_dir_all(dir);
        if !data.writeToFile_atomically(&NSString::from_str(&path.to_string_lossy()), true) {
            return None;
        }
    }
    Some(path.to_string_lossy().into_owned())
}

/// Tells Halo something: `hello`, `bye`, or an action.
fn post(message: serde_json::Value) {
    let center = NSDistributedNotificationCenter::defaultCenter();
    let text = NSString::from_str(&message.to_string());
    unsafe { center.postNotificationName_object_userInfo_deliverImmediately(&NSString::from_str(TO_HALO), Some(&text), None, true) };
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Mock {
    /// The made-up states by name, for `msg trigger halo state=<name>`; times as seconds ago
    /// (`since`) or ahead (`until`, `from` ago).
    states: HashMap<String, State>,
    start: String,
}

pub struct Halo {
    notch: bool,
    hover: bool,
    mock: Option<Mock>,
    state: State,
    /// The pictures of each thing, written to the cache: (photo, preview).
    pictures: HashMap<String, (Option<String>, Option<String>)>,
    /// The thing whose card the popup shows (the first, without one).
    selected: Option<String>,
    /// The thing that opened the popup by itself (see `Item::open`): it doesn't again, once closed.
    opened: Option<String>,
    noticed: Option<String>,
    /// The ticks that redraw the times while one counts: a newer chain stops the older.
    ticks: u64,
    ticking: bool,
    listener: Option<Listener>,
    quits: Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

impl Halo {
    pub fn new(options: &Options) -> Halo {
        Halo {
            notch: options.bool("notch").unwrap_or(true),
            hover: options.bool("hover").unwrap_or(true),
            mock: crate::mock::load::<Mock>("halo"),
            state: State::default(),
            pictures: HashMap::new(),
            selected: None,
            opened: None,
            noticed: None,
            ticks: 0,
            ticking: false,
            listener: None,
            quits: None,
        }
    }

    fn dir() -> PathBuf {
        crate::config::home().join("Library/Caches/rustybar/halo")
    }

    fn accent(&self) -> Option<Rgba> {
        Rgba::parse(&self.state.accent)
    }

    /// The notch's black with Halo's accent, or the bar's colors with it under a pill.
    fn theme(&self, rx: &Rx, island: bool) -> Theme {
        let accent = self.accent().unwrap_or(rx.theme.primary);
        if island {
            rx.theme.notch(Some((accent, crate::ui::ink(accent))))
        } else {
            let mut t = rx.theme.clone();
            (t.primary, t.on_primary) = (accent, crate::ui::ink(accent));
            t
        }
    }

    fn item(&self, id: &str) -> Option<&Item> {
        self.state.items.iter().find(|i| i.id == id)
    }

    /// A new state from Halo (or from the made-up data).
    fn received(&mut self, mut state: State, cx: &mut Cx) {
        if state.ask && self.mock.is_none() {
            post(serde_json::json!({ "type": "hello", "version": VERSION }));
        }
        if state.version > VERSION {
            crate::log(&format!("halo: format {} is newer than {VERSION}: read as far as it goes", state.version));
        }
        // The pictures to files, and the ones no thing shows anymore away
        let dir = Self::dir();
        let mut pictures = HashMap::new();
        for item in &mut state.items {
            let photo = if !item.photo_file.is_empty() { Some(item.photo_file.clone()) } else if item.photo.is_empty() { None } else { picture(&dir, &item.photo) };
            let preview = if !item.preview_file.is_empty() { Some(item.preview_file.clone()) } else if item.preview.is_empty() { None } else { picture(&dir, &item.preview) };
            // Kept as files: the text needn't stay in memory
            item.photo.clear();
            item.preview.clear();
            pictures.insert(item.id.clone(), (photo, preview));
        }
        let kept: HashSet<String> = pictures.values().flat_map(|(a, b)| [a.clone(), b.clone()]).flatten().collect();
        if let Ok(files) = std::fs::read_dir(&dir) {
            for f in files.flatten() {
                if !kept.contains(&*f.path().to_string_lossy()) {
                    let _ = std::fs::remove_file(f.path());
                }
            }
        }
        self.pictures = pictures;
        let notice = state.notice.clone().filter(|n| !n.id.is_empty() && self.noticed.as_deref() != Some(&n.id));
        self.state = state;
        if self.selected.as_deref().is_some_and(|id| self.item(id).is_none()) {
            self.selected = None;
        }
        // The intercom ringing opens the popup with its card, until it stops
        match self.state.items.iter().find(|i| i.open).map(|i| i.id.clone()) {
            Some(id) if self.opened.as_deref() != Some(&id) => {
                self.opened = Some(id.clone());
                self.selected = Some(id);
                cx.open_popup();
            }
            Some(_) => {}
            None => {
                if self.opened.take().is_some() && cx.popup_open {
                    cx.close_popup();
                }
            }
        }
        self.publish(cx);
        if let Some(n) = notice {
            self.noticed = Some(n.id.clone());
            SHARED.with_borrow_mut(|s| s.notice = Some((n, time::now())));
            cx.notice();
        }
        self.tick(cx);
        cx.redraw();
    }

    /// Tells the island of the music and of the deck what Halo has.
    fn publish(&self, cx: &mut Cx) {
        let first = self.state.items.first().cloned();
        SHARED.with_borrow_mut(|s| {
            let notice = if s.generation == cx.generation { s.notice.take() } else { None };
            *s = Shared {
                generation: cx.generation,
                holds: self.notch && first.as_ref().is_some_and(|i| i.urgent),
                accent: self.accent(),
                more: self.state.items.len().saturating_sub(1),
                first,
                notice,
            };
        });
    }

    /// Redraws every second while a time counts, in the bar or in the popup.
    fn tick(&mut self, cx: &mut Cx) {
        let counts = self.state.items.iter().any(|i| i.since.is_some() || i.until.is_some());
        if !counts || self.ticking {
            return;
        }
        self.ticking = true;
        self.ticks += 1;
        let serial = self.ticks;
        cx.after::<Halo>(1.0, move |w, cx| w.ticked(serial, cx));
    }

    fn ticked(&mut self, serial: u64, cx: &mut Cx) {
        if serial != self.ticks {
            return;
        }
        self.ticking = false;
        cx.redraw();
        self.tick(cx);
    }

    /// Halo's state, cleared: Halo quit, or the made-up data said none.
    fn clear(&mut self, cx: &mut Cx) {
        self.received(State::default(), cx);
    }

    fn pretend(&mut self, name: &str, cx: &mut Cx) {
        let Some(mut state) = self.mock.as_ref().and_then(|m| m.states.get(name)).cloned() else {
            return self.clear(cx);
        };
        let now = time::now() * 1000.0;
        let dir = std::env::var_os("RUSTYBAR_MOCK").map(PathBuf::from).unwrap_or_default();
        let file = |f: &mut String| {
            if !f.is_empty() && !f.starts_with('/') {
                *f = dir.join(&*f).to_string_lossy().into_owned();
            }
        };
        for item in &mut state.items {
            item.since = item.since.map(|s| now - s * 1000.0);
            item.until = item.until.map(|u| now + u * 1000.0);
            item.from = item.from.map(|f| now - f * 1000.0);
            file(&mut item.photo_file);
            file(&mut item.preview_file);
        }
        if let Some(n) = &mut state.notice {
            n.id = format!("{}-{now}", n.id);
        }
        self.received(state, cx);
    }

    // ---- drawing ------------------------------------------------------------------------------

    /// The first thing's symbol and label, cut to `room`.
    fn label_nodes(&self, th: &Theme, accent: Rgba, item: &Item, size: f64, room: Option<f64>) -> Vec<Node> {
        let mut nodes = vec![Node::symbol(&item.symbol, size, Weight::Semibold, tint(th, accent, &item.tint)).opacity(if item.paused { 0.6 } else { 1.0 }).key("symbol")];
        if let Some(room) = room {
            nodes.push(Node::text(&item.label, th.font(), if item.paused { th.subtext } else { th.text }).max_width(room).key("label"));
        }
        nodes
    }

    /// The time and `+1`.
    fn time_nodes(&self, th: &Theme, item: &Item, now: f64) -> Vec<Node> {
        let mut nodes = Vec::new();
        let time = clock(item, now);
        if item.done {
            nodes.push(Node::symbol("checkmark.circle.fill", 12.0, Weight::Bold, th.green).key("done"));
        } else if !time.is_empty() {
            let font = th.font_with(Weight::Semibold, th.font_size);
            // A time that counts keeps its width as its digits change
            let least = if item.since.is_some() || item.until.is_some() { crate::gfx::measure_text(&time.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect::<String>(), &font).width.ceil() } else { 0.0 };
            nodes.push(Node::text(time, font, th.text).min_width(least).key("time"));
        }
        let more = self.state.items.len().saturating_sub(1);
        if more > 0 {
            nodes.push(Node::text(format!("+{more}"), th.font_with(Weight::Bold, 10.0), th.subtext).padding(1.0, 5.0, 1.0, 5.0).background(th.surface).radius(7.0).key("more"));
        }
        nodes
    }

    fn line(&self, th: &Theme, item: &Item, now: f64) -> Option<Trace> {
        let value = fraction(item, now)?;
        Some(Trace { value, at: now, rate: 0.0, along: Along::Bottom, width: 2.0, color: if item.paused { th.overlay } else { th.primary }, track: None })
    }

    /// At rest, around the notch: the first thing left of it, its time and the others right of it.
    fn island_bar(&self, rx: &Rx, island: Island) -> Node {
        let theme = self.theme(rx, true);
        let rx = &Rx { theme: &theme, ..*rx };
        let th = rx.theme;
        let item = &self.state.items[0];
        let now = time::now();
        let size = (island.height - 16.0).clamp(12.0, 18.0);
        let inset = ((island.height - size) / 2.0).round().max(8.0);
        let room = (!rx.compact).then(|| {
            let whole = crate::gfx::measure_text(&item.label, &th.font()).width.ceil();
            let least = whole.min(48.0);
            least + (whole - least).clamp(0.0, island.left.max(0.0))
        });
        let left = self.label_nodes(th, th.primary, item, size, room);
        let mut right = self.time_nodes(th, item, now);
        right.extend(super::fn_keys::island_mark(th));
        right.extend(super::whatsapp::island_mark(th));
        let music = super::now_playing::island_mark();
        let end = if music.is_some() { if island.floating { 5.0 } else { inset } } else { island.text_end(inset) };
        right.extend(music);
        let left = Node::row(left).gap(7.0).align(Align::Center).height(island.height).padding(0.0, 8.0, 0.0, inset).key("wing");
        let right = Node::row(right).gap(6.0).align(Align::Center).height(island.height).padding(0.0, end, 0.0, 8.0).key("wing");
        let node = rx.island(vec![left], vec![right]).click(rx.toggle_popup()).hover(Rgba::TRANSPARENT);
        match self.line(th, item, now) {
            Some(line) => rx.island_line(node, line),
            None => node,
        }
    }

    /// Without a notch: the same in a pill.
    fn pill(&self, rx: &Rx) -> Node {
        let theme = self.theme(rx, false);
        let rx = &Rx { theme: &theme, ..*rx };
        let th = rx.theme;
        let item = &self.state.items[0];
        let now = time::now();
        let room = (!rx.compact).then(|| 160.0 + rx.spare.clamp(0.0, 80.0));
        let mut children = self.label_nodes(th, th.primary, item, th.icon_size, room);
        children.extend(self.time_nodes(th, item, now));
        let mut pill = rx.pill(children).click(rx.toggle_popup());
        if let Some(line) = self.line(th, item, now) {
            pill = pill.trace(line);
        }
        if self.hover { pill.hover(Rgba::TRANSPARENT) } else { pill }
    }

    /// A row of the peek and of the popup: symbol, label, time, the line, and `button` on the
    /// right if given. A click shows its card.
    fn row(&self, rx: &Rx, item: &Item, now: f64, button: bool) -> Node {
        let th = rx.theme;
        let mut top = vec![Node::text(&item.label, th.font(), if item.paused { th.subtext } else { th.text }).max_width(WIDTH - 140.0).key("label"), Node::spacer()];
        if item.done {
            top.push(Node::symbol("checkmark.circle.fill", 12.0, Weight::Bold, th.green).key("done"));
        } else {
            top.push(Node::text(clock(item, now), th.font_with(Weight::Semibold, th.font_size), th.text).key("time"));
        }
        let mut lines = vec![Node::row(top).align(Align::Center).key("top")];
        if let Some(f) = fraction(item, now) {
            lines.push(Node::new(Kind::Progress { value: f, color: if item.paused { th.overlay } else { th.primary }, track: th.surface }).height(3.0).key("progress"));
        }
        let mut row = vec![
            Node::row(vec![Node::symbol(&item.symbol, 14.0, Weight::Semibold, tint(th, th.primary, &item.tint)).key("s")]).width(20.0).justify(Justify::Center).key("symbol"),
            Node::column(lines).gap(4.0).grow().key("lines"),
        ];
        if button && let Some(b) = item.buttons.first() {
            let mut round = Node::row(vec![Node::symbol(&b.symbol, 11.0, Weight::Bold, th.text).key("s")])
                .size(24.0, 24.0)
                .justify(Justify::Center)
                .align(Align::Center)
                .radius(12.0)
                .background(th.surface)
                .tip(b.label.clone())
                .key("button");
            if b.enabled {
                round = round.click(rx.action(&format!("do:{}:{}", item.id, b.action))).hover(th.highlight);
            } else {
                round = round.opacity(0.4);
            }
            row.push(round);
        }
        Node::row(row).gap(8.0).align(Align::Center).padding(4.0, 6.0, 4.0, 6.0).radius(th.row_radius).click(rx.action(&format!("select:{}", item.id))).hover(th.highlight).key(format!("row:{}", item.id))
    }

    /// The whole card of a thing: caption, title, text, picture, line and buttons.
    fn card(&self, rx: &Rx, item: &Item, now: f64) -> Node {
        let th = rx.theme;
        let width = WIDTH - 28.0;
        let mut column = Vec::new();
        let (photo, preview) = self.pictures.get(&item.id).cloned().unwrap_or_default();
        if let Some(path) = photo {
            // The intercom's camera: as wide as the card
            column.push(Node::image(path, width, 0.0, None).radius(14.0).key("picture"));
        } else if let Some(path) = preview {
            // A print's model or the robot's map: no taller than PREVIEW, centred
            let tall = crate::gfx::image_file(&path, width, 0.0, None, rx.display.scale).is_some_and(|b| b.height > PREVIEW);
            let image = if tall { Node::image(path, 0.0, PREVIEW, None) } else { Node::image(path, width, 0.0, None) };
            column.push(Node::row(vec![image.radius(14.0)]).justify(Justify::Center).key("picture"));
        }
        let mut lines = Vec::new();
        if !item.caption.is_empty() {
            lines.push(Node::text(&item.caption, th.small_font(), th.subtext).key("caption"));
        }
        let title = if item.title.is_empty() { &item.label } else { &item.title };
        let mut head = vec![Node::text(title, th.font_with(Weight::Semibold, th.font_size + 3.0), th.text).max_width(width - 70.0).key("title"), Node::spacer()];
        if !item.done && !item.short.is_empty() && item.since.is_none() && item.until.is_none() {
            head.push(Node::text(&item.short, th.font_with(Weight::Semibold, th.font_size), th.text).padding(3.0, 9.0, 3.0, 9.0).background(th.primary.faded(0.22)).radius(10.0).key("short"));
        }
        lines.push(Node::row(head).align(Align::Center).key("head"));
        if !item.text.is_empty() {
            // Up to three lines: a payslip's summary, the reserve's queue
            let font = th.font();
            let wrapped = wrap(&fill(&item.text, item, now), &font, width);
            let more = wrapped.len() > 3;
            for (i, mut line) in wrapped.into_iter().take(3).enumerate() {
                if more && i == 2 {
                    line.push('…');
                }
                lines.push(Node::text(line, font.clone(), th.subtext).max_width(width).key(format!("text-{i}")));
            }
        }
        column.push(Node::column(lines).gap(2.0).key("lines"));
        if let Some(f) = fraction(item, now) {
            column.push(Node::new(Kind::Progress { value: f, color: if item.paused { th.overlay } else { th.primary }, track: th.surface }).height(4.0).key("progress"));
        }
        // The small ones over the others, centred (the intercom's Silence); the others under a photo as wide as it,
        // side by side
        let (small, big): (Vec<&Button>, Vec<&Button>) = item.buttons.iter().partition(|b| b.style == "small");
        if !small.is_empty() {
            let row = small.into_iter().map(|b| button(rx, item, b, false)).collect();
            column.push(Node::row(row).gap(8.0).justify(Justify::Center).key("small"));
        }
        if !big.is_empty() {
            let wide = item.open || self.pictures.get(&item.id).is_some_and(|(p, _)| p.is_some());
            let row = big.into_iter().map(|b| button(rx, item, b, wide)).collect();
            column.push(Node::row(row).gap(8.0).key("buttons"));
        }
        Node::column(column).gap(10.0).key(format!("card:{}", item.id))
    }
}

/// `<id>:<action>` of a button back in two. Both can have colons (`citofono:<id>` with `apri`, `casa:<id>` with
/// `tasto:pausa`), so the id is the longest of the things shown that `rest` starts with, then a colon.
fn split_do<'a, 'b>(ids: impl Iterator<Item = &'b str>, rest: &'a str) -> Option<(&'a str, &'a str)> {
    ids.filter(|id| rest.len() > id.len() && rest.starts_with(id) && rest.as_bytes()[id.len()] == b':')
        .max_by_key(|id| id.len())
        .map(|id| (&rest[..id.len()], &rest[id.len() + 1..]))
}

/// A button of a card: a pill in its style, `wide` to share the row with the others.
fn button(rx: &Rx, item: &Item, b: &Button, wide: bool) -> Node {
    let th = rx.theme;
    let small = b.style == "small";
    let (back, fore) = match b.style.as_str() {
        "red" => (th.red, crate::ui::ink(th.red)),
        "green" => (th.green, crate::ui::ink(th.green)),
        "plain" | "small" => (th.surface, th.text),
        _ => (th.primary, th.on_primary),
    };
    let (height, size) = if small { (26.0, th.font_size - 1.0) } else { (30.0, th.font_size) };
    let mut children = Vec::new();
    if !b.symbol.is_empty() {
        children.push(Node::symbol(&b.symbol, size - 1.0, Weight::Bold, fore).key("s"));
    }
    children.push(Node::text(&b.label, th.font_with(Weight::Semibold, size), fore).key("l"));
    let pad = if small { 12.0 } else { 14.0 };
    let mut node = Node::row(children).gap(5.0).height(height).padding(0.0, pad, 0.0, pad).justify(Justify::Center).align(Align::Center).radius(height / 2.0).background(back).key(format!("b:{}", b.action));
    if wide {
        node = node.grow();
    }
    if b.enabled {
        node.click(rx.action(&format!("do:{}:{}", item.id, b.action))).hover(back.faded(0.8))
    } else {
        node.opacity(0.4)
    }
}

impl Widget for Halo {
    fn start(&mut self, cx: &mut Cx) {
        if let Some(start) = self.mock.as_ref().map(|m| m.start.clone()) {
            self.pretend(&start, cx);
            return;
        }
        let Some(mtm) = MainThreadMarker::new() else { return };
        let handle = cx.handle::<Halo>();
        self.listener = Some(Listener::new(mtm, FROM_HALO, move |n: &NSNotification| {
            let text = n.object().and_then(|o| o.downcast::<NSString>().ok()).map(|s| s.to_string()).unwrap_or_default();
            match serde_json::from_str::<State>(&text) {
                Ok(state) => handle.send(move |w, cx| w.received(state, cx)),
                Err(e) => crate::log(&format!("halo: {e}")),
            }
        }));
        // Halo quit (or crashed): what it showed goes
        let handle = cx.handle::<Halo>();
        let block = RcBlock::new(move |n: NonNull<NSNotification>| {
            let n = unsafe { n.as_ref() };
            let quit = n
                .userInfo()
                .and_then(|info| info.objectForKey(unsafe { NSWorkspaceApplicationKey }))
                .and_then(|o| o.downcast::<NSRunningApplication>().ok())
                .and_then(|app| app.bundleIdentifier())
                // Also a test build of Halo, which has a bundle of its own under Halo's
                .is_some_and(|b| b.to_string().starts_with(HALO_BUNDLE));
            if quit {
                handle.send(|w, cx| w.clear(cx));
            }
        });
        let ws = NSWorkspace::sharedWorkspace();
        self.quits = Some(unsafe { ws.notificationCenter().addObserverForName_object_queue_usingBlock(Some(NSWorkspaceDidTerminateApplicationNotification), None, None, &block) });
        post(serde_json::json!({ "type": "hello", "version": VERSION }));
        self.publish(cx);
    }

    fn bar(&self, rx: &Rx) -> Option<Node> {
        self.state.items.first()?;
        if let Some(island) = rx.island.filter(|_| self.notch) {
            return Some(self.island_bar(rx, island));
        }
        // Another widget is the island (the music, the deck): Halo is a mark in it
        if self.notch && rx.notch_island {
            return None;
        }
        Some(self.pill(rx))
    }

    /// Under the mouse: a row for each thing, with its first button.
    fn peek(&self, rx: &Rx) -> Option<Node> {
        if !self.hover || self.state.items.is_empty() {
            return None;
        }
        let island = rx.island.filter(|_| self.notch);
        let theme = self.theme(rx, island.is_some());
        let rx = &Rx { theme: &theme, ..*rx };
        let now = time::now();
        let rows: Vec<Node> = self.state.items.iter().take(4).map(|item| self.row(rx, item, now, true)).collect();
        let peek = Node::column(rows).gap(2.0);
        Some(match island {
            Some(_) => peek.padding(4.0, 10.0, 10.0, 10.0).min_width(WIDTH),
            None => peek.padding(2.0, 8.0, 8.0, 8.0).min_width(WIDTH - 40.0),
        })
    }

    /// The card of the selected thing (the first), the others in rows under it, and Open Halo.
    fn popup(&self, rx: &Rx) -> Option<Node> {
        let first = self.state.items.first()?;
        let island = rx.island.filter(|_| self.notch);
        let theme = self.theme(rx, island.is_some());
        let rx = &Rx { theme: &theme, ..*rx };
        let th = rx.theme;
        let now = time::now();
        let item = self.selected.as_deref().and_then(|id| self.item(id)).unwrap_or(first);
        let mut column = vec![self.card(rx, item, now).padding(4.0, 6.0, 6.0, 6.0)];
        let others: Vec<Node> = self.state.items.iter().filter(|i| i.id != item.id).map(|i| self.row(rx, i, now, false)).collect();
        if !others.is_empty() {
            column.push(rx.divider().key("d1"));
            column.extend(others);
        }
        column.push(rx.divider().key("d2"));
        column.push(rx.row_button(vec![Node::symbol("arrow.up.forward.app", 12.0, Weight::Semibold, th.subtext).key("s"), Node::text(t("Apri Halo", "Open Halo"), th.font(), th.text).key("l")], vec![], rx.action(&format!("show:{}", item.id))).key("show"));
        let popup = Node::column(column).gap(6.0);
        Some(match island {
            Some(_) => popup.padding(6.0, 10.0, 10.0, 10.0).min_width(WIDTH),
            None => popup.padding(8.0, 8.0, 8.0, 8.0).min_width(WIDTH - 20.0).max_width(WIDTH),
        })
    }

    /// What just ended, for a moment.
    fn notice(&self, rx: &Rx) -> Option<Node> {
        let island = rx.island.filter(|_| self.notch);
        // Halo's own, if it just came; else a message, for the chats' widgets, while Halo is the
        // island (the music's notice has no island while Halo has it)
        let Some(n) = shared()?.notice.filter(|(_, at)| time::now() - at < FRESH).map(|(n, _)| n) else {
            return island.and_then(|_| super::whatsapp::guest_notice(rx));
        };
        let theme = self.theme(rx, island.is_some());
        let node = notice_node(&theme, theme.primary, &n);
        Some(match island {
            Some(_) => node.padding(4.0, 14.0, 12.0, 14.0).min_width(WIDTH),
            None => node.padding(4.0, 12.0, 12.0, 12.0).min_width(WIDTH - 40.0),
        })
    }

    fn action(&mut self, name: &str, _value: Option<f64>, cx: &mut Cx) {
        let (verb, rest) = name.split_once(':').unwrap_or((name, ""));
        match verb {
            "select" => {
                self.selected = Some(rest.to_string());
                if cx.popup_open {
                    cx.redraw();
                } else {
                    cx.toggle_popup();
                }
            }
            "do" => {
                let Some((id, action)) = split_do(self.state.items.iter().map(|i| i.id.as_str()), rest) else { return };
                if self.mock.is_none() {
                    post(serde_json::json!({ "type": "action", "item": id, "action": action }));
                }
            }
            "show" => {
                if self.mock.is_none() {
                    post(serde_json::json!({ "type": "action", "item": rest, "action": "show" }));
                }
                cx.close_popup();
            }
            _ => {}
        }
    }

    fn event(&mut self, event: &Event, cx: &mut Cx) {
        match event {
            Event::PopupClosed => self.selected = None,
            // `rustybar msg trigger halo [state=<name>]`: a made-up state, or Halo asked again
            Event::Trigger { name, args } if name == "halo" => match (args.get("state"), self.mock.is_some()) {
                (Some(state), true) => {
                    let state = state.clone();
                    self.pretend(&state, cx);
                }
                (_, false) => post(serde_json::json!({ "type": "hello", "version": VERSION })),
                _ => {}
            },
            _ => {}
        }
    }

    crate::any_widget!();
}

impl Drop for Halo {
    fn drop(&mut self) {
        if let Some(o) = self.quits.take() {
            unsafe { NSWorkspace::sharedWorkspace().notificationCenter().removeObserver(o.as_ref()) };
        }
        if self.mock.is_none() && self.listener.is_some() {
            post(serde_json::json!({ "type": "bye" }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(json: &str) -> Item {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn splits_a_button_back() {
        fn split(rest: &str) -> Option<(&str, &str)> {
            let ids = ["prova", "citofono:6efa03", "casa:camera.robot", "buste:riserva:12", "buste:riserva:1"];
            split_do(ids.into_iter(), rest)
        }
        assert_eq!(split("prova:ok"), Some(("prova", "ok")));
        assert_eq!(split("citofono:6efa03:apri"), Some(("citofono:6efa03", "apri")), "the intercom's ids have a colon");
        assert_eq!(split("casa:camera.robot:tasto:pausa"), Some(("casa:camera.robot", "tasto:pausa")), "and so do Casa's actions");
        assert_eq!(split("buste:riserva:12:apri"), Some(("buste:riserva:12", "apri")), "the longest id wins");
        assert_eq!(split("buste:riserva:1:apri"), Some(("buste:riserva:1", "apri")));
        assert_eq!(split("citofono:altro:apri"), None, "only a thing shown");
        assert_eq!(split("prova"), None);
        assert_eq!(split("prova:"), Some(("prova", "")));
    }

    #[test]
    fn reads_what_halo_posts() {
        let state: State = serde_json::from_str(
            r##"{"version":1,"accent":"#cba6f7","items":[{"id":"citofono:1","urgent":true,"open":true,"symbol":"bell.and.waves.left.and.right.fill","tint":"yellow","label":"Citofono","title":"Suonano al citofono","caption":"Citofono · Ingresso","text":"Suona da {time}","since":1000,"buttons":[{"action":"aggancia","label":"Aggancia","symbol":"phone.down.fill","style":"red"},{"action":"apri","label":"Apri","style":"green","enabled":false}],"something":"new"}],"notice":{"id":"n1","title":"Stampa finita"}}"##,
        )
        .unwrap();
        assert_eq!(state.items.len(), 1);
        let i = &state.items[0];
        assert!(i.urgent && i.open);
        assert_eq!(i.since, Some(1000.0));
        assert!(i.buttons[0].enabled, "a button is enabled unless it says otherwise");
        assert!(!i.buttons[1].enabled);
        assert_eq!(state.notice.unwrap().id, "n1");
    }

    #[test]
    fn times() {
        let now = 1_000_000.0;
        assert_eq!(clock(&item(&format!(r#"{{"since":{}}}"#, (now - 12.4) * 1000.0)), now), "0:12");
        assert_eq!(clock(&item(&format!(r#"{{"until":{}}}"#, (now + 9.0) * 1000.0)), now), "0:09");
        assert_eq!(clock(&item(&format!(r#"{{"since":{}}}"#, (now - 3723.0) * 1000.0)), now), "1:02:03");
        assert_eq!(clock(&item(r#"{"short":"1 h 12"}"#), now), "1 h 12");
        // A countdown past its end stays at 0
        assert_eq!(clock(&item(&format!(r#"{{"until":{}}}"#, (now - 5.0) * 1000.0)), now), "0:00");
    }

    #[test]
    fn lines() {
        let now = 1_000_000.0;
        assert_eq!(fraction(&item(r#"{"progress":0.45}"#), now), Some(0.45));
        assert_eq!(fraction(&item(r#"{"progress":0.45,"done":true}"#), now), None);
        // What's left of a countdown of 10 s, 4 s in
        let door = item(&format!(r#"{{"from":{},"until":{}}}"#, (now - 4.0) * 1000.0, (now + 6.0) * 1000.0));
        assert!((fraction(&door, now).unwrap() - 0.6).abs() < 1e-9);
        assert_eq!(fraction(&item(r#"{"short":"25 min"}"#), now), None);
    }

    #[test]
    fn the_line_of_the_island_goes_under_the_notch() {
        let theme = Theme::from_config(&crate::config::ThemeConfig::default());
        let frame = objc2_core_foundation::CGRect::new(objc2_core_foundation::CGPoint::new(0.0, 0.0), objc2_core_foundation::CGSize::new(1512.0, 982.0));
        let display = crate::display::DisplayInfo { id: 1, name: "Test".into(), frame, scale: 2.0, notch: Some((646.0, 866.0)), notch_height: 38.0, large: false };
        let mut rx = Rx::new("halo", &theme, &display, crate::fit::Form::Full, false);
        let mut halo = Halo::new(&Options::default());
        let layout = crate::ui::Layout { scale: 2.0 };
        // Where the island ends, where its line starts and how tall what's beside the notch is
        let mut measure = |json: &str, height: f64| {
            rx.island = Some(Island { notch: 220.0, height, ear: 6.0, radius: 10.0, left: 0.0, right: 0.0, ..Default::default() });
            halo.state.items = vec![item(json)];
            let n = halo.bar(&rx).expect("an island");
            let h = layout.intrinsic(&n, None).1;
            (h, n.style.trace.map(|t| h - t.width), n.children[0].children[0].style.height)
        };
        assert_eq!(measure(r#"{"progress":0.45}"#, 38.0), (41.0, Some(39.0), Some(38.0)));
        // As tall as the notch without one
        assert_eq!(measure(r#"{"short":"25 min"}"#, 38.0), (38.0, None, Some(38.0)));
        // Under the notch in a bar lower than it too
        assert_eq!(measure(r#"{"progress":0.45}"#, 30.0), (41.0, Some(39.0), Some(30.0)));
    }

    #[test]
    fn it_hangs_in_a_bar_without_a_notch() {
        let theme = Theme::from_config(&crate::config::ThemeConfig::default());
        let frame = objc2_core_foundation::CGRect::new(objc2_core_foundation::CGPoint::new(0.0, 0.0), objc2_core_foundation::CGSize::new(1920.0, 1080.0));
        let display = crate::display::DisplayInfo { id: 1, name: "Test".into(), frame, scale: 1.0, notch: None, notch_height: 0.0, large: false };
        let mut rx = Rx::new("halo", &theme, &display, crate::fit::Form::Full, false);
        let mut halo = Halo::new(&Options::default());
        halo.state.items = vec![item(r#"{"label":"Print","progress":0.45}"#)];
        rx.island = Some(Island { height: 32.0, radius: 16.0, floating: true, ..Default::default() });
        let n = halo.bar(&rx).expect("an island");
        let shape = n.style.notch.expect("an island's shape");
        assert!(shape.round && shape.ear == 0.0);
        // As tall with the line as without it, its two parts side by side
        let layout = crate::ui::Layout { scale: 1.0 };
        assert!(n.style.trace.is_some());
        assert_eq!(layout.intrinsic(&n, None).1, 32.0);
        let width = |i: usize| layout.intrinsic(&n.children[i], None).0;
        assert_eq!(width(1), 0.0);
        assert!((layout.intrinsic(&n, None).0 - width(0) - width(2)).abs() < 1.0);
        // A pill when the config wants no island, nothing beside another widget's
        rx.island = None;
        assert!(halo.bar(&rx).expect("a pill").style.notch.is_none());
        rx.notch_island = true;
        assert!(halo.bar(&rx).is_none());
    }

    #[test]
    fn fills_the_time() {
        let now = 1_000_000.0;
        let i = item(&format!(r#"{{"since":{}}}"#, (now - 75.0) * 1000.0));
        assert_eq!(fill("Suona da {time}", &i, now), "Suona da 1:15");
        assert_eq!(fill("Strato 120 di 300", &i, now), "Strato 120 di 300");
    }
}

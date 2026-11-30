//! Guitar Pro 8 for `deck`, as the Stream Deck's profile has it (the helper of the
//! `streamdeck-guitarpro` plugin, brought in): every command of the deck is an item of Guitar
//! Pro's menu bar, pressed through Accessibility (`AXPress`, as choosing it from the menu: Guitar
//! Pro needn't be in front) and read (ticked or not, usable or not, its title: Play says Stop
//! while it plays). Items are found by their path in Italian, as Guitar Pro 8.1.5 has them, else
//! by their shortcut, the same in every language. Two are in its window instead: the relative
//! speed (× 0.5) and the tracks shown in the multitrack view (Chitarre: all the guitar tracks
//! together, by their names; pressed again, as they were).
//!
//! All of it on a thread of its own (`start`), as each answer comes from another process: the
//! widget sends it jobs and gets back the state when it changed. Guitar Pro has no events for its
//! menus, so the widget asks for a read while its deck shows (see `deck`), and after each press.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSRunningApplication;
use objc2_foundation::{NSArray, NSString};

use crate::i18n::t;

pub const BUNDLE: &str = "com.arobas-music.guitarpro8";

/// A shortcut as Guitar Pro's menu reports it: a character, or a virtual key, with the
/// modifiers of `AXMenuItemCmdModifiers` (0 = ⌘, +1 ⇧, +2 ⌥, +4 ⌃, +8 without ⌘).
#[derive(Clone, Copy, Debug)]
pub struct Shortcut {
    c: &'static str,
    vk: Option<i64>,
    m: i64,
}

const fn vk(vk: i64, m: i64) -> Option<Shortcut> {
    Some(Shortcut { c: "", vk: Some(vk), m })
}

const fn ch(c: &'static str, m: i64) -> Option<Shortcut> {
    Some(Shortcut { c, vk: None, m })
}

/// A command of the deck.
#[derive(Clone, Copy, Debug)]
pub struct Def {
    pub id: &'static str,
    /// What its key says, in Italian and in English.
    pub label: (&'static str, &'static str),
    /// Its icon (see `icons`).
    pub icon: &'static str,
    /// The key shows whether it's on: the item is ticked.
    pub toggle: bool,
    /// Where it is in the menu bar, in Italian; empty for one that isn't an item.
    path: &'static [&'static str],
    key: Option<Shortcut>,
}

const fn def(id: &'static str, label: (&'static str, &'static str), icon: &'static str, toggle: bool, path: &'static [&'static str], key: Option<Shortcut>) -> Def {
    Def { id, label, icon, toggle, path, key }
}

pub const DEFS: &[Def] = &[
    // Practice and playback
    def("play", ("Play", "Play"), "play", false, &["Suono", "Play"], vk(49, 8)),
    def("start", ("Dall'inizio", "From start"), "restart", false, &["Suono", "Riproduci dall'inizio"], vk(49, 9)),
    def("loop", ("Loop", "Loop"), "loop", true, &["Suono", "Loop"], vk(101, 8)),
    def("metronome", ("Metronomo", "Metronome"), "metronome", true, &["Suono", "Metronomo"], None),
    def("countin", ("Count-in", "Count-in"), "countin", true, &["Suono", "Count-in"], None),
    def("first", ("Inizio", "First bar"), "first", false, &["Suono", "Prima battuta"], vk(115, 0)),
    def("last", ("Fine", "Last bar"), "last", false, &["Suono", "Ultima battuta"], vk(119, 0)),
    def("barPrev", ("Indietro", "Back"), "barPrev", false, &["Suono", "Indietro"], vk(123, 0)),
    def("barNext", ("Avanti", "Forward"), "barNext", false, &["Suono", "Avanti veloce"], vk(124, 0)),
    def("secPrev", ("Sez. prec.", "Prev. section"), "secPrev", false, &["Sezione", "Sezione precedente"], vk(123, 2)),
    def("secNext", ("Sez. succ.", "Next section"), "secNext", false, &["Sezione", "Sezione successiva"], vk(124, 2)),
    def("trackPrev", ("Traccia su", "Track up"), "trackPrev", false, &["Traccia", "Traccia precedente"], vk(126, 0)),
    def("trackNext", ("Traccia giù", "Track down"), "trackNext", false, &["Traccia", "Traccia successiva"], vk(125, 0)),
    def("multitrack", ("Multitraccia", "Multitrack"), "multitrack", true, &["Vista", "Multitraccia"], vk(99, 8)),
    def("fretboard", ("Manico", "Fretboard"), "fretboard", true, &["Vista", "Mostra il Manico Virtuale"], None),
    def("piano", ("Tastiera", "Piano"), "piano", true, &["Vista", "Mostra la Tastiera Virtuale"], None),
    def("zoomIn", ("Zoom +", "Zoom +"), "zoomIn", false, &["Vista", "Ingrandisci"], ch(">", 0)),
    def("zoomOut", ("Zoom −", "Zoom −"), "zoomOut", false, &["Vista", "Riduci"], ch("<", 0)),
    // Not items: in the window, or the deck's own
    def("guitars", ("Chitarre", "Guitars"), "guitars", true, &[], None),
    def("halfSpeed", ("× 0.5", "× 0.5"), "slow", true, &[], None),
    def("recent", ("Recenti", "Recent"), "recent", false, &[], None),
    // Writing
    def("quarter", ("Quarto", "Quarter"), "n4", true, &["Nota", "Durata", "Quarto (+/-)"], None),
    def("eighth", ("Ottavo", "Eighth"), "n8", true, &["Nota", "Durata", "Ottavo (+/-)"], None),
    def("sixteenth", ("Sedicesimo", "Sixteenth"), "n16", true, &["Nota", "Durata", "Sedicesimo (+/-)"], None),
    def("dot", ("Punto", "Dot"), "dot", true, &["Nota", "Durata", "Punto"], ch(".", 8)),
    def("triplet", ("Terzina", "Triplet"), "triplet", true, &["Nota", "Durata", "-3-"], ch("/", 8)),
    def("rest", ("Pausa", "Rest"), "rest", true, &["Nota", "Pausa"], ch("R", 8)),
    def("tie", ("Legatura", "Tie"), "tie", true, &["Nota", "Lega note"], ch("L", 8)),
    def("undo", ("Annulla", "Undo"), "undo", false, &["Modifica", "Annulla"], ch("Z", 0)),
    def("redo", ("Ripristina", "Redo"), "redo", false, &["Modifica", "Ripristina"], ch("Z", 1)),
    def("save", ("Salva", "Save"), "save", false, &["File", "Salva"], ch("S", 0)),
    def("insertBar", ("Ins. battuta", "Insert bar"), "insertBar", false, &["Battuta", "Inserisci battuta"], ch("+", 12)),
    def("deleteBeat", ("Canc. beat", "Delete beat"), "deleteBeat", false, &["Nota", "Cancella i beat"], ch("-", 0)),
    // Effects of the selected note
    def("bend", ("Bend", "Bend"), "bend", true, &["Effetti", "Bend"], ch("B", 8)),
    def("hammer", ("Hammer", "Hammer"), "hammer", true, &["Effetti", "Hammer On / Pull Off"], ch("H", 8)),
    def("slide", ("Slide", "Slide"), "slide", true, &["Effetti", "Slide", "Slide legato"], ch("S", 8)),
    def("palmMute", ("Palm mute", "Palm mute"), "palmMute", true, &["Effetti", "Palm mute sulla nota"], ch("P", 8)),
    def("vibrato", ("Vibrato", "Vibrato"), "vibrato", true, &["Effetti", "Vibrato", "Vibrato mano sinistra (leggero)"], ch("V", 8)),
    def("deadNote", ("Nota muta", "Dead note"), "deadNote", true, &["Effetti", "Nota muta"], ch("X", 8)),
    def("letRing", ("Let ring", "Let ring"), "letRing", true, &["Effetti", "Lasciar vibrare"], ch("I", 8)),
    def("harmonic", ("Armonico", "Harmonic"), "harmonic", true, &["Effetti", "Armonico naturale"], ch("Y", 8)),
];

pub fn find(id: &str) -> Option<&'static Def> {
    DEFS.iter().find(|d| d.id == id)
}

impl Def {
    pub fn label(&self) -> &'static str {
        t(self.label.0, self.label.1)
    }
}

/// What the dials do: turned left and right, pushed.
pub struct Dial {
    pub label: (&'static str, &'static str),
    pub left: &'static str,
    pub right: &'static str,
    pub push: &'static str,
}

pub const DIALS: &[Dial] = &[
    Dial { label: ("Battute", "Bars"), left: "barPrev", right: "barNext", push: "play" },
    Dial { label: ("Sezioni", "Sections"), left: "secPrev", right: "secNext", push: "loop" },
    Dial { label: ("Tracce", "Tracks"), left: "trackPrev", right: "trackNext", push: "multitrack" },
];

/// An item as last read: usable, ticked, its title.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
pub struct Item(pub bool, pub bool, pub String);

/// A track of the global view: its number, its name, shown in the multitrack view.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
pub struct Track(pub u32, pub String, pub bool);

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct Tracks {
    /// The global view shows: the eyes are there.
    pub overview: bool,
    pub multi: Option<bool>,
    /// Empty while the global view is hidden.
    pub rows: Vec<Track>,
    /// The current track ("5. Solo Gtr"), by its title.
    pub current: String,
}

/// What Guitar Pro shows.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct State {
    pub running: bool,
    /// RustyBar has Accessibility.
    pub ax: bool,
    /// The title of its window: the score.
    pub title: String,
    pub items: HashMap<String, Item>,
    /// The relative speed: on, and at what ("50%").
    pub speed: Option<(bool, String)>,
    pub tracks: Option<Tracks>,
    /// The tracks shown are the guitars, as Chitarre left them.
    pub guitars: bool,
}

/// The speed of × 0.5, as the speed menu has it.
pub const HALF: &str = "50%";

impl State {
    /// It plays: its Play item says Stop or Pausa while it does.
    pub fn playing(&self) -> bool {
        self.items.get("play").is_some_and(|i| !i.2.trim().is_empty() && !i.2.trim().eq_ignore_ascii_case("play"))
    }

    /// The score open, from the window's title.
    pub fn score(&self) -> String {
        let mut title = self.title.trim();
        for sep in [" - ", " – ", " — "] {
            if let Some(s) = title.strip_suffix(&format!("{sep}Guitar Pro 8")) {
                title = s.trim();
            }
        }
        if title.eq_ignore_ascii_case("guitar pro 8") { String::new() } else { title.to_string() }
    }

    /// The current track's name, without its number.
    pub fn track(&self) -> String {
        let current = self.tracks.as_ref().map(|t| t.current.as_str()).unwrap_or_default();
        current.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches('.').trim().to_string()
    }

    /// What's wrong for the keys to work, if anything.
    pub fn problem(&self) -> Option<&'static str> {
        if !self.running {
            Some(t("Guitar Pro è chiuso", "Guitar Pro isn't open"))
        } else if !self.ax {
            Some(t("Serve Accessibilità", "Needs Accessibility"))
        } else {
            None
        }
    }

    /// A command's key: usable, on.
    pub fn item(&self, id: &str) -> (bool, bool) {
        match id {
            "halfSpeed" => (self.speed.is_some(), self.speed.as_ref().is_some_and(|(on, at)| *on && at == HALF)),
            "guitars" => (self.tracks.is_some(), self.guitars),
            "recent" => (true, false),
            _ => self.items.get(id).map(|i| (i.0, i.1)).unwrap_or((false, false)),
        }
    }
}

/// A score Guitar Pro opened lately.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct Score {
    pub name: String,
    pub path: String,
    pub folder: String,
}

/// What the thread is asked.
pub enum Job {
    /// The items `ids` (those the deck shows now), and with `full` the speed and the eyes of the
    /// tracks too; at rest only what the island shows.
    Read { ids: Vec<&'static str>, full: bool },
    Press(&'static str),
    Speed,
    Guitars,
}

/// What the thread answers.
pub enum Reply {
    State(State),
    /// A press that didn't go, in words for the deck.
    Failed(String),
}

/// Starts the thread: it takes jobs until the sender is dropped or `alive` says no.
pub fn start(alive: impl Fn() -> bool + Send + 'static, reply: impl Fn(Reply) + Send + 'static) -> Sender<Job> {
    let (tx, rx) = std::sync::mpsc::channel();
    crate::runtime::spawn("guitarpro", move || Worker::default().run(rx, alive, reply));
    tx
}

/// The app, if it runs.
fn app() -> Option<Retained<NSRunningApplication>> {
    NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(BUNDLE)).iter().find(|a| !a.isTerminated())
}

/// Opens a score in Guitar Pro (starting it, if it's closed), as `open -b` does.
pub fn open(path: &str) {
    use objc2_app_kit::{NSWorkspace, NSWorkspaceOpenConfiguration};
    use objc2_foundation::NSURL;
    let ws = NSWorkspace::sharedWorkspace();
    let Some(app_url) = ws.URLForApplicationWithBundleIdentifier(&NSString::from_str(BUNDLE)) else { return };
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    let config = NSWorkspaceOpenConfiguration::configuration();
    config.setActivates(true);
    ws.openURLs_withApplicationAtURL_configuration_completionHandler(&NSArray::from_retained_slice(&[url]), &app_url, &config, None);
}

/// The scores of File › Apri recenti, the latest first, that are still there: from Guitar Pro's
/// preferences (`application.paths.recentFilePaths`, file URLs), so also with Guitar Pro closed.
pub fn scores(max: usize) -> Vec<Score> {
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFPreferencesCopyAppValue(key: crate::iokit::CFTypeRef, app: crate::iokit::CFTypeRef) -> crate::iokit::CFTypeRef;
    }
    let key = NSString::from_str("application.paths.recentFilePaths");
    let app = NSString::from_str(BUNDLE);
    let value: Option<Retained<AnyObject>> = unsafe { crate::iokit::owned(CFPreferencesCopyAppValue(crate::iokit::cf(&*key), crate::iokit::cf(&*app))) };
    let Some(list) = value.and_then(|v| v.downcast::<NSArray>().ok()) else { return Vec::new() };
    let urls: Vec<String> = list.iter().filter_map(|u| u.downcast::<NSString>().ok()).map(|s| s.to_string()).collect();
    score_list(&urls, max, |p| std::path::Path::new(p).exists())
}

fn score_list(urls: &[String], max: usize, exists: impl Fn(&str) -> bool) -> Vec<Score> {
    let mut seen = std::collections::HashSet::new();
    urls.iter()
        .filter_map(|u| {
            let path = percent_decode(u.strip_prefix("file://")?);
            let p = std::path::Path::new(&path);
            let name = p.file_stem()?.to_string_lossy().into_owned();
            let folder = p.parent().and_then(|f| f.file_name()).map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            Some(Score { name, folder, path })
        })
        .filter(|s| exists(&s.path) && seen.insert(s.path.clone()))
        .take(max)
        .collect()
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Some(b) = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A track by its name only, as the plugin tells them: "Clean Gtr", "Guitar 2", "Chitarra
/// ritmica", not "Bass Gtr".
fn looks_like_guitar(name: &str) -> bool {
    let n = name.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| n.contains(w));
    !any(&["bass", "basso", "bajo", "vox", "voc", "voce", "synth", "key", "piano", "organ", "drum", "batter", "perc"])
        && any(&["gtr", "guit", "chitarr", "gitarr", "acoustic", "acustic", "clean", "distort", "overdriv", "crunch"])
}

/// The guitars are what the multitrack view shows, and only them.
fn guitars_shown(tracks: &Tracks) -> bool {
    tracks.multi == Some(true) && tracks.rows.iter().any(|r| looks_like_guitar(&r.1)) && tracks.rows.iter().all(|r| r.2 == looks_like_guitar(&r.1))
}

/// How menu titles are compared: no case, no "…", single spaces.
fn norm(s: &str) -> String {
    s.to_lowercase().replace('…', "").replace("...", "").split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Default)]
struct Worker {
    menus: Menus,
    window: Window,
    state: State,
    /// What Chitarre puts back: the tracks shown, the view, the current track; for the score whose
    /// tracks are these.
    before: Option<(String, Vec<u32>, bool, Option<u32>)>,
}

impl Worker {
    fn run(mut self, rx: Receiver<Job>, alive: impl Fn() -> bool, reply: impl Fn(Reply)) {
        loop {
            let job = match rx.recv_timeout(Duration::from_secs(5)) {
                Ok(job) => job,
                Err(RecvTimeoutError::Timeout) if alive() => continue,
                _ => return,
            };
            if !alive() {
                return;
            }
            // Reads asked while one went on: one read of all of them
            let mut jobs = vec![job];
            jobs.extend(rx.try_iter());
            let mut read: Option<(Vec<&'static str>, bool)> = None;
            for job in jobs {
                match job {
                    Job::Read { ids, full } => {
                        let (all, any_full) = read.get_or_insert((Vec::new(), false));
                        for id in ids {
                            if !all.contains(&id) {
                                all.push(id);
                            }
                        }
                        *any_full |= full;
                    }
                    Job::Press(id) => {
                        if let Err(e) = self.press(id) {
                            reply(Reply::Failed(e));
                        }
                    }
                    Job::Speed => {
                        if let Err(e) = self.speed() {
                            reply(Reply::Failed(e));
                        }
                    }
                    Job::Guitars => {
                        if let Err(e) = self.guitars() {
                            reply(Reply::Failed(e));
                        }
                    }
                }
            }
            if let Some((ids, full)) = read {
                let before = self.state.clone();
                self.read(&ids, full);
                if self.state != before {
                    reply(Reply::State(self.state.clone()));
                }
            }
        }
    }

    fn ready(&mut self) -> Result<i32, String> {
        let app = app().ok_or_else(|| t("Guitar Pro è chiuso", "Guitar Pro isn't open").to_string())?;
        if !ax::trusted() {
            return Err(t("RustyBar non ha il permesso Accessibilità", "RustyBar lacks the Accessibility permission").into());
        }
        let pid = app.processIdentifier();
        self.menus.ensure(pid, false);
        Ok(pid)
    }

    fn read(&mut self, ids: &[&'static str], full: bool) {
        let Some(app) = app() else {
            self.menus = Menus::default();
            self.window = Window::default();
            self.state = State { ax: ax::trusted(), ..State::default() };
            return;
        };
        let ax = ax::trusted();
        self.state.running = true;
        self.state.ax = ax;
        if !ax {
            return;
        }
        let pid = app.processIdentifier();
        self.menus.ensure(pid, false);
        let mut stale = false;
        for id in ids {
            let Some(def) = find(id).filter(|d| !d.path.is_empty()) else { continue };
            let Some(item) = self.menus.find(def) else { continue };
            let Some(enabled) = ax::bool(&item, "AXEnabled") else {
                // Gone: the menus are read again next time
                stale = true;
                continue;
            };
            self.state.items.insert(id.to_string(), Item(enabled, !ax::string(&item, "AXMenuItemMarkChar").is_empty(), ax::string(&item, "AXTitle")));
        }
        if stale {
            self.menus.reset();
        }
        self.window.ensure(pid, false);
        self.state.speed = self.window.speed();
        self.state.tracks = self.window.tracks(full);
        self.state.guitars = self.state.tracks.as_ref().is_some_and(guitars_shown);
        let app_el = ax::app(pid);
        self.state.title = ax::element(&app_el, "AXFocusedWindow").or_else(|| ax::element(&app_el, "AXMainWindow")).map(|w| ax::string(&w, "AXTitle")).unwrap_or_default();
    }

    fn press(&mut self, id: &'static str) -> Result<(), String> {
        let def = find(id).ok_or("?")?;
        let pid = self.ready()?;
        let mut item = self.menus.find(def);
        if item.as_ref().is_none_or(|i| ax::bool(i, "AXEnabled").is_none()) {
            // A new window or process: the menus again
            self.menus.ensure(pid, true);
            item = self.menus.find(def);
        }
        let item = item.ok_or_else(|| t("Voce di menu non trovata", "Menu item not found").to_string())?;
        if ax::bool(&item, "AXEnabled") == Some(false) {
            return Err(format!("{}: {}", def.label(), t("non si può ora", "not available now")));
        }
        ax::press(&item)
    }

    /// × 0.5: at 50% already, the speed button turns it on or off; at another speed, 50% is
    /// chosen from the menu beside it (which turns it on).
    fn speed(&mut self) -> Result<(), String> {
        let pid = self.ready()?;
        self.window.ensure(pid, true);
        let speed = self.window.speed.clone().ok_or_else(|| t("Velocità non trovata", "Speed not found").to_string())?;
        if ax::string(&speed, "AXTitle") == HALF {
            return ax::press(&speed);
        }
        let menu = self.window.speed_menu.clone().ok_or_else(|| t("Menu della velocità non trovato", "Speed menu not found").to_string())?;
        // Qt opens it, and answers late
        ax::action(&menu, "AXShowMenu");
        let mut item = None;
        for _ in 0..20 {
            item = popup_items(pid).into_iter().find(|i| ax::string(i, "AXTitle") == HALF);
            if item.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let result = match item {
            Some(item) => ax::press(&item),
            None => Err(format!("{HALF} {}", t("non è nel menu", "isn't in the menu"))),
        };
        std::thread::sleep(Duration::from_millis(100));
        // Pressed, Guitar Pro leaves its menu open
        if !popup_items(pid).is_empty() {
            crate::compose::press(pid, 0x35, 0);
        }
        result
    }

    /// Chitarre: the guitar tracks, and only them, in the multitrack view; pressed again, the
    /// tracks shown, the view and the current track as they were (not known: single track).
    fn guitars(&mut self) -> Result<(), String> {
        let pid = self.ready()?;
        let (rows, multi, current) = self.window.with_tracks(pid, |w| (w.rows(), w.multi_on(), w.current_number()))?;
        let key = format!("{}\u{1}{}", self.state.title, rows.iter().map(|r| r.1.as_str()).collect::<Vec<_>>().join("\u{1}"));
        let flags: Vec<bool> = rows.iter().map(|r| looks_like_guitar(&r.1)).collect();
        let shown = multi == Some(true) && flags.iter().any(|f| *f) && rows.iter().zip(&flags).all(|(r, f)| r.2 == *f);
        if shown {
            let before = self.before.take().filter(|b| b.0 == key);
            return match before {
                Some((_, shown, multi, current)) => self.window.set_tracks(pid, Some(&shown), multi, current),
                None => self.window.set_tracks(pid, None, false, None),
            };
        }
        let show: Vec<u32> = rows.iter().zip(&flags).filter(|(_, f)| **f).map(|(r, _)| r.0).collect();
        if show.is_empty() {
            return Err(t("Nessuna traccia di chitarra", "No guitar tracks").into());
        }
        let was: Vec<u32> = rows.iter().filter(|r| r.2).map(|r| r.0).collect();
        self.before = Some((key, was, multi.unwrap_or(false), current));
        self.window.set_tracks(pid, Some(&show), true, None)
    }
}

/// An item of the menu bar: its path (normalised titles from the bar down) and shortcut.
struct MenuItem {
    path: Vec<String>,
    ch: String,
    key: Option<i64>,
    mods: i64,
    element: ax::El,
}

/// The app's menus, read once (a few hundred items) and again when the app is a new process or an
/// item no longer answers.
#[derive(Default)]
struct Menus {
    pid: i32,
    items: Vec<MenuItem>,
    resolved: HashMap<&'static str, usize>,
    /// When they were last read in vain: the app still starting.
    tried: Option<Instant>,
}

impl Menus {
    fn reset(&mut self) {
        self.items.clear();
        self.resolved.clear();
    }

    fn ensure(&mut self, pid: i32, force: bool) {
        if !force && self.pid == pid && !self.items.is_empty() {
            return;
        }
        if !force && self.tried.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) && self.pid == pid {
            return;
        }
        let app = ax::app(pid);
        let mut out = Vec::new();
        if let Some(bar) = ax::element(&app, "AXMenuBar") {
            // Not the Apple menu
            for top in ax::elements(&bar, "AXChildren").into_iter().skip(1) {
                let title = norm(&ax::string(&top, "AXTitle"));
                for menu in ax::elements(&top, "AXChildren") {
                    walk(&menu, vec![title.clone()], &mut out, 0);
                }
            }
        }
        self.pid = pid;
        self.items = out;
        self.resolved.clear();
        self.tried = self.items.is_empty().then(Instant::now);
    }

    /// The item of `def`: by its path, else by its shortcut.
    fn find(&mut self, def: &'static Def) -> Option<ax::El> {
        if let Some(&i) = self.resolved.get(def.id) {
            return self.items.get(i).map(|m| m.element.clone());
        }
        let want: Vec<String> = def.path.iter().map(|p| norm(p)).collect();
        let mut hit = self.items.iter().position(|m| m.path == want);
        if hit.is_none()
            && let Some(key) = def.key
        {
            hit = self.items.iter().position(|m| {
                let mc = m.ch.trim().to_lowercase();
                m.mods == key.m && if !key.c.is_empty() { mc == key.c.to_lowercase() } else { key.vk.is_some() && mc.is_empty() && m.key == key.vk }
            });
        }
        let i = hit?;
        self.resolved.insert(def.id, i);
        Some(self.items[i].element.clone())
    }
}

fn walk(menu: &ax::El, path: Vec<String>, out: &mut Vec<MenuItem>, depth: usize) {
    for item in ax::elements(menu, "AXChildren") {
        let title = ax::string(&item, "AXTitle");
        if title.is_empty() {
            continue;
        }
        let mut p = path.clone();
        p.push(norm(&title));
        let subs = if depth < 3 { ax::elements(&item, "AXChildren") } else { Vec::new() };
        out.push(MenuItem {
            path: p.clone(),
            ch: ax::string(&item, "AXMenuItemCmdChar"),
            key: ax::number(&item, "AXMenuItemCmdVirtualKey"),
            mods: ax::number(&item, "AXMenuItemCmdModifiers").unwrap_or(0),
            element: item,
        });
        for sub in subs {
            walk(&sub, p.clone(), out, depth + 1);
        }
    }
}

/// The items of a menu of the window that's open (not of the menu bar).
fn popup_items(pid: i32) -> Vec<ax::El> {
    fn walk(e: &ax::El, out: &mut Vec<ax::El>, depth: usize) {
        for k in ax::elements(e, "AXChildren") {
            if ax::string(&k, "AXRole") == "AXMenuItem" {
                out.push(k);
            } else if depth < 4 {
                walk(&k, out, depth + 1);
            }
        }
    }
    let mut out = Vec::new();
    for w in ax::elements(&ax::app(pid), "AXWindows") {
        if ax::string(&w, "AXSubrole") != "AXStandardWindow" {
            walk(&w, &mut out, 0);
        }
    }
    out
}

/// What's read and pressed in Guitar Pro's window, for what its menus haven't got: the relative
/// speed button and its menu; the tracks of the global view (number, name and eye of each); the
/// single track / multitrack switch; the current track. Found by what Guitar Pro says of them in
/// Italian (8.1.5): it has no other names for them.
#[derive(Default)]
struct Window {
    pid: i32,
    window: Option<ax::El>,
    children: i64,
    title: String,
    scanned: Option<Instant>,
    speed: Option<ax::El>,
    speed_menu: Option<ax::El>,
    multi: Option<ax::El>,
    overview: Option<ax::El>,
    current: Option<ax::El>,
    tracks: Vec<(u32, String, ax::El)>,
}

const SPEED: &str = "Velocità relativa";
const EYE: &str = "Mostra/Nascondi Traccia";
const MULTI: &str = "Vista traccia singola / multitraccia";
const OVERVIEW: &str = "Mostra/Nascondi vista generale";
const CURRENT: &str = "Traccia attuale";
const TRACK_MENU: &str = "Traccia";

impl Window {
    /// Finds the buttons again when the window is another or has other things (another score,
    /// the global view shown or hidden), and every 10 seconds (a track renamed).
    fn ensure(&mut self, pid: i32, force: bool) {
        let main = ax::elements(&ax::app(pid), "AXWindows").into_iter().find(|w| ax::string(w, "AXSubrole") == "AXStandardWindow");
        let Some(w) = main else {
            *self = Window::default();
            return;
        };
        let n = ax::count(&w, "AXChildren");
        let title = ax::string(&w, "AXTitle");
        let same = self.window.as_ref().is_some_and(|old| ax::same(old, &w));
        if !force && pid == self.pid && same && n == self.children && title == self.title && self.scanned.is_some_and(|s| s.elapsed() < Duration::from_secs(10)) {
            return;
        }
        *self = Window { pid, children: n, title, scanned: Some(Instant::now()), ..Window::default() };
        self.scan(ax::elements(&w, "AXChildren"));
        self.window = Some(w);
    }

    fn scan(&mut self, kids: Vec<ax::El>) {
        // A track of the global view: its number ("2."), its name, …, its eye
        let mut number = 0;
        let mut name: Option<String> = None;
        for (i, k) in kids.iter().enumerate() {
            let role = ax::string(k, "AXRole");
            if role == "AXStaticText" {
                let v = ax::string(k, "AXValue");
                if let Some(n) = v.strip_suffix('.').and_then(|n| n.parse::<u32>().ok()) {
                    number = n;
                    name = None;
                } else if number > 0 && name.is_none() {
                    name = Some(v);
                }
                continue;
            }
            let label = ax::string(k, "AXDescription");
            if role == "AXCheckBox" {
                if label == EYE && number > 0 {
                    self.tracks.push((number, name.take().unwrap_or_default(), k.clone()));
                    number = 0;
                } else if label.contains(SPEED) {
                    self.speed = Some(k.clone());
                    if let Some(next) = kids.get(i + 1).filter(|n| ax::string(n, "AXRole") == "AXMenuButton") {
                        self.speed_menu = Some(next.clone());
                    }
                } else if label == MULTI {
                    self.multi = Some(k.clone());
                } else if label.starts_with(OVERVIEW) {
                    self.overview = Some(k.clone());
                }
            } else if role == "AXMenuButton" && label.contains(CURRENT) {
                self.current = Some(k.clone());
            }
        }
    }

    fn on(e: Option<&ax::El>) -> Option<bool> {
        ax::number(e?, "AXValue").map(|v| v != 0)
    }

    fn speed(&mut self) -> Option<(bool, String)> {
        let speed = self.speed.as_ref()?;
        match Window::on(Some(speed)) {
            Some(on) => Some((on, ax::string(speed, "AXTitle"))),
            None => {
                self.children = -1;
                None
            }
        }
    }

    fn multi_on(&self) -> Option<bool> {
        Window::on(self.multi.as_ref())
    }

    /// The current track's number, from its title ("5. Solo Gtr").
    fn current_number(&self) -> Option<u32> {
        let title = ax::string(self.current.as_ref()?, "AXTitle");
        title.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()
    }

    fn rows(&self) -> Vec<Track> {
        self.tracks.iter().map(|(n, name, eye)| Track(*n, name.clone(), Window::on(Some(eye)).unwrap_or(false))).collect()
    }

    /// The tracks as the deck shows them: with `full` the eyes of each, else only the view and
    /// the current track. None without a score.
    fn tracks(&mut self, full: bool) -> Option<Tracks> {
        self.window.as_ref()?;
        let rows = if full { self.rows() } else { Vec::new() };
        Some(Tracks {
            overview: Window::on(self.overview.as_ref()).unwrap_or(false),
            multi: self.multi_on(),
            rows,
            current: self.current.as_ref().map(|c| ax::string(c, "AXTitle")).unwrap_or_default(),
        })
    }

    /// `f` on the tracks of the global view, shown for that if it's hidden (and hidden again).
    fn with_tracks<T>(&mut self, pid: i32, f: impl FnOnce(&Window) -> T) -> Result<T, String> {
        self.ensure(pid, true);
        let mut opened = false;
        if (self.tracks.is_empty() || self.multi.is_none())
            && let Some(o) = self.overview.clone()
            && Window::on(Some(&o)) == Some(false)
        {
            ax::press(&o)?;
            opened = true;
            std::thread::sleep(Duration::from_millis(300));
            self.ensure(pid, true);
        }
        let result = if self.multi.is_none() || self.tracks.is_empty() { Err(t("Tracce non trovate", "Tracks not found").to_string()) } else { Ok(f(self)) };
        if opened && let Some(o) = self.overview.clone() {
            let _ = ax::press(&o);
            self.children = -1;
        }
        result
    }

    /// Shows the tracks `show` (their numbers) in the multitrack view and hides the others (none:
    /// as they are), then leaves the view multitrack or single (`multi`) and the current track
    /// `current`.
    fn set_tracks(&mut self, pid: i32, show: Option<&[u32]>, multi: bool, current: Option<u32>) -> Result<(), String> {
        self.ensure(pid, true);
        let mut opened = false;
        if let Some(o) = self.overview.clone()
            && Window::on(Some(&o)) == Some(false)
        {
            ax::press(&o)?;
            opened = true;
            std::thread::sleep(Duration::from_millis(300));
            self.ensure(pid, true);
        }
        let mut result = match self.tracks.is_empty() {
            true => Err(t("Tracce non trovate", "Tracks not found").to_string()),
            false => Ok(()),
        };
        let mut note = |r: Result<(), String>| {
            if r.is_err() {
                result = r;
            }
        };
        if let Some(switch) = self.multi.clone().filter(|_| !self.tracks.is_empty()) {
            // In the single track view the eyes show the current track only
            if Window::on(Some(&switch)) == Some(false) {
                note(ax::press(&switch));
                std::thread::sleep(Duration::from_millis(150));
            }
            if let Some(show) = show {
                // First the ones to show: Guitar Pro keeps at least one
                for (n, _, eye) in &self.tracks {
                    if show.contains(n) && Window::on(Some(eye)) == Some(false) {
                        note(ax::press(eye));
                    }
                }
                for (n, _, eye) in &self.tracks {
                    if !show.contains(n) && Window::on(Some(eye)) == Some(true) {
                        note(ax::press(eye));
                    }
                }
            }
            if let Some(want) = current
                && Some(want) != self.current_number()
            {
                note(select_track(pid, want));
            }
            if !multi {
                note(ax::press(&switch));
            }
        }
        if opened && let Some(o) = self.overview.clone() {
            let _ = ax::press(&o);
        }
        self.children = -1;
        result
    }
}

/// The current track, from the Traccia menu ("5 Solo Gtr").
fn select_track(pid: i32, number: u32) -> Result<(), String> {
    let prefix = format!("{number} ");
    let item = ax::element(&ax::app(pid), "AXMenuBar")
        .and_then(|bar| ax::elements(&bar, "AXChildren").into_iter().find(|m| ax::string(m, "AXTitle") == TRACK_MENU))
        .and_then(|top| ax::elements(&top, "AXChildren").into_iter().next())
        .and_then(|menu| ax::elements(&menu, "AXChildren").into_iter().find(|i| ax::string(i, "AXTitle").starts_with(&prefix)));
    match item {
        Some(item) => ax::press(&item),
        None => Err(format!("{} {number}", t("Nessuna traccia", "No track"))),
    }
}

mod ax {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_foundation::{NSArray, NSNumber, NSString};

    use crate::iokit::{CFTypeRef, cf, owned};

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> u8;
        fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
        fn AXUIElementCopyAttributeValue(element: CFTypeRef, attribute: CFTypeRef, value: *mut CFTypeRef) -> i32;
        fn AXUIElementGetAttributeValueCount(element: CFTypeRef, attribute: CFTypeRef, count: *mut isize) -> i32;
        fn AXUIElementPerformAction(element: CFTypeRef, action: CFTypeRef) -> i32;
        fn AXUIElementSetMessagingTimeout(element: CFTypeRef, seconds: f32) -> i32;
        fn CFEqual(a: CFTypeRef, b: CFTypeRef) -> u8;
    }

    /// An element of Guitar Pro, asked on the thread that has it.
    #[derive(Clone)]
    pub struct El(Retained<AnyObject>);

    pub fn trusted() -> bool {
        unsafe { AXIsProcessTrusted() != 0 }
    }

    pub fn app(pid: i32) -> El {
        let app: Retained<AnyObject> = unsafe { owned(AXUIElementCreateApplication(pid)) }.expect("an application element");
        unsafe { AXUIElementSetMessagingTimeout(cf(&*app), 1.0) };
        El(app)
    }

    fn attribute(e: &El, name: &str) -> Option<Retained<AnyObject>> {
        let mut value: CFTypeRef = std::ptr::null();
        if unsafe { AXUIElementCopyAttributeValue(cf(&*e.0), cf(&*NSString::from_str(name)), &mut value) } != 0 {
            return None;
        }
        unsafe { owned(value) }
    }

    pub fn string(e: &El, name: &str) -> String {
        attribute(e, name).and_then(|v| v.downcast::<NSString>().ok()).map(|s| s.to_string()).unwrap_or_default()
    }

    pub fn number(e: &El, name: &str) -> Option<i64> {
        attribute(e, name).and_then(|v| v.downcast::<NSNumber>().ok()).map(|n| n.longLongValue())
    }

    /// None when the element doesn't answer: gone.
    pub fn bool(e: &El, name: &str) -> Option<bool> {
        attribute(e, name).and_then(|v| v.downcast::<NSNumber>().ok()).map(|n| n.boolValue())
    }

    pub fn element(e: &El, name: &str) -> Option<El> {
        attribute(e, name).filter(|v| v.downcast_ref::<NSString>().is_none() && v.downcast_ref::<NSArray>().is_none() && v.downcast_ref::<NSNumber>().is_none()).map(El)
    }

    pub fn elements(e: &El, name: &str) -> Vec<El> {
        attribute(e, name).and_then(|v| v.downcast::<NSArray>().ok()).map(|a| a.iter().map(El).collect()).unwrap_or_default()
    }

    pub fn count(e: &El, name: &str) -> i64 {
        let mut n: isize = 0;
        unsafe { AXUIElementGetAttributeValueCount(cf(&*e.0), cf(&*NSString::from_str(name)), &mut n) };
        n as i64
    }

    pub fn same(a: &El, b: &El) -> bool {
        unsafe { CFEqual(cf(&*a.0), cf(&*b.0)) != 0 }
    }

    pub fn action(e: &El, name: &str) -> i32 {
        unsafe { AXUIElementPerformAction(cf(&*e.0), cf(&*NSString::from_str(name))) }
    }

    pub fn press(e: &El) -> Result<(), String> {
        match action(e, "AXPress") {
            0 => {
                std::thread::sleep(std::time::Duration::from_millis(30));
                Ok(())
            }
            r => Err(format!("AX {r}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guitars_by_name() {
        for name in ["Clean Gtr", "Guitar 2", "Chitarra ritmica", "Distortion", "Acoustic"] {
            assert!(looks_like_guitar(name), "{name}");
        }
        for name in ["Bass Gtr", "Basso", "Drums", "Vox", "Piano", "Synth Lead"] {
            assert!(!looks_like_guitar(name), "{name}");
        }
        let track = |n: u32, name: &str, shown: bool| Track(n, name.into(), shown);
        let mut tracks = Tracks { overview: true, multi: Some(true), rows: vec![track(1, "Clean Gtr", true), track(2, "Bass", false), track(3, "Lead Guitar", true)], current: "1. Clean Gtr".into() };
        assert!(guitars_shown(&tracks));
        tracks.rows[1].2 = true;
        assert!(!guitars_shown(&tracks), "the bass shows too");
        tracks.rows[1].2 = false;
        tracks.multi = Some(false);
        assert!(!guitars_shown(&tracks), "single track view");
    }

    #[test]
    fn what_the_state_says() {
        let mut s = State { running: true, ax: true, title: "Neon Harbor - Guitar Pro 8".into(), ..State::default() };
        assert_eq!(s.score(), "Neon Harbor");
        s.items.insert("play".into(), Item(true, false, "Play".into()));
        assert!(!s.playing());
        s.items.insert("play".into(), Item(true, false, "Stop".into()));
        assert!(s.playing());
        s.tracks = Some(Tracks { current: "5. Solo Gtr".into(), ..Tracks::default() });
        assert_eq!(s.track(), "Solo Gtr");
        s.speed = Some((true, "50%".into()));
        assert_eq!(s.item("halfSpeed"), (true, true));
        s.speed = Some((true, "75%".into()));
        assert_eq!(s.item("halfSpeed"), (true, false));
        assert_eq!(State { title: "Guitar Pro 8".into(), ..State::default() }.score(), "");
        assert!(State::default().problem().is_some());
    }

    #[test]
    fn recent_scores() {
        let urls = ["file:///Users/me/Tabs/Neon%20Harbor.gp", "file:///Users/me/Tabs/gone.gp", "file:///Users/me/Tabs/Neon%20Harbor.gp", "https://example.com/x.gp"].map(String::from);
        let list = score_list(&urls, 10, |p| !p.ends_with("gone.gp"));
        assert_eq!(list, vec![Score { name: "Neon Harbor".into(), path: "/Users/me/Tabs/Neon Harbor.gp".into(), folder: "Tabs".into() }]);
    }

    #[test]
    fn every_command_has_an_icon() {
        for d in DEFS {
            assert!(super::super::deck::icon_known(d.icon), "{}", d.icon);
        }
        for dial in DIALS {
            for id in [dial.left, dial.right, dial.push] {
                assert!(find(id).is_some(), "{id}");
            }
        }
    }
}

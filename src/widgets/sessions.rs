//! The Claude Code sessions at work, for `claude`: each session keeps a file of its own in its
//! config folder, `sessions/<pid>.json`, with what it's doing (`status`: `busy`, `idle`, or
//! `waiting` for the user, and then `waitingFor`), its name and its folder. Read in-process each
//! time one is written, comes or goes (kqueue), and when the process of one at work ends without
//! a word (a crash leaves its file saying `busy`): no polling, no processes.
//!
//! The turns that ended and that the user hasn't seen yet are the Claude app's: each copy of it
//! (one for each account, with its own data folder) keeps their list in its localStorage, the
//! sessions with a dot in its sidebar, blue, or yellow when the turn ended asking the user to
//! choose. The list is read, and followed the same way, while that copy runs; what each turn came
//! to is in the app's own record of the session. Not from the session's file: the app ends the
//! process of one that's been idle for a while, and the file goes with it.

use objc2::rc::Retained;
use objc2::{ClassType, msg_send};
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventSendOptions, NSString};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// A session that's working, that waits for the user, or whose last turn they haven't seen yet.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Session {
    /// Its process; the Claude app's, for a turn not seen yet.
    pub pid: i32,
    /// Its name, or the name of its folder.
    pub name: String,
    /// The folder it works in, its last part.
    pub folder: String,
    /// What it waits for from the user (`input needed`, `permission prompt`…, or `DECISION`);
    /// None while it works, and once its turn is done.
    pub waiting: Option<String>,
    /// Its turn ended, asking nothing, and the user hasn't seen it yet: the app's blue dot.
    pub done: bool,
    /// Its id in the Claude app (`local_…`), for a session of the app: what opens it there.
    pub host: String,
}

impl Session {
    /// What tells it from the others: its id in the Claude app, or its process.
    pub fn id(&self) -> String {
        if self.host.is_empty() { self.pid.to_string() } else { self.host.clone() }
    }

    /// Whether it's neither waiting nor done.
    pub fn working(&self) -> bool {
        self.waiting.is_none() && !self.done
    }
}

/// What `Session::waiting` says of a session whose turn ended asking the user to choose, a turn
/// they haven't seen yet.
pub const DECISION: &str = "decision";

/// What a session's file says, as far as it matters here.
#[derive(Deserialize)]
struct File {
    pid: i32,
    #[serde(default)]
    name: String,
    #[serde(default)]
    cwd: String,
    #[serde(default)]
    status: String,
    #[serde(default, rename = "waitingFor")]
    waiting_for: Option<String>,
    /// Kept warm by the desktop app for the next chat: nobody's session yet.
    #[serde(default)]
    spare: bool,
    #[serde(default, rename = "hostSessionId")]
    host: String,
}

/// A session's file: the session, at work or waiting, or neither (`idle`: its turn ended, or it's
/// a spare).
#[derive(Clone, Debug, PartialEq)]
struct Found {
    session: Session,
    idle: bool,
}

/// What a file's text says. `Err` for a text that isn't a session's (read halfway through a
/// write).
fn parse(text: &str) -> Result<Found, ()> {
    let f: File = serde_json::from_str(text).map_err(|_| ())?;
    let (waiting, idle) = match f.status.as_str() {
        "busy" => (None, f.spare),
        "waiting" => (Some(f.waiting_for.unwrap_or_default()), f.spare),
        _ => (None, true),
    };
    let folder = folder(&f.cwd);
    let name = if f.name.trim().is_empty() { folder.clone() } else { f.name };
    Ok(Found { session: Session { pid: f.pid, name, folder, waiting, done: false, host: f.host }, idle })
}

/// The last part of a session's folder.
fn folder(cwd: &str) -> String {
    Path::new(cwd).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// What the Claude app keeps of one of its sessions, as far as it matters here: its title and
/// folder, what it made of the last turn (`postTurnSummary`), and of which message
/// (`postTurnSummaryFor`), the error that ended it, and when, in milliseconds since 1970, that
/// turn ended and the session last came on screen.
#[derive(Deserialize)]
struct Record {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    cwd: String,
    #[serde(default, rename = "isArchived")]
    archived: bool,
    #[serde(default, rename = "postTurnSummary")]
    summary: Option<Summary>,
    #[serde(default, rename = "postTurnSummaryFor")]
    summary_for: Option<String>,
    #[serde(default, rename = "lastAssistantUuid")]
    last: Option<String>,
    #[serde(default)]
    error: Option<serde_json::Value>,
    #[serde(default, rename = "lastTurnEdgeAt")]
    ended: Option<f64>,
    #[serde(default, rename = "lastFocusedAt")]
    focused: Option<f64>,
}

#[derive(Deserialize)]
struct Summary {
    #[serde(default)]
    status_category: String,
}

/// A turn the user hasn't seen, from the record of its session.
#[derive(Clone, Debug, PartialEq)]
struct Turn {
    /// Waiting (it ended asking the user to choose) or done; without its process and id.
    session: Session,
    /// The session came on screen after it ended.
    shown: bool,
}

/// The turn a record's text tells of, one the user hasn't seen: None for what the app shows with
/// neither a blue dot nor a yellow one, a session that's archived or whose turn failed (a red
/// one). It waits if the turn ended asking something of the user (`blocked` or `need_input`, as
/// the app takes them), that turn, not the one before: its summary comes a few seconds after it.
/// `Err` for a text that isn't a record's.
fn turn(text: &str) -> Result<Option<Turn>, ()> {
    let r: Record = serde_json::from_str(text).map_err(|_| ())?;
    let outcome = r.summary.filter(|_| r.summary_for.is_some() && r.summary_for == r.last).map(|s| s.status_category).unwrap_or_default();
    if r.archived || outcome == "failed" || r.error.is_some_and(|e| !e.is_null()) {
        return Ok(None);
    }
    let asks = matches!(outcome.as_str(), "blocked" | "need_input");
    let folder = folder(&r.cwd);
    let name = r.title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| folder.clone());
    let shown = matches!((r.focused, r.ended), (Some(focused), Some(ended)) if focused > ended);
    Ok(Some(Turn { session: Session { name, folder, waiting: asks.then(|| DECISION.to_string()), done: !asks, ..Default::default() }, shown }))
}

/// Where a copy of the Claude app keeps the localStorage of its pages, in its data folder.
const STORAGE: &str = "Local Storage/leveldb";

/// The app's list of the sessions with a turn the user hasn't seen yet: a key of the
/// localStorage of claude.ai (its pages are), `{"state":{"unreadIds":[…]}}`, the latest at the
/// end. A turn that ends while its session is on screen isn't on it, and it goes when the user
/// opens the session; `explicitUnreadIds` are those they marked as unread themselves.
const UNREAD: &[u8] = b"_https://claude.ai\x00\x01epitaxy-unread-v1";

#[derive(Deserialize)]
struct Stored {
    state: Unread,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
struct Unread {
    #[serde(default, rename = "unreadIds")]
    ids: Vec<String>,
    #[serde(default, rename = "explicitUnreadIds")]
    marked: Vec<String>,
}

/// The sessions with a turn the user hasn't seen yet, in the copy of the Claude app with data
/// folder `data`. `Err` if its localStorage can't be read now.
fn unread(data: &Path) -> Result<Unread, ()> {
    let Some(value) = crate::leveldb::get(&data.join(STORAGE), UNREAD)? else { return Ok(Unread::default()) };
    Ok(serde_json::from_str::<Stored>(&storage_text(&value)).map(|s| s.state).unwrap_or_default())
}

/// A value of Chromium's localStorage as text: after a byte that says how, in UTF-16 (0) or in
/// Latin-1 (1).
fn storage_text(value: &[u8]) -> String {
    match value.split_first() {
        Some((0, rest)) => String::from_utf16_lossy(&rest.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect::<Vec<_>>()),
        Some((1, rest)) => rest.iter().map(|&b| char::from(b)).collect(),
        _ => String::new(),
    }
}

/// The path of process `pid`'s program.
fn program(pid: i32) -> Option<String> {
    let mut buf = vec![0u8; 4 * libc::PATH_MAX as usize];
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    (n > 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
}

/// The data folder of the copy of the Claude app that runs process `pid`, a session: the one it
/// keeps that Claude Code in (`…/Application Support/Claude-Work/claude-code/2.1.0/…/claude`).
fn home(pid: i32) -> Option<PathBuf> {
    home_of(&program(pid)?)
}

/// The data folder of the copy of the Claude app that keeps `program` (see `home`).
fn home_of(program: &str) -> Option<PathBuf> {
    Some(PathBuf::from(&program[..program.find("/claude-code/")?]))
}

/// The record of session `host` in the app's data folder `data`: one folder down for the account
/// and one for the organization.
fn record(data: &Path, host: &str) -> Option<PathBuf> {
    if !host.starts_with("local_") || host.contains('/') {
        return None;
    }
    let name = format!("{host}.json");
    let accounts = std::fs::read_dir(data.join("claude-code-sessions")).ok()?;
    accounts.flatten().flat_map(|account| std::fs::read_dir(account.path()).into_iter().flatten().flatten()).map(|org| org.path().join(&name)).find(|p| p.is_file())
}

/// The process of the copy of the Claude app with data folder `data`, None while it's closed: the
/// one that holds the lock of its localStorage (LevelDB's, an `fcntl` one, which is only asked
/// about here).
fn app(data: &Path) -> Option<i32> {
    let file = std::fs::File::open(data.join(STORAGE).join("LOCK")).ok()?;
    let mut lock: libc::flock = unsafe { std::mem::zeroed() };
    (lock.l_type, lock.l_whence) = (libc::F_WRLCK, libc::SEEK_SET as i16);
    let asked = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETLK, &mut lock) } == 0;
    (asked && lock.l_type != libc::F_UNLCK && lock.l_pid > 0).then_some(lock.l_pid)
}

/// The Claude app.
const CLAUDE_APP: &str = "com.anthropic.claudefordesktop";

/// Brings session `host`, run by process `pid`, to the front: the copy of the Claude app that
/// runs it (one for each account, with its own data folder), opened on it with the link the app
/// gives its sessions, sent to that copy (the system would hand a link to any of them); a session
/// of a terminal, the terminal. On the main thread.
pub fn open(pid: i32, host: &str) {
    let Some((app, bundle)) = super::call::app_of(pid) else { return };
    if let Some(running) = NSRunningApplication::runningApplicationWithProcessIdentifier(app) {
        running.activateWithOptions(NSApplicationActivationOptions::empty());
    }
    if bundle == CLAUDE_APP && host.starts_with("local_") {
        let link = format!("claude://claude.ai/epitaxy/{host}");
        crate::runtime::spawn("claude-open", move || {
            if let Err(e) = get_url(app, &link) {
                crate::log(&format!("claude: opening {link}: {e}"));
            }
        });
    }
}

/// Sends the app of process `pid` the Apple event of a link (`GURL`, as `open location` does)
/// and waits for its answer: the first time, macOS asks whether RustyBar may control the app.
fn get_url(pid: i32, link: &str) -> Result<(), String> {
    let code = |b: &[u8; 4]| u32::from_be_bytes(*b);
    let target = NSAppleEventDescriptor::descriptorWithProcessIdentifier(pid);
    // The constructor is behind CoreServices in objc2-foundation: call it directly
    let event: Retained<NSAppleEventDescriptor> = unsafe {
        msg_send![
            NSAppleEventDescriptor::class(),
            appleEventWithEventClass: code(b"GURL"),
            eventID: code(b"GURL"),
            targetDescriptor: &*target,
            returnID: -1i16, // kAutoGenerateReturnID
            transactionID: 0i32 // kAnyTransactionID
        ]
    };
    let url = NSAppleEventDescriptor::descriptorWithString(&NSString::from_str(link));
    unsafe {
        let _: () = msg_send![&*event, setParamDescriptor: &*url, forKeyword: code(b"----")];
    }
    event.sendEventWithOptions_timeout_error(NSAppleEventSendOptions::WaitForReply | NSAppleEventSendOptions::NeverInteract, 120.0).map(|_| ()).map_err(|e| e.localizedDescription().to_string())
}

/// Whether process `pid` is there.
fn alive(pid: i32) -> bool {
    pid > 0 && (unsafe { libc::kill(pid, 0) } == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM))
}

/// The files of the sessions in `dir`.
fn files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    files.sort();
    files
}

/// Stops the watch when dropped.
pub struct Watch {
    /// Closed with the watch: the thread sees it and ends.
    _stop: OwnedFd,
}

/// What `watch` tells: the sessions of each account, at work, waiting or with a turn not seen yet,
/// and the data folder of the copy of the Claude app that runs them, once known.
pub type Told = (Vec<Vec<Session>>, Vec<Option<PathBuf>>);

/// Calls `changed` (on a thread of its own) with the sessions of each of `dirs` (the `sessions`
/// folder of an account, and the app's data folder if it's known from before), now and each time
/// they change, until the watch is dropped.
pub fn watch(dirs: Vec<(PathBuf, Option<PathBuf>)>, changed: impl Fn(Told) + Send + 'static) -> Option<Watch> {
    watch_with(dirs, home, app, changed)
}

/// A file as it was when it was last read: its length and its last write.
type Stamp = (u64, SystemTime);

/// The files of a LevelDB, each as it was when they were last read.
type Stamps = Vec<(PathBuf, Option<Stamp>)>;

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

/// The files of the LevelDB in `db` as they are now.
fn stamps(db: &Path) -> Stamps {
    let mut files: Vec<_> = std::fs::read_dir(db).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "log" || e == "ldb")).map(|p| (p.clone(), stamp(&p))).collect();
    files.sort();
    files
}

/// `watch`, with `home` finding the data folder of the app that runs a process, and `app` the
/// process of the app with a data folder.
fn watch_with(dirs: Vec<(PathBuf, Option<PathBuf>)>, home: impl Fn(i32) -> Option<PathBuf> + Send + 'static, app: impl Fn(&Path) -> Option<i32> + Send + 'static, changed: impl Fn(Told) + Send + 'static) -> Option<Watch> {
    let mut ends = [0; 2];
    if unsafe { libc::pipe(ends.as_mut_ptr()) } != 0 {
        return None;
    }
    let (stopped, stop) = unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) };
    crate::runtime::spawn("claude-sessions", move || {
        const GONE: u32 = libc::NOTE_DELETE | libc::NOTE_RENAME | libc::NOTE_REVOKE;
        let event_only = |path: &Path| -> Option<OwnedFd> {
            let path = CString::new(path.to_string_lossy().as_bytes()).ok()?;
            let fd = unsafe { libc::open(path.as_ptr(), libc::O_EVTONLY | libc::O_CLOEXEC) };
            (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) })
        };
        let queue = unsafe { libc::kqueue() };
        if queue < 0 {
            return;
        }
        let queue = unsafe { OwnedFd::from_raw_fd(queue) };
        let add = |ident: usize, filter: i16, what: u32| {
            let ev = libc::kevent { ident, filter, flags: libc::EV_ADD | libc::EV_CLEAR, fflags: what, data: 0, udata: std::ptr::null_mut() };
            unsafe { libc::kevent(queue.as_raw_fd(), &ev, 1, std::ptr::null_mut(), 0, std::ptr::null()) == 0 }
        };
        if !add(stopped.as_raw_fd() as usize, libc::EVFILT_READ, 0) {
            return;
        }
        let (dirs, mut homes): (Vec<PathBuf>, Vec<Option<PathBuf>>) = dirs.into_iter().unzip();
        // A folder that isn't there (an account never used) is one without sessions
        let _folders: Vec<OwnedFd> = dirs.iter().filter_map(|d| event_only(d).filter(|fd| add(fd.as_raw_fd() as usize, libc::EVFILT_VNODE, libc::NOTE_WRITE))).collect();
        // What each file said last, for one caught halfway through a write
        let mut known: HashMap<PathBuf, Found> = HashMap::new();
        // The same for each record, and as it was then: one that hasn't changed isn't read again
        let mut known_turns: HashMap<PathBuf, (Option<Stamp>, Option<Turn>)> = HashMap::new();
        // And for the list of the turns not seen yet in each copy of the app (its data folder),
        // whose localStorage may also be caught in the middle of a compaction
        let mut known_unread: HashMap<PathBuf, (Stamps, Unread)> = HashMap::new();
        // Where each session's record is, found once
        let mut records: HashMap<String, PathBuf> = HashMap::new();
        let mut told: Option<Told> = None;
        loop {
            // The files as they are now, watched again each time: one written by renaming a new
            // one over it isn't the file that was open
            let mut open = Vec::new();
            let mut watch_file = |path: &Path| open.extend(event_only(path).filter(|fd| add(fd.as_raw_fd() as usize, libc::EVFILT_VNODE, libc::NOTE_WRITE | libc::NOTE_EXTEND | GONE)));
            let mut seen = HashMap::new();
            let mut lists: Vec<Vec<Session>> = Vec::new();
            for (dir, home_of_dir) in dirs.iter().zip(&mut homes) {
                let mut list = Vec::new();
                let mut running = Vec::new();
                for path in files(dir) {
                    watch_file(&path);
                    let found = std::fs::read_to_string(&path).map_err(|_| ()).and_then(|text| parse(&text)).ok().or_else(|| known.get(&path).cloned());
                    // A session that ended without a word left its file as it was
                    let Some(found) = found.filter(|f| alive(f.session.pid)) else { continue };
                    seen.insert(path, found.clone());
                    running.extend(home(found.session.pid));
                    if !found.idle {
                        // Its end is news too
                        add(found.session.pid as usize, libc::EVFILT_PROC, libc::NOTE_EXIT);
                        list.push(found.session);
                    }
                }
                // Which copy of the app is this account's: the one that runs its sessions, also
                // once none is left
                if !home_of_dir.as_ref().is_some_and(|h| running.contains(h)) && let Some(found) = running.into_iter().next() {
                    *home_of_dir = Some(found);
                }
                lists.push(list);
            }
            known = seen;

            // The turns not seen yet, the latest first: in the app's list, followed while it runs
            // (its log grows with each write, the folder changes with a compaction, and when the
            // app opens)
            let mut seen_turns = HashMap::new();
            let mut seen_unread = HashMap::new();
            let mut listed: HashSet<String> = lists.iter().flatten().map(|s| s.host.clone()).collect();
            for (list, data) in lists.iter_mut().zip(&homes) {
                let Some(data) = data else { continue };
                let db = data.join(STORAGE);
                watch_file(&db);
                let Some(app) = app(data) else { continue };
                add(app as usize, libc::EVFILT_PROC, libc::NOTE_EXIT);
                if !seen_unread.contains_key(data) {
                    let now = stamps(&db);
                    for (path, _) in now.iter().filter(|(p, _)| p.extension().is_some_and(|e| e == "log")) {
                        watch_file(path);
                    }
                    let entry = match known_unread.remove(data) {
                        Some((then, list)) if then == now => (then, list),
                        // Read halfway: as it was, and again the next time
                        before => unread(data).map(|list| (now, list)).unwrap_or_else(|()| (Vec::new(), before.map(|(_, list)| list).unwrap_or_default())),
                    };
                    seen_unread.insert(data.clone(), entry);
                }
                let unseen = &seen_unread[data].1;
                for host in unseen.ids.iter().rev() {
                    // At work again, or waiting for a permission: its file says so
                    if listed.contains(host) {
                        continue;
                    }
                    let Some(path) = records.get(host).filter(|p| p.is_file()).cloned().or_else(|| record(data, host)) else { continue };
                    records.insert(host.clone(), path.clone());
                    watch_file(&path);
                    let now = stamp(&path);
                    let entry = match known_turns.remove(&path) {
                        Some((then, turn)) if then == now && now.is_some() => (then, turn),
                        before => match std::fs::read_to_string(&path).map_err(|_| ()).and_then(|text| turn(&text)) {
                            Ok(turn) => (now, turn),
                            Err(()) => (None, before.and_then(|(_, turn)| turn)),
                        },
                    };
                    let turn = entry.1.clone();
                    seen_turns.insert(path, entry);
                    // On screen since that turn ended: seen, which the app writes in its list
                    // some time later. Unless the user marked it as unread then
                    if let Some(turn) = turn.filter(|t| !t.shown || unseen.marked.contains(host)) {
                        listed.insert(host.clone());
                        list.push(Session { pid: app, host: host.clone(), ..turn.session });
                    }
                }
                // Those that wait for a choice before those that only ended
                list.sort_by_key(|s| s.done);
            }
            known_turns = seen_turns;
            known_unread = seen_unread;
            let now = (lists, homes.clone());
            if told.as_ref() != Some(&now) {
                told = Some(now.clone());
                changed(now);
            }
            let mut ev: libc::kevent = unsafe { std::mem::zeroed() };
            let n = unsafe { libc::kevent(queue.as_raw_fd(), std::ptr::null(), 0, &mut ev, 1, std::ptr::null()) };
            if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            if n <= 0 || ev.filter == libc::EVFILT_READ {
                return;
            }
            // The rest of a write, and of a few at once
            std::thread::sleep(Duration::from_millis(100));
            drop(open);
        }
    });
    Some(Watch { _stop: stop })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_session() {
        let busy = r#"{"pid":4242,"sessionId":"x","cwd":"/Users/alex/Developer/shop","name":"Fix the cart","status":"busy","kind":"interactive"}"#;
        assert_eq!(parse(busy), Ok(Found { session: Session { pid: 4242, name: "Fix the cart".into(), folder: "shop".into(), ..Default::default() }, idle: false }));
        let waiting = r#"{"pid":7,"cwd":"/Users/alex/Developer/shop","status":"waiting","waitingFor":"input needed","hostSessionId":"local_1"}"#;
        assert_eq!(parse(waiting), Ok(Found { session: Session { pid: 7, name: "shop".into(), folder: "shop".into(), waiting: Some("input needed".into()), done: false, host: "local_1".into() }, idle: false }));
        // Neither at work nor waiting: its turn ended, nothing said, a spare
        let idle = |text: &str| parse(text).map(|f| f.idle);
        assert_eq!(idle(r#"{"pid":7,"cwd":"/tmp","status":"idle","hostSessionId":"local_1"}"#), Ok(true));
        assert_eq!(idle(r#"{"pid":7,"cwd":"/tmp"}"#), Ok(true));
        assert_eq!(idle(r#"{"pid":7,"cwd":"/tmp","status":"busy","spare":true}"#), Ok(true));
        assert_eq!(idle(r#"{"pid":7,"cwd":"/tm"#), Err(()));
    }

    #[test]
    fn reads_the_record() {
        let asks = r#"{"sessionId":"local_1","title":"Fix the cart","cwd":"/Users/alex/Developer/shop","isArchived":false,"postTurnSummary":{"status_category":"blocked","needs_action":"pick one"},"postTurnSummaryFor":"m2","lastAssistantUuid":"m2","lastFocusedAt":1000,"lastTurnEdgeAt":2000}"#;
        let session = |text: &str| turn(text).map(|t| t.map(|t| t.session));
        let waits = Session { name: "Fix the cart".into(), folder: "shop".into(), waiting: Some(DECISION.into()), ..Default::default() };
        let done = Session { waiting: None, done: true, ..waits.clone() };
        assert_eq!(turn(asks), Ok(Some(Turn { session: waits.clone(), shown: false })));
        assert_eq!(session(&asks.replace("blocked", "need_input")), Ok(Some(waits)));
        assert_eq!(session(&asks.replace("blocked", "completed")), Ok(Some(done.clone())));
        // A summary of the turn before, while the one of the last is on its way, or none at all
        assert_eq!(session(&asks.replace(r#""lastAssistantUuid":"m2""#, r#""lastAssistantUuid":"m3""#)), Ok(Some(done.clone())));
        assert_eq!(session(r#"{"title":" ","cwd":"/tmp/shop","postTurnSummary":{},"postTurnSummaryFor":null}"#), Ok(Some(Session { name: "shop".into(), ..done })));
        // Not a blue dot nor a yellow one: archived, failed, stopped by an error
        assert_eq!(session(&asks.replace(r#""isArchived":false"#, r#""isArchived":true"#)), Ok(None));
        assert_eq!(session(&asks.replace("blocked", "failed")), Ok(None));
        assert_eq!(session(&asks.replace(r#""isArchived":false"#, r#""error":"overloaded""#)), Ok(None));
        // On screen after the turn ended
        assert_eq!(turn(&asks.replace("1000", "3000")).map(|t| t.map(|t| t.shown)), Ok(Some(true)));
        assert_eq!(turn(r#"{"postTurnSumm"#), Err(()));

        // In the app's data folder, under the account and the organization
        let data = std::env::temp_dir().join(format!("rustybar-records-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(data.join("claude-code-sessions/account/org")).unwrap();
        std::fs::write(data.join("claude-code-sessions/account/org/local_1.json"), asks).unwrap();
        assert_eq!(home_of(&format!("{}/claude-code/2.1.0/abc/claude.app/Contents/MacOS/claude", data.display())), Some(data.clone()));
        assert_eq!(home_of("/usr/local/bin/claude"), None);
        assert_eq!(record(&data, "local_1"), Some(data.join("claude-code-sessions/account/org/local_1.json")));
        assert_eq!(record(&data, "local_2"), None);
        assert_eq!(record(&data, "../local_1"), None);
        // Nobody has its localStorage open
        assert_eq!(app(&data), None);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn finds_who_has_the_storage_open() {
        let data = std::env::temp_dir().join(format!("rustybar-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(data.join(STORAGE)).unwrap();
        let lock = data.join(STORAGE).join("LOCK");
        std::fs::write(&lock, "").unwrap();
        assert_eq!(app(&data), None);
        // A process with the lock LevelDB takes: Perl's, for `fcntl`
        let script = r#"use Fcntl; open(my $f, '+<', $ARGV[0]) or die; my $l = pack('q q l s s', 0, 0, 0, F_WRLCK, 0); fcntl($f, F_SETLK, $l) or die; $| = 1; print "held\n"; <STDIN>;"#;
        let mut child = std::process::Command::new("/usr/bin/perl").args(["-e", script]).arg(&lock).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(child.stdout.take().unwrap()), &mut line).unwrap();
        assert_eq!((line.as_str(), app(&data)), ("held\n", Some(child.id() as i32)));
        drop(child.stdin.take());
        child.wait().unwrap();
        assert_eq!(app(&data), None);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// A value of the localStorage as Chromium writes it: in Latin-1, or in UTF-16.
    fn stored(text: &str, utf16: bool) -> Vec<u8> {
        if utf16 { std::iter::once(0).chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect() } else { std::iter::once(1).chain(text.bytes()).collect() }
    }

    #[test]
    fn reads_the_turns_not_seen() {
        let data = std::env::temp_dir().join(format!("rustybar-unread-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(data.join(STORAGE)).unwrap();
        // Nothing written yet
        assert_eq!(unread(&data), Ok(Unread::default()));
        let list = r#"{"state":{"unreadIds":["local_1","local_2"],"explicitUnreadIds":["local_2"],"stoppedRuns":[]},"version":0}"#;
        for utf16 in [false, true] {
            std::fs::write(data.join(STORAGE).join("000003.log"), crate::leveldb::tests::log(7, &[(UNREAD, Some(&stored(list, utf16)))])).unwrap();
            assert_eq!(unread(&data), Ok(Unread { ids: vec!["local_1".into(), "local_2".into()], marked: vec!["local_2".into()] }));
        }
        // Another site's key of the same name isn't the app's
        std::fs::write(data.join(STORAGE).join("000003.log"), crate::leveldb::tests::log(7, &[(b"_https://example.com\x00\x01epitaxy-unread-v1", Some(&stored(list, false)))])).unwrap();
        assert_eq!(unread(&data), Ok(Unread::default()));
        assert_eq!(unread(&data.join("gone")), Err(()));
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn follows_the_files() {
        let dir = std::env::temp_dir().join(format!("rustybar-sessions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let watch = watch(vec![(dir.clone(), None)], move |(lists, _)| drop(tx.send(lists))).unwrap();
        let next = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(next(), vec![vec![]]);
        // This process is one that's there
        let me = std::process::id();
        let file = dir.join(format!("{me}.json"));
        std::fs::write(&file, format!(r#"{{"pid":{me},"cwd":"/tmp/shop","status":"busy"}}"#)).unwrap();
        assert_eq!(next()[0].len(), 1);
        std::fs::write(&file, format!(r#"{{"pid":{me},"cwd":"/tmp/shop","status":"waiting","waitingFor":"input needed"}}"#)).unwrap();
        assert_eq!(next()[0][0].waiting.as_deref(), Some("input needed"));
        // A process that isn't: its file says busy, nobody is
        std::fs::write(dir.join("1.json"), r#"{"pid":2147483000,"cwd":"/tmp","status":"busy"}"#).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(next(), vec![vec![]]);
        drop(watch);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn follows_the_turns_not_seen() {
        let dir = std::env::temp_dir().join(format!("rustybar-decisions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sessions")).unwrap();
        // The app's data folder: the records under the account and the organization, the
        // localStorage
        let data = dir.join("data");
        std::fs::create_dir_all(data.join("claude-code-sessions/account/org")).unwrap();
        std::fs::create_dir_all(data.join(STORAGE)).unwrap();
        let rec = |host: &str, category: &str, of: &str, focused: u32| {
            // Written by renaming a new one over it, as the app may do
            let path = data.join(format!("claude-code-sessions/account/org/{host}.json"));
            let text = format!(r#"{{"title":"{host}","cwd":"/tmp/shop","postTurnSummary":{{"status_category":"{category}"}},"postTurnSummaryFor":"{of}","lastAssistantUuid":"m2","lastTurnEdgeAt":2000,"lastFocusedAt":{focused}}}"#);
            std::fs::write(path.with_extension("tmp"), text).unwrap();
            std::fs::rename(path.with_extension("tmp"), path).unwrap();
        };
        let not_seen = |seq: u64, ids: &str, marked: &str, utf16: bool| {
            let list = format!(r#"{{"state":{{"unreadIds":[{ids}],"explicitUnreadIds":[{marked}],"stoppedRuns":[]}},"version":0}}"#);
            std::fs::write(data.join(STORAGE).join("000003.log"), crate::leveldb::tests::log(seq, &[(UNREAD, Some(&stored(&list, utf16)))])).unwrap();
        };
        let me = std::process::id() as i32;
        let file = dir.join(format!("sessions/{me}.json"));
        let says = |status: &str| std::fs::write(&file, format!(r#"{{"pid":{me},"cwd":"/tmp/shop","status":"{status}","hostSessionId":"local_1"}}"#)).unwrap();
        rec("local_1", "completed", "m1", 1000);
        rec("local_2", "completed", "m2", 1000);
        not_seen(4, "", "", false);

        let (tx, rx) = std::sync::mpsc::channel();
        let open = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let (of_app, running) = (data.clone(), open.clone());
        let watch = watch_with(
            vec![(dir.join("sessions"), None)],
            move |_| Some(of_app.clone()),
            move |_| running.load(std::sync::atomic::Ordering::SeqCst).then_some(me),
            move |told| drop(tx.send(told)),
        )
        .unwrap();
        // What each change tells: the sessions, as their ids and `done`, `waits` or `works`
        let next = || {
            let (lists, homes) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
            let said = lists[0].iter().map(|s| format!("{} {}", s.id(), if s.done { "done" } else if s.waiting.as_deref() == Some(DECISION) { "waits" } else { "works" })).collect::<Vec<_>>().join(", ");
            (said, homes[0].clone())
        };
        let quiet = || assert_eq!(rx.recv_timeout(Duration::from_millis(600)).ok(), None);
        assert_eq!(next(), (String::new(), None));
        // The first session says which copy of the app is this account's
        says("busy");
        assert_eq!(next(), ("local_1 works".into(), Some(data.clone())));
        // Its turn ended on screen: nothing to see
        says("idle");
        assert_eq!(next().0, "");
        // Not on screen: the app's list has it, its summary is still the one of the turn before
        not_seen(5, r#""local_9","local_1""#, "", false);
        assert_eq!(next().0, "local_1 done");
        // The summary: it asks to choose
        rec("local_1", "blocked", "m2", 1000);
        assert_eq!(next().0, "local_1 waits");
        // Another one, whose process the app ended long ago; the one that waits comes first
        not_seen(6, r#""local_9","local_1","local_2""#, "", true);
        assert_eq!(next().0, "local_1 waits, local_2 done");
        // At work again, whatever the list says
        says("busy");
        assert_eq!(next().0, "local_1 works, local_2 done");
        // Its process gone too, as the app does after a while
        std::fs::remove_file(&file).unwrap();
        assert_eq!(next(), ("local_1 waits, local_2 done".into(), Some(data.clone())));
        // Opened in the app: its record says it's on screen before the list does
        rec("local_2", "completed", "m2", 3000);
        assert_eq!(next().0, "local_1 waits");
        not_seen(7, r#""local_1""#, "", false);
        quiet();
        // Marked as unread by the user, on screen or not
        not_seen(8, r#""local_1","local_2""#, r#""local_2""#, false);
        assert_eq!(next().0, "local_1 waits, local_2 done");
        // A turn that fails has a red dot
        rec("local_1", "failed", "m2", 1000);
        assert_eq!(next().0, "local_2 done");
        // The app closed
        open.store(false, std::sync::atomic::Ordering::SeqCst);
        not_seen(9, r#""local_2""#, r#""local_2""#, false);
        assert_eq!(next().0, "");
        drop(watch);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

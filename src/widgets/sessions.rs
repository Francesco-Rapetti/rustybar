//! The Claude Code sessions at work, for `claude`: each session keeps a file of its own in its
//! config folder, `sessions/<pid>.json`, with what it's doing (`status`: `busy`, `idle`, or
//! `waiting` for the user, and then `waitingFor`), its name and its folder. Read in-process each
//! time one is written, comes or goes (kqueue), and when the process of one at work ends without
//! a word (a crash leaves its file saying `busy`): no polling, no processes.
//!
//! A session of the Claude app whose turn ended asking the user to choose says `idle` in its
//! file: the app writes that in its own record of the session, in its data folder, which is read
//! (and followed, the same way) while the session is idle. As for the app's yellow dot, it waits
//! only until the user sees that turn: while it's in the app's list of the turns not seen yet,
//! in its localStorage (read, and followed, only while a turn asks).

use objc2::rc::Retained;
use objc2::{ClassType, msg_send};
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventSendOptions, NSString};
use serde::Deserialize;
use std::collections::HashMap;
use std::ffi::CString;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A session that's working, or that waits for the user.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Session {
    pub pid: i32,
    /// Its name, or the name of its folder.
    pub name: String,
    /// The folder it works in, its last part.
    pub folder: String,
    /// What it waits for from the user (`input needed`, `permission prompt`…, or `DECISION`);
    /// None while it works.
    pub waiting: Option<String>,
    /// Its id in the Claude app (`local_…`), for a session of the app: what opens it there.
    pub host: String,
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

/// A session's file: the session, at work or waiting, or `idle` (its turn ended: it waits for
/// the user only if the Claude app says so).
#[derive(Clone, Debug, PartialEq)]
struct Found {
    session: Session,
    idle: bool,
}

/// What a file's text says: a session, unless it's a spare or neither at work, waiting nor idle
/// in the Claude app. `Err` for a text that isn't a session's (read halfway through a write).
fn parse(text: &str) -> Result<Option<Found>, ()> {
    let f: File = serde_json::from_str(text).map_err(|_| ())?;
    let (waiting, idle) = match f.status.as_str() {
        "busy" => (None, false),
        "waiting" => (Some(f.waiting_for.unwrap_or_default()), false),
        // Only the app's can wait for a decision
        "idle" if !f.host.is_empty() => (None, true),
        _ => return Ok(None),
    };
    if f.spare {
        return Ok(None);
    }
    let folder = Path::new(&f.cwd).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let name = if f.name.trim().is_empty() { folder.clone() } else { f.name };
    Ok(Some(Found { session: Session { pid: f.pid, name, folder, waiting, host: f.host }, idle }))
}

/// What the Claude app keeps of one of its sessions, as far as it matters here: what it made of
/// the last turn (`postTurnSummary`), and of which message (`postTurnSummaryFor`).
#[derive(Deserialize)]
struct Record {
    #[serde(default, rename = "isArchived")]
    archived: bool,
    #[serde(default, rename = "postTurnSummary")]
    summary: Option<Summary>,
    #[serde(default, rename = "postTurnSummaryFor")]
    summary_for: Option<String>,
    #[serde(default, rename = "lastAssistantUuid")]
    last: Option<String>,
}

#[derive(Deserialize)]
struct Summary {
    #[serde(default)]
    status_category: String,
}

/// Whether a record's text says the session's last turn ended asking something of the user
/// (`blocked` or `need_input`, as the app takes them): for that turn, not one before (its summary
/// comes a few seconds after the turn). `Err` for a text that isn't a record's.
fn blocked(text: &str) -> Result<bool, ()> {
    let r: Record = serde_json::from_str(text).map_err(|_| ())?;
    let asks = r.summary.is_some_and(|s| matches!(s.status_category.as_str(), "blocked" | "need_input"));
    Ok(!r.archived && asks && r.summary_for.is_some() && r.summary_for == r.last)
}

/// Where a copy of the Claude app keeps the localStorage of its pages, in its data folder.
const STORAGE: &str = "Local Storage/leveldb";

/// The app's list of the sessions with a turn the user hasn't seen yet: a key of the
/// localStorage of claude.ai (its pages are), `{"state":{"unreadIds":[…]}}`. A turn that ends
/// while its session is on screen isn't on it, and it goes when the user opens the session.
const UNREAD: &[u8] = b"_https://claude.ai\x00\x01epitaxy-unread-v1";

#[derive(Deserialize)]
struct Stored {
    state: Unread,
}

#[derive(Deserialize)]
struct Unread {
    #[serde(default, rename = "unreadIds")]
    ids: Vec<String>,
}

/// The sessions with a turn the user hasn't seen yet, in the copy of the Claude app with data
/// folder `data`. `Err` if its localStorage can't be read now.
fn unread(data: &Path) -> Result<Vec<String>, ()> {
    let Some(value) = crate::leveldb::get(&data.join(STORAGE), UNREAD)? else { return Ok(Vec::new()) };
    Ok(serde_json::from_str::<Stored>(&storage_text(&value)).map(|s| s.state.ids).unwrap_or_default())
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

/// The record of session `host`, run by process `pid`: in the data folder of the Claude app
/// that runs it, the one it keeps that Claude Code in
/// (`…/Application Support/Claude-Work/claude-code/2.1.0/…/claude`), one folder down for the
/// account and one for the organization.
fn record(pid: i32, host: &str) -> Option<PathBuf> {
    record_of(&program(pid)?, host)
}

/// The record of session `host`, run by `program` (see `record`).
fn record_of(program: &str, host: &str) -> Option<PathBuf> {
    if !host.starts_with("local_") || host.contains('/') {
        return None;
    }
    let data = Path::new(&program[..program.find("/claude-code/")?]).join("claude-code-sessions");
    let name = format!("{host}.json");
    std::fs::read_dir(data).ok()?.flatten().flat_map(|account| std::fs::read_dir(account.path()).into_iter().flatten().flatten()).map(|org| org.path().join(&name)).find(|p| p.is_file())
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

/// Calls `changed` (on a thread of its own) with the sessions at work in each of `dirs` (the
/// `sessions` folders), now and each time they change, until the watch is dropped.
pub fn watch(dirs: Vec<PathBuf>, changed: impl Fn(Vec<Vec<Session>>) + Send + 'static) -> Option<Watch> {
    watch_with(dirs, record, changed)
}

/// `watch`, with `record` finding the record of a session (its pid and id in the app).
fn watch_with(dirs: Vec<PathBuf>, record: impl Fn(i32, &str) -> Option<PathBuf> + Send + 'static, changed: impl Fn(Vec<Vec<Session>>) + Send + 'static) -> Option<Watch> {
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
        // A folder that isn't there (an account never used) is one without sessions
        let _folders: Vec<OwnedFd> = dirs.iter().filter_map(|d| event_only(d).filter(|fd| add(fd.as_raw_fd() as usize, libc::EVFILT_VNODE, libc::NOTE_WRITE))).collect();
        // What each file and record said last, for one caught halfway through a write
        let mut known: HashMap<PathBuf, Option<Found>> = HashMap::new();
        let mut known_records: HashMap<PathBuf, bool> = HashMap::new();
        // The turns not seen yet in each copy of the app (its data folder), for its localStorage
        // caught in the middle of a compaction
        let mut known_unread: HashMap<PathBuf, Vec<String>> = HashMap::new();
        // Where each session's record is, found once
        let mut records: HashMap<String, PathBuf> = HashMap::new();
        let mut told: Option<Vec<Vec<Session>>> = None;
        loop {
            // The files as they are now, watched again each time: one written by renaming a new
            // one over it isn't the file that was open
            let mut open = Vec::new();
            let mut seen = HashMap::new();
            let mut seen_records = HashMap::new();
            let mut seen_unread: HashMap<PathBuf, Vec<String>> = HashMap::new();
            let mut watch_file = |path: &Path| open.extend(event_only(path).filter(|fd| add(fd.as_raw_fd() as usize, libc::EVFILT_VNODE, libc::NOTE_WRITE | libc::NOTE_EXTEND | GONE)));
            let lists: Vec<Vec<Session>> = dirs
                .iter()
                .map(|dir| {
                    let mut list = Vec::new();
                    for path in files(dir) {
                        watch_file(&path);
                        let found = match std::fs::read_to_string(&path).map_err(|_| ()).and_then(|text| parse(&text)) {
                            Ok(found) => found,
                            Err(()) => known.get(&path).cloned().flatten(),
                        };
                        // A session that ended without a word left its file as it was
                        let found = found.filter(|f| alive(f.session.pid));
                        seen.insert(path, found.clone());
                        let Some(Found { mut session, idle }) = found else { continue };
                        if idle {
                            // Its record, followed while it's idle: the app's summary of the turn
                            // comes a few seconds after the file says so
                            let Some(rec) = records.get(&session.host).filter(|p| p.is_file()).cloned().or_else(|| record(session.pid, &session.host)) else { continue };
                            records.insert(session.host.clone(), rec.clone());
                            watch_file(&rec);
                            let asks = match std::fs::read_to_string(&rec).map_err(|_| ()).and_then(|text| blocked(&text)) {
                                Ok(asks) => asks,
                                Err(()) => known_records.get(&rec).copied().unwrap_or(false),
                            };
                            seen_records.insert(rec.clone(), asks);
                            // And only until the user sees that turn: the app's list of the turns
                            // not seen yet, followed while one asks (its log grows with each
                            // write, the folder changes with a compaction)
                            let Some(data) = rec.ancestors().nth(4).map(Path::to_path_buf).filter(|_| asks) else { continue };
                            if !seen_unread.contains_key(&data) {
                                let db = data.join(STORAGE);
                                watch_file(&db);
                                for log in std::fs::read_dir(&db).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "log")) {
                                    watch_file(&log);
                                }
                                let ids = unread(&data).or_else(|()| known_unread.get(&data).cloned().ok_or(())).unwrap_or_default();
                                seen_unread.insert(data.clone(), ids);
                            }
                            if !seen_unread[&data].contains(&session.host) {
                                continue;
                            }
                            session.waiting = Some(DECISION.to_string());
                        }
                        // Its end is news too
                        add(session.pid as usize, libc::EVFILT_PROC, libc::NOTE_EXIT);
                        list.push(session);
                    }
                    list
                })
                .collect();
            known = seen;
            known_records = seen_records;
            known_unread = seen_unread;
            if told.as_ref() != Some(&lists) {
                told = Some(lists.clone());
                changed(lists);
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
        let session = |f: Option<Found>| f.map(|f| f.session);
        let busy = r#"{"pid":4242,"sessionId":"x","cwd":"/Users/alex/Developer/shop","name":"Fix the cart","status":"busy","kind":"interactive"}"#;
        assert_eq!(parse(busy).map(session), Ok(Some(Session { pid: 4242, name: "Fix the cart".into(), folder: "shop".into(), ..Default::default() })));
        let waiting = r#"{"pid":7,"cwd":"/Users/alex/Developer/shop","status":"waiting","waitingFor":"input needed","hostSessionId":"local_1"}"#;
        assert_eq!(parse(waiting), Ok(Some(Found { session: Session { pid: 7, name: "shop".into(), folder: "shop".into(), waiting: Some("input needed".into()), host: "local_1".into() }, idle: false })));
        // Idle: of the app, it may wait for a decision; of a terminal, it doesn't
        assert_eq!(parse(r#"{"pid":7,"cwd":"/tmp","status":"idle","hostSessionId":"local_1"}"#).map(|f| f.map(|f| f.idle)), Ok(Some(true)));
        assert_eq!(parse(r#"{"pid":7,"cwd":"/tmp","status":"idle"}"#), Ok(None));
        assert_eq!(parse(r#"{"pid":7,"cwd":"/tmp"}"#), Ok(None));
        assert_eq!(parse(r#"{"pid":7,"cwd":"/tmp","status":"busy","spare":true}"#), Ok(None));
        assert_eq!(parse(r#"{"pid":7,"cwd":"/tm"#), Err(()));
    }

    #[test]
    fn reads_the_record() {
        let asks = r#"{"sessionId":"local_1","isArchived":false,"postTurnSummary":{"status_category":"blocked","needs_action":"pick one"},"postTurnSummaryFor":"m2","lastAssistantUuid":"m2"}"#;
        assert_eq!(blocked(asks), Ok(true));
        // A summary of the turn before, while the one of the last is on its way
        assert_eq!(blocked(&asks.replace(r#""lastAssistantUuid":"m2""#, r#""lastAssistantUuid":"m3""#)), Ok(false));
        assert_eq!(blocked(&asks.replace("blocked", "completed")), Ok(false));
        assert_eq!(blocked(&asks.replace("blocked", "need_input")), Ok(true));
        assert_eq!(blocked(&asks.replace(r#""isArchived":false"#, r#""isArchived":true"#)), Ok(false));
        assert_eq!(blocked(r#"{"postTurnSummary":{},"postTurnSummaryFor":null}"#), Ok(false));
        assert_eq!(blocked(r#"{"postTurnSumm"#), Err(()));

        // In the app's data folder, under the account and the organization
        let data = std::env::temp_dir().join(format!("rustybar-records-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(data.join("claude-code-sessions/account/org")).unwrap();
        std::fs::write(data.join("claude-code-sessions/account/org/local_1.json"), asks).unwrap();
        let program = format!("{}/claude-code/2.1.0/abc/claude.app/Contents/MacOS/claude", data.display());
        assert_eq!(record_of(&program, "local_1"), Some(data.join("claude-code-sessions/account/org/local_1.json")));
        assert_eq!(record_of(&program, "local_2"), None);
        assert_eq!(record_of(&program, "../local_1"), None);
        assert_eq!(record_of("/usr/local/bin/claude", "local_1"), None);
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
        assert_eq!(unread(&data), Ok(vec![]));
        let list = r#"{"state":{"unreadIds":["local_1","local_2"],"explicitUnreadIds":[],"stoppedRuns":[]},"version":0}"#;
        for utf16 in [false, true] {
            std::fs::write(data.join(STORAGE).join("000003.log"), crate::leveldb::tests::log(7, &[(UNREAD, Some(&stored(list, utf16)))])).unwrap();
            assert_eq!(unread(&data), Ok(vec!["local_1".to_string(), "local_2".to_string()]));
        }
        // Another site's key of the same name isn't the app's
        std::fs::write(data.join(STORAGE).join("000003.log"), crate::leveldb::tests::log(7, &[(b"_https://example.com\x00\x01epitaxy-unread-v1", Some(&stored(list, false)))])).unwrap();
        assert_eq!(unread(&data), Ok(vec![]));
        assert_eq!(unread(&data.join("gone")), Err(()));
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn follows_the_files() {
        let dir = std::env::temp_dir().join(format!("rustybar-sessions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let watch = watch(vec![dir.clone()], move |lists| drop(tx.send(lists))).unwrap();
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
    fn follows_the_records() {
        let dir = std::env::temp_dir().join(format!("rustybar-decisions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sessions")).unwrap();
        // The app's data folder: the record under the account and the organization, the
        // localStorage
        let data = dir.join("data");
        std::fs::create_dir_all(data.join("claude-code-sessions/account/org")).unwrap();
        std::fs::create_dir_all(data.join(STORAGE)).unwrap();
        let rec = data.join("claude-code-sessions/account/org/local_1.json");
        let summary = |category: &str, of: &str| format!(r#"{{"postTurnSummary":{{"status_category":"{category}"}},"postTurnSummaryFor":"{of}","lastAssistantUuid":"m2"}}"#);
        std::fs::write(&rec, summary("completed", "m1")).unwrap();
        let not_seen = |seq: u64, ids: &str, utf16: bool| {
            let list = format!(r#"{{"state":{{"unreadIds":[{ids}],"explicitUnreadIds":[],"stoppedRuns":[]}},"version":0}}"#);
            std::fs::write(data.join(STORAGE).join("000003.log"), crate::leveldb::tests::log(seq, &[(UNREAD, Some(&stored(&list, utf16)))])).unwrap();
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let found = rec.clone();
        let watch = watch_with(vec![dir.join("sessions")], move |_, host| (host == "local_1").then(|| found.clone()), move |lists| drop(tx.send(lists))).unwrap();
        let next = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(next(), vec![vec![]]);
        // The turn ended: idle, and the summary is still the one of the turn before
        let me = std::process::id();
        std::fs::write(dir.join(format!("sessions/{me}.json")), format!(r#"{{"pid":{me},"cwd":"/tmp/shop","status":"idle","hostSessionId":"local_1"}}"#)).unwrap();
        // The app's summary of this turn: it asks to choose. Written by renaming a new one over
        // it, as the app may do. The user saw it end: it doesn't wait
        let new = rec.with_extension("json.tmp");
        std::fs::write(&new, summary("blocked", "m2")).unwrap();
        std::fs::rename(&new, &rec).unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(600)).is_err());
        // Not seen yet, as the app writes it in its localStorage
        not_seen(5, r#""local_9","local_1""#, false);
        let lists = next();
        assert_eq!(lists[0].len(), 1);
        assert_eq!(lists[0][0].waiting.as_deref(), Some(DECISION));
        assert_eq!(lists[0][0].host, "local_1");
        // Opened in the app: seen
        not_seen(6, r#""local_9""#, true);
        assert_eq!(next(), vec![vec![]]);
        // Answered: at work again
        std::fs::write(dir.join(format!("sessions/{me}.json")), format!(r#"{{"pid":{me},"cwd":"/tmp/shop","status":"busy","hostSessionId":"local_1"}}"#)).unwrap();
        assert_eq!(next()[0][0].waiting, None);
        drop(watch);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

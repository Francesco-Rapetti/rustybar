//! The Claude Code sessions at work, for `claude`: each session keeps a file of its own in its
//! config folder, `sessions/<pid>.json`, with what it's doing (`status`: `busy`, `idle`, or
//! `waiting` for the user, and then `waitingFor`), its name and its folder. Read in-process each
//! time one is written, comes or goes (kqueue), and when the process of one at work ends without
//! a word (a crash leaves its file saying `busy`): no polling, no processes.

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
    /// What it waits for from the user (`input needed`, `dialog open`…); None while it works.
    pub waiting: Option<String>,
}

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
}

/// The session of a file's text, if it's at work or waiting. `Err` for a text that isn't a
/// session's (read halfway through a write).
pub fn parse(text: &str) -> Result<Option<Session>, ()> {
    let f: File = serde_json::from_str(text).map_err(|_| ())?;
    let waiting = match f.status.as_str() {
        "busy" => None,
        "waiting" => Some(f.waiting_for.unwrap_or_default()),
        _ => return Ok(None),
    };
    if f.spare {
        return Ok(None);
    }
    let folder = Path::new(&f.cwd).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let name = if f.name.trim().is_empty() { folder.clone() } else { f.name };
    Ok(Some(Session { pid: f.pid, name, folder, waiting }))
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
        // What each file said last, for one caught halfway through a write
        let mut known: HashMap<PathBuf, Option<Session>> = HashMap::new();
        let mut told: Option<Vec<Vec<Session>>> = None;
        loop {
            // The files as they are now, watched again each time: one written by renaming a new
            // one over it isn't the file that was open
            let mut open = Vec::new();
            let mut seen = HashMap::new();
            let lists: Vec<Vec<Session>> = dirs
                .iter()
                .map(|dir| {
                    let mut list = Vec::new();
                    for path in files(dir) {
                        open.extend(event_only(&path).filter(|fd| add(fd.as_raw_fd() as usize, libc::EVFILT_VNODE, libc::NOTE_WRITE | libc::NOTE_EXTEND | GONE)));
                        let session = match std::fs::read_to_string(&path).map_err(|_| ()).and_then(|text| parse(&text)) {
                            Ok(session) => session,
                            Err(()) => known.get(&path).cloned().flatten(),
                        };
                        // A session that ended without a word left its file as it was
                        let session = session.filter(|s| alive(s.pid));
                        if let Some(s) = &session {
                            // Its end is news too
                            add(s.pid as usize, libc::EVFILT_PROC, libc::NOTE_EXIT);
                            list.push(s.clone());
                        }
                        seen.insert(path, session);
                    }
                    list
                })
                .collect();
            known = seen;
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
        let busy = r#"{"pid":4242,"sessionId":"x","cwd":"/Users/alex/Developer/shop","name":"Fix the cart","status":"busy","kind":"interactive"}"#;
        assert_eq!(parse(busy), Ok(Some(Session { pid: 4242, name: "Fix the cart".into(), folder: "shop".into(), waiting: None })));
        let waiting = r#"{"pid":7,"cwd":"/Users/alex/Developer/shop","status":"waiting","waitingFor":"input needed"}"#;
        assert_eq!(parse(waiting), Ok(Some(Session { pid: 7, name: "shop".into(), folder: "shop".into(), waiting: Some("input needed".into()) })));
        assert_eq!(parse(r#"{"pid":7,"cwd":"/tmp","status":"idle"}"#), Ok(None));
        assert_eq!(parse(r#"{"pid":7,"cwd":"/tmp"}"#), Ok(None));
        assert_eq!(parse(r#"{"pid":7,"cwd":"/tmp","status":"busy","spare":true}"#), Ok(None));
        assert_eq!(parse(r#"{"pid":7,"cwd":"/tm"#), Err(()));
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
}

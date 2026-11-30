//! VS Code for `deck`, as the Stream Deck's profile has it: through the bridge of the Galleon Dev
//! Deck extension, which the focused window of VS Code keeps in `~/.galleon-deck/state.json` (git,
//! problems, unsaved files, debug, terminals, the editor's tabs, the nine keys of its page as SVG
//! images and the palette they're drawn in, rewritten at each change and every 20 s) and which
//! takes commands from files dropped in `~/.galleon-deck/cmd/`: a press of one of its keys
//! (`slot`: run, or cancel while it runs) or one of the VS Code commands it allows (`command`), for
//! the owner window and within 10 s. The rest of the profile are shortcuts (`press`), sent to VS
//! Code's process, and the recent projects, read from VS Code's own storage (`recent`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication};
use objc2_foundation::NSString;
use serde::Deserialize;

pub const BUNDLES: &[&str] = &["com.microsoft.VSCode", "com.microsoft.VSCodeInsiders"];

/// The bridge's folder.
pub fn dir() -> PathBuf {
    crate::config::home().join(".galleon-deck")
}

/// What the bridge says of the window of VS Code that owns it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct State {
    pub owner: String,
    /// False once the window closed, with no other to take over.
    pub active: bool,
    pub workspace: String,
    pub folder: String,
    pub git: Option<Git>,
    pub problems: Problems,
    pub unsaved: u32,
    pub debug: Debug,
    pub terminals: Terminals,
    pub editor: Editor,
    /// The npm scripts that run.
    pub running: Vec<String>,
    /// The keys of the extension's page, as it shows it now (home, scripts or release): nine.
    pub slots: Vec<Option<Slot>>,
    /// The keys that are always there: `align`.
    pub fixed: HashMap<String, Slot>,
    pub palette: Option<Palette>,
    /// How the last press that went on for a while ended.
    pub outcome: Option<Outcome>,
}

/// A press that went on for a while (`complete` in the extension), as it ended.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Outcome {
    pub id: String,
    /// `success`, `error` or `canceled`.
    pub result: String,
    /// When, in ms since 1970.
    pub ts: f64,
}

/// Something that goes on in VS Code: its key (as the extension's, so that its outcome is found
/// by it) and its name for the bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub id: String,
    pub label: String,
}

impl Task {
    fn new(id: impl Into<String>) -> Task {
        let id = id.into();
        Task { label: label(&id), id }
    }
}

/// The name of one of the extension's keys, for the bar: an npm script's own name, a release's.
pub fn label(id: &str) -> String {
    use crate::i18n::t;
    match id {
        "sync" => "Sync".into(),
        "tsc" => "Typecheck".into(),
        "align" => t("Allinea", "Align").into(),
        "debug" => "Debug".into(),
        _ => match (id.strip_prefix("script-").and_then(unhex), id.strip_prefix("rel-")) {
            (Some(name), _) => name,
            (_, Some(rel)) => format!("Release {rel}"),
            _ => id.to_string(),
        },
    }
}

/// The key of the npm script `name`, as the extension names it.
pub fn script_key(name: &str) -> String {
    format!("script-{}", hex(name))
}

/// The extension's names of the scripts' keys are their names in hex.
fn hex(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<String> {
    let bytes = (0..text.len()).step_by(2).map(|i| text.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect::<Option<Vec<u8>>>()?;
    String::from_utf8(bytes).ok()
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Git {
    pub branch: String,
    pub detached: bool,
    pub upstream: bool,
    pub ahead: u32,
    pub behind: u32,
    pub changes: u32,
    pub conflicts: u32,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Problems {
    pub e: u32,
    pub w: u32,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Debug {
    pub count: u32,
    pub name: String,
    pub paused: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Terminals {
    pub count: u32,
    /// -1: none in use.
    pub index: i32,
    pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Editor {
    pub file: String,
    pub tabs: u32,
    pub index: i32,
}

/// A key of the extension: what it does, and its image.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Slot {
    #[serde(rename = "scriptId")]
    pub id: String,
    /// The image as the bridge has it, a data URI; emptied once it's a file (`image`).
    pub svg: String,
    /// `running` while what it started goes on: a press then cancels it.
    pub status: String,
    /// The image in the cache, or with the made-up data a file of their folder.
    pub image: Option<String>,
}

impl Slot {
    pub fn running(&self) -> bool {
        self.status == "running"
    }

    /// Nothing there: a key the extension leaves empty on a page of scripts.
    pub fn blank(&self) -> bool {
        self.id.starts_with("blank-")
    }
}

/// The colors the extension draws its keys in (Catppuccin Mocha), `#rrggbb`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Palette {
    pub bg: String,
    pub mantle: String,
    pub crust: String,
    pub surface: String,
    pub overlay: String,
    pub subtext: String,
    pub text: String,
    pub yellow: String,
    pub green: String,
    pub red: String,
    pub blue: String,
}

impl State {
    /// A window of VS Code has the bridge, and takes its commands.
    pub fn live(&self) -> bool {
        self.active && !self.owner.is_empty()
    }

    /// The ten keys of the page: the nine of the extension, then `align`.
    pub fn keys(&self) -> Vec<Option<&Slot>> {
        let mut keys: Vec<Option<&Slot>> = (0..9).map(|i| self.slots.get(i).and_then(Option::as_ref).filter(|s| !s.blank())).collect();
        keys.push(self.fixed.get("align"));
        keys
    }

    /// The slot with `id`, wherever it is.
    pub fn slot(&self, id: &str) -> Option<&Slot> {
        self.slots.iter().flatten().chain(self.fixed.values()).find(|s| s.id == id)
    }

    /// What goes on now: the presses of the extension's keys that haven't finished (those of the
    /// page it shows, and align), the npm scripts that run, and a debug session.
    pub fn tasks(&self) -> Vec<Task> {
        let mut tasks: Vec<Task> = Vec::new();
        let pressed = self.slots.iter().flatten().chain(self.fixed.values()).filter(|s| s.running()).map(|s| Task::new(s.id.clone()));
        let scripts = self.running.iter().map(|name| Task { id: script_key(name), label: name.clone() });
        for task in pressed.chain(scripts) {
            if !tasks.iter().any(|t| t.id == task.id) {
                tasks.push(task);
            }
        }
        if self.debug.count > 0 {
            let label = if self.debug.name.is_empty() { "Debug".to_string() } else { self.debug.name.clone() };
            tasks.push(Task { id: "debug".into(), label });
        }
        tasks
    }
}

/// The state in `dir`, its images written to `cache` as files: `kept` has those of the last
/// state, which stay as long as this one may still be drawn with them; the others go. None while
/// there's no bridge (the extension never ran).
pub fn read(dir: &Path, cache: &Path, kept: &mut HashSet<PathBuf>) -> Option<State> {
    let text = std::fs::read_to_string(dir.join("state.json")).ok()?;
    let mut state: State = match serde_json::from_str(&text) {
        Ok(s) => s,
        Err(e) => {
            crate::log(&format!("deck: state.json: {e}"));
            return None;
        }
    };
    let _ = std::fs::create_dir_all(cache);
    let mut now = HashSet::new();
    for slot in state.slots.iter_mut().flatten().chain(state.fixed.values_mut()) {
        let svg = std::mem::take(&mut slot.svg);
        let Some(bytes) = svg.strip_prefix("data:image/svg+xml;base64,").and_then(unbase64) else { continue };
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        bytes.hash(&mut hasher);
        let path = cache.join(format!("{:016x}.svg", hasher.finish()));
        if !path.exists() {
            let tmp = path.with_extension("tmp");
            if std::fs::write(&tmp, &bytes).is_err() || std::fs::rename(&tmp, &path).is_err() {
                continue;
            }
        }
        slot.image = Some(path.to_string_lossy().into_owned());
        now.insert(path);
    }
    // An image is drawn once for its path: one of an older state is never needed again
    if let Ok(entries) = std::fs::read_dir(cache) {
        for e in entries.flatten() {
            let path = e.path();
            if path.extension().is_some_and(|x| x == "svg") && !now.contains(&path) && !kept.contains(&path) {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    *kept = now;
    Some(state)
}

/// Base64 (with or without padding, no line breaks) to bytes.
fn unbase64(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let text = text.trim().trim_end_matches('=');
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut count) = (0u32, 0);
    for c in text.bytes() {
        bits = (bits << 6) | value(c)?;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    Some(out)
}

/// Tells apart the files of the commands dropped in the same millisecond.
static SERIAL: AtomicU64 = AtomicU64::new(0);

/// Drops a command for the bridge's owner window: written aside, then renamed, as the bridge reads
/// any `.json` there as soon as it's there.
fn drop_command(owner: &str, mut body: serde_json::Value) -> bool {
    let cmd = dir().join("cmd");
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    body["owner"] = owner.into();
    body["ts"] = ts.into();
    let name = format!("rustybar-{ts}-{}", SERIAL.fetch_add(1, Ordering::Relaxed));
    let (tmp, file) = (cmd.join(format!("{name}.tmp")), cmd.join(format!("{name}.json")));
    let ok = std::fs::write(&tmp, body.to_string()).and_then(|_| std::fs::rename(&tmp, &file)).is_ok();
    if !ok {
        crate::log("deck: can't write a command for VS Code");
    }
    ok
}

/// Presses the extension's key `id`: what it does, or, while that runs, stops it.
pub fn slot(owner: &str, id: &str, cancel: bool) -> bool {
    drop_command(owner, serde_json::json!({ "slot": id, "action": if cancel { "cancel" } else { "run" } }))
}

/// Runs a command of VS Code (one of those the bridge allows) `times` times.
pub fn command(owner: &str, command: &str, args: serde_json::Value, times: u32) -> bool {
    let mut body = serde_json::json!({ "command": command, "times": times.clamp(1, 10) });
    if !args.is_null() {
        body["args"] = args;
    }
    drop_command(owner, body)
}

/// VS Code, if it runs: the one in front, else the first.
fn app() -> Option<objc2::rc::Retained<NSRunningApplication>> {
    let mut apps = Vec::new();
    for bundle in BUNDLES {
        apps.extend(NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(bundle)).iter().filter(|a| !a.isTerminated()));
    }
    apps.iter().position(|a| a.isActive()).map(|i| apps.swap_remove(i)).or_else(|| apps.into_iter().next())
}

/// Sends the shortcut `code` with `flags` (see `compose::press`) to VS Code: brought to the front
/// first, if it isn't, as it takes keys only there. On the main thread. False when it doesn't run.
pub fn press(code: u16, flags: u64) -> bool {
    let Some(app) = app() else { return false };
    let pid = app.processIdentifier();
    if app.isActive() {
        crate::compose::press(pid, code, flags);
    } else {
        app.activateWithOptions(NSApplicationActivationOptions::empty());
        crate::runtime::after(0.25, move |_| crate::compose::press(pid, code, flags));
    }
    true
}

/// Brings VS Code to the front, or opens it.
pub fn show() {
    match app() {
        Some(app) => {
            app.activateWithOptions(NSApplicationActivationOptions::empty());
        }
        None => crate::runtime::open_app(BUNDLES[0]),
    }
}

/// A project VS Code opened lately: a folder or a workspace.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Project {
    pub name: String,
    pub path: String,
}

/// The projects VS Code opened last, the latest first: the folders and workspaces on this Mac that
/// are still there, at most `max`. From VS Code's storage (`history.recentlyOpenedPathsList`):
/// shared by its profiles since 1.148, in the global storage before. Blocking: a background thread.
pub fn recent(max: usize) -> Vec<Project> {
    let home = crate::config::home();
    let stores = [home.join(".vscode-shared/sharedStorage/state.vscdb"), home.join("Library/Application Support/Code/User/globalStorage/state.vscdb")];
    for store in stores.iter().filter(|p| p.is_file()) {
        let Ok(db) = super::wa::Db::open(store) else { continue };
        let mut value = Vec::new();
        let _ = db.each("SELECT value FROM ItemTable WHERE key = 'history.recentlyOpenedPathsList'", &[], |row| value = row.blob(0));
        if value.is_empty() {
            continue;
        }
        return projects(&String::from_utf8_lossy(&value), max, |p| Path::new(p).exists());
    }
    Vec::new()
}

/// The local folders and workspaces of a `history.recentlyOpenedPathsList`, that `exists`.
fn projects(json: &str, max: usize, exists: impl Fn(&str) -> bool) -> Vec<Project> {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct List {
        entries: Vec<Entry>,
    }
    #[derive(Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    struct Entry {
        folder_uri: Option<String>,
        workspace: Option<Workspace>,
        remote_authority: Option<String>,
    }
    #[derive(Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    struct Workspace {
        config_path: Option<String>,
    }
    let Ok(list) = serde_json::from_str::<List>(json) else { return Vec::new() };
    let mut seen = HashSet::new();
    list.entries
        .into_iter()
        .filter(|e| e.remote_authority.is_none())
        .filter_map(|e| {
            let (uri, workspace) = match (e.folder_uri, e.workspace.and_then(|w| w.config_path)) {
                (Some(uri), _) => (uri, false),
                (None, Some(uri)) => (uri, true),
                _ => return None,
            };
            let path = percent_decode(uri.strip_prefix("file://")?);
            let base = path.trim_end_matches('/').rsplit('/').next().unwrap_or(&path);
            let name = if workspace { base.trim_end_matches(".code-workspace").to_string() } else { base.to_string() };
            Some(Project { name, path })
        })
        .filter(|p| exists(&p.path) && seen.insert(p.path.clone()))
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

/// Opens a project in VS Code, as `open -b` does, without a process of our own.
pub fn open(project: &Project) {
    use objc2_app_kit::{NSWorkspace, NSWorkspaceOpenConfiguration};
    use objc2_foundation::{NSArray, NSURL};
    let ws = NSWorkspace::sharedWorkspace();
    let bundle = app().and_then(|a| a.bundleIdentifier()).map(|b| b.to_string()).unwrap_or_else(|| BUNDLES[0].to_string());
    let Some(app_url) = ws.URLForApplicationWithBundleIdentifier(&NSString::from_str(&bundle)) else { return };
    let url = NSURL::fileURLWithPath(&NSString::from_str(&project.path));
    let config = NSWorkspaceOpenConfiguration::configuration();
    config.setActivates(true);
    ws.openURLs_withApplicationAtURL_configuration_completionHandler(&NSArray::from_retained_slice(&[url]), &app_url, &config, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_on() {
        let state: State = serde_json::from_str(
            r#"{"active": true, "owner": "w", "running": ["dev", "test:unit"],
                "slots": [{"scriptId": "tsc", "status": "running"}, {"scriptId": "sync", "status": "idle"},
                          {"scriptId": "script-646576", "status": "running"}, {"scriptId": "rel-prod", "status": "running"}],
                "fixed": {"align": {"scriptId": "align", "status": "running"}},
                "debug": {"count": 1, "name": "Launch API", "paused": false},
                "outcome": {"id": "sync", "result": "error", "ts": 1795697367319}}"#,
        )
        .unwrap();
        let labels: Vec<String> = state.tasks().into_iter().map(|t| t.label).collect();
        assert_eq!(labels, ["Typecheck", "dev", "Release prod", &label("align"), "test:unit", "Launch API"]);
        assert_eq!(state.outcome.as_ref().map(|o| (o.id.as_str(), o.result.as_str())), Some(("sync", "error")));
        assert_eq!(label(&format!("script-{}", hex("build:ü"))), "build:ü");
        assert_eq!(label("script-zz"), "script-zz", "not hex: as it is");
    }

    #[test]
    fn base64_with_and_without_padding() {
        assert_eq!(unbase64("PHN2Zy8+").as_deref(), Some(&b"<svg/>"[..]));
        assert_eq!(unbase64("YWI=").as_deref(), Some(&b"ab"[..]));
        assert_eq!(unbase64("YQ").as_deref(), Some(&b"a"[..]));
        assert_eq!(unbase64("a b"), None);
    }

    #[test]
    fn the_bridge_state_with_its_keys() {
        let json = r#"{"owner":"abc","active":true,"workspace":"shop","git":{"branch":"main","ahead":1},
            "problems":{"e":0,"w":3},"slots":[{"scriptId":"git","svg":"data:image/svg+xml;base64,PHN2Zy8+","status":"idle"},null,
            {"scriptId":"blank-2","svg":"","status":"idle"}],"fixed":{"align":{"scriptId":"align","svg":"","status":"running"}},"tsc":{"r":"ok"}}"#;
        let state: State = serde_json::from_str(json).unwrap();
        assert!(state.live());
        assert_eq!(state.git.as_ref().map(|g| (g.branch.as_str(), g.ahead)), Some(("main", 1)));
        let keys = state.keys();
        assert_eq!(keys.len(), 10);
        assert_eq!(keys[0].map(|s| s.id.as_str()), Some("git"));
        assert!(keys[1].is_none() && keys[2].is_none(), "nothing, and a blank key, are empty");
        assert!(keys[9].is_some_and(|s| s.running()));
        // A window that closed
        let gone: State = serde_json::from_str(r#"{"owner":"","active":false,"ts":1}"#).unwrap();
        assert!(!gone.live());
    }

    #[test]
    fn images_become_files_and_old_ones_go() {
        let dir = std::env::temp_dir().join(format!("rustybar-deck-{}", std::process::id()));
        let cache = dir.join("cache");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let write = |svg: &str| std::fs::write(dir.join("state.json"), format!(r#"{{"owner":"a","active":true,"slots":[{{"scriptId":"git","svg":"data:image/svg+xml;base64,{svg}"}}]}}"#)).unwrap();
        let mut kept = HashSet::new();
        write("PHN2Zy8+");
        let first = read(&dir, &cache, &mut kept).unwrap().slots[0].clone().unwrap().image.unwrap();
        assert_eq!(std::fs::read(&first).unwrap(), b"<svg/>");
        write("PHN2ZyAvPg==");
        let second = read(&dir, &cache, &mut kept).unwrap().slots[0].clone().unwrap().image.unwrap();
        assert!(Path::new(&first).exists(), "the last state's image stays a state longer");
        write("PHN2Zy8+");
        read(&dir, &cache, &mut kept).unwrap();
        assert!(Path::new(&first).exists() && Path::new(&second).exists());
        write("PGcvPg==");
        read(&dir, &cache, &mut kept).unwrap();
        assert!(!Path::new(&second).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recent_projects_are_local_folders_and_workspaces() {
        let json = r#"{"entries":[
            {"folderUri":"file:///Users/me/Developer/shop"},
            {"fileUri":"file:///Users/me/notes.md"},
            {"workspace":{"id":"1","configPath":"file:///Users/me/work/All%20of%20it.code-workspace"}},
            {"folderUri":"vscode-remote://ssh-remote%2Bbox/home/me/app","remoteAuthority":"ssh-remote+box"},
            {"folderUri":"file:///Users/me/Developer/gone"},
            {"folderUri":"file:///Users/me/Developer/shop"},
            {"folderUri":"file:///Users/me/Developer/caf%C3%A8"}]}"#;
        let list = projects(json, 10, |p| !p.ends_with("gone"));
        let names: Vec<&str> = list.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["shop", "All of it", "cafè"]);
        assert_eq!(list[1].path, "/Users/me/work/All of it.code-workspace");
        assert_eq!(projects(json, 1, |_| true).len(), 1);
    }
}

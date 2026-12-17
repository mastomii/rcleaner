//! Deep uninstall: run an app's own uninstaller, wait for it to finish, then look for what it
//! left behind (folders, shortcuts, registry keys) so the person can remove that too.
//!
//! Matching is deliberately strict. A trace is only pre-ticked (`sure`) when it can hardly
//! belong to anything else: the install folder itself, a folder or key carrying the app's own
//! name, or an entry that points into the install folder. Anything looser is listed unticked.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

use crate::programs::Program;

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum TraceKind {
    Folder,
    File,
    Shortcut,
    RegKey,
    RegValue,
}

impl TraceKind {
    pub fn label(self) -> &'static str {
        match self {
            TraceKind::Folder => "Folder",
            TraceKind::File => "File",
            TraceKind::Shortcut => "Shortcut",
            TraceKind::RegKey => "Registry key",
            TraceKind::RegValue => "Registry value",
        }
    }
    pub fn is_registry(self) -> bool {
        matches!(self, TraceKind::RegKey | TraceKind::RegValue)
    }
}

#[derive(Clone, Debug)]
pub struct Trace {
    pub kind: TraceKind,
    /// A file-system path, or a full registry key ("HKEY_CURRENT_USER\\Software\\...").
    pub path: String,
    /// The value name, for `RegValue`.
    pub value: Option<String>,
    pub size: u64,
    /// Certain to belong to the app: ticked by default.
    pub sure: bool,
}

pub const WAITING: u8 = 0;
pub const STILL_THERE: u8 = 1;
pub const SCANNING: u8 = 2;
pub const DONE: u8 = 3;
pub const FAILED: u8 = 4;
pub const CANCELLED: u8 = 5;

/// Shared state of one deep uninstall, polled by the UI.
#[derive(Default)]
pub struct Job {
    pub stage: AtomicU8,
    /// Set by the UI: stop waiting for the uninstaller and scan now.
    pub look_now: AtomicBool,
    pub cancel: AtomicBool,
    pub result: Mutex<Option<Vec<Trace>>>,
    pub error: Mutex<Option<String>>,
}

pub struct Report {
    pub removed: u64,
    pub bytes: u64,
    pub failed: Vec<(String, String)>,
    pub backup: Option<PathBuf>,
}

/// Start the uninstaller of `p` and, once it is done, scan for leftovers. `others` are the
/// other installed programs; nothing they own is ever listed.
pub fn start(p: Program, others: Vec<Program>) -> Arc<Job> {
    let job = Arc::new(Job::default());
    let j = job.clone();
    std::thread::spawn(move || {
        // the footprint is taken first: the uninstaller is about to erase what describes the app
        let fp = Footprint::of(&p, &others);
        let run = match launch(&p.uninstall) {
            Ok(r) => r,
            Err(e) => {
                *j.error.lock().unwrap() = Some(e);
                j.stage.store(FAILED, SeqCst);
                return;
            }
        };
        loop {
            if j.cancel.load(SeqCst) {
                j.stage.store(CANCELLED, SeqCst);
                return;
            }
            if j.look_now.load(SeqCst) {
                break;
            }
            if !run.active() {
                if !key_exists(&p.key) {
                    break;
                }
                // the uninstaller is gone but the app is still registered: it was cancelled,
                // or it handed over to a process we cannot follow. Let the person decide.
                j.stage.store(STILL_THERE, SeqCst);
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        j.stage.store(SCANNING, SeqCst);
        // uninstallers often delete their last files a moment after they exit
        std::thread::sleep(std::time::Duration::from_millis(900));
        let traces = scan(&fp);
        *j.result.lock().unwrap() = Some(traces);
        j.stage.store(DONE, SeqCst);
    });
    job
}

// --- names -----------------------------------------------------------------------------

/// Lowercase letters and digits only: "7-Zip" -> "7zip", "Mozilla Firefox" -> "mozillafirefox".
fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// Names too common to identify one app, or shared by a whole vendor.
const GENERIC: &[&str] = &[
    "microsoft", "windows", "common", "commonfiles", "programs", "program", "temp", "system", "users", "public",
    "default", "packages", "intel", "amd", "nvidia", "google", "adobe", "apple", "oracle", "java", "python",
    "update", "updater", "setup", "install", "installer", "uninstall", "data", "cache", "config", "settings",
    "app", "apps", "application", "games", "game", "tools", "driver", "drivers", "classes", "policies",
    "wow6432node", "clients", "software", "bin", "lib", "local", "roaming", "desktop", "startup", "accessories",
];

/// The key of a file or folder name. Dot-names (".git", ".config") are somebody's working
/// data, never an installed app, so they match nothing.
fn entry_key(name: &std::ffi::OsStr) -> String {
    let n = name.to_string_lossy();
    if n.starts_with('.') { String::new() } else { norm(&n) }
}

fn generic(key: &str) -> bool {
    key.chars().count() < 3 || GENERIC.contains(&key)
}

/// The display name without version numbers and architecture tags:
/// "7-Zip 24.08 (x64)" -> "7-Zip", "Mozilla Firefox (x64 en-US)" -> "Mozilla Firefox".
fn name_words(display: &str) -> Vec<String> {
    let mut plain = String::new();
    let mut depth = 0i32;
    for c in display.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    let mut words: Vec<String> = plain.split_whitespace().map(|w| w.to_string()).collect();
    let tag = |w: &str| {
        let l = w.to_ascii_lowercase();
        let versionish = {
            let v = l.strip_prefix('v').unwrap_or(&l);
            v.contains('.') && v.chars().all(|c| c.is_ascii_digit() || c == '.') && v.chars().any(|c| c.is_ascii_digit())
        };
        versionish || matches!(l.as_str(), "x64" | "x86" | "64-bit" | "32-bit" | "amd64" | "arm64" | "version" | "-")
    };
    while words.len() > 1 && words.last().is_some_and(|w| tag(w)) {
        words.pop();
    }
    words
}

/// The publisher without company suffixes: "Acme Software Ltd" -> ["Acme", "Software"].
fn publisher_words(publisher: &str) -> Vec<String> {
    let mut words: Vec<String> = publisher
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
        .map(|w| w.to_string())
        .collect();
    let suffix = |w: &str| {
        matches!(
            w.trim_end_matches('.').to_ascii_lowercase().as_str(),
            "inc" | "llc" | "ltd" | "corporation" | "corp" | "gmbh" | "co" | "sa" | "s.a" | "ag" | "bv" | "b.v" | "limited"
                | "company" | "pty" | "srl" | "s.r.o" | "oy" | "ab" | "kg" | "plc"
        )
    };
    while words.len() > 1 && words.last().is_some_and(|w| suffix(w)) {
        words.pop();
    }
    if words.len() > 1 && words[0].eq_ignore_ascii_case("the") {
        words.remove(0);
    }
    words
}

/// What identifies one installed app, recorded before its uninstaller runs.
pub struct Footprint {
    pub key: String,
    pub uninstall: String,
    pub location: Option<PathBuf>,
    /// Normalised names that mean this app wherever they appear.
    pub names: Vec<String>,
    /// The name without its publisher prefix; only trusted inside a publisher's own folder.
    pub alt: Option<String>,
    /// Normalised publisher names: folders that may hold the app, never traces themselves.
    pub publishers: Vec<String>,
    /// Another installed program goes by the same name: nothing found by name is pre-ticked.
    pub shared: bool,
    pub other_locations: Vec<PathBuf>,
}

impl Footprint {
    pub fn of(p: &Program, others: &[Program]) -> Footprint {
        let words = name_words(&p.name);
        let name_key = norm(&words.join(" "));
        let pub_words = publisher_words(&p.publisher);
        let mut publishers = Vec::new();
        let full = norm(&pub_words.join(" "));
        if full.chars().count() >= 3 {
            publishers.push(full);
        }
        if let Some(first) = pub_words.first().map(|w| norm(w)) {
            if first.chars().count() >= 4 && !publishers.contains(&first) {
                publishers.push(first);
            }
        }
        let location = p
            .location
            .as_deref()
            .map(|l| PathBuf::from(l.trim().trim_matches('"').trim_end_matches(['\\', '/'])))
            .filter(|l| l.is_absolute() && !protected(l));
        let mut names = Vec::new();
        if !generic(&name_key) && !publishers.contains(&name_key) {
            names.push(name_key.clone());
        }
        // the name without a leading publisher word: "Mozilla Firefox" -> "firefox"
        let alt = (words.len() > 1 && pub_words.first().is_some_and(|f| f.eq_ignore_ascii_case(&words[0])))
            .then(|| norm(&words[1..].join(" ")))
            .filter(|a| !generic(a));
        let other_locations: Vec<PathBuf> = others
            .iter()
            .filter(|o| o.key != p.key)
            .filter_map(|o| o.location.as_deref())
            .map(|l| PathBuf::from(l.trim().trim_matches('"').trim_end_matches(['\\', '/'])))
            .filter(|l| l.is_absolute())
            .collect();
        if let Some(folder) = location.as_ref().and_then(|l| l.file_name()).map(|f| norm(&f.to_string_lossy())) {
            let taken = other_locations.iter().any(|o| o.file_name().is_some_and(|f| norm(&f.to_string_lossy()) == folder));
            if !generic(&folder) && !publishers.contains(&folder) && !names.contains(&folder) && !taken {
                names.push(folder);
            }
        }
        let shared = others.iter().filter(|o| o.key != p.key).any(|o| norm(&name_words(&o.name).join(" ")) == name_key);
        Footprint { key: p.key.clone(), uninstall: p.uninstall.clone(), location, names, alt, publishers, shared, other_locations }
    }
}

// --- safety ----------------------------------------------------------------------------

fn lower(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// True when `inner` is `outer` or lies inside it (case-insensitive, by path component).
fn within(inner: &Path, outer: &Path) -> bool {
    let (a, b) = (lower(inner), lower(outer));
    a == b || a.starts_with(&format!("{b}\\"))
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute())
}

/// Places that must never be offered for removal: drive roots, Windows, the profile and
/// program folders themselves, and anything that contains one of them.
pub fn protected(p: &Path) -> bool {
    if p.parent().is_none() || !p.is_absolute() {
        return true;
    }
    if let Some(win) = env_path("WINDIR").or_else(|| env_path("SystemRoot")) {
        if within(p, &win) {
            return true;
        }
    }
    let mut special: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "PUBLIC", "CommonProgramFiles", "CommonProgramFiles(x86)", "TEMP"]
        .iter()
        .filter_map(|n| env_path(n))
        .collect();
    if let Some(home) = env_path("USERPROFILE") {
        for sub in ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos", "AppData", "AppData\\LocalLow", "OneDrive"] {
            special.push(home.join(sub));
        }
    }
    if let Some(local) = env_path("LOCALAPPDATA") {
        special.push(local.join("Programs"));
    }
    // equal to a special folder, or an ancestor of one
    special.iter().any(|s| within(s, p))
}

// --- scanning --------------------------------------------------------------------------

fn dir_size(root: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    let mut seen = 0usize;
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            seen += 1;
            if seen > 300_000 {
                return total;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(e.path());
            } else if let Ok(m) = e.metadata() {
                total += m.len();
            }
        }
    }
    total
}

struct Found {
    out: Vec<Trace>,
}

impl Found {
    fn has(&self, kind_reg: bool, path: &str, value: Option<&str>) -> bool {
        self.out.iter().any(|t| t.kind.is_registry() == kind_reg && t.path.eq_ignore_ascii_case(path) && t.value.as_deref() == value)
    }
    fn fs(&mut self, fp: &Footprint, kind: TraceKind, path: &Path, sure: bool) {
        if protected(path) || fp.other_locations.iter().any(|o| within(o, path)) {
            return;
        }
        let s = path.to_string_lossy().to_string();
        if self.has(false, &s, None) {
            return;
        }
        let size = if path.is_dir() { dir_size(path) } else { std::fs::metadata(path).map(|m| m.len()).unwrap_or(0) };
        self.out.push(Trace { kind, path: s, value: None, size, sure });
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    fn reg(&mut self, kind: TraceKind, key: String, value: Option<String>, sure: bool) {
        if !self.has(true, &key, value.as_deref()) {
            self.out.push(Trace { kind, path: key, value, size: 0, sure });
        }
    }
}

/// Folders named after the app directly inside `roots`, or inside a folder named after its
/// publisher there.
fn scan_dirs(fp: &Footprint, roots: &[PathBuf], found: &mut Found) {
    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else { continue };
        for e in rd.flatten() {
            if !e.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let n = entry_key(&e.file_name());
            if fp.names.contains(&n) {
                found.fs(fp, TraceKind::Folder, &e.path(), !fp.shared);
            } else if fp.publishers.contains(&n) {
                let Ok(inner) = std::fs::read_dir(e.path()) else { continue };
                let (mut hits, mut total) = (0usize, 0usize);
                for c in inner.flatten() {
                    total += 1;
                    if !c.file_type().is_ok_and(|t| t.is_dir()) {
                        continue;
                    }
                    let cn = entry_key(&c.file_name());
                    let by_name = fp.names.contains(&cn);
                    if by_name || (!cn.is_empty() && fp.alt.as_deref() == Some(cn.as_str())) {
                        hits += 1;
                        // the short name is only certain inside a vendor folder that is the vendor's alone
                        found.fs(fp, TraceKind::Folder, &c.path(), !fp.shared && (by_name || !generic(&n)));
                    }
                }
                // a publisher folder that would be left empty is offered too, never pre-ticked
                if hits > 0 && hits == total && !generic(&n) {
                    found.fs(fp, TraceKind::Folder, &e.path(), false);
                }
            }
        }
    }
}

/// Case-insensitive search for `needle` in `hay`, as plain bytes and as UTF-16LE.
fn mentions(hay: &[u8], needle: &str) -> bool {
    if needle.len() < 6 {
        return false;
    }
    let hay: Vec<u8> = hay.iter().map(|b| b.to_ascii_lowercase()).collect();
    let plain = needle.to_ascii_lowercase().into_bytes();
    let wide: Vec<u8> = needle.to_ascii_lowercase().encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let has = |n: &[u8]| hay.windows(n.len()).any(|w| w == n);
    has(&plain) || has(&wide)
}

/// Shortcuts that are named after the app or point into its install folder. In a Start Menu
/// root (`true`) the search goes into sub-folders and a folder named after the app counts too;
/// on a desktop or the taskbar only the shortcut files themselves are looked at, because a
/// folder there is the person's own.
fn scan_shortcuts(fp: &Footprint, roots: &[(PathBuf, bool)], found: &mut Found) {
    let loc = fp.location.as_ref().map(|l| format!("{}\\", l.to_string_lossy()));
    let mut stack: Vec<(PathBuf, u32, bool)> = roots.iter().map(|(r, menu)| (r.clone(), 0, *menu)).collect();
    while let Some((dir, depth, menu)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            let path = e.path();
            if ft.is_dir() {
                if !menu {
                    continue;
                }
                if fp.names.contains(&entry_key(&e.file_name())) {
                    found.fs(fp, TraceKind::Folder, &path, !fp.shared);
                } else if depth < 3 {
                    stack.push((path, depth + 1, menu));
                }
                continue;
            }
            if !path.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                continue;
            }
            let points_in = loc.as_deref().is_some_and(|l| {
                std::fs::metadata(&path).is_ok_and(|m| m.len() <= 256 * 1024) && std::fs::read(&path).is_ok_and(|b| mentions(&b, l))
            });
            let stem = path.file_stem().map(|s| norm(&s.to_string_lossy())).unwrap_or_default();
            if points_in {
                found.fs(fp, TraceKind::Shortcut, &path, true);
            } else if fp.names.contains(&stem) {
                found.fs(fp, TraceKind::Shortcut, &path, !fp.shared);
            }
        }
    }
}

fn unique(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for p in paths {
        if !out.iter().any(|o| lower(o) == lower(&p)) {
            out.push(p);
        }
    }
    out
}

fn data_roots() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = ["APPDATA", "LOCALAPPDATA", "ProgramData", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"].iter().filter_map(|n| env_path(n)).collect();
    if let Some(l) = env_path("LOCALAPPDATA") {
        v.push(l.join("Programs"));
    }
    if let Some(h) = env_path("USERPROFILE") {
        v.push(h.join("AppData").join("LocalLow"));
    }
    unique(v)
}

fn shortcut_roots() -> Vec<(PathBuf, bool)> {
    let mut v = Vec::new();
    for base in ["APPDATA", "ProgramData"] {
        if let Some(b) = env_path(base) {
            v.push((b.join("Microsoft").join("Windows").join("Start Menu").join("Programs"), true));
        }
    }
    if let Some(a) = env_path("APPDATA") {
        v.push((a.join("Microsoft").join("Internet Explorer").join("Quick Launch").join("User Pinned").join("TaskBar"), false));
    }
    for base in ["USERPROFILE", "PUBLIC"] {
        if let Some(b) = env_path(base) {
            v.push((b.join("Desktop"), false));
        }
    }
    v
}

/// Everything the app left behind, the certain finds first.
pub fn scan(fp: &Footprint) -> Vec<Trace> {
    let mut found = Found { out: Vec::new() };
    if let Some(loc) = &fp.location {
        if loc.is_dir() {
            found.fs(fp, TraceKind::Folder, loc, true);
        }
    }
    scan_dirs(fp, &data_roots(), &mut found);
    scan_shortcuts(fp, &shortcut_roots(), &mut found);
    scan_registry(fp, &mut found);
    let mut out = found.out;
    out.sort_by(|a, b| b.sure.cmp(&a.sure).then(a.kind.cmp(&b.kind)).then_with(|| a.path.to_lowercase().cmp(&b.path.to_lowercase())));
    out
}

#[cfg(windows)]
fn key_exists(full: &str) -> bool {
    crate::registry::split_path(full).and_then(|(r, s)| crate::registry::open(r, s)).is_some()
}

#[cfg(not(windows))]
fn key_exists(_full: &str) -> bool {
    false
}

#[cfg(windows)]
fn scan_registry(fp: &Footprint, found: &mut Found) {
    use crate::registry::{open, root_name, HKCU, HKLM, RUN, RUN32};
    // keys named after the app under the software hives
    for (root, base) in [(HKCU, "Software"), (HKLM, "SOFTWARE"), (HKLM, r"SOFTWARE\WOW6432Node")] {
        let Some(k) = open(root, base) else { continue };
        for sub in k.subkeys() {
            let n = norm(&sub);
            let full = format!("{}\\{}\\{}", root_name(root), base, sub);
            if fp.names.contains(&n) {
                found.reg(TraceKind::RegKey, full, None, !fp.shared);
            } else if fp.publishers.contains(&n) {
                let Some(pk) = open(root, &format!("{base}\\{sub}")) else { continue };
                let children = pk.subkeys();
                let mut hits = 0usize;
                for c in &children {
                    let cn = norm(c);
                    let by_name = fp.names.contains(&cn);
                    if by_name || fp.alt.as_deref() == Some(cn.as_str()) {
                        hits += 1;
                        found.reg(TraceKind::RegKey, format!("{full}\\{c}"), None, !fp.shared && (by_name || !generic(&n)));
                    }
                }
                if hits > 0 && hits == children.len() && pk.values().is_empty() && !generic(&n) {
                    found.reg(TraceKind::RegKey, full, None, false);
                }
            }
        }
    }
    // the uninstall entry itself, when the uninstaller left it
    if key_exists(&fp.key) {
        let folder_gone = fp.location.as_ref().is_some_and(|l| !l.exists());
        let tool_gone = crate::sys::command_target(&fp.uninstall).is_some_and(|t| !t.exists());
        found.reg(TraceKind::RegKey, fp.key.clone(), None, folder_gone || tool_gone);
    }
    // entries that point into the install folder
    let Some(loc) = fp.location.as_ref().map(|l| format!("{}\\", l.to_string_lossy()).to_lowercase()) else { return };
    if loc.len() < 8 {
        return;
    }
    let points_in = |s: &str| crate::sys::expand_env(s).to_lowercase().contains(&loc);
    for (root, path) in [(HKCU, RUN), (HKLM, RUN), (HKLM, RUN32)] {
        let Some(k) = open(root, path) else { continue };
        for v in k.values() {
            if v.as_string().is_some_and(|s| points_in(&s)) {
                found.reg(TraceKind::RegValue, format!("{}\\{}", root_name(root), path), Some(v.name.clone()), true);
            }
        }
    }
    const APP_PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
    for root in [HKCU, HKLM] {
        let Some(k) = open(root, APP_PATHS) else { continue };
        for sub in k.subkeys() {
            let Some(sk) = open(root, &format!("{APP_PATHS}\\{sub}")) else { continue };
            if sk.string("").is_some_and(|s| points_in(&s)) {
                found.reg(TraceKind::RegKey, format!("{}\\{}\\{}", root_name(root), APP_PATHS, sub), None, true);
            }
        }
    }
}

#[cfg(not(windows))]
fn scan_registry(_fp: &Footprint, _found: &mut Found) {}

// --- removal ---------------------------------------------------------------------------

/// Remove the given traces: registry entries are exported to a .reg file first and are left
/// alone if that backup cannot be written; files and folders go to the Recycle Bin.
pub fn remove(traces: &[Trace], backup_dir: &Path) -> Report {
    use crate::registry::{Issue, IssueKind};
    let mut rep = Report { removed: 0, bytes: 0, failed: Vec::new(), backup: None };
    let issues: Vec<Issue> = traces
        .iter()
        .filter(|t| t.kind.is_registry())
        .map(|t| Issue { kind: IssueKind::ObsoleteSoftware, problem: String::new(), data: String::new(), key: t.path.clone(), value: t.value.clone(), needs_admin: false })
        .collect();
    if !issues.is_empty() {
        match crate::registry::backup(&issues, backup_dir) {
            Ok(path) => {
                rep.backup = Some(path);
                let r = crate::registry::fix(&issues);
                rep.removed += r.fixed as u64;
                rep.failed.extend(r.failed.into_iter().map(|(i, e)| (i.key, e)));
            }
            Err(e) => rep.failed.extend(issues.iter().map(|i| (i.key.clone(), format!("Backup failed, left untouched ({e})")))),
        }
    }
    let files: Vec<&Trace> = traces.iter().filter(|t| !t.kind.is_registry()).collect();
    for t in &files {
        let p = Path::new(&t.path);
        // a folder that goes takes everything inside it along
        if files.iter().any(|o| o.path != t.path && within(p, Path::new(&o.path))) {
            rep.removed += 1;
            continue;
        }
        if protected(p) {
            rep.failed.push((t.path.clone(), "Protected location".to_string()));
            continue;
        }
        if !p.exists() {
            rep.removed += 1;
            continue;
        }
        match crate::sys::move_to_recycle_bin(&[p.to_path_buf()]) {
            Ok(()) if !p.exists() => {
                rep.removed += 1;
                rep.bytes += t.size;
            }
            Ok(()) => rep.failed.push((t.path.clone(), "Still there; it may be in use or need administrator rights".to_string())),
            Err(e) => rep.failed.push((t.path.clone(), e)),
        }
    }
    rep
}

// --- running the uninstaller -----------------------------------------------------------

#[cfg(windows)]
struct Run {
    child: Option<std::process::Child>,
    job: windows_sys::Win32::Foundation::HANDLE,
    process: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl Run {
    /// True while the uninstaller, or anything it started, is still running.
    fn active(&self) -> bool {
        use windows_sys::Win32::System::JobObjects::{JobObjectBasicAccountingInformation, QueryInformationJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION};
        use windows_sys::Win32::System::Threading::WaitForSingleObject;
        const WAIT_TIMEOUT: u32 = 258;
        if !self.job.is_null() {
            let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
            let ok = unsafe {
                QueryInformationJobObject(
                    self.job,
                    JobObjectBasicAccountingInformation,
                    &mut info as *mut _ as *mut core::ffi::c_void,
                    std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                    std::ptr::null_mut(),
                )
            };
            if ok != 0 {
                return info.ActiveProcesses > 0;
            }
        }
        if !self.process.is_null() {
            return unsafe { WaitForSingleObject(self.process, 0) } == WAIT_TIMEOUT;
        }
        false
    }
}

#[cfg(windows)]
impl Drop for Run {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        unsafe {
            if !self.job.is_null() {
                CloseHandle(self.job);
            }
            if self.child.is_none() && !self.process.is_null() {
                CloseHandle(self.process);
            }
        }
    }
}

/// Start an uninstall command line and keep hold of it so its end can be seen. Uninstallers
/// commonly copy themselves elsewhere and exit, so the process goes into a job object that
/// also counts whatever it starts.
#[cfg(windows)]
fn launch(cmd: &str) -> Result<Run, String> {
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    const ERROR_ELEVATION_REQUIRED: i32 = 740;

    let (prog, args) = crate::sys::split_command(cmd);
    let prog = crate::sys::expand_env(prog.trim());
    if prog.is_empty() {
        return Err("Empty command".to_string());
    }
    let args = args.trim().to_string();
    let mut c = std::process::Command::new(&prog);
    if !args.is_empty() {
        c.raw_arg(&args);
    }
    match c.spawn() {
        Ok(child) => {
            let process = child.as_raw_handle() as windows_sys::Win32::Foundation::HANDLE;
            let mut job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if !job.is_null() && unsafe { AssignProcessToJobObject(job, process) } == 0 {
                unsafe { windows_sys::Win32::Foundation::CloseHandle(job) };
                job = std::ptr::null_mut();
            }
            Ok(Run { child: Some(child), job, process })
        }
        // the uninstaller asks for administrator rights: let Windows show its prompt
        Err(e) if e.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED) => {
            let file = crate::sys::wide(&prog);
            let params = crate::sys::wide(&args);
            let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
            info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
            info.fMask = SEE_MASK_NOCLOSEPROCESS;
            info.lpFile = file.as_ptr();
            info.lpParameters = if args.is_empty() { std::ptr::null() } else { params.as_ptr() };
            info.nShow = 1;
            if unsafe { ShellExecuteExW(&mut info) } == 0 {
                return Err(format!("Could not start {prog}"));
            }
            Ok(Run { child: None, job: std::ptr::null_mut(), process: info.hProcess })
        }
        Err(e) => Err(format!("Could not start {prog}: {e}")),
    }
}

#[cfg(not(windows))]
struct Run;

#[cfg(not(windows))]
impl Run {
    fn active(&self) -> bool {
        false
    }
}

#[cfg(not(windows))]
fn launch(_cmd: &str) -> Result<Run, String> {
    Err("Unsupported".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programs::Scope;

    fn prog(name: &str, publisher: &str, location: Option<&str>, key: &str) -> Program {
        Program {
            name: name.into(),
            publisher: publisher.into(),
            version: String::new(),
            install_date: String::new(),
            size: 0,
            uninstall: String::new(),
            quiet_uninstall: None,
            location: location.map(|s| s.to_string()),
            icon: None,
            scope: Scope::User,
            key: key.into(),
        }
    }

    #[test]
    fn names_lose_versions_and_tags() {
        assert_eq!(name_words("7-Zip 24.08 (x64)").join(" "), "7-Zip");
        assert_eq!(name_words("Mozilla Firefox (x64 en-US)").join(" "), "Mozilla Firefox");
        assert_eq!(name_words("Visual Studio 2022").join(" "), "Visual Studio 2022");
        assert_eq!(name_words("Python 3.12.1 (64-bit)").join(" "), "Python");
        assert_eq!(publisher_words("Acme Software Ltd").join(" "), "Acme Software");
        assert_eq!(publisher_words("Mozilla Corporation").join(" "), "Mozilla");
    }

    #[test]
    fn footprint_keys() {
        let p = prog("Mozilla Firefox (x64 en-US)", "Mozilla", Some(r"D:\Apps\Mozilla Firefox"), "k1");
        let fp = Footprint::of(&p, &[]);
        assert_eq!(fp.names, vec!["mozillafirefox".to_string()]);
        assert_eq!(fp.alt.as_deref(), Some("firefox"));
        assert_eq!(fp.publishers, vec!["mozilla".to_string()]);
        assert!(!fp.shared);
        // a generic name identifies nothing
        let g = Footprint::of(&prog("Java 8.0.1", "Oracle Corporation", None, "k2"), &[]);
        assert!(g.names.is_empty());
        // two installs of the same name: nothing is certain
        let twin = prog("Mozilla Firefox (x86 en-US)", "Mozilla", None, "k3");
        assert!(Footprint::of(&p, &[twin]).shared);
    }

    #[test]
    fn system_places_are_protected() {
        for n in ["WINDIR", "ProgramFiles", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "ProgramData"] {
            if let Some(p) = env_path(n) {
                assert!(protected(&p), "{n}");
                if let Some(parent) = p.parent() {
                    assert!(protected(parent), "parent of {n}");
                }
            }
        }
        assert!(protected(Path::new("C:\\")));
        if let Some(pf) = env_path("ProgramFiles") {
            assert!(!protected(&pf.join("Some App")));
        }
        if let Some(w) = env_path("WINDIR") {
            assert!(protected(&w.join("System32").join("drivers")));
        }
    }

    #[test]
    fn folders_are_matched_strictly() {
        let root = std::env::temp_dir().join(format!("rc-deep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mk = |rel: &str| std::fs::create_dir_all(root.join(rel)).unwrap();
        mk("roam/Acme Rocket");
        mk("roam/Acme Rocket Pro");
        mk("roam/Acme/Rocket");
        mk("roam/Acme/Other Tool");
        mk("local/Solo Vendor/Rocket");
        mk("local/Unrelated");
        std::fs::write(root.join("roam/Acme Rocket/data.bin"), vec![0u8; 2048]).unwrap();
        let p = prog("Acme Rocket 2.1", "Acme Inc.", None, "k1");
        let mut fp = Footprint::of(&p, &[]);
        fp.publishers.push("solovendor".into());
        let mut found = Found { out: Vec::new() };
        scan_dirs(&fp, &[root.join("roam"), root.join("local")], &mut found);
        let names: Vec<(String, bool)> = found.out.iter().map(|t| (t.path.replace(&root.to_string_lossy().to_string(), "").replace('\\', "/"), t.sure)).collect();
        assert!(names.contains(&("/roam/Acme Rocket".into(), true)), "{names:?}");
        assert!(names.contains(&("/roam/Acme/Rocket".into(), true)), "{names:?}");
        assert!(names.contains(&("/local/Solo Vendor/Rocket".into(), true)), "{names:?}");
        // the vendor folder that would be empty is offered, but not ticked
        assert!(names.contains(&("/local/Solo Vendor".into(), false)), "{names:?}");
        // a different product, a shared vendor folder and strangers are left alone
        assert!(!names.iter().any(|(n, _)| n.ends_with("Rocket Pro") || n == "/roam/Acme" || n.ends_with("Other Tool") || n.ends_with("Unrelated")), "{names:?}");
        assert_eq!(found.out.iter().find(|t| t.path.ends_with("Acme Rocket")).unwrap().size, 2048);
        // anything another installed program lives in is never offered
        let other = prog("Neighbour", "X", Some(&root.join("roam/Acme Rocket/sub").to_string_lossy()), "k9");
        let fp2 = Footprint::of(&p, &[other]);
        let mut f2 = Found { out: Vec::new() };
        scan_dirs(&fp2, &[root.join("roam")], &mut f2);
        assert!(!f2.out.iter().any(|t| t.path.ends_with("Acme Rocket")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn shortcuts_by_target_or_name() {
        let root = std::env::temp_dir().join(format!("rc-deep-lnk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("menu/Acme Rocket")).unwrap();
        std::fs::create_dir_all(root.join("menu/Tools")).unwrap();
        let wide: Vec<u8> = r"D:\Apps\Rocket\rocket.exe".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        std::fs::write(root.join("menu/Tools/Launch.lnk"), &wide).unwrap();
        std::fs::write(root.join("menu/Tools/Acme Rocket.lnk"), b"nothing").unwrap();
        std::fs::write(root.join("menu/Tools/Other.lnk"), b"C:\\Elsewhere\\x.exe").unwrap();
        let p = prog("Acme Rocket", "Acme", Some(r"D:\Apps\Rocket"), "k1");
        let fp = Footprint::of(&p, &[]);
        let mut found = Found { out: Vec::new() };
        scan_shortcuts(&fp, &[(root.join("menu"), true)], &mut found);
        let got: Vec<String> = found.out.iter().map(|t| Path::new(&t.path).file_name().unwrap().to_string_lossy().to_string()).collect();
        assert!(got.contains(&"Launch.lnk".to_string()) && got.contains(&"Acme Rocket.lnk".to_string()) && got.contains(&"Acme Rocket".to_string()), "{got:?}");
        assert!(!got.contains(&"Other.lnk".to_string()));
        // on a desktop a folder is the person's own, whatever it is called, and so is a dot-folder anywhere
        std::fs::create_dir_all(root.join("desk/Acme Rocket")).unwrap();
        std::fs::create_dir_all(root.join("desk/project/.rocket")).unwrap();
        std::fs::create_dir_all(root.join("menu/.acme rocket")).unwrap();
        std::fs::write(root.join("desk/Acme Rocket.lnk"), b"x").unwrap();
        let mut f2 = Found { out: Vec::new() };
        scan_shortcuts(&fp, &[(root.join("desk"), false), (root.join("menu"), true)], &mut f2);
        assert!(f2.out.iter().any(|t| t.path.ends_with("Acme Rocket.lnk") && t.path.contains("desk")));
        assert!(!f2.out.iter().any(|t| t.kind == TraceKind::Folder && (t.path.contains("desk") || t.path.contains(".acme"))), "{:?}", f2.out);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Dry run against this PC: `RC_APP="name" cargo test dry_run -- --ignored --nocapture`
    /// lists what would be offered for an installed app, without uninstalling anything.
    #[test]
    #[ignore]
    fn dry_run() {
        let want = std::env::var("RC_APP").unwrap_or_default().to_lowercase();
        let all = crate::programs::list();
        for p in all.iter().filter(|p| !want.is_empty() && p.name.to_lowercase().contains(&want)) {
            let fp = Footprint::of(p, &all);
            println!("== {} | names {:?} alt {:?} publishers {:?} shared {} loc {:?}", p.name, fp.names, fp.alt, fp.publishers, fp.shared, fp.location);
            for t in scan(&fp) {
                println!("  [{}] {:<14} {} {} ({} bytes)", if t.sure { "x" } else { " " }, t.kind.label(), t.path, t.value.unwrap_or_default(), t.size);
            }
        }
    }
}

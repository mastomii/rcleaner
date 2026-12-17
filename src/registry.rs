//! Registry helpers plus a conservative registry issue scanner and fixer.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum IssueKind {
    SharedDlls,
    AppPaths,
    ObsoleteSoftware,
    Startup,
    MuiCache,
    InstallerFolders,
    HelpFiles,
}

impl IssueKind {
    pub fn all() -> &'static [IssueKind] {
        use IssueKind::*;
        &[SharedDlls, AppPaths, ObsoleteSoftware, Startup, MuiCache, InstallerFolders, HelpFiles]
    }

    pub fn label(self) -> &'static str {
        match self {
            IssueKind::SharedDlls => "Missing shared DLLs",
            IssueKind::AppPaths => "Application paths",
            IssueKind::ObsoleteSoftware => "Obsolete software",
            IssueKind::Startup => "Startup entries",
            IssueKind::MuiCache => "MUI cache",
            IssueKind::InstallerFolders => "Installer folders",
            IssueKind::HelpFiles => "Help files",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            IssueKind::SharedDlls => "Shared DLL reference counts for files that no longer exist.",
            IssueKind::AppPaths => "App Paths registrations pointing to missing programs.",
            IssueKind::ObsoleteSoftware => {
                "Uninstall entries whose uninstaller and install folder are gone."
            }
            IssueKind::Startup => "Run entries that launch programs which no longer exist.",
            IssueKind::MuiCache => "Cached program names for executables that were removed.",
            IssueKind::InstallerFolders => "Windows Installer folder records for deleted folders.",
            IssueKind::HelpFiles => "Help file registrations pointing to missing files.",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Issue {
    pub kind: IssueKind,
    pub problem: String,
    pub data: String,
    pub key: String,
    pub value: Option<String>,
    pub needs_admin: bool,
}

/// Shared state of a background registry scan, polled by the UI.
#[derive(Default)]
pub struct RegShared {
    pub cancel: AtomicBool,
    pub done: AtomicBool,
    pub scanned: AtomicU64,
    pub found: AtomicU64,
    pub current: Mutex<String>,
    pub result: Mutex<Option<Vec<Issue>>>,
}

pub struct FixReport {
    pub fixed: usize,
    pub failed: Vec<(Issue, String)>,
}

/// Start a scan of the given kinds on a background thread.
pub fn start_scan(kinds: Vec<IssueKind>) -> Arc<RegShared> {
    let shared = Arc::new(RegShared::default());
    let s = shared.clone();
    std::thread::spawn(move || {
        #[cfg(windows)]
        let issues = imp::scan(&s, &kinds);
        #[cfg(not(windows))]
        let issues = {
            let _ = &kinds;
            Vec::new()
        };
        if let Ok(mut r) = s.result.lock() {
            *r = Some(issues);
        }
        s.done.store(true, Ordering::SeqCst);
    });
    shared
}

/// Human text for a Win32 error code.
pub fn error_text(code: u32) -> String {
    match code {
        5 => "Needs administrator".to_string(),
        2 => "Not found".to_string(),
        c => format!("Registry error {c}"),
    }
}

#[cfg(windows)]
pub use imp::*;

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::sys::{expand_env, from_wide, wide};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::System::Registry::*;

    pub use windows_sys::Win32::System::Registry::HKEY;
    pub const HKLM: HKEY = HKEY_LOCAL_MACHINE;
    pub const HKCU: HKEY = HKEY_CURRENT_USER;

    const ERROR_FILE_NOT_FOUND: u32 = 2;
    const ERROR_MORE_DATA: u32 = 234;
    const ERROR_NO_MORE_ITEMS: u32 = 259;

    /// One registry value with its raw type and bytes.
    #[derive(Clone, Debug)]
    pub struct RegValue {
        pub name: String,
        pub kind: u32,
        pub data: Vec<u8>,
    }

    impl RegValue {
        /// REG_SZ / REG_EXPAND_SZ as text (not expanded).
        pub fn as_string(&self) -> Option<String> {
            (self.kind == REG_SZ || self.kind == REG_EXPAND_SZ).then(|| utf16_bytes(&self.data))
        }
        pub fn as_u32(&self) -> Option<u32> {
            (self.kind == REG_DWORD && self.data.len() >= 4)
                .then(|| u32::from_le_bytes([self.data[0], self.data[1], self.data[2], self.data[3]]))
        }
    }

    /// Decode UTF-16LE bytes, dropping trailing NULs.
    pub fn utf16_bytes(data: &[u8]) -> String {
        let w: Vec<u16> = data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        from_wide(&w)
    }

    /// An open registry key, closed on drop.
    pub struct Key(pub HKEY);

    impl Drop for Key {
        fn drop(&mut self) {
            unsafe { RegCloseKey(self.0) };
        }
    }

    /// Open for reading (64-bit view).
    pub fn open(root: HKEY, path: &str) -> Option<Key> {
        open_access(root, path, KEY_READ).ok()
    }

    #[allow(clippy::not_unsafe_ptr_arg_deref)] // roots are predefined HKEY constants
    pub fn open_access(root: HKEY, path: &str, access: u32) -> Result<Key, u32> {
        let w = wide(path);
        let mut h: HKEY = null_mut();
        let r = unsafe { RegOpenKeyExW(root, w.as_ptr(), 0, access | KEY_WOW64_64KEY, &mut h) };
        if r == 0 { Ok(Key(h)) } else { Err(r) }
    }

    /// Open or create a key for read/write.
    #[allow(clippy::not_unsafe_ptr_arg_deref)]
    pub fn create(root: HKEY, path: &str) -> Result<Key, u32> {
        let w = wide(path);
        let mut h: HKEY = null_mut();
        let r = unsafe {
            RegCreateKeyExW(
                root,
                w.as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_WRITE | KEY_WOW64_64KEY,
                null(),
                &mut h,
                null_mut(),
            )
        };
        if r == 0 { Ok(Key(h)) } else { Err(r) }
    }

    /// Split "HKEY_LOCAL_MACHINE\\Sub\\Key" (or HKLM/HKCU/...) into root and sub-path.
    pub fn split_path(full: &str) -> Option<(HKEY, &str)> {
        let (root, rest) = match full.find('\\') {
            Some(i) => (&full[..i], &full[i + 1..]),
            None => (full, ""),
        };
        let h = match root.to_ascii_uppercase().as_str() {
            "HKEY_LOCAL_MACHINE" | "HKLM" => HKEY_LOCAL_MACHINE,
            "HKEY_CURRENT_USER" | "HKCU" => HKEY_CURRENT_USER,
            "HKEY_CLASSES_ROOT" | "HKCR" => HKEY_CLASSES_ROOT,
            "HKEY_USERS" | "HKU" => HKEY_USERS,
            _ => return None,
        };
        Some((h, rest))
    }

    /// Full display name for a root handle.
    pub fn root_name(root: HKEY) -> &'static str {
        if root == HKEY_LOCAL_MACHINE {
            "HKEY_LOCAL_MACHINE"
        } else if root == HKEY_CURRENT_USER {
            "HKEY_CURRENT_USER"
        } else if root == HKEY_CLASSES_ROOT {
            "HKEY_CLASSES_ROOT"
        } else {
            "HKEY_USERS"
        }
    }

    pub fn open_full(full: &str, access: u32) -> Result<Key, u32> {
        let (root, sub) = split_path(full).ok_or(ERROR_FILE_NOT_FOUND)?;
        open_access(root, sub, access)
    }

    impl Key {
        fn info(&self) -> (u32, u32, u32) {
            let (mut max_sub, mut max_name, mut max_data) = (0u32, 0u32, 0u32);
            unsafe {
                RegQueryInfoKeyW(
                    self.0, null_mut(), null_mut(), null(), null_mut(), &mut max_sub, null_mut(),
                    null_mut(), &mut max_name, &mut max_data, null_mut(), null_mut(),
                )
            };
            (max_sub, max_name, max_data)
        }

        /// Names of direct subkeys.
        pub fn subkeys(&self) -> Vec<String> {
            let mut out = Vec::new();
            let mut buf = vec![0u16; self.info().0 as usize + 2];
            let mut i = 0u32;
            loop {
                let mut len = buf.len() as u32;
                let r = unsafe {
                    RegEnumKeyExW(self.0, i, buf.as_mut_ptr(), &mut len, null(), null_mut(), null_mut(), null_mut())
                };
                match r {
                    0 => {
                        out.push(String::from_utf16_lossy(&buf[..len as usize]));
                        i += 1;
                    }
                    ERROR_MORE_DATA if buf.len() < 32768 => buf.resize(buf.len() * 2 + 256, 0),
                    _ => break,
                }
            }
            out
        }

        /// All values with type and raw data.
        pub fn values(&self) -> Vec<RegValue> {
            let (_, max_name, max_data) = self.info();
            let mut name = vec![0u16; max_name as usize + 2];
            let mut data = vec![0u8; max_data as usize + 2];
            let mut out = Vec::new();
            let mut i = 0u32;
            loop {
                let mut nlen = name.len() as u32;
                let mut dlen = data.len() as u32;
                let mut kind = 0u32;
                let r = unsafe {
                    RegEnumValueW(self.0, i, name.as_mut_ptr(), &mut nlen, null(), &mut kind, data.as_mut_ptr(), &mut dlen)
                };
                match r {
                    0 => {
                        out.push(RegValue {
                            name: String::from_utf16_lossy(&name[..nlen as usize]),
                            kind,
                            data: data[..dlen as usize].to_vec(),
                        });
                        i += 1;
                    }
                    ERROR_MORE_DATA if name.len() < 65536 && data.len() < (64 << 20) => {
                        name.resize(name.len() * 2 + 256, 0);
                        data.resize(data.len() * 2 + 4096, 0);
                    }
                    ERROR_NO_MORE_ITEMS => break,
                    _ => break,
                }
            }
            out
        }

        /// Read one value ("" = default value).
        pub fn get(&self, value: &str) -> Option<RegValue> {
            let w = wide(value);
            let mut kind = 0u32;
            let mut len = 0u32;
            let r = unsafe { RegQueryValueExW(self.0, w.as_ptr(), null(), &mut kind, null_mut(), &mut len) };
            if r != 0 && r != ERROR_MORE_DATA {
                return None;
            }
            let mut data = vec![0u8; len as usize + 2];
            for _ in 0..4 {
                let mut l = data.len() as u32;
                let r = unsafe { RegQueryValueExW(self.0, w.as_ptr(), null(), &mut kind, data.as_mut_ptr(), &mut l) };
                match r {
                    0 => {
                        data.truncate(l as usize);
                        return Some(RegValue { name: value.to_string(), kind, data });
                    }
                    ERROR_MORE_DATA => data.resize(data.len() * 2 + 256, 0),
                    _ => return None,
                }
            }
            None
        }

        pub fn string(&self, value: &str) -> Option<String> {
            self.get(value)?.as_string()
        }

        pub fn dword(&self, value: &str) -> Option<u32> {
            self.get(value)?.as_u32()
        }

        pub fn set_binary(&self, value: &str, data: &[u8]) -> Result<(), u32> {
            let w = wide(value);
            let r = unsafe { RegSetValueExW(self.0, w.as_ptr(), 0, REG_BINARY, data.as_ptr(), data.len() as u32) };
            if r == 0 { Ok(()) } else { Err(r) }
        }

        pub fn delete_value(&self, value: &str) -> Result<(), u32> {
            let w = wide(value);
            let r = unsafe { RegDeleteValueW(self.0, w.as_ptr()) };
            if r == 0 { Ok(()) } else { Err(r) }
        }
    }

    /// Delete one value of a key given by full path.
    pub fn delete_value(full_key: &str, value: &str) -> Result<(), u32> {
        open_full(full_key, KEY_SET_VALUE)?.delete_value(value)
    }

    /// Delete a key and everything below it.
    pub fn delete_tree(full_key: &str) -> Result<(), u32> {
        let (root, sub) = split_path(full_key).ok_or(ERROR_FILE_NOT_FOUND)?;
        let sub = sub.trim_end_matches('\\');
        let (parent, name) = match sub.rfind('\\') {
            Some(i) => (&sub[..i], &sub[i + 1..]),
            None => return Err(5), // refuse to delete a top-level key
        };
        {
            let k = open_access(root, sub, KEY_ALL_ACCESS)?;
            let r = unsafe { RegDeleteTreeW(k.0, null()) };
            if r != 0 {
                return Err(r);
            }
        }
        let p = open_access(root, parent, KEY_ALL_ACCESS)?;
        let w = wide(name);
        let r = unsafe { RegDeleteKeyExW(p.0, w.as_ptr(), KEY_WOW64_64KEY, 0) };
        if r == 0 { Ok(()) } else { Err(r) }
    }

    // ---------------------------------------------------------------- scanning

    /// Path existence oracle that only says "missing" when it is sure.
    struct Checker {
        drives: u32,
        windir: String,
    }

    impl Checker {
        fn new() -> Self {
            let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
            Checker { drives: crate::sys::logical_drives(), windir: windir.to_lowercase() }
        }

        fn drive_ok(&self, letter: u8) -> bool {
            let i = letter.to_ascii_uppercase().wrapping_sub(b'A');
            if i >= 26 || self.drives & (1 << i) == 0 {
                return false;
            }
            let t = crate::sys::drive_type(&format!("{}:\\", letter as char));
            t == crate::sys::DRIVE_FIXED || t == crate::sys::DRIVE_REMOVABLE
        }

        fn protected(&self, p: &str) -> bool {
            let l = p.to_lowercase();
            l.starts_with(&self.windir) || l.contains("\\windowsapps\\")
        }

        /// True only when `p` is a local absolute path on a present drive that clearly does not exist.
        fn missing(&self, p: &Path, allow_windir: bool) -> bool {
            let s = p.to_string_lossy();
            let s = s.trim_start_matches("\\\\?\\");
            let b = s.as_bytes();
            if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || (b[2] != b'\\' && b[2] != b'/') {
                return false;
            }
            if !self.drive_ok(b[0]) || (!allow_windir && self.protected(s)) {
                return false;
            }
            matches!(Path::new(s).try_exists(), Ok(false))
        }
    }

    struct Ctx<'a> {
        sh: &'a RegShared,
        chk: Checker,
        out: Vec<Issue>,
    }

    impl Ctx<'_> {
        fn cancelled(&self) -> bool {
            self.sh.cancel.load(Ordering::Relaxed)
        }
        fn tick(&self, what: &str) {
            self.sh.scanned.fetch_add(1, Ordering::Relaxed);
            if let Ok(mut c) = self.sh.current.lock() {
                c.clear();
                c.push_str(what);
            }
        }
        fn push(&mut self, kind: IssueKind, problem: &str, data: String, key: String, value: Option<String>) {
            let needs_admin = key.starts_with("HKEY_LOCAL_MACHINE");
            self.out.push(Issue { kind, problem: problem.to_string(), data, key, value, needs_admin });
            self.sh.found.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn full(root: HKEY, path: &str) -> String {
        format!("{}\\{}", root_name(root), path)
    }

    pub(super) fn scan(sh: &RegShared, kinds: &[IssueKind]) -> Vec<Issue> {
        let mut cx = Ctx { sh, chk: Checker::new(), out: Vec::new() };
        for &k in kinds {
            if cx.cancelled() {
                break;
            }
            match k {
                IssueKind::SharedDlls => scan_shared_dlls(&mut cx),
                IssueKind::AppPaths => scan_app_paths(&mut cx),
                IssueKind::ObsoleteSoftware => scan_uninstall(&mut cx),
                IssueKind::Startup => scan_run(&mut cx),
                IssueKind::MuiCache => scan_muicache(&mut cx),
                IssueKind::InstallerFolders => scan_installer_folders(&mut cx),
                IssueKind::HelpFiles => scan_help(&mut cx),
            }
        }
        if let Ok(mut c) = sh.current.lock() {
            c.clear();
        }
        cx.out
    }

    const SHARED_DLLS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\SharedDLLs";
    const APP_PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
    pub const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    pub const UNINSTALL32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
    pub const RUN: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
    pub const RUN32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
    const MUICACHE: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";
    const INSTALLER_FOLDERS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\Folders";
    const HELP: [&str; 2] = [r"SOFTWARE\Microsoft\Windows\Help", r"SOFTWARE\Microsoft\Windows\HTML Help"];

    fn scan_shared_dlls(cx: &mut Ctx) {
        let Some(k) = open(HKLM, SHARED_DLLS) else { return };
        for v in k.values() {
            if cx.cancelled() {
                return;
            }
            cx.tick(&v.name);
            let p = PathBuf::from(expand_env(&v.name));
            if cx.chk.missing(&p, false) {
                cx.push(IssueKind::SharedDlls, "Missing shared file", v.name.clone(), full(HKLM, SHARED_DLLS), Some(v.name));
            }
        }
    }

    fn scan_app_paths(cx: &mut Ctx) {
        for root in [HKLM, HKCU] {
            let Some(k) = open(root, APP_PATHS) else { continue };
            for name in k.subkeys() {
                if cx.cancelled() {
                    return;
                }
                let path = format!("{APP_PATHS}\\{name}");
                cx.tick(&full(root, &path));
                let Some(sk) = open(root, &path) else { continue };
                let Some(cmd) = sk.string("") else { continue };
                let Some(t) = crate::sys::command_target(&cmd) else { continue };
                if cx.chk.missing(&t, false) {
                    cx.push(IssueKind::AppPaths, "Missing application", t.display().to_string(), full(root, &path), None);
                }
            }
        }
    }

    fn scan_uninstall(cx: &mut Ctx) {
        for (root, base) in [(HKLM, UNINSTALL), (HKLM, UNINSTALL32), (HKCU, UNINSTALL)] {
            let Some(k) = open(root, base) else { continue };
            for name in k.subkeys() {
                if cx.cancelled() {
                    return;
                }
                let path = format!("{base}\\{name}");
                cx.tick(&full(root, &path));
                let Some(sk) = open(root, &path) else { continue };
                let display = sk.string("DisplayName").unwrap_or_default();
                let un = sk.string("UninstallString").unwrap_or_default();
                if display.trim().is_empty() || un.trim().is_empty() {
                    continue;
                }
                if sk.dword("SystemComponent") == Some(1)
                    || sk.dword("WindowsInstaller") == Some(1)
                    || un.to_ascii_lowercase().contains("msiexec")
                {
                    continue;
                }
                let Some(t) = crate::sys::command_target(&un) else { continue };
                if !cx.chk.missing(&t, false) {
                    continue;
                }
                let loc = sk.string("InstallLocation").map(|l| expand_env(l.trim().trim_matches('"'))).unwrap_or_default();
                if !loc.is_empty() && !cx.chk.missing(Path::new(&loc), false) {
                    continue;
                }
                let problem = format!("Uninstaller missing for \"{}\"", display.trim());
                cx.push(IssueKind::ObsoleteSoftware, &problem, t.display().to_string(), full(root, &path), None);
            }
        }
    }

    fn scan_run(cx: &mut Ctx) {
        for (root, path) in [(HKCU, RUN), (HKLM, RUN), (HKLM, RUN32)] {
            let Some(k) = open(root, path) else { continue };
            for v in k.values() {
                if cx.cancelled() {
                    return;
                }
                cx.tick(&format!("{}\\{}", full(root, path), v.name));
                let Some(cmd) = v.as_string() else { continue };
                let Some(t) = crate::sys::command_target(&cmd) else { continue };
                if cx.chk.missing(&t, false) {
                    cx.push(IssueKind::Startup, "Missing startup program", t.display().to_string(), full(root, path), Some(v.name));
                }
            }
        }
    }

    fn scan_muicache(cx: &mut Ctx) {
        let Some(k) = open(HKCU, MUICACHE) else { return };
        for v in k.values() {
            if cx.cancelled() {
                return;
            }
            cx.tick(&v.name);
            let Some(dot) = v.name.rfind('.') else { continue };
            let suffix = &v.name[dot + 1..];
            if !suffix.eq_ignore_ascii_case("FriendlyAppName") && !suffix.eq_ignore_ascii_case("ApplicationCompany") {
                continue;
            }
            let exe = &v.name[..dot];
            if v.name.starts_with('@') || !exe.to_ascii_lowercase().ends_with(".exe") {
                continue;
            }
            if cx.chk.missing(Path::new(exe), true) {
                cx.push(IssueKind::MuiCache, "Missing program", exe.to_string(), full(HKCU, MUICACHE), Some(v.name.clone()));
            }
        }
    }

    fn scan_installer_folders(cx: &mut Ctx) {
        let Some(k) = open(HKLM, INSTALLER_FOLDERS) else { return };
        for v in k.values() {
            if cx.cancelled() {
                return;
            }
            cx.tick(&v.name);
            if cx.chk.missing(Path::new(&expand_env(&v.name)), false) {
                cx.push(IssueKind::InstallerFolders, "Missing folder", v.name.clone(), full(HKLM, INSTALLER_FOLDERS), Some(v.name));
            }
        }
    }

    fn scan_help(cx: &mut Ctx) {
        for path in HELP {
            let Some(k) = open(HKLM, path) else { continue };
            for v in k.values() {
                if cx.cancelled() {
                    return;
                }
                cx.tick(&v.name);
                let Some(dir) = v.as_string() else { continue };
                let dir = expand_env(dir.trim());
                if v.name.is_empty() || dir.is_empty() {
                    continue;
                }
                let file = Path::new(&dir).join(&v.name);
                if cx.chk.missing(&file, true) {
                    cx.push(IssueKind::HelpFiles, "Missing help file", file.display().to_string(), full(HKLM, path), Some(v.name));
                }
            }
        }
    }

    // ---------------------------------------------------------------- backup / fix

    fn reg_escape(s: &str) -> String {
        s.replace('\\', "\\\\").replace('"', "\\\"")
    }

    fn hex_list(prefix: &str, data: &[u8]) -> String {
        let mut s = String::from(prefix);
        let mut col = prefix.len();
        for (i, b) in data.iter().enumerate() {
            s.push_str(&format!("{b:02x}"));
            col += 2;
            if i + 1 < data.len() {
                s.push(',');
                col += 1;
                if col > 76 {
                    s.push_str("\\\r\n  ");
                    col = 2;
                }
            }
        }
        s
    }

    /// One `"name"=...` line in .reg syntax.
    pub fn reg_value_line(v: &RegValue) -> String {
        let name = if v.name.is_empty() { "@".to_string() } else { format!("\"{}\"", reg_escape(&v.name)) };
        let rhs = match v.kind {
            REG_SZ => {
                let s = utf16_bytes(&v.data);
                if s.chars().any(|c| c == '\r' || c == '\n') {
                    hex_list("hex(1):", &v.data)
                } else {
                    format!("\"{}\"", reg_escape(&s))
                }
            }
            REG_DWORD if v.data.len() == 4 => format!("dword:{:08x}", u32::from_le_bytes([v.data[0], v.data[1], v.data[2], v.data[3]])),
            REG_BINARY => hex_list("hex:", &v.data),
            REG_EXPAND_SZ => hex_list("hex(2):", &v.data),
            REG_MULTI_SZ => hex_list("hex(7):", &v.data),
            REG_QWORD => hex_list("hex(b):", &v.data),
            k => hex_list(&format!("hex({k:x}):"), &v.data),
        };
        let mut line = format!("{name}=");
        // Hex continuation columns are computed from the value text only; fine for regedit.
        line.push_str(&rhs);
        line
    }

    /// Export a whole key with reg.exe; returns the body without the header.
    fn export_key(key: &str) -> Result<String, String> {
        use std::os::windows::process::CommandExt;
        let tmp = std::env::temp_dir().join(format!(
            "rusty-cleaner-export-{}-{}.reg",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
        ));
        let status = std::process::Command::new("reg.exe")
            .arg("export")
            .arg(key)
            .arg(&tmp)
            .arg("/y")
            .arg("/reg:64")
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map_err(|e| format!("reg.exe: {e}"))?;
        let bytes = std::fs::read(&tmp);
        let _ = std::fs::remove_file(&tmp);
        if !status.success() {
            return Err(format!("reg.exe export failed for {key}"));
        }
        let bytes = bytes.map_err(|e| e.to_string())?;
        let text = if bytes.starts_with(&[0xFF, 0xFE]) {
            utf16_bytes(&bytes[2..])
        } else {
            String::from_utf8_lossy(&bytes).into_owned()
        };
        let body = match text.find("Windows Registry Editor Version 5.00") {
            Some(i) => &text[i + "Windows Registry Editor Version 5.00".len()..],
            None => &text[..],
        };
        let body = body.trim_start_matches(['\r', '\n']).trim_end();
        Ok(body.replace("\r\n", "\n").replace('\n', "\r\n"))
    }

    fn local_stamp() -> String {
        let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
        unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
        format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
    }

    pub fn backup(issues: &[Issue], dir: &Path) -> Result<PathBuf, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
        let mut text = String::from("Windows Registry Editor Version 5.00\r\n\r\n");

        // Whole keys first (deduplicated), then values grouped by key.
        let mut done_keys: Vec<String> = Vec::new();
        for i in issues.iter().filter(|i| i.value.is_none()) {
            if done_keys.iter().any(|k| k.eq_ignore_ascii_case(&i.key)) {
                continue;
            }
            done_keys.push(i.key.clone());
            if let Ok(body) = export_key(&i.key) {
                if !body.is_empty() {
                    text.push_str(&body);
                    text.push_str("\r\n\r\n");
                }
            }
        }
        let mut keys: Vec<&str> = Vec::new();
        for i in issues.iter().filter(|i| i.value.is_some()) {
            if !keys.iter().any(|k| k.eq_ignore_ascii_case(&i.key)) {
                keys.push(&i.key);
            }
        }
        for key in keys {
            let Ok(k) = open_full(key, KEY_READ) else { continue };
            let mut lines = Vec::new();
            let mut seen: Vec<&str> = Vec::new();
            for i in issues.iter().filter(|i| i.key.eq_ignore_ascii_case(key)) {
                let Some(name) = i.value.as_deref() else { continue };
                if seen.contains(&name) {
                    continue;
                }
                seen.push(name);
                if let Some(v) = k.get(name) {
                    lines.push(reg_value_line(&v));
                }
            }
            if !lines.is_empty() {
                text.push_str(&format!("[{key}]\r\n"));
                for l in lines {
                    text.push_str(&l);
                    text.push_str("\r\n");
                }
                text.push_str("\r\n");
            }
        }

        let stamp = local_stamp();
        let mut path = dir.join(format!("rusty-cleaner-registry-{stamp}.reg"));
        let mut n = 2;
        while path.exists() {
            path = dir.join(format!("rusty-cleaner-registry-{stamp}-{n}.reg"));
            n += 1;
        }
        let mut bytes = vec![0xFF, 0xFE];
        for u in text.encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        std::fs::write(&path, bytes).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        Ok(path)
    }

    pub fn fix(issues: &[Issue]) -> FixReport {
        let mut rep = FixReport { fixed: 0, failed: Vec::new() };
        for i in issues {
            let r = match &i.value {
                Some(v) => delete_value(&i.key, v),
                None => delete_tree(&i.key),
            };
            match r {
                Ok(()) | Err(ERROR_FILE_NOT_FOUND) => rep.fixed += 1,
                Err(e) => rep.failed.push((i.clone(), error_text(e))),
            }
        }
        rep
    }
}

#[cfg(not(windows))]
pub fn backup(_issues: &[Issue], _dir: &Path) -> Result<PathBuf, String> {
    Err("Unsupported".into())
}

#[cfg(not(windows))]
pub fn fix(issues: &[Issue]) -> FixReport {
    FixReport { fixed: 0, failed: issues.iter().map(|i| (i.clone(), "Unsupported".into())).collect() }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    const TEST: &str = r"HKEY_CURRENT_USER\Software\RustyCleanerTest";

    #[test]
    fn helpers_backup_fix_roundtrip() {
        let _ = delete_tree(TEST);
        let k = create(HKCU, r"Software\RustyCleanerTest\Sub\Deeper").expect("create");
        k.set_binary("bin", &[1, 2, 3]).unwrap();
        drop(k);
        let root = create(HKCU, r"Software\RustyCleanerTest").unwrap();
        let sz = wide_bytes("C:\\a \"quoted\" path");
        unsafe {
            use windows_sys::Win32::System::Registry::*;
            let n = crate::sys::wide("str");
            RegSetValueExW(root.0, n.as_ptr(), 0, REG_SZ, sz.as_ptr(), sz.len() as u32);
            let n = crate::sys::wide("num");
            let d = 0x1234u32.to_le_bytes();
            RegSetValueExW(root.0, n.as_ptr(), 0, REG_DWORD, d.as_ptr(), 4);
            let n = crate::sys::wide("exp");
            let e = wide_bytes("%TEMP%\\x");
            RegSetValueExW(root.0, n.as_ptr(), 0, REG_EXPAND_SZ, e.as_ptr(), e.len() as u32);
        }
        assert_eq!(root.string("str").as_deref(), Some("C:\\a \"quoted\" path"));
        assert_eq!(root.dword("num"), Some(0x1234));
        assert_eq!(root.values().len(), 3);
        assert_eq!(root.subkeys(), vec!["Sub".to_string()]);
        drop(root);

        let mk = |v: Option<&str>, key: &str| Issue {
            kind: IssueKind::Startup,
            problem: "test".into(),
            data: String::new(),
            key: key.into(),
            value: v.map(String::from),
            needs_admin: false,
        };
        let issues = vec![
            mk(Some("str"), TEST),
            mk(Some("num"), TEST),
            mk(Some("exp"), TEST),
            mk(None, &format!("{TEST}\\Sub")),
        ];
        let dir = std::env::temp_dir().join("rusty-cleaner-test-backup");
        let file = backup(&issues, &dir).expect("backup");
        let bytes = std::fs::read(&file).unwrap();
        assert_eq!(&bytes[..2], &[0xFF, 0xFE]);
        let text = utf16_bytes(&bytes[2..]);
        assert!(text.starts_with("Windows Registry Editor Version 5.00\r\n"));
        assert!(text.contains("\"str\"=\"C:\\\\a \\\"quoted\\\" path\""));
        assert!(text.contains("\"num\"=dword:00001234"));
        assert!(text.contains("\"exp\"=hex(2):"));
        assert!(text.contains("[HKEY_CURRENT_USER\\Software\\RustyCleanerTest\\Sub\\Deeper]"));
        assert!(text.contains("\"bin\"=hex:01,02,03"));
        assert_eq!(text.matches("Windows Registry Editor").count(), 1);

        let rep = fix(&issues);
        assert_eq!(rep.fixed, 4, "{:?}", rep.failed.iter().map(|f| &f.1).collect::<Vec<_>>());
        let root = open(HKCU, r"Software\RustyCleanerTest").unwrap();
        assert!(root.values().is_empty() && root.subkeys().is_empty());
        drop(root);

        // Restore from the backup with reg.exe import, then verify.
        let st = std::process::Command::new("reg.exe").arg("import").arg(&file).output().unwrap();
        assert!(st.status.success());
        let root = open(HKCU, r"Software\RustyCleanerTest").unwrap();
        assert_eq!(root.string("str").as_deref(), Some("C:\\a \"quoted\" path"));
        assert_eq!(root.get("exp").map(|v| v.kind), Some(2));
        assert!(open(HKCU, r"Software\RustyCleanerTest\Sub\Deeper").is_some());
        drop(root);

        delete_tree(TEST).unwrap();
        assert!(open(HKCU, r"Software\RustyCleanerTest").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_cancel() {
        let sh = start_scan(IssueKind::all().to_vec());
        sh.cancel.store(true, Ordering::SeqCst);
        while !sh.done.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(sh.result.lock().unwrap().is_some());
    }

    fn wide_bytes(s: &str) -> Vec<u8> {
        crate::sys::wide(s).iter().flat_map(|u| u.to_le_bytes()).collect()
    }
}

//! Small Windows system helpers (elevation, processes, recycle bin, drives, shell).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// A ready fixed or removable volume.
#[derive(Clone, Debug)]
pub struct Drive {
    pub root: String,
    pub label: String,
    pub total: u64,
    pub free: u64,
    pub removable: bool,
}

/// Expand `%VAR%` (case-insensitive); unknown variables are left as-is.
pub fn expand_env(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                let val = if name.is_empty() { None } else { std::env::var_os(name) };
                match val {
                    Some(v) => {
                        out.push_str(&v.to_string_lossy());
                        rest = &after[end + 1..];
                    }
                    None => {
                        // Keep "%name" and let the closing '%' start a new candidate.
                        out.push('%');
                        out.push_str(name);
                        rest = &after[end..];
                    }
                }
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

const EXEC_EXTS: &[&str] = &[
    "exe", "com", "bat", "cmd", "dll", "scr", "cpl", "msc", "vbs", "vbe", "js", "jse", "wsf",
    "ps1", "lnk", "msi", "hta", "pif",
];

fn has_exec_ext(p: &str) -> bool {
    Path::new(p)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| EXEC_EXTS.iter().any(|x| x.eq_ignore_ascii_case(e)))
        .unwrap_or(false)
}

/// Split a command line into (program, arguments). Unquoted programs with spaces are
/// resolved by preferring an existing file, then the first prefix with an executable extension.
pub(crate) fn split_command(cmd: &str) -> (String, String) {
    let s = cmd.trim();
    if let Some(inner) = s.strip_prefix('"') {
        return match inner.find('"') {
            Some(end) => (inner[..end].to_string(), inner[end + 1..].to_string()),
            None => (inner.to_string(), String::new()),
        };
    }
    let lower = s.to_ascii_lowercase();
    for pre in ["msiexec.exe", "msiexec"] {
        if lower.starts_with(pre) {
            let rest = &s[pre.len()..];
            if rest.is_empty() || rest.starts_with(|c: char| c.is_whitespace() || c == '/') {
                return ("msiexec.exe".to_string(), rest.to_string());
            }
        }
    }
    let mut ext_cut = None;
    let mut first_cut = None;
    let cuts = s
        .char_indices()
        .filter(|(_, c)| c.is_whitespace())
        .map(|(i, _)| i)
        .chain(std::iter::once(s.len()));
    for i in cuts {
        let prefix = s[..i].trim_end();
        if prefix.is_empty() {
            continue;
        }
        if first_cut.is_none() {
            first_cut = Some(i);
        }
        if Path::new(&expand_env(prefix)).is_file() {
            return (prefix.to_string(), s[i..].to_string());
        }
        if ext_cut.is_none() && has_exec_ext(prefix) {
            ext_cut = Some(i);
        }
    }
    match ext_cut.or(first_cut) {
        Some(i) => (s[..i].trim_end().to_string(), s[i..].to_string()),
        None => (s.to_string(), String::new()),
    }
}

fn is_bare_name(p: &str) -> bool {
    !p.contains('\\') && !p.contains('/') && !p.contains(':')
}

fn is_absolute_win(p: &str) -> bool {
    let b = p.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
        || p.starts_with("\\\\")
}

/// Resolve a bare file name in %WINDIR%\System32 or %WINDIR%.
fn lookup_system(name: &str) -> Option<PathBuf> {
    let windir = std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot"))?;
    let windir = PathBuf::from(windir);
    let mut names = vec![name.to_string()];
    if Path::new(name).extension().is_none() {
        names.push(format!("{name}.exe"));
    }
    for dir in [windir.join("System32"), windir.clone()] {
        for n in &names {
            let p = dir.join(n);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Best-effort file path referenced by a command line; `None` when it cannot be resolved.
pub fn command_target(cmd: &str) -> Option<PathBuf> {
    let expanded = expand_env(cmd.trim());
    if expanded.is_empty() {
        return None;
    }
    let (prog, args) = split_command(&expanded);
    let prog = prog.trim().trim_start_matches("\\\\?\\").to_string();
    let file = Path::new(&prog)
        .file_name()
        .map(|f| f.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if file == "msiexec.exe" || file == "msiexec" {
        return None;
    }
    let target = if file == "rundll32.exe" || file == "rundll32" {
        let a = args.trim();
        let dll = match a.strip_prefix('"') {
            Some(inner) => inner.split('"').next().unwrap_or("").to_string(),
            None => a.split(',').next().unwrap_or("").trim().to_string(),
        };
        let dll = dll.split(',').next().unwrap_or("").trim().to_string();
        if dll.is_empty() {
            return None;
        }
        dll
    } else {
        prog
    };
    if target.is_empty() {
        return None;
    }
    if is_bare_name(&target) {
        return lookup_system(&target);
    }
    if !is_absolute_win(&target) {
        return None;
    }
    let p = PathBuf::from(&target);
    // Without an executable-looking extension we only trust paths that exist.
    if p.extension().is_none() && !p.exists() && !args.trim().is_empty() {
        return None;
    }
    Some(p)
}

#[cfg(windows)]
pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
pub(crate) fn wide_os(s: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
pub(crate) fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Quote one argument per the MSVC command-line rules.
#[cfg(windows)]
fn quote_arg(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '"']) {
        return a.to_string();
    }
    let mut out = String::from("\"");
    let mut slashes = 0usize;
    for c in a.chars() {
        if c == '\\' {
            slashes += 1;
            continue;
        }
        if c == '"' {
            out.push_str(&"\\".repeat(slashes * 2 + 1));
        } else {
            out.push_str(&"\\".repeat(slashes));
        }
        out.push(c);
        slashes = 0;
    }
    out.push_str(&"\\".repeat(slashes * 2));
    out.push('"');
    out
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::UI::Shell::{
        IsUserAnAdmin, SHEmptyRecycleBinW, SHFileOperationW, SHQueryRecycleBinW, ShellExecuteW,
        FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
        SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHFILEOPSTRUCTW, SHQUERYRBINFO,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    pub const DRIVE_REMOVABLE: u32 = 2;
    pub const DRIVE_FIXED: u32 = 3;

    pub fn is_admin() -> bool {
        unsafe { IsUserAnAdmin() != 0 }
    }

    fn shell_execute(verb: &str, file: &std::ffi::OsStr, params: Option<&str>) -> bool {
        let verb = wide(verb);
        let file = wide_os(file);
        let params = params.map(wide);
        let r = unsafe {
            ShellExecuteW(
                null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                params.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        r as isize > 32
    }

    pub fn relaunch_as_admin() -> bool {
        let Ok(exe) = std::env::current_exe() else { return false };
        let args: Vec<String> = std::env::args_os()
            .skip(1)
            .map(|a| quote_arg(&a.to_string_lossy()))
            .collect();
        let params = args.join(" ");
        shell_execute("runas", exe.as_os_str(), (!params.is_empty()).then_some(params.as_str()))
    }

    pub fn running_processes() -> HashSet<String> {
        let mut set = HashSet::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE || snap.is_null() {
                return set;
            }
            let mut pe: PROCESSENTRY32W = std::mem::zeroed();
            pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snap, &mut pe);
            while ok != 0 {
                let name = from_wide(&pe.szExeFile).to_lowercase();
                if !name.is_empty() {
                    set.insert(name);
                }
                ok = Process32NextW(snap, &mut pe);
            }
            CloseHandle(snap);
        }
        set
    }

    pub fn recycle_bin_info() -> (u64, u64) {
        let mut info: SHQUERYRBINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<SHQUERYRBINFO>() as u32;
        let root = wide("");
        let hr = unsafe { SHQueryRecycleBinW(root.as_ptr(), &mut info) };
        if hr < 0 {
            return (0, 0);
        }
        let (size, items) = (info.i64Size, info.i64NumItems);
        (size.max(0) as u64, items.max(0) as u64)
    }

    pub fn empty_recycle_bin() -> bool {
        if recycle_bin_info().1 == 0 {
            return true;
        }
        let hr = unsafe {
            SHEmptyRecycleBinW(
                null_mut(),
                std::ptr::null(),
                SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
            )
        };
        hr >= 0 || recycle_bin_info().1 == 0
    }

    /// Bitmask of drive letters that exist right now.
    pub fn logical_drives() -> u32 {
        unsafe { GetLogicalDrives() }
    }

    pub fn drive_type(root: &str) -> u32 {
        let w = wide(root);
        unsafe { GetDriveTypeW(w.as_ptr()) }
    }

    pub fn drives() -> Vec<Drive> {
        let mask = logical_drives();
        let mut out = Vec::new();
        for i in 0..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let root = format!("{}:\\", (b'A' + i as u8) as char);
            let ty = drive_type(&root);
            if ty != DRIVE_FIXED && ty != DRIVE_REMOVABLE {
                continue;
            }
            let w = wide(&root);
            let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
            if unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut avail, &mut total, &mut free) } == 0 {
                continue; // not ready
            }
            let mut label = [0u16; 261];
            let ok = unsafe {
                GetVolumeInformationW(
                    w.as_ptr(),
                    label.as_mut_ptr(),
                    label.len() as u32,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    0,
                )
            };
            let label = if ok != 0 { from_wide(&label) } else { String::new() };
            out.push(Drive { root, label, total, free: avail, removable: ty == DRIVE_REMOVABLE });
        }
        out
    }

    pub fn reveal_in_explorer(path: &Path) {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn();
    }

    pub fn open_path(path: &Path) {
        shell_execute("open", path.as_os_str(), None);
    }

    pub fn move_to_recycle_bin(paths: &[PathBuf]) -> Result<(), String> {
        use std::os::windows::ffi::OsStrExt;
        if paths.is_empty() {
            return Ok(());
        }
        let mut list: Vec<u16> = Vec::new();
        for p in paths {
            let abs = std::path::absolute(p).unwrap_or_else(|_| p.clone());
            list.extend(abs.as_os_str().encode_wide());
            list.push(0);
        }
        list.push(0);
        let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
        op.wFunc = FO_DELETE;
        op.pFrom = list.as_ptr();
        op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16;
        let r = unsafe { SHFileOperationW(&mut op) };
        if r != 0 {
            Err(format!("Could not move to Recycle Bin (code 0x{r:X})"))
        } else if op.fAnyOperationsAborted != 0 {
            Err("Operation was aborted".to_string())
        } else {
            Ok(())
        }
    }

    pub fn memory() -> (u64, u64) {
        let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
            return (0, 0);
        }
        (m.ullTotalPhys, m.ullAvailPhys)
    }
}

#[cfg(windows)]
pub(crate) use imp::{drive_type, logical_drives, DRIVE_FIXED, DRIVE_REMOVABLE};

#[cfg(windows)]
pub use imp::{
    drives, empty_recycle_bin, is_admin, memory, move_to_recycle_bin, open_path,
    recycle_bin_info, relaunch_as_admin, reveal_in_explorer, running_processes,
};

/// e.g. "Windows 11 Pro 24H2 (build 26100)".
#[cfg(windows)]
pub fn windows_version() -> String {
    use crate::registry::{open, HKLM};
    let Some(k) = open(HKLM, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion") else {
        return "Windows".to_string();
    };
    let mut product = k.string("ProductName").unwrap_or_else(|| "Windows".to_string());
    let build = k.string("CurrentBuild").unwrap_or_default();
    let display = k
        .string("DisplayVersion")
        .or_else(|| k.string("ReleaseId"))
        .unwrap_or_default();
    if build.trim().parse::<u32>().unwrap_or(0) >= 22000 && product.contains("Windows 10") {
        product = product.replacen("Windows 10", "Windows 11", 1);
    }
    let mut s = product;
    if !display.is_empty() {
        s.push(' ');
        s.push_str(&display);
    }
    if !build.is_empty() {
        s.push_str(&format!(" (build {build})"));
    }
    s
}

/// Spawn (without waiting) an uninstall-style command line.
#[cfg(windows)]
pub fn run_command_line(cmd: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let (prog, args) = split_command(cmd);
    let prog = expand_env(prog.trim());
    if prog.is_empty() {
        return Err("Empty command".to_string());
    }
    let mut c = std::process::Command::new(&prog);
    let args = args.trim();
    if !args.is_empty() {
        c.raw_arg(args);
    }
    c.spawn().map(|_| ()).map_err(|e| format!("Could not start {prog}: {e}"))
}

#[cfg(not(windows))]
mod stubs {
    use super::*;
    pub fn is_admin() -> bool { false }
    pub fn relaunch_as_admin() -> bool { false }
    pub fn running_processes() -> HashSet<String> { HashSet::new() }
    pub fn recycle_bin_info() -> (u64, u64) { (0, 0) }
    pub fn empty_recycle_bin() -> bool { false }
    pub fn drives() -> Vec<Drive> { Vec::new() }
    pub fn reveal_in_explorer(_path: &Path) {}
    pub fn open_path(_path: &Path) {}
    pub fn move_to_recycle_bin(_paths: &[PathBuf]) -> Result<(), String> { Err("Unsupported".into()) }
    pub fn memory() -> (u64, u64) { (0, 0) }
    pub fn windows_version() -> String { String::new() }
    pub fn run_command_line(_cmd: &str) -> Result<(), String> { Err("Unsupported".into()) }
}
#[cfg(not(windows))]
pub use stubs::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand() {
        std::env::set_var("RC_TEST_VAR", "xyz");
        assert_eq!(expand_env("a%rc_test_var%b"), "axyzb");
        assert_eq!(expand_env("%NOPE_NOT_SET%\\x"), "%NOPE_NOT_SET%\\x");
        assert_eq!(expand_env("100% %RC_TEST_VAR%"), "100% xyz");
        assert_eq!(expand_env("50%"), "50%");
    }

    #[test]
    fn split() {
        assert_eq!(
            split_command(r#""C:\Program Files\A\u.exe" /S"#),
            (r"C:\Program Files\A\u.exe".into(), " /S".into())
        );
        assert_eq!(
            split_command(r"C:\Program Files\Nope Dir\uninst.exe /x y"),
            (r"C:\Program Files\Nope Dir\uninst.exe".into(), " /x y".into())
        );
        assert_eq!(split_command("MsiExec.exe /X{ABC}").0, "msiexec.exe");
        assert_eq!(split_command("MsiExec.exe/X{ABC}").1, "/X{ABC}");
    }

    #[cfg(windows)]
    #[test]
    fn targets() {
        assert_eq!(command_target("MsiExec.exe /X{1}"), None);
        let t = command_target("rundll32.exe shell32.dll,Control_RunDLL").unwrap();
        assert!(t.to_string_lossy().to_lowercase().ends_with("system32\\shell32.dll"));
        let t = command_target(r#"%windir%\system32\rundll32.exe "C:\No Such\x.dll",Entry"#).unwrap();
        assert_eq!(t, PathBuf::from(r"C:\No Such\x.dll"));
        let t = command_target(r"C:\Program Files\Missing App\app.exe -min").unwrap();
        assert_eq!(t, PathBuf::from(r"C:\Program Files\Missing App\app.exe"));
        assert!(command_target("notepad.exe").is_some());
        assert_eq!(command_target("definitely-not-a-program-xyz"), None);
        assert_eq!(command_target(r"relative\x.exe"), None);
    }

    #[cfg(windows)]
    #[test]
    fn quoting() {
        assert_eq!(quote_arg("abc"), "abc");
        assert_eq!(quote_arg("a b"), "\"a b\"");
        assert_eq!(quote_arg(r"C:\x y\"), "\"C:\\x y\\\\\"");
        assert_eq!(quote_arg("a\"b"), "\"a\\\"b\"");
    }
}

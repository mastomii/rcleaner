//! Startup entries (Run and RunOnce keys, Startup folders) with Task Manager-compatible
//! enable/disable. Scheduled tasks and services live in `tasks.rs` and `services.rs`.

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Location {
    UserRun,
    MachineRun,
    MachineRun32,
    UserFolder,
    CommonFolder,
    UserRunOnce,
    MachineRunOnce,
}

impl Location {
    pub fn label(self) -> &'static str {
        match self {
            Location::UserRun => "Registry (current user)",
            Location::MachineRun => "Registry (all users)",
            Location::MachineRun32 => "Registry (all users, 32-bit)",
            Location::UserFolder => "Startup folder (current user)",
            Location::CommonFolder => "Startup folder (all users)",
            Location::UserRunOnce => "Next sign-in only (current user)",
            Location::MachineRunOnce => "Next sign-in only (all users)",
        }
    }

    pub fn needs_admin(self) -> bool {
        matches!(self, Location::MachineRun | Location::MachineRun32 | Location::CommonFolder | Location::MachineRunOnce)
    }

    /// RunOnce entries run a single time and Windows has no switch for them: remove only.
    pub fn can_toggle(self) -> bool {
        !matches!(self, Location::UserRunOnce | Location::MachineRunOnce)
    }
}

#[derive(Clone, Debug)]
pub struct StartupItem {
    pub name: String,
    pub command: String,
    pub location: Location,
    pub enabled: bool,
    pub target: Option<PathBuf>,
    pub target_exists: bool,
    pub file: Option<PathBuf>,
}

#[cfg(windows)]
pub use imp::*;

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::registry::{create, error_text, open, open_access, HKCU, HKEY, HKLM, RUN, RUN32};
    use std::path::Path;

    const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
    const ERROR_FILE_NOT_FOUND: u32 = 2;
    const RUN_ONCE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce";

    /// (root, approved subkey) for a location.
    fn approved(loc: Location) -> (HKEY, String) {
        let (root, sub) = match loc {
            Location::UserRun => (HKCU, "Run"),
            Location::MachineRun => (HKLM, "Run"),
            Location::MachineRun32 => (HKLM, "Run32"),
            Location::UserFolder => (HKCU, "StartupFolder"),
            Location::CommonFolder => (HKLM, "StartupFolder"),
            // never read or written: RunOnce has no approval record
            Location::UserRunOnce => (HKCU, "RunOnce"),
            Location::MachineRunOnce => (HKLM, "RunOnce"),
        };
        (root, format!("{APPROVED}\\{sub}"))
    }

    fn run_key(loc: Location) -> Option<(HKEY, &'static str)> {
        match loc {
            Location::UserRun => Some((HKCU, RUN)),
            Location::MachineRun => Some((HKLM, RUN)),
            Location::MachineRun32 => Some((HKLM, RUN32)),
            Location::UserRunOnce => Some((HKCU, RUN_ONCE)),
            Location::MachineRunOnce => Some((HKLM, RUN_ONCE)),
            _ => None,
        }
    }

    fn startup_folder(loc: Location) -> Option<PathBuf> {
        let (var, rel) = match loc {
            Location::UserFolder => ("APPDATA", r"Microsoft\Windows\Start Menu\Programs\Startup"),
            Location::CommonFolder => ("ProgramData", r"Microsoft\Windows\Start Menu\Programs\StartUp"),
            _ => return None,
        };
        Some(PathBuf::from(std::env::var_os(var)?).join(rel))
    }

    fn is_enabled(loc: Location, name: &str) -> bool {
        if !loc.can_toggle() {
            return true;
        }
        let (root, path) = approved(loc);
        match open(root, &path).and_then(|k| k.get(name)) {
            Some(v) => v.data.first().is_none_or(|b| b & 1 == 0),
            None => true,
        }
    }

    fn exists_or_unknown(p: &Path) -> bool {
        !matches!(p.try_exists(), Ok(false))
    }

    pub fn list() -> Vec<StartupItem> {
        let mut out = Vec::new();
        for loc in [Location::UserRun, Location::MachineRun, Location::MachineRun32, Location::UserRunOnce, Location::MachineRunOnce] {
            let Some((root, path)) = run_key(loc) else { continue };
            let Some(k) = open(root, path) else { continue };
            for v in k.values() {
                let Some(command) = v.as_string() else { continue };
                let target = crate::sys::command_target(&command);
                let target_exists = target.as_deref().is_none_or(exists_or_unknown);
                out.push(StartupItem {
                    enabled: is_enabled(loc, &v.name),
                    name: v.name,
                    command,
                    location: loc,
                    target,
                    target_exists,
                    file: None,
                });
            }
        }
        for loc in [Location::UserFolder, Location::CommonFolder] {
            let Some(dir) = startup_folder(loc) else { continue };
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let path = e.path();
                if !path.is_file() {
                    continue;
                }
                let file_name = e.file_name().to_string_lossy().into_owned();
                if file_name.eq_ignore_ascii_case("desktop.ini") {
                    continue;
                }
                let is_lnk = path.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk"));
                let target = if is_lnk { lnk_target(&path) } else { Some(path.clone()) };
                let target_exists = target.as_deref().is_none_or(exists_or_unknown);
                let name = if is_lnk {
                    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| file_name.clone())
                } else {
                    file_name.clone()
                };
                out.push(StartupItem {
                    name,
                    command: target.as_ref().unwrap_or(&path).display().to_string(),
                    location: loc,
                    enabled: is_enabled(loc, &file_name),
                    target,
                    target_exists,
                    file: Some(path),
                });
            }
        }
        out
    }

    /// Name used in StartupApproved (value name, or file name for folder items).
    fn approved_name(item: &StartupItem) -> String {
        match &item.file {
            Some(f) => f.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            None => item.name.clone(),
        }
    }

    pub fn set_enabled(item: &StartupItem, on: bool) -> Result<(), String> {
        if !item.location.can_toggle() {
            return Err("Windows has no on/off switch for this kind of entry.".into());
        }
        let (root, path) = approved(item.location);
        let mut data = [0u8; 12];
        if on {
            data[0] = 2;
        } else {
            data[0] = 3;
            let mut ft: windows_sys::Win32::Foundation::FILETIME = unsafe { std::mem::zeroed() };
            unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut ft) };
            data[4..8].copy_from_slice(&ft.dwLowDateTime.to_le_bytes());
            data[8..12].copy_from_slice(&ft.dwHighDateTime.to_le_bytes());
        }
        let k = create(root, &path).map_err(error_text)?;
        k.set_binary(&approved_name(item), &data).map_err(error_text)
    }

    pub fn delete(item: &StartupItem) -> Result<(), String> {
        match (&item.file, run_key(item.location)) {
            (Some(f), _) => crate::sys::move_to_recycle_bin(std::slice::from_ref(f))?,
            (None, Some((root, path))) => {
                let k = open_access(root, path, windows_sys::Win32::System::Registry::KEY_SET_VALUE)
                    .map_err(error_text)?;
                match k.delete_value(&item.name) {
                    Ok(()) | Err(ERROR_FILE_NOT_FOUND) => {}
                    Err(e) => return Err(error_text(e)),
                }
            }
            (None, None) => return Err("Nothing to delete".to_string()),
        }
        if !item.location.can_toggle() {
            return Ok(());
        }
        // Best-effort cleanup of the approval record.
        let (root, path) = approved(item.location);
        if let Ok(k) = open_access(root, &path, windows_sys::Win32::System::Registry::KEY_SET_VALUE) {
            let _ = k.delete_value(&approved_name(item));
        }
        Ok(())
    }

    /// Minimal .lnk parser: local base path (+ suffix) from LinkInfo.
    fn lnk_target(path: &Path) -> Option<PathBuf> {
        let b = std::fs::read(path).ok()?;
        let u32_at = |o: usize| -> Option<u32> { Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?)) };
        let u16_at = |o: usize| -> Option<u16> { Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?)) };
        if u32_at(0)? != 0x4C {
            return None;
        }
        let flags = u32_at(0x14)?;
        let mut off = 0x4C;
        if flags & 1 != 0 {
            off += 2 + u16_at(off)? as usize;
        }
        if flags & 2 == 0 {
            return None;
        }
        let li = off;
        let header = u32_at(li + 4)? as usize;
        let li_flags = u32_at(li + 8)?;
        if li_flags & 1 == 0 {
            return None; // network target
        }
        let cstr = |o: usize| -> Option<String> {
            let s = b.get(o..)?;
            let end = s.iter().position(|&c| c == 0)?;
            Some(String::from_utf8_lossy(&s[..end]).into_owned())
        };
        let wstr = |o: usize| -> Option<String> {
            let s = b.get(o..)?;
            let w: Vec<u16> = s.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
            Some(String::from_utf16_lossy(&w))
        };
        let (base, suffix) = if header >= 0x24 {
            (wstr(li + u32_at(li + 0x1C)? as usize)?, wstr(li + u32_at(li + 0x20)? as usize).unwrap_or_default())
        } else {
            (cstr(li + u32_at(li + 0x10)? as usize)?, cstr(li + u32_at(li + 0x18)? as usize).unwrap_or_default())
        };
        if base.is_empty() {
            return None;
        }
        Some(PathBuf::from(format!("{base}{suffix}")))
    }
}

#[cfg(not(windows))]
pub fn list() -> Vec<StartupItem> {
    Vec::new()
}

#[cfg(not(windows))]
pub fn set_enabled(_item: &StartupItem, _on: bool) -> Result<(), String> {
    Err("Unsupported".into())
}

#[cfg(not(windows))]
pub fn delete(_item: &StartupItem) -> Result<(), String> {
    Err("Unsupported".into())
}

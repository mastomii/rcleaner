//! Windows services: background programs that start with Windows, before anyone signs in.
//!
//! Listed through the Service Control Manager, which any account may read. Changing how a
//! service starts needs administrator rights. Services whose program lives in the Windows
//! folder belong to Windows itself and are hidden unless asked for.

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StartMode {
    Automatic,
    Delayed,
    Manual,
    Disabled,
    /// Boot or system start (drivers); not offered for change.
    Early,
}

impl StartMode {
    pub fn label(self) -> &'static str {
        match self {
            StartMode::Automatic => "Automatic",
            StartMode::Delayed => "Automatic (delayed)",
            StartMode::Manual => "Manual",
            StartMode::Disabled => "Disabled",
            StartMode::Early => "At boot",
        }
    }

    /// Starts by itself with Windows.
    pub fn starts_with_windows(self) -> bool {
        matches!(self, StartMode::Automatic | StartMode::Delayed | StartMode::Early)
    }

    /// The choices offered in the page, in order.
    pub const CHOICES: [StartMode; 4] = [StartMode::Automatic, StartMode::Delayed, StartMode::Manual, StartMode::Disabled];
}

#[derive(Clone, Debug)]
pub struct Service {
    /// Short key name, e.g. `ArmouryCrateService`.
    pub name: String,
    pub display: String,
    pub description: String,
    pub mode: StartMode,
    pub running: bool,
    pub command: String,
    pub target: Option<PathBuf>,
    pub target_exists: bool,
    /// The program lives in the Windows folder.
    pub windows: bool,
}

fn in_windows_dir(target: Option<&std::path::Path>, command: &str) -> bool {
    let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    let win = win.trim_end_matches('\\');
    match target {
        Some(t) => t.to_string_lossy().to_lowercase().starts_with(&format!("{win}\\")),
        None => {
            let c = crate::sys::expand_env(command).to_lowercase();
            let c = c.trim_start_matches('"');
            c.starts_with(&format!("{win}\\")) || c.starts_with("\\systemroot\\") || c.starts_with("system32\\")
        }
    }
}

#[cfg(windows)]
pub use imp::*;

#[cfg(windows)]
mod imp {
    use super::*;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ACCESS_DENIED};
    use windows_sys::Win32::System::Services::*;

    struct Handle(SC_HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CloseServiceHandle(self.0) };
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn from_wide(p: *const u16) -> String {
        if p.is_null() {
            return String::new();
        }
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }

    fn manager(access: u32) -> Option<Handle> {
        let h = unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), access) };
        (!h.is_null()).then_some(Handle(h))
    }

    /// Buffer sized by a first call that reports the bytes needed.
    unsafe fn query2(h: SC_HANDLE, level: u32) -> Option<Vec<u64>> {
        let mut need = 0u32;
        QueryServiceConfig2W(h, level, std::ptr::null_mut(), 0, &mut need);
        if need == 0 {
            return None;
        }
        let mut buf = vec![0u64; (need as usize).div_ceil(8)];
        (QueryServiceConfig2W(h, level, buf.as_mut_ptr() as *mut u8, need, &mut need) != 0).then_some(buf)
    }

    fn details(scm: &Handle, name: &str) -> Option<(StartMode, String, String)> {
        unsafe {
            let h = Handle(OpenServiceW(scm.0, wide(name).as_ptr(), SERVICE_QUERY_CONFIG));
            if h.0.is_null() {
                return None;
            }
            let mut need = 0u32;
            QueryServiceConfigW(h.0, std::ptr::null_mut(), 0, &mut need);
            if need == 0 {
                return None;
            }
            let mut buf = vec![0u64; (need as usize).div_ceil(8)];
            let cfg = buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
            if QueryServiceConfigW(h.0, cfg, need, &mut need) == 0 {
                return None;
            }
            let cfg = &*cfg;
            let command = from_wide(cfg.lpBinaryPathName);
            let mut mode = match cfg.dwStartType {
                SERVICE_AUTO_START => StartMode::Automatic,
                SERVICE_DEMAND_START => StartMode::Manual,
                SERVICE_DISABLED => StartMode::Disabled,
                _ => StartMode::Early,
            };
            if mode == StartMode::Automatic {
                if let Some(b) = query2(h.0, SERVICE_CONFIG_DELAYED_AUTO_START_INFO) {
                    let info = &*(b.as_ptr() as *const SERVICE_DELAYED_AUTO_START_INFO);
                    if info.fDelayedAutostart != 0 {
                        mode = StartMode::Delayed;
                    }
                }
            }
            let description = query2(h.0, SERVICE_CONFIG_DESCRIPTION)
                .map(|b| from_wide((*(b.as_ptr() as *const SERVICE_DESCRIPTIONW)).lpDescription))
                .unwrap_or_default();
            Some((mode, command, description))
        }
    }

    pub fn list() -> Vec<Service> {
        let Some(scm) = manager(SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE) else { return Vec::new() };
        let mut out = Vec::new();
        unsafe {
            let mut need = 0u32;
            let mut count = 0u32;
            let mut resume = 0u32;
            EnumServicesStatusExW(scm.0, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_STATE_ALL, std::ptr::null_mut(), 0, &mut need, &mut count, &mut resume, std::ptr::null());
            if need == 0 {
                return out;
            }
            // Leave room for services added between the two calls.
            let size = need + 16 * 1024;
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            resume = 0;
            if EnumServicesStatusExW(scm.0, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_STATE_ALL, buf.as_mut_ptr() as *mut u8, size, &mut need, &mut count, &mut resume, std::ptr::null()) == 0 {
                return out;
            }
            let items = std::slice::from_raw_parts(buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW, count as usize);
            for it in items {
                // Per-user copies of a service template (`Name_1a2b3c`) mirror their template.
                const SERVICE_USERSERVICE_INSTANCE: u32 = 0x80;
                if it.ServiceStatusProcess.dwServiceType & SERVICE_USERSERVICE_INSTANCE != 0 {
                    continue;
                }
                let name = from_wide(it.lpServiceName);
                let display = from_wide(it.lpDisplayName);
                let Some((mode, command, description)) = details(&scm, &name) else { continue };
                let target = crate::sys::command_target(&command);
                let target_exists = target.as_deref().is_none_or(|p| !matches!(p.try_exists(), Ok(false)));
                let windows = in_windows_dir(target.as_deref(), &command);
                let state = it.ServiceStatusProcess.dwCurrentState;
                out.push(Service {
                    display: if display.is_empty() { name.clone() } else { display },
                    name,
                    description,
                    mode,
                    running: state == SERVICE_RUNNING || state == SERVICE_START_PENDING,
                    command,
                    target,
                    target_exists,
                    windows,
                });
            }
        }
        out.sort_by(|a, b| a.windows.cmp(&b.windows).then_with(|| a.display.to_lowercase().cmp(&b.display.to_lowercase())));
        out
    }

    pub fn set_mode(svc: &Service, mode: StartMode) -> Result<(), String> {
        let denied = || "Changing a service needs administrator rights.".to_string();
        let fail = |what: &str| {
            let e = unsafe { GetLastError() };
            if e == ERROR_ACCESS_DENIED { denied() } else { format!("{what}: {}", crate::registry::error_text(e)) }
        };
        let start = match mode {
            StartMode::Automatic | StartMode::Delayed => SERVICE_AUTO_START,
            StartMode::Manual => SERVICE_DEMAND_START,
            StartMode::Disabled => SERVICE_DISABLED,
            StartMode::Early => return Err("This service starts at boot and is left as it is.".into()),
        };
        let scm = manager(SC_MANAGER_CONNECT).ok_or_else(|| fail("Could not reach the service manager"))?;
        unsafe {
            let h = Handle(OpenServiceW(scm.0, wide(&svc.name).as_ptr(), SERVICE_CHANGE_CONFIG));
            if h.0.is_null() {
                return Err(fail("Could not open the service"));
            }
            let none = std::ptr::null();
            if ChangeServiceConfigW(h.0, SERVICE_NO_CHANGE, start, SERVICE_NO_CHANGE, none, none, std::ptr::null_mut(), none, none, none, none) == 0 {
                return Err(fail("Could not change the service"));
            }
            if start == SERVICE_AUTO_START {
                let info = SERVICE_DELAYED_AUTO_START_INFO { fDelayedAutostart: (mode == StartMode::Delayed) as i32 };
                ChangeServiceConfig2W(h.0, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, &info as *const _ as *const core::ffi::c_void);
            }
        }
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn list() -> Vec<Service> {
    Vec::new()
}
#[cfg(not(windows))]
pub fn set_mode(_s: &Service, _m: StartMode) -> Result<(), String> {
    Err("Unsupported".into())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn lists_windows_services() {
        let v = list();
        // Every Windows install has these, readable by any account.
        let names: Vec<String> = v.iter().map(|s| s.name.to_lowercase()).collect();
        assert!(names.iter().any(|n| n == "eventlog"), "{names:?}");
        assert!(v.iter().filter(|s| s.name.eq_ignore_ascii_case("EventLog")).all(|s| s.windows));
    }

    #[test]
    fn windows_folder_detection() {
        let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        assert!(in_windows_dir(Some(std::path::Path::new(&format!(r"{win}\System32\svchost.exe"))), ""));
        assert!(!in_windows_dir(Some(std::path::Path::new(r"C:\Program Files\Acme\svc.exe")), ""));
        assert!(in_windows_dir(None, r"\SystemRoot\System32\drivers\x.sys"));
    }
}

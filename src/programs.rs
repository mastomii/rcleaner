//! Installed programs from the Uninstall registry keys.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    Machine,
    Machine32,
    User,
}

#[derive(Clone, Debug)]
pub struct Program {
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub install_date: String,
    pub size: u64,
    pub uninstall: String,
    pub quiet_uninstall: Option<String>,
    pub location: Option<String>,
    /// The file that holds the app's icon, when the installer recorded one.
    pub icon: Option<String>,
    pub scope: Scope,
    pub key: String,
}

/// "20250314" -> "2025-03-14"; anything else -> "".
fn format_date(s: &str) -> String {
    let s = s.trim();
    if s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}-{}-{}", &s[..4], &s[4..6], &s[6..])
    } else {
        String::new()
    }
}

/// True for names containing "KB" followed by a digit (hotfix entries).
fn is_kb_name(name: &str) -> bool {
    name.as_bytes().windows(3).any(|w| w[0] == b'K' && w[1] == b'B' && w[2].is_ascii_digit())
}

#[cfg(windows)]
pub fn list() -> Vec<Program> {
    use crate::registry::{open, root_name, HKCU, HKLM, UNINSTALL, UNINSTALL32};
    let mut out: Vec<Program> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (root, base, scope) in [
        (HKLM, UNINSTALL, Scope::Machine),
        (HKLM, UNINSTALL32, Scope::Machine32),
        (HKCU, UNINSTALL, Scope::User),
    ] {
        let Some(k) = open(root, base) else { continue };
        for sub in k.subkeys() {
            let path = format!("{base}\\{sub}");
            let Some(sk) = open(root, &path) else { continue };
            let text = |n: &str| sk.string(n).map(|s| s.trim().to_string()).unwrap_or_default();
            let name = text("DisplayName");
            let uninstall = text("UninstallString");
            if name.is_empty() || uninstall.is_empty() || is_kb_name(&name) {
                continue;
            }
            if sk.dword("SystemComponent") == Some(1) || !text("ParentKeyName").is_empty() {
                continue;
            }
            let rt = text("ReleaseType");
            if ["Update", "Hotfix", "Security Update"].iter().any(|t| rt.eq_ignore_ascii_case(t)) {
                continue;
            }
            let version = sk
                .get("DisplayVersion")
                .and_then(|v| v.as_string().or_else(|| v.as_u32().map(|n| n.to_string())))
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            if !seen.insert((name.to_lowercase(), version.clone())) {
                continue;
            }
            let quiet = text("QuietUninstallString");
            let loc = text("InstallLocation");
            let icon = crate::appicon::clean_path(&text("DisplayIcon"))
                .filter(|p| std::path::Path::new(p).is_file())
                .or_else(|| crate::appicon::guess(&loc, &uninstall, &name));
            out.push(Program {
                publisher: text("Publisher"),
                install_date: format_date(&text("InstallDate")),
                size: sk.dword("EstimatedSize").map_or(0, |kb| kb as u64 * 1024),
                quiet_uninstall: (!quiet.is_empty()).then_some(quiet),
                location: (!loc.is_empty()).then_some(loc),
                icon,
                key: format!("{}\\{}", root_name(root), path),
                name,
                version,
                uninstall,
                scope,
            });
        }
    }
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

#[cfg(not(windows))]
pub fn list() -> Vec<Program> {
    Vec::new()
}

/// Launch the program's uninstaller (does not wait).
pub fn uninstall(p: &Program) -> Result<(), String> {
    crate::sys::run_command_line(&p.uninstall)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(format_date("20250314"), "2025-03-14");
        assert_eq!(format_date("3/14/2025"), "");
        assert!(is_kb_name("Security Update for Windows (KB5034441)"));
        assert!(!is_kb_name("KBC Mobile"));
    }
}

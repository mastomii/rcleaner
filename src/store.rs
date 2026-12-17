//! Settings and history, kept as JSON in %APPDATA%\Rusty Cleaner.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum ThemeChoice {
    Light,
    #[default]
    Dark,
    System,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeChoice,
    /// Keep Windows Temp files younger than 24 hours.
    pub temp_24h: bool,
    pub confirm_clean: bool,
    /// Rule id → ticked. Rules not listed use their default.
    pub rules: HashMap<String, bool>,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    pub reg_backup: bool,
    pub reg_kinds_off: Vec<String>,
    pub dupe_min_kb: u64,
    pub hide_missing_apps: bool,
    pub animations: bool,
    /// Which generation of the interface these settings were last saved by. The Phosphor look
    /// (2) is dark first, so settings from before it start in the dark theme once. A file
    /// without the field reads as 0, not as the struct default.
    #[serde(default = "look_unset")]
    pub look: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: ThemeChoice::Dark,
            temp_24h: true,
            confirm_clean: true,
            rules: HashMap::new(),
            include: Vec::new(),
            exclude: Vec::new(),
            reg_backup: true,
            reg_kinds_off: Vec::new(),
            dupe_min_kb: 512,
            hide_missing_apps: true,
            animations: true,
            look: LOOK,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum EventKind {
    Clean,
    Registry,
    Duplicates,
    Files,
}

impl EventKind {
    pub fn label(self) -> &'static str {
        match self {
            EventKind::Clean => "Junk cleaned",
            EventKind::Registry => "Registry fixed",
            EventKind::Duplicates => "Duplicates removed",
            EventKind::Files => "Files removed",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub at_ms: i64,
    pub kind: EventKind,
    pub bytes: u64,
    pub items: u64,
    pub failed: u64,
    pub ms: u64,
    /// (label, bytes) per area, largest first.
    #[serde(default)]
    pub details: Vec<(String, u64)>,
}

/// `data` beside the exe when that folder exists (portable mode), else %APPDATA%\Rusty Cleaner.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("data"))) {
        if dir.is_dir() {
            return dir;
        }
    }
    let base = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir());
    base.join("Rusty Cleaner")
}

pub fn backup_dir() -> PathBuf {
    data_dir().join("Registry backups")
}

fn read<T: for<'de> Deserialize<'de> + Default>(name: &str) -> T {
    std::fs::read_to_string(data_dir().join(name)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn write<T: Serialize>(name: &str, v: &T) {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(s) = serde_json::to_string_pretty(v) {
        let tmp = dir.join(format!("{name}.tmp"));
        if std::fs::write(&tmp, s).is_ok() {
            let _ = std::fs::rename(&tmp, dir.join(name));
        }
    }
}

/// The current interface generation, see `Settings::look`.
pub const LOOK: u32 = 2;

fn look_unset() -> u32 {
    0
}

pub fn load_settings() -> Settings {
    let mut s: Settings = read("settings.json");
    if s.look < LOOK {
        s.theme = ThemeChoice::Dark;
        s.look = LOOK;
    }
    s
}

pub fn save_settings(s: &Settings) {
    write("settings.json", s);
}

pub fn load_history() -> Vec<Event> {
    read("history.json")
}

pub fn save_history(h: &[Event]) {
    write("history.json", &h.to_vec());
}

/// Seconds to add to UTC for local time.
pub fn local_offset_secs() -> i64 {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
        let mut tz: TIME_ZONE_INFORMATION = std::mem::zeroed();
        let id = GetTimeZoneInformation(&mut tz);
        let mut bias = tz.Bias;
        if id == 2 {
            bias += tz.DaylightBias;
        } else if id == 1 {
            bias += tz.StandardBias;
        }
        -(bias as i64) * 60
    }
    #[cfg(not(windows))]
    {
        0
    }
}

//! Scheduled tasks: what the Task Scheduler runs at sign-in, at start-up or on a timer.
//!
//! Read with `schtasks /query /xml ONE`, whose XML does not change with the Windows display
//! language, and changed with `schtasks /change` and `schtasks /delete`. Only the tasks this
//! account may see are listed; tasks of other accounts and most Windows tasks need
//! administrator rights to change.

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Trigger {
    SignIn,
    Startup,
    Schedule,
    Daily,
    Weekly,
    Monthly,
    Idle,
    Event,
    Session,
    Registration,
    System,
}

impl Trigger {
    pub fn label(self) -> &'static str {
        match self {
            Trigger::SignIn => "At sign-in",
            Trigger::Startup => "At start-up",
            Trigger::Schedule => "On a timer",
            Trigger::Daily => "Daily",
            Trigger::Weekly => "Weekly",
            Trigger::Monthly => "Monthly",
            Trigger::Idle => "When idle",
            Trigger::Event => "On an event",
            Trigger::Session => "On lock or unlock",
            Trigger::Registration => "When created",
            Trigger::System => "On a system signal",
        }
    }

    /// Runs whenever Windows starts or someone signs in.
    pub fn at_start(self) -> bool {
        matches!(self, Trigger::SignIn | Trigger::Startup)
    }
}

#[derive(Clone, Debug)]
pub struct Task {
    /// Full path in the Task Scheduler library, e.g. `\ASUS\ArmourySocketServer`.
    pub path: String,
    pub name: String,
    /// Folder part of the path without the leading `\`, empty for the root.
    pub folder: String,
    pub enabled: bool,
    pub hidden: bool,
    pub author: String,
    pub description: String,
    pub triggers: Vec<Trigger>,
    /// The program and its arguments, or a note for COM handlers.
    pub command: String,
    pub target: Option<PathBuf>,
    pub target_exists: bool,
    /// A task that ships with Windows (`\Microsoft\…`).
    pub windows: bool,
    /// Runs as the signed-in account, so it can be changed without administrator rights.
    pub mine: bool,
}

impl Task {
    pub fn trigger_text(&self) -> String {
        if self.triggers.is_empty() {
            return "Only when started".into();
        }
        let mut v: Vec<&str> = self.triggers.iter().map(|t| t.label()).collect();
        v.dedup();
        v.join(", ")
    }

    pub fn at_start(&self) -> bool {
        self.triggers.iter().any(|t| t.at_start())
    }
}

// ---------------------------------------------------------------------------
// XML helpers (the format is fixed and simple; no general XML parser needed)
// ---------------------------------------------------------------------------

fn between<'a>(s: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let a = s.find(open)? + open.len();
    let b = s[a..].find(close)? + a;
    Some(&s[a..b])
}

fn tag<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    between(s, &format!("<{name}>"), &format!("</{name}>"))
}

fn unescape(s: &str) -> String {
    s.trim()
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn triggers(xml: &str) -> Vec<Trigger> {
    let Some(block) = tag(xml, "Triggers") else { return Vec::new() };
    let mut out = Vec::new();
    let mut rest = block;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        if rest.starts_with('/') {
            continue;
        }
        let end = rest.find(|c: char| c == '>' || c == ' ' || c == '/').unwrap_or(rest.len());
        let name = &rest[..end];
        if !name.ends_with("Trigger") {
            continue;
        }
        let body = between(rest, ">", &format!("</{name}>")).unwrap_or("");
        let t = match name {
            "LogonTrigger" => Trigger::SignIn,
            "BootTrigger" => Trigger::Startup,
            "TimeTrigger" => Trigger::Schedule,
            "CalendarTrigger" if body.contains("<ScheduleByDay>") => Trigger::Daily,
            "CalendarTrigger" if body.contains("<ScheduleByWeek>") => Trigger::Weekly,
            "CalendarTrigger" if body.contains("<ScheduleByMonth") => Trigger::Monthly,
            "CalendarTrigger" => Trigger::Schedule,
            "IdleTrigger" => Trigger::Idle,
            "EventTrigger" => Trigger::Event,
            "SessionStateChangeTrigger" => Trigger::Session,
            "RegistrationTrigger" => Trigger::Registration,
            _ => Trigger::System,
        };
        // A trigger switched off on its own does not count.
        if !body.contains("<Enabled>false</Enabled>") {
            out.push(t);
        }
    }
    out.sort();
    out.dedup();
    out
}

/// One task from its `<!-- \path -->` comment and `<Task>` element.
pub fn parse_task(path: &str, xml: &str) -> Task {
    let path = path.trim().to_string();
    let (folder, name) = match path.rfind('\\') {
        Some(i) => (path[..i].trim_start_matches('\\').to_string(), path[i + 1..].to_string()),
        None => (String::new(), path.clone()),
    };
    let settings = tag(xml, "Settings").unwrap_or("");
    // `<Enabled>` also appears inside triggers and idle settings: look only at the direct child
    // of <Settings>, which comes after any nested block that could hold one.
    let enabled = !strip_nested(settings).contains("<Enabled>false</Enabled>");
    let hidden = strip_nested(settings).contains("<Hidden>true</Hidden>");
    let info = tag(xml, "RegistrationInfo").unwrap_or("");
    let author = tag(info, "Author").map(unescape).unwrap_or_default();
    let description = tag(info, "Description").map(unescape).unwrap_or_default();
    let (command, target) = match tag(xml, "Exec") {
        Some(exec) => {
            let prog = tag(exec, "Command").map(unescape).unwrap_or_default();
            let args = tag(exec, "Arguments").map(unescape).unwrap_or_default();
            let shown = if args.is_empty() { prog.clone() } else { format!("{prog} {args}") };
            let target = crate::sys::command_target(&if prog.contains(' ') && !prog.starts_with('"') {
                format!("\"{prog}\"")
            } else {
                prog.clone()
            });
            (shown, target)
        }
        None if xml.contains("<ComHandler>") => ("Built-in Windows component".to_string(), None),
        None => (String::new(), None),
    };
    let target_exists = target.as_deref().is_none_or(|p| !matches!(p.try_exists(), Ok(false)));
    let user = tag(xml, "UserId").map(unescape).unwrap_or_default();
    let me = std::env::var("USERNAME").unwrap_or_default().to_lowercase();
    let mine = user.starts_with("S-1-5-21-")
        || (!me.is_empty() && (user.to_lowercase() == me || user.to_lowercase().ends_with(&format!("\\{me}"))));
    Task {
        windows: path.to_lowercase().starts_with("\\microsoft\\"),
        triggers: triggers(xml),
        path,
        name,
        folder,
        enabled,
        hidden,
        author,
        description,
        command,
        target,
        target_exists,
        mine,
    }
}

/// `<Settings>` with nested blocks removed, so only its own children remain.
fn strip_nested(settings: &str) -> String {
    let mut s = settings.to_string();
    for block in ["IdleSettings", "NetworkSettings", "MaintenanceSettings", "RestartOnFailure"] {
        while let (Some(a), Some(b)) = (s.find(&format!("<{block}>")), s.find(&format!("</{block}>"))) {
            if b < a {
                break;
            }
            s.replace_range(a..b + block.len() + 3, "");
        }
    }
    s
}

/// Every task in the output of `schtasks /query /xml ONE`.
pub fn parse_all(text: &str) -> Vec<Task> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(a) = rest.find("<!--") {
        let after = &rest[a + 4..];
        let Some(b) = after.find("-->") else { break };
        let path = after[..b].trim().to_string();
        let body_start = &after[b + 3..];
        let end = body_start.find("<!--").unwrap_or(body_start.len());
        let xml = &body_start[..end];
        if xml.contains("<Task") {
            out.push(parse_task(&path, xml));
        }
        rest = &body_start[end..];
    }
    out.sort_by(|a, b| a.windows.cmp(&b.windows).then_with(|| a.path.to_lowercase().cmp(&b.path.to_lowercase())));
    out
}

#[cfg(windows)]
pub use imp::*;

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// Console output in the OEM code page, as schtasks writes it to a pipe.
    fn decode(bytes: &[u8]) -> String {
        if let Ok(s) = std::str::from_utf8(bytes) {
            return s.to_string();
        }
        use windows_sys::Win32::Globalization::{MultiByteToWideChar, CP_OEMCP};
        unsafe {
            let n = MultiByteToWideChar(CP_OEMCP, 0, bytes.as_ptr(), bytes.len() as i32, std::ptr::null_mut(), 0);
            if n <= 0 {
                return String::from_utf8_lossy(bytes).into_owned();
            }
            let mut w = vec![0u16; n as usize];
            MultiByteToWideChar(CP_OEMCP, 0, bytes.as_ptr(), bytes.len() as i32, w.as_mut_ptr(), n);
            String::from_utf16_lossy(&w)
        }
    }

    fn schtasks(args: &[&str]) -> Result<String, String> {
        let out = Command::new("schtasks.exe")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Could not run schtasks: {e}"))?;
        if out.status.success() {
            Ok(decode(&out.stdout))
        } else {
            let err = decode(&out.stderr);
            let err = err.trim().trim_start_matches("ERROR:").trim();
            if err.to_lowercase().contains("denied") || out.status.code() == Some(5) {
                Err("This task needs administrator rights to change.".into())
            } else if err.is_empty() {
                Err("The Task Scheduler refused the change.".into())
            } else {
                Err(err.to_string())
            }
        }
    }

    pub fn list() -> Vec<Task> {
        match schtasks(&["/query", "/xml", "ONE"]) {
            Ok(text) => parse_all(&text),
            Err(_) => Vec::new(),
        }
    }

    pub fn set_enabled(task: &Task, on: bool) -> Result<(), String> {
        schtasks(&["/change", "/tn", &task.path, if on { "/enable" } else { "/disable" }]).map(|_| ())
    }

    pub fn delete(task: &Task) -> Result<(), String> {
        schtasks(&["/delete", "/tn", &task.path, "/f"]).map(|_| ())
    }
}

#[cfg(not(windows))]
pub fn list() -> Vec<Task> {
    Vec::new()
}
#[cfg(not(windows))]
pub fn set_enabled(_t: &Task, _on: bool) -> Result<(), String> {
    Err("Unsupported".into())
}
#[cfg(not(windows))]
pub fn delete(_t: &Task) -> Result<(), String> {
    Err("Unsupported".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
<Tasks>
<!-- \Vendor\Updater -->
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Author>Acme &amp; Co</Author><Description>Keeps Acme up to date</Description></RegistrationInfo>
  <Triggers>
    <LogonTrigger><Enabled>true</Enabled></LogonTrigger>
    <CalendarTrigger><StartBoundary>2026-01-01T10:00:00</StartBoundary><ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay></CalendarTrigger>
    <BootTrigger><Enabled>false</Enabled></BootTrigger>
  </Triggers>
  <Principals><Principal id="Author"><UserId>S-1-5-21-1-2-3-1001</UserId></Principal></Principals>
  <Settings>
    <IdleSettings><StopOnIdleEnd>true</StopOnIdleEnd></IdleSettings>
    <Enabled>false</Enabled>
    <Hidden>true</Hidden>
  </Settings>
  <Actions Context="Author"><Exec><Command>C:\Program Files\Acme\update.exe</Command><Arguments>/silent</Arguments></Exec></Actions>
</Task>
<!-- \Microsoft\Windows\Defrag\ScheduledDefrag -->
<Task version="1.6" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Principals><Principal id="LocalSystem"><UserId>S-1-5-18</UserId></Principal></Principals>
  <Settings><Enabled>true</Enabled></Settings>
  <Actions Context="LocalSystem"><ComHandler><ClassId>{1}</ClassId></ComHandler></Actions>
</Task>
</Tasks>"#;

    #[test]
    fn parses_tasks() {
        let v = parse_all(SAMPLE);
        assert_eq!(v.len(), 2);
        let a = &v[0];
        assert_eq!(a.path, r"\Vendor\Updater");
        assert_eq!(a.name, "Updater");
        assert_eq!(a.folder, "Vendor");
        assert!(!a.enabled);
        assert!(a.hidden);
        assert!(a.mine);
        assert!(!a.windows);
        assert_eq!(a.author, "Acme & Co");
        assert_eq!(a.triggers, vec![Trigger::SignIn, Trigger::Daily]);
        assert!(a.at_start());
        assert_eq!(a.command, r"C:\Program Files\Acme\update.exe /silent");
        assert_eq!(a.target.as_deref(), Some(std::path::Path::new(r"C:\Program Files\Acme\update.exe")));
        let b = &v[1];
        assert!(b.windows && b.enabled && !b.mine);
        assert!(b.triggers.is_empty());
        assert_eq!(b.command, "Built-in Windows component");
    }
}

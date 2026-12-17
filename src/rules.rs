//! What Rusty Cleaner knows how to clean. Each rule names a few folders (with %ENV% variables
//! and `*` wildcards in folder names), the file pattern to take inside them and whether to go
//! into subfolders. Rules are grouped for the cleaner page.

use crate::icons::Icon;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Group {
    System,
    Explorer,
    Browsers,
    Apps,
    Developer,
    Custom,
}

impl Group {
    pub fn all() -> &'static [Group] {
        &[Group::System, Group::Explorer, Group::Browsers, Group::Apps, Group::Developer, Group::Custom]
    }
    pub fn label(self) -> &'static str {
        match self {
            Group::System => "Windows",
            Group::Explorer => "File Explorer",
            Group::Browsers => "Browsers",
            Group::Apps => "Applications",
            Group::Developer => "Developer caches",
            Group::Custom => "Your folders",
        }
    }
    pub fn icon(self) -> Icon {
        match self {
            Group::System => Icon::Monitor,
            Group::Explorer => Icon::Folder,
            Group::Browsers => Icon::Globe,
            Group::Apps => Icon::Window,
            Group::Developer => Icon::Code,
            Group::Custom => Icon::Plus,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Target {
    /// Folder, with %VARS% and `*` / `a|b` alternatives inside single path segments.
    pub path: String,
    /// File-name patterns separated by `|`; `*` takes everything.
    pub pattern: String,
    pub recurse: bool,
    /// Remove folders left empty below the target folder (never the folder itself).
    pub prune: bool,
    /// Keep files younger than this.
    pub min_age_hours: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Special {
    None,
    RecycleBin,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AgeRule {
    /// Use each target's own `min_age_hours`.
    Fixed,
    /// The Windows Temp rule: 24 h when the setting is on, otherwise nothing is kept.
    WindowsTemp,
}

#[derive(Clone, Debug)]
pub struct Rule {
    pub id: String,
    pub group: Group,
    /// Application or area the rule belongs to ("Google Chrome", "System").
    pub app: String,
    pub name: String,
    pub desc: String,
    pub targets: Vec<Target>,
    pub default_on: bool,
    /// A folder that must exist for the rule to apply (the app is installed).
    pub detect: Option<String>,
    pub special: Special,
    pub age: AgeRule,
    /// The app's process: cleaning works best while it is closed.
    pub process: Option<String>,
    /// Needs administrator rights to do its full job.
    pub admin: bool,
    /// Removing it signs you out or forgets something you may want; shown with a note.
    pub caution: Option<String>,
}

fn t(path: &str, pattern: &str, recurse: bool) -> Target {
    Target { path: path.into(), pattern: pattern.into(), recurse, prune: recurse, min_age_hours: 0 }
}

#[allow(clippy::too_many_arguments)]
fn rule(id: &str, group: Group, app: &str, name: &str, desc: &str, on: bool, targets: Vec<Target>) -> Rule {
    Rule {
        id: id.into(),
        group,
        app: app.into(),
        name: name.into(),
        desc: desc.into(),
        targets,
        default_on: on,
        detect: None,
        special: Special::None,
        age: AgeRule::Fixed,
        process: None,
        admin: false,
        caution: None,
    }
}

impl Rule {
    fn detect(mut self, p: &str) -> Self {
        self.detect = Some(p.into());
        self
    }
    fn process(mut self, p: &str) -> Self {
        self.process = Some(p.into());
        self
    }
    fn admin(mut self) -> Self {
        self.admin = true;
        self
    }
    fn caution(mut self, c: &str) -> Self {
        self.caution = Some(c.into());
        self
    }
}

const PROFILES: &str = "Default|Profile *|Guest Profile";

/// The rules for one Chromium-based browser.
fn chromium(key: &str, app: &str, data: &str, exe: &str) -> Vec<Rule> {
    let p = |rest: &str| format!("{}\\{}\\{}", data, PROFILES, rest);
    vec![
        rule(&format!("{key}.cache"), Group::Browsers, app, "Internet cache", "Pictures, scripts and pages saved to load sites faster.", true, vec![t(&p("Cache"), "*", true), t(&p("Code Cache"), "*", true), t(&p("GPUCache"), "*", true)])
            .detect(data)
            .process(exe),
        rule(&format!("{key}.shader"), Group::Browsers, app, "Graphics cache", "Compiled graphics shaders; rebuilt automatically.", true, vec![t(&format!("{data}\\ShaderCache"), "*", true), t(&format!("{data}\\GrShaderCache"), "*", true), t(&format!("{data}\\GraphiteDawnCache"), "*", true)])
            .detect(data)
            .process(exe),
        rule(&format!("{key}.sw"), Group::Browsers, app, "Offline site data", "Service worker caches kept by websites for offline use.", false, vec![t(&p("Service Worker\\CacheStorage"), "*", true), t(&p("Service Worker\\ScriptCache"), "*", true)])
            .detect(data)
            .process(exe),
        rule(&format!("{key}.cookies"), Group::Browsers, app, "Cookies", "Signs you out of websites.", false, vec![t(&p("Network"), "Cookies|Cookies-journal", false)])
            .detect(data)
            .process(exe)
            .caution("You will be signed out of websites."),
        rule(&format!("{key}.history"), Group::Browsers, app, "Browsing history", "The list of sites you visited.", false, vec![t(&p(""), "History|History-journal|Visited Links|Top Sites|Top Sites-journal", false)])
            .detect(data)
            .process(exe)
            .caution("Your browsing history will be gone."),
        rule(&format!("{key}.session"), Group::Browsers, app, "Last session", "Tabs that reopen after a restart.", false, vec![t(&p("Sessions"), "*", false)])
            .detect(data)
            .process(exe)
            .caution("Tabs from your last session will not be restored."),
    ]
}

/// Every built-in rule, in display order.
pub fn builtin() -> Vec<Rule> {
    let mut v = vec![
        // Windows
        Rule { age: AgeRule::WindowsTemp, ..rule("win.temp", Group::System, "System", "Windows temporary files", "Leftovers from installers and system tasks.", true, vec![t("%WINDIR%\\Temp", "*", true)]).admin() },
        rule("win.usertemp", Group::System, "System", "Your temporary files", "Scratch files apps forgot to remove.", true, vec![t("%TEMP%", "*", true)]),
        Rule { special: Special::RecycleBin, ..rule("win.recycle", Group::System, "System", "Recycle Bin", "Files you already deleted.", true, vec![]) },
        rule("win.wer", Group::System, "System", "Error reports", "Crash reports Windows keeps after apps fail.", true, vec![t("%LOCALAPPDATA%\\Microsoft\\Windows\\WER", "*", true), t("%PROGRAMDATA%\\Microsoft\\Windows\\WER\\ReportArchive", "*", true), t("%PROGRAMDATA%\\Microsoft\\Windows\\WER\\ReportQueue", "*", true)]),
        rule("win.dumps", Group::System, "System", "Memory dumps", "Snapshots saved after a crash; useful only for debugging.", true, vec![t("%LOCALAPPDATA%\\CrashDumps", "*.dmp", true), t("%WINDIR%\\Minidump", "*.dmp", false), t("%WINDIR%", "MEMORY.DMP", false)]).admin(),
        rule("win.dx", Group::System, "System", "DirectX shader cache", "Game and app graphics cache; rebuilt when needed.", true, vec![t("%LOCALAPPDATA%\\D3DSCache", "*", true)]),
        rule("win.gpu", Group::System, "System", "Graphics driver cache", "NVIDIA and AMD shader caches.", true, vec![t("%LOCALAPPDATA%\\NVIDIA\\DXCache", "*", true), t("%LOCALAPPDATA%\\NVIDIA\\GLCache", "*", true), t("%LOCALAPPDATA%\\AMD\\DxCache", "*", true), t("%LOCALAPPDATA%\\AMD\\DxcCache", "*", true), t("%LOCALAPPDATA%\\AMD\\VkCache", "*", true)]),
        rule("win.logs", Group::System, "System", "Windows log files", "Setup and diagnostic logs.", false, vec![t("%WINDIR%\\Logs", "*.log|*.etl|*.txt", true), t("%WINDIR%\\Panther", "*.log", false), t("%WINDIR%\\Debug", "*.log", false)]).admin(),
        rule("win.update", Group::System, "System", "Windows Update downloads", "Update files already installed.", false, vec![t("%WINDIR%\\SoftwareDistribution\\Download", "*", true)]).admin(),
        rule("win.do", Group::System, "System", "Delivery Optimization", "Update pieces shared with other PCs.", false, vec![t("%WINDIR%\\SoftwareDistribution\\DeliveryOptimization\\Cache", "*", true)]).admin(),
        // Explorer
        rule("exp.thumbs", Group::Explorer, "File Explorer", "Thumbnail cache", "Picture previews; rebuilt when you open a folder.", true, vec![t("%LOCALAPPDATA%\\Microsoft\\Windows\\Explorer", "thumbcache_*.db", false)]).process("explorer.exe"),
        rule("exp.recent", Group::Explorer, "File Explorer", "Recent files list", "Shortcuts to files you opened lately.", false, vec![t("%APPDATA%\\Microsoft\\Windows\\Recent", "*.lnk", false)]).caution("Quick access will forget recent files."),
        rule("exp.jump", Group::Explorer, "File Explorer", "Jump lists", "Recent items on taskbar right-click menus.", false, vec![t("%APPDATA%\\Microsoft\\Windows\\Recent\\AutomaticDestinations", "*", false), t("%APPDATA%\\Microsoft\\Windows\\Recent\\CustomDestinations", "*", false)]).caution("Pinned jump-list items are reset."),
        rule("exp.inet", Group::Explorer, "File Explorer", "Web cache", "Files cached by Windows for web content.", true, vec![t("%LOCALAPPDATA%\\Microsoft\\Windows\\INetCache", "*", true)]),
    ];
    v.extend(chromium("chrome", "Google Chrome", "%LOCALAPPDATA%\\Google\\Chrome\\User Data", "chrome.exe"));
    v.extend(chromium("edge", "Microsoft Edge", "%LOCALAPPDATA%\\Microsoft\\Edge\\User Data", "msedge.exe"));
    v.extend(chromium("brave", "Brave", "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data", "brave.exe"));
    v.extend(chromium("vivaldi", "Vivaldi", "%LOCALAPPDATA%\\Vivaldi\\User Data", "vivaldi.exe"));
    let opera = "%APPDATA%\\Opera Software\\Opera Stable";
    v.push(rule("opera.cache", Group::Browsers, "Opera", "Internet cache", "Pages and pictures saved to load sites faster.", true, vec![t("%LOCALAPPDATA%\\Opera Software\\Opera Stable\\Cache", "*", true), t(&format!("{opera}\\Code Cache"), "*", true), t(&format!("{opera}\\GPUCache"), "*", true)]).detect(opera).process("opera.exe"));
    let ff_local = "%LOCALAPPDATA%\\Mozilla\\Firefox\\Profiles";
    let ff_roam = "%APPDATA%\\Mozilla\\Firefox\\Profiles";
    v.push(rule("firefox.cache", Group::Browsers, "Mozilla Firefox", "Internet cache", "Pages and pictures saved to load sites faster.", true, vec![t(&format!("{ff_local}\\*\\cache2"), "*", true), t(&format!("{ff_local}\\*\\startupCache"), "*", true), t(&format!("{ff_local}\\*\\thumbnails"), "*", true)]).detect(ff_roam).process("firefox.exe"));
    v.push(rule("firefox.cookies", Group::Browsers, "Mozilla Firefox", "Cookies", "Signs you out of websites.", false, vec![t(&format!("{ff_roam}\\*"), "cookies.sqlite|cookies.sqlite-wal", false)]).detect(ff_roam).process("firefox.exe").caution("You will be signed out of websites."));
    v.push(rule("firefox.session", Group::Browsers, "Mozilla Firefox", "Last session", "Tabs that reopen after a restart.", false, vec![t(&format!("{ff_roam}\\*\\sessionstore-backups"), "*", false)]).detect(ff_roam).process("firefox.exe").caution("Tabs from your last session will not be restored."));
    // Applications
    v.extend([
        rule("discord", Group::Apps, "Discord", "Cache", "Images and media Discord saved.", true, vec![t("%APPDATA%\\discord\\Cache", "*", true), t("%APPDATA%\\discord\\Code Cache", "*", true), t("%APPDATA%\\discord\\GPUCache", "*", true)]).detect("%APPDATA%\\discord").process("discord.exe"),
        rule("spotify", Group::Apps, "Spotify", "Song cache", "Streamed music kept on disk; offline downloads are kept.", false, vec![t("%LOCALAPPDATA%\\Spotify\\Data", "*", true), t("%LOCALAPPDATA%\\Spotify\\Browser\\Cache", "*", true)]).detect("%LOCALAPPDATA%\\Spotify").process("spotify.exe"),
        rule("teams", Group::Apps, "Microsoft Teams", "Cache", "Cached chats, images and web data.", true, vec![t("%APPDATA%\\Microsoft\\Teams\\Cache", "*", true), t("%APPDATA%\\Microsoft\\Teams\\Code Cache", "*", true), t("%APPDATA%\\Microsoft\\Teams\\GPUCache", "*", true), t("%LOCALAPPDATA%\\Packages\\MSTeams_8wekyb3d8bbwe\\LocalCache\\Microsoft\\MSTeams\\EBWebView\\Default\\Cache", "*", true)]).process("ms-teams.exe"),
        rule("slack", Group::Apps, "Slack", "Cache", "Images and files Slack saved.", true, vec![t("%APPDATA%\\Slack\\Cache", "*", true), t("%APPDATA%\\Slack\\Code Cache", "*", true), t("%APPDATA%\\Slack\\GPUCache", "*", true)]).detect("%APPDATA%\\Slack").process("slack.exe"),
        rule("zoom", Group::Apps, "Zoom", "Logs", "Meeting and app logs.", true, vec![t("%APPDATA%\\Zoom\\logs", "*", true)]).detect("%APPDATA%\\Zoom").process("zoom.exe"),
        rule("steam", Group::Apps, "Steam", "Web cache", "The store and community pages Steam saved.", true, vec![t("%LOCALAPPDATA%\\Steam\\htmlcache", "*", true)]).detect("%LOCALAPPDATA%\\Steam").process("steam.exe"),
        rule("office", Group::Apps, "Microsoft Office", "Temporary files", "Office scratch files and logs.", true, vec![t("%LOCALAPPDATA%\\Microsoft\\Office\\16.0\\OfficeFileCache", "*.tmp", true), t("%TEMP%", "~*.tmp|*.odlgz|*.odl", false)]).detect("%LOCALAPPDATA%\\Microsoft\\Office"),
        rule("whatsapp", Group::Apps, "WhatsApp", "Cache", "Cached media and web data.", false, vec![t("%LOCALAPPDATA%\\Packages\\5319275A.WhatsAppDesktop_cv1g1gvanyjgm\\LocalCache", "*", true)]).detect("%LOCALAPPDATA%\\Packages\\5319275A.WhatsAppDesktop_cv1g1gvanyjgm").process("whatsapp.exe"),
    ]);
    // Developer
    v.extend([
        rule("dev.vscode", Group::Developer, "Visual Studio Code", "Editor cache", "Cached data, logs and extension downloads.", false, vec![t("%APPDATA%\\Code\\Cache", "*", true), t("%APPDATA%\\Code\\CachedData", "*", true), t("%APPDATA%\\Code\\CachedExtensionVSIXs", "*", true), t("%APPDATA%\\Code\\logs", "*", true), t("%APPDATA%\\Code\\Code Cache", "*", true)]).detect("%APPDATA%\\Code").process("code.exe"),
        rule("dev.npm", Group::Developer, "npm", "Package cache", "Downloaded packages; fetched again when needed.", false, vec![t("%LOCALAPPDATA%\\npm-cache\\_cacache", "*", true)]).detect("%LOCALAPPDATA%\\npm-cache"),
        rule("dev.yarn", Group::Developer, "Yarn", "Package cache", "Downloaded packages; fetched again when needed.", false, vec![t("%LOCALAPPDATA%\\Yarn\\Cache", "*", true)]).detect("%LOCALAPPDATA%\\Yarn\\Cache"),
        rule("dev.pip", Group::Developer, "pip", "Package cache", "Downloaded Python wheels.", false, vec![t("%LOCALAPPDATA%\\pip\\cache", "*", true)]).detect("%LOCALAPPDATA%\\pip\\cache"),
        rule("dev.nuget", Group::Developer, "NuGet", "HTTP cache", "Downloaded .NET package metadata.", false, vec![t("%LOCALAPPDATA%\\NuGet\\v3-cache", "*", true), t("%LOCALAPPDATA%\\NuGet\\plugins-cache", "*", true)]).detect("%LOCALAPPDATA%\\NuGet"),
        rule("dev.cargo", Group::Developer, "Cargo", "Crate downloads", "Downloaded Rust crate archives.", false, vec![t("%USERPROFILE%\\.cargo\\registry\\cache", "*.crate", true)]).detect("%USERPROFILE%\\.cargo\\registry"),
        rule("dev.gradle", Group::Developer, "Gradle", "Build cache", "Cached build outputs and downloads.", false, vec![t("%USERPROFILE%\\.gradle\\caches", "*", true)]).detect("%USERPROFILE%\\.gradle\\caches"),
    ]);
    v
}

/// One rule per folder the user added in Settings.
pub fn custom(folders: &[String]) -> Vec<Rule> {
    folders
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let name = std::path::Path::new(f).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| f.clone());
            rule(&format!("custom.{i}"), Group::Custom, "Your folders", &name, f, true, vec![t(f, "*", true)])
        })
        .collect()
}

// --- path expansion --------------------------------------------------------------------

/// Expand %VARS%. Returns None when a variable is unknown or empty, so a missing variable can
/// never turn into a path at the root of a drive.
pub fn expand_vars(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let end = after.find('%')?;
        let name = &after[..end];
        let val = std::env::var(name).ok().filter(|v| !v.trim().is_empty())?;
        out.push_str(&val);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

/// Case-insensitive wildcard match with `*` and `?`.
pub fn wild(pat: &str, name: &str) -> bool {
    let p: Vec<char> = pat.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    let (mut pi, mut ni) = (0usize, 0usize);
    let (mut star, mut mark) = (None, 0usize);
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ni;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// `a|b|c` alternatives, each a wildcard.
pub fn matches_any(pats: &str, name: &str) -> bool {
    pats.split('|').any(|p| wild(p.trim(), name))
}

/// Resolve a target folder into real folders: expand variables, then fan out segments that
/// hold wildcards. Only existing folders come back.
pub fn resolve(path: &str) -> Vec<std::path::PathBuf> {
    use std::path::PathBuf;
    let Some(full) = expand_vars(path) else { return vec![] };
    let parts: Vec<&str> = full.split(['\\', '/']).filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return vec![];
    }
    let mut cur: Vec<PathBuf> = vec![PathBuf::from(format!("{}\\", parts[0]))];
    for seg in &parts[1..] {
        let mut next = Vec::new();
        if seg.contains(['*', '?', '|']) {
            for base in &cur {
                if let Ok(rd) = std::fs::read_dir(base) {
                    for e in rd.flatten() {
                        let is_dir = e.file_type().map(|ft| ft.is_dir() && !ft.is_symlink()).unwrap_or(false);
                        if is_dir && matches_any(seg, &e.file_name().to_string_lossy()) {
                            next.push(e.path());
                        }
                    }
                }
            }
        } else {
            for base in &cur {
                next.push(base.join(seg));
            }
        }
        cur = next;
        if cur.is_empty() {
            break;
        }
    }
    cur.into_iter().filter(|p| p.is_dir() && safe_root(p)).collect()
}

/// Refuse to treat a drive root or a top-level folder (C:\, C:\Users, C:\Windows) as something
/// to empty.
pub fn safe_root(p: &std::path::Path) -> bool {
    use std::path::Component;
    p.components().filter(|c| matches!(c, Component::Normal(_))).count() >= 2
}

/// True when the rule's app looks installed (or the rule has no detection).
pub fn detected(r: &Rule) -> bool {
    match &r.detect {
        None => true,
        Some(d) => !resolve(d).is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcards() {
        assert!(wild("thumbcache_*.db", "thumbcache_1024.db"));
        assert!(wild("*", "anything"));
        assert!(!wild("*.log", "a.txt"));
        assert!(wild("Profile *", "profile 3"));
        assert!(matches_any("Default|Profile *", "Default"));
        assert!(wild("~*.tmp", "~WRL0001.tmp"));
    }

    #[test]
    fn missing_vars_never_resolve() {
        assert_eq!(expand_vars("%RUSTY_NOT_A_VAR%\\x"), None);
        assert!(resolve("%RUSTY_NOT_A_VAR%\\Temp").is_empty());
    }

    #[test]
    fn roots_are_refused() {
        assert!(!safe_root(std::path::Path::new("C:\\")));
        assert!(!safe_root(std::path::Path::new("C:\\Windows")));
        assert!(safe_root(std::path::Path::new("C:\\Windows\\Temp")));
    }

    #[test]
    fn rule_ids_are_unique() {
        let r = builtin();
        let mut ids: Vec<&str> = r.iter().map(|r| r.id.as_str()).collect();
        ids.sort();
        let n = ids.len();
        ids.dedup();
        assert_eq!(n, ids.len());
    }
}

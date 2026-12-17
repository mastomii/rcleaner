//! Application state and the window shell: a frameless window with a title bar, an icon rail on
//! the left, the current page filling the rest, and a status line along the bottom.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex};

use egui::{pos2, vec2, Align2, Color32, FontId, Id, Rect, Sense, Stroke, StrokeKind, Ui};

use crate::engine::{self, CleanShared, RuleClean, RuleScan, ScanShared};
use crate::icons::{self, Icon};
use crate::motion;
use crate::registry::{self, Issue, IssueKind, RegShared};
use crate::rules::{self, Rule};
use crate::store::{self, Event, EventKind, Settings, ThemeChoice};
use crate::theme::{self, Palette, RAIL_WIDTH, R_CONTROL, STATUS_H, TOP_H};
use crate::widgets::{self as w, Toast, ToastKind};
use crate::{diskmap, dupes, fx, programs, services, startup, sys, tasks};

/// Scans finish quickly; keep the scan visuals up at least this long so they read.
pub const MIN_SCAN_SECS: f64 = 1.6;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Page {
    Overview,
    Cleaner,
    Registry,
    Startup,
    Programs,
    Disk,
    Dupes,
    History,
    Settings,
}

impl Page {
    /// Every page in rail order; Ctrl+1…9 follow it.
    pub const ALL: [Page; 9] = [Page::Overview, Page::Cleaner, Page::Registry, Page::Startup, Page::Programs, Page::Disk, Page::Dupes, Page::History, Page::Settings];

    /// The one-word name under the rail icon.
    pub fn short(self) -> &'static str {
        match self {
            Page::Startup => "Autostart",
            Page::Disk => "Space",
            Page::Dupes => "Copies",
            other => other.title(),
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Page::Overview => "Home",
            Page::Cleaner => "Sweep",
            Page::Registry => "Leftovers",
            Page::Startup => "Autostart",
            Page::Programs => "Apps",
            Page::Disk => "Space map",
            Page::Dupes => "Copies",
            Page::History => "Log",
            Page::Settings => "Settings",
        }
    }
    /// Each tool has its own hue; the whole page takes it as its accent.
    pub fn hue(self, dark: bool) -> egui::Color32 {
        let _ = self;
        let (d, l) = (0xF07A3A, 0xE2581C);
        theme::rgb(if dark { d } else { l })
    }

    pub fn icon(self) -> Icon {
        match self {
            Page::Overview => Icon::Gauge,
            Page::Cleaner => Icon::Sparkles,
            Page::Registry => Icon::Registry,
            Page::Startup => Icon::Rocket,
            Page::Programs => Icon::Package,
            Page::Disk => Icon::PieChart,
            Page::Dupes => Icon::Copy,
            Page::History => Icon::History,
            Page::Settings => Icon::Settings,
        }
    }
    fn from_name(s: &str) -> Option<Page> {
        Some(match s {
            "overview" => Page::Overview,
            "cleaner" => Page::Cleaner,
            "registry" => Page::Registry,
            "startup" => Page::Startup,
            "programs" => Page::Programs,
            "disk" => Page::Disk,
            "dupes" => Page::Dupes,
            "history" => Page::History,
            "settings" => Page::Settings,
            _ => return None,
        })
    }
}

#[derive(Default, Clone)]
pub struct Launch {
    pub shot: Option<String>,
    pub page: String,
    pub frames: u32,
    pub dark: bool,
    pub light: bool,
    pub action: String,
}

/// A value loaded on a worker thread.
pub type Slot<T> = Arc<Mutex<Option<T>>>;

pub fn load_async<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Slot<T> {
    let slot: Slot<T> = Arc::new(Mutex::new(None));
    let s = slot.clone();
    std::thread::spawn(move || {
        let v = f();
        if let Ok(mut g) = s.lock() {
            *g = Some(v);
        }
    });
    slot
}

pub fn take<T>(slot: &Option<Slot<T>>) -> Option<T> {
    slot.as_ref().and_then(|s| s.lock().ok().and_then(|mut g| g.take()))
}

// --- cleaner state ---------------------------------------------------------------------

pub struct CleanSummary {
    pub freed: u64,
    pub removed: u64,
    pub failed: u64,
    pub ms: u64,
    pub per_rule: Vec<RuleClean>,
}

pub enum CleanPhase {
    Idle,
    Scanning { job: Arc<ScanShared>, since: f64 },
    Results,
    Cleaning { job: Arc<CleanShared>, since: f64 },
    Done(CleanSummary),
}

pub struct Cleaner {
    pub rules: Vec<Rule>,
    pub on: Vec<bool>,
    pub detected: Vec<bool>,
    pub phase: CleanPhase,
    pub results: Vec<RuleScan>,
    pub scan_ms: u64,
    pub expanded: HashSet<usize>,
    pub collapsed: HashSet<String>,
    pub confirm: bool,
    pub running: HashSet<String>,
    pub running_at: f64,
    pub filter: String,
}

impl Cleaner {
    pub fn found_bytes(&self) -> u64 {
        self.results.iter().map(|r| r.bytes).sum()
    }
    pub fn found_items(&self) -> u64 {
        self.results.iter().map(|r| r.count()).sum()
    }
    pub fn busy(&self) -> bool {
        matches!(self.phase, CleanPhase::Scanning { .. } | CleanPhase::Cleaning { .. })
    }
}

// --- registry state --------------------------------------------------------------------

pub enum RegPhase {
    Idle,
    Scanning { job: Arc<RegShared>, since: f64 },
    Results,
    Fixing { slot: Slot<(registry::FixReport, Option<Result<PathBuf, String>>)>, since: f64, count: usize },
    Fixed { fixed: usize, failed: Vec<(Issue, String)>, backup: Option<Result<PathBuf, String>> },
}

pub struct Reg {
    pub kinds_on: Vec<(IssueKind, bool)>,
    pub phase: RegPhase,
    pub issues: Vec<Issue>,
    pub selected: Vec<bool>,
    pub filter: Option<IssueKind>,
    pub confirm: bool,
}

// --- tools state -----------------------------------------------------------------------

#[derive(Default)]
pub struct StartupState {
    pub items: Option<Vec<startup::StartupItem>>,
    pub loading: Option<Slot<Vec<startup::StartupItem>>>,
    pub since: f64,
    pub confirm_delete: Option<usize>,
    /// 0 apps, 1 scheduled tasks, 2 services.
    pub tab: usize,
    pub tasks: Option<Vec<tasks::Task>>,
    pub tasks_loading: Option<Slot<Vec<tasks::Task>>>,
    pub services: Option<Vec<services::Service>>,
    pub services_loading: Option<Slot<Vec<services::Service>>>,
    /// Also list the tasks and services that ship with Windows.
    pub show_windows: bool,
    pub filter: String,
    pub confirm_task: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProgSort {
    Name,
    Size,
    Date,
}

pub struct ProgramsState {
    pub items: Option<Vec<programs::Program>>,
    pub loading: Option<Slot<Vec<programs::Program>>>,
    pub search: String,
    pub sort: ProgSort,
    pub confirm: Option<usize>,
    pub deep: Option<DeepState>,
}

/// One deep uninstall in flight: the uninstaller running, then the leftovers it turned up.
pub struct DeepState {
    pub program: programs::Program,
    pub job: Arc<crate::deepclean::Job>,
    pub traces: Option<Vec<crate::deepclean::Trace>>,
    pub picked: Vec<bool>,
    pub removing: Option<Slot<crate::deepclean::Report>>,
}

#[derive(Default)]
pub struct DiskState {
    pub drives: Vec<sys::Drive>,
    pub job: Option<(Arc<diskmap::DiskShared>, f64)>,
    pub report: Option<diskmap::DiskReport>,
    pub kind_filter: Option<diskmap::FileKind>,
    pub confirm: Option<PathBuf>,
}

pub struct DupesState {
    pub roots: Vec<PathBuf>,
    pub min_kb: u64,
    pub job: Option<(Arc<dupes::DupeShared>, f64)>,
    pub report: Option<dupes::DupeReport>,
    pub marked: HashSet<PathBuf>,
    pub confirm: bool,
}

pub struct App {
    pub pal: Palette,
    pub settings: Settings,
    pub history: Vec<Event>,
    pub page: Page,
    pub cleaner: Cleaner,
    pub reg: Reg,
    pub startup: StartupState,
    pub programs: ProgramsState,
    pub disk: DiskState,
    pub dupes: DupesState,
    pub toasts: Vec<Toast>,
    pub admin: bool,
    pub winver: String,
    pub smart: bool,
    pub launch: Launch,
    frame_no: u32,
    shot_sent: bool,
    applied: Option<Palette>,
    pub ram: (u64, u64),
    pub ram_at: f64,
    pub drives_at: f64,
    pub dirty_settings: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, launch: Launch) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        let mut settings = store::load_settings();
        if launch.light {
            settings.theme = ThemeChoice::Light;
        } else if launch.dark || launch.shot.is_some() {
            settings.theme = ThemeChoice::Dark;
        }
        let pal = if settings.theme == ThemeChoice::Dark { Palette::dark() } else { Palette::light() };
        theme::apply(&cc.egui_ctx, &pal);
        cc.egui_ctx.data_mut(|d| d.insert_temp(Id::new("theme-boot"), settings.theme == ThemeChoice::Dark));
        let mut rules = rules::builtin();
        rules.extend(rules::custom(&settings.include));
        let on = rules.iter().map(|r| *settings.rules.get(&r.id).unwrap_or(&r.default_on)).collect();
        let detected = rules.iter().map(rules::detected).collect();
        let kinds_on = IssueKind::all().iter().map(|k| (*k, !settings.reg_kinds_off.contains(&format!("{:?}", k)))).collect();
        let min_kb = settings.dupe_min_kb;
        let mut app = App {
            pal,
            history: store::load_history(),
            page: Page::from_name(&launch.page).unwrap_or(Page::Overview),
            cleaner: Cleaner {
                rules,
                on,
                detected,
                phase: CleanPhase::Idle,
                results: Vec::new(),
                scan_ms: 0,
                expanded: HashSet::new(),
                collapsed: HashSet::new(),
                confirm: false,
                running: sys::running_processes(),
                running_at: 0.0,
                filter: String::new(),
            },
            reg: Reg { kinds_on, phase: RegPhase::Idle, issues: Vec::new(), selected: Vec::new(), filter: None, confirm: false },
            startup: StartupState::default(),
            programs: ProgramsState { items: None, loading: None, search: String::new(), sort: ProgSort::Name, confirm: None, deep: None },
            disk: DiskState { drives: sys::drives(), ..Default::default() },
            dupes: DupesState { roots: default_dupe_roots(), min_kb, job: None, report: None, marked: HashSet::new(), confirm: false },
            toasts: Vec::new(),
            admin: sys::is_admin(),
            winver: sys::windows_version(),
            smart: false,
            settings,
            launch,
            frame_no: 0,
            shot_sent: false,
            applied: None,
            ram: sys::memory(),
            ram_at: 0.0,
            drives_at: 0.0,
            dirty_settings: false,
        };
        match app.launch.action.as_str() {
            "analyze" => app.start_scan(),
            "smart" => app.smart_scan(),
            "registry" => app.start_reg_scan(),
            a if a.starts_with("disk:") => app.start_disk(PathBuf::from(&a[5..])),
            "disk" => {
                if let Some(d) = app.disk.drives.first().map(|d| PathBuf::from(&d.root)) {
                    app.start_disk(d);
                }
            }
            "dupes" => app.start_dupes(),
            a if a.starts_with("autostart:") => {
                app.startup.tab = match &a[10..] {
                    "tasks" | "tasks-all" => 1,
                    "services" | "services-all" => 2,
                    _ => 0,
                };
                app.startup.show_windows = a.ends_with("-all");
            }
            a if a.starts_with("dupes:") => {
                app.dupes.roots = vec![PathBuf::from(&a[6..])];
                app.start_dupes();
            }
            // rehearsal of a deep uninstall: "deep:<part of the name>" stops at the list of
            // leftovers, "deepall:<...>" also removes the ticked ones
            a if a.starts_with("deep:") || a.starts_with("deepall:") => {
                let want = a.split_once(':').map(|(_, n)| n.to_lowercase()).unwrap_or_default();
                let all = programs::list();
                if let Some(p) = all.iter().find(|p| !want.is_empty() && p.name.to_lowercase().contains(&want)).cloned() {
                    let job = crate::deepclean::start(p.clone(), all.clone());
                    app.programs.deep = Some(DeepState { program: p, job, traces: None, picked: Vec::new(), removing: None });
                }
                app.programs.items = Some(all);
            }
            "demo-clean" => {
                // A safe rehearsal: fill a throwaway folder and clean only that.
                let dir = std::env::temp_dir().join("rusty-cleaner-demo");
                let _ = std::fs::create_dir_all(&dir);
                for i in 0..4000 {
                    let sub = dir.join(format!("d{}", i % 40));
                    let _ = std::fs::create_dir_all(&sub);
                    let _ = std::fs::write(sub.join(format!("f{i}.tmp")), vec![7u8; 4096 + (i % 13) * 1024]);
                }
                app.cleaner.rules = rules::custom(&[dir.to_string_lossy().to_string()]);
                app.cleaner.on = vec![true];
                app.cleaner.detected = vec![true];
                app.start_scan();
            }
            _ => {}
        }
        app
    }

    pub fn toast(&mut self, ctx: &egui::Context, kind: ToastKind, text: impl Into<String>) {
        self.toasts.push(Toast { text: text.into(), kind, born: ctx.input(|i| i.time) });
    }

    pub fn save_settings(&mut self) {
        for (r, on) in self.cleaner.rules.iter().zip(&self.cleaner.on) {
            if *on != r.default_on {
                self.settings.rules.insert(r.id.clone(), *on);
            } else {
                self.settings.rules.remove(&r.id);
            }
        }
        self.settings.reg_kinds_off = self.reg.kinds_on.iter().filter(|(_, on)| !on).map(|(k, _)| format!("{:?}", k)).collect();
        self.settings.dupe_min_kb = self.dupes.min_kb;
        if self.launch.shot.is_none() {
            store::save_settings(&self.settings);
        }
    }

    pub fn add_event(&mut self, e: Event) {
        self.history.insert(0, e);
        self.history.truncate(500);
        if self.launch.shot.is_none() {
            store::save_history(&self.history);
        }
    }

    pub fn rebuild_rules(&mut self) {
        let mut rules = rules::builtin();
        rules.extend(rules::custom(&self.settings.include));
        self.cleaner.on = rules.iter().map(|r| *self.settings.rules.get(&r.id).unwrap_or(&r.default_on)).collect();
        self.cleaner.detected = rules.iter().map(rules::detected).collect();
        self.cleaner.rules = rules;
        self.cleaner.results.clear();
        self.cleaner.phase = CleanPhase::Idle;
    }

    // --- actions ---------------------------------------------------------------------

    pub fn start_scan(&mut self) {
        if self.cleaner.busy() {
            return;
        }
        let list: Vec<(usize, Rule)> = self
            .cleaner
            .rules
            .iter()
            .enumerate()
            .filter(|(i, _)| self.cleaner.on[*i] && self.cleaner.detected[*i])
            .map(|(i, r)| (i, r.clone()))
            .collect();
        let job = engine::start_scan(list, engine::ScanOpts { temp_24h: self.settings.temp_24h, exclude: self.settings.exclude.clone() });
        self.cleaner.results.clear();
        self.cleaner.expanded.clear();
        self.cleaner.phase = CleanPhase::Scanning { job, since: now() };
    }

    pub fn start_clean(&mut self) {
        if self.cleaner.busy() || self.cleaner.results.is_empty() {
            return;
        }
        let scans = std::mem::take(&mut self.cleaner.results);
        let job = engine::start_clean(scans.clone(), self.cleaner.rules.clone());
        self.cleaner.results = scans;
        self.cleaner.confirm = false;
        self.cleaner.phase = CleanPhase::Cleaning { job, since: now() };
    }

    pub fn smart_scan(&mut self) {
        self.smart = true;
        self.start_scan();
        self.start_reg_scan();
    }

    pub fn start_reg_scan(&mut self) {
        if matches!(self.reg.phase, RegPhase::Scanning { .. } | RegPhase::Fixing { .. }) {
            return;
        }
        let kinds: Vec<IssueKind> = self.reg.kinds_on.iter().filter(|(_, on)| *on).map(|(k, _)| *k).collect();
        let job = registry::start_scan(kinds);
        self.reg.issues.clear();
        self.reg.selected.clear();
        self.reg.phase = RegPhase::Scanning { job, since: now() };
    }

    pub fn start_reg_fix(&mut self) {
        let picked: Vec<Issue> = self.reg.issues.iter().zip(&self.reg.selected).filter(|(_, s)| **s).map(|(i, _)| i.clone()).collect();
        if picked.is_empty() {
            return;
        }
        let count = picked.len();
        let backup = self.settings.reg_backup;
        let slot = load_async(move || {
            let b = if backup { Some(registry::backup(&picked, &store::backup_dir())) } else { None };
            if let Some(Err(_)) = &b {
                // never fix without the backup the person asked for
                return (registry::FixReport { fixed: 0, failed: picked.into_iter().map(|i| (i, "Backup failed, nothing was changed".to_string())).collect() }, b);
            }
            (registry::fix(&picked), b)
        });
        self.reg.confirm = false;
        self.reg.phase = RegPhase::Fixing { slot, since: now(), count };
    }

    pub fn start_disk(&mut self, root: PathBuf) {
        self.disk.report = None;
        self.disk.kind_filter = None;
        self.disk.job = Some((diskmap::start(root), now()));
    }

    pub fn start_dupes(&mut self) {
        if self.dupes.roots.is_empty() {
            return;
        }
        self.dupes.report = None;
        self.dupes.marked.clear();
        let opts = dupes::DupeOptions { roots: self.dupes.roots.clone(), min_size: self.dupes.min_kb * 1024, skip_hidden_system: true };
        self.dupes.job = Some((dupes::start(opts), now()));
    }

    /// Advance background jobs; called every frame before drawing.
    pub fn logic(&mut self, ctx: &egui::Context) {
        let t = now();
        // cleaner scan
        if let CleanPhase::Scanning { job, since } = &self.cleaner.phase {
            if job.done.load(SeqCst) && t - since >= MIN_SCAN_SECS {
                let mut res = job.results.lock().map(|r| r.clone()).unwrap_or_default();
                res.retain(|r| r.count() > 0);
                res.sort_by(|a, b| b.bytes.cmp(&a.bytes));
                self.cleaner.scan_ms = job.elapsed_ms.load(SeqCst);
                let cancelled = job.cancel.load(SeqCst);
                self.cleaner.results = res;
                self.cleaner.phase = CleanPhase::Results;
                if cancelled {
                    self.toast(ctx, ToastKind::Info, "Preview stopped. Showing what was found so far.");
                }
            }
        }
        if self.launch.action == "demo-clean" && matches!(self.cleaner.phase, CleanPhase::Results) && self.cleaner.rules.len() == 1 {
            self.start_clean();
        }
        // cleaning
        if let CleanPhase::Cleaning { job, since } = &self.cleaner.phase {
            if job.done.load(SeqCst) && t - since >= MIN_SCAN_SECS {
                let per_rule = job.per_rule.lock().map(|v| v.clone()).unwrap_or_default();
                let sum = CleanSummary { freed: job.freed.load(SeqCst), removed: job.removed.load(SeqCst), failed: job.failed.load(SeqCst), ms: job.elapsed_ms.load(SeqCst), per_rule };
                let mut details: HashMap<String, u64> = HashMap::new();
                for rc in &sum.per_rule {
                    if let Some(r) = self.cleaner.rules.get(rc.rule) {
                        *details.entry(r.app.clone()).or_default() += rc.freed;
                    }
                }
                let mut details: Vec<(String, u64)> = details.into_iter().filter(|(_, b)| *b > 0).collect();
                details.sort_by(|a, b| b.1.cmp(&a.1));
                self.add_event(Event { at_ms: w::now_ms(), kind: EventKind::Clean, bytes: sum.freed, items: sum.removed, failed: sum.failed, ms: sum.ms, details });
                self.cleaner.results.clear();
                self.cleaner.phase = CleanPhase::Done(sum);
            }
        }
        // registry scan
        if let RegPhase::Scanning { job, since } = &self.reg.phase {
            if job.done.load(SeqCst) && t - since >= MIN_SCAN_SECS {
                let issues = job.result.lock().ok().and_then(|mut r| r.take()).unwrap_or_default();
                self.reg.selected = vec![true; issues.len()];
                self.reg.issues = issues;
                self.reg.phase = RegPhase::Results;
            }
        }
        if let RegPhase::Fixing { slot, since, .. } = &self.reg.phase {
            if t - since >= 1.2 {
                let got = slot.lock().ok().and_then(|mut g| g.take());
                if let Some((rep, backup)) = got {
                    if rep.fixed > 0 {
                        self.add_event(Event { at_ms: w::now_ms(), kind: EventKind::Registry, bytes: 0, items: rep.fixed as u64, failed: rep.failed.len() as u64, ms: 0, details: vec![] });
                    }
                    self.reg.issues.clear();
                    self.reg.selected.clear();
                    self.reg.phase = RegPhase::Fixed { fixed: rep.fixed, failed: rep.failed, backup };
                }
            }
        }
        // tools
        if let Some(v) = take(&self.startup.loading) {
            self.startup.items = Some(v);
            self.startup.loading = None;
            self.startup.since = t;
        }
        if let Some(v) = take(&self.startup.tasks_loading) {
            self.startup.tasks = Some(v);
            self.startup.tasks_loading = None;
        }
        if let Some(v) = take(&self.startup.services_loading) {
            self.startup.services = Some(v);
            self.startup.services_loading = None;
        }
        if let Some(v) = take(&self.programs.loading) {
            self.programs.items = Some(v);
            self.programs.loading = None;
        }
        if let Some((job, since)) = &self.disk.job {
            if job.done.load(SeqCst) && t - since >= MIN_SCAN_SECS {
                self.disk.report = job.result.lock().ok().and_then(|mut r| r.take());
                self.disk.job = None;
            }
        }
        if let Some((job, since)) = &self.dupes.job {
            if job.done.load(SeqCst) && t - since >= MIN_SCAN_SECS {
                self.dupes.report = job.result.lock().ok().and_then(|mut r| r.take());
                self.dupes.job = None;
            }
        }
        if self.smart && !self.cleaner.busy() && !matches!(self.reg.phase, RegPhase::Scanning { .. }) {
            self.smart = false;
        }
        // light housekeeping
        if t - self.cleaner.running_at > 3.0 && self.page == Page::Cleaner {
            self.cleaner.running = sys::running_processes();
            self.cleaner.running_at = t;
        }
        if t - self.drives_at > 20.0 {
            self.disk.drives = sys::drives();
            self.drives_at = t;
        }
        if t - self.ram_at > 2.0 {
            self.ram = sys::memory();
            self.ram_at = t;
        }
        if self.dirty_settings {
            self.dirty_settings = false;
            self.save_settings();
        }
        self.theme_tick(ctx);
        self.screenshot_tick(ctx);
    }

    fn theme_tick(&mut self, ctx: &egui::Context) {
        let want_dark = match self.settings.theme {
            ThemeChoice::Light => false,
            ThemeChoice::Dark => true,
            ThemeChoice::System => ctx.system_theme().map(|t| t == egui::Theme::Dark).unwrap_or(false),
        };
        let boot: bool = ctx.data(|d| d.get_temp(Id::new("theme-boot")).unwrap_or(false));
        let id = Id::new("theme-mix");
        let k = ctx.animate_bool_with_time_and_easing(id, want_dark, 0.4, egui::emath::easing::cubic_in_out);
        let k = if self.applied.is_none() { if boot { 1.0 } else { 0.0 } } else { k };
        let base = Palette::blend(&Palette::light(), &Palette::dark(), k);
        // the accent glides to the hue of the page in view
        let target = self.page.hue(k > 0.5);
        let hid = Id::new("hue-now");
        let cur: egui::Color32 = ctx.data(|d| d.get_temp(hid)).unwrap_or(target);
        let far = |a: egui::Color32, b: egui::Color32| (0..3).map(|i| (a[i] as i32 - b[i] as i32).abs()).max().unwrap_or(0);
        let hue = if far(cur, target) < 5 {
            target
        } else {
            ctx.request_repaint();
            motion::mix(cur, target, (ctx.input(|i| i.stable_dt).min(0.05) * 9.0).min(1.0))
        };
        ctx.data_mut(|d| d.insert_temp(hid, hue));
        let pal = base.tinted(hue);
        if self.applied != Some(pal) {
            theme::apply(ctx, &pal);
            self.pal = pal;
            self.applied = Some(pal);
        }
    }

    fn screenshot_tick(&mut self, ctx: &egui::Context) {
        let Some(path) = self.launch.shot.clone() else { return };
        self.frame_no += 1;
        ctx.request_repaint();
        let frames = if self.launch.frames > 0 { self.launch.frames } else { 120 };
        if self.frame_no >= frames && !self.shot_sent {
            self.shot_sent = true;
            ctx.request_screenshot(move |img| {
                let ok = save_png(&path, &img).is_ok();
                std::process::exit(if ok { 0 } else { 1 });
            });
        }
    }

    // --- shell -----------------------------------------------------------------------

    pub fn frame_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let pal = self.pal;
        let screen = ctx.content_rect();
        let rounding = w::window_rounding(&ctx);
        ui.painter().rect(screen, rounding, pal.window, Stroke::new(1.0, pal.border_hi), StrokeKind::Inside);

        self.shortcuts(&ctx);

        let top = Rect::from_min_size(screen.min, vec2(screen.width(), TOP_H));
        let status = Rect::from_min_max(pos2(screen.left(), screen.bottom() - STATUS_H), screen.max);
        let rail = Rect::from_min_max(pos2(screen.left(), top.bottom()), pos2(screen.left() + RAIL_WIDTH, status.top()));
        let body = Rect::from_min_max(pos2(rail.right(), top.bottom()), pos2(screen.right() - 1.0, status.top()));

        // the page surface, with a faint glow falling in from under the title bar
        {
            let p = ui.painter();
            p.rect_filled(body, 0.0, pal.content);
            let glow = Rect::from_min_size(body.min, vec2(body.width(), body.height().min(240.0)));
            p.add(fx::gradient_v(glow, pal.accent.gamma_multiply(if pal.dark { 0.04 } else { 0.0 }), pal.accent.gamma_multiply(0.0)));
            let line = Stroke::new(1.0, pal.border);
            p.hline((screen.left() + 1.0)..=(screen.right() - 1.0), top.bottom(), line);
            p.hline((screen.left() + 1.0)..=(screen.right() - 1.0), status.top(), line);
            p.vline(rail.right(), rail.y_range(), line);
        }

        self.top_bar(ui, top);
        {
            let mut rui = ui.new_child(egui::UiBuilder::new().max_rect(rail).layout(egui::Layout::top_down(egui::Align::Min)));
            self.rail(&mut rui, rail);
        }
        self.status_bar(ui, status);

        let since = motion::since_shown(&ctx, Id::new(("page", self.page)));
        let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
        bui.set_clip_rect(body);
        bui.set_opacity(motion::ease_out(since / 0.2));
        match self.page {
            Page::Overview => self.page_overview(&mut bui),
            Page::Cleaner => self.page_cleaner(&mut bui),
            Page::Registry => self.page_registry(&mut bui),
            Page::Startup => self.page_startup(&mut bui),
            Page::Programs => self.page_programs(&mut bui),
            Page::Disk => self.page_disk(&mut bui),
            Page::Dupes => self.page_dupes(&mut bui),
            Page::History => self.page_history(&mut bui),
            Page::Settings => self.page_settings(&mut bui),
        }
        self.dialogs(&ctx);
        let mut toasts = std::mem::take(&mut self.toasts);
        w::toasts(&ctx, &pal, &mut toasts);
        self.toasts = toasts;
        w::resize_edges(&ctx);
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let (ctrl_num, esc) = ctx.input(|i| {
            let mut n = None;
            if i.modifiers.ctrl {
                for (k, key) in [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4, egui::Key::Num5, egui::Key::Num6, egui::Key::Num7, egui::Key::Num8, egui::Key::Num9].iter().enumerate() {
                    if i.key_pressed(*key) {
                        n = Some(k);
                    }
                }
            }
            (n, i.key_pressed(egui::Key::Escape))
        });
        if let Some(n) = ctrl_num {
            self.page = Page::ALL[n];
            self.on_enter(self.page);
        }
        if esc {
            self.cleaner.confirm = false;
            self.reg.confirm = false;
            self.startup.confirm_delete = None;
            self.startup.confirm_task = None;
            self.programs.confirm = None;
            self.disk.confirm = None;
            self.dupes.confirm = false;
        }
    }

    /// The title bar: brand mark over the rail, the wordmark and current page written as a
    /// path, then the smart scan command and the window buttons.
    fn top_bar(&mut self, ui: &mut Ui, bar: Rect) {
        let pal = self.pal;
        let ctx = ui.ctx().clone();
        let t = ctx.input(|i| i.time);
        w::title_drag(ui, bar, "top-drag");
        let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(8.0, 8.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
        w::window_buttons(&mut bui, &pal);
        bui.add_space(10.0);
        let busy = self.smart || self.cleaner.busy();
        if smart_button(&mut bui, &pal, busy, t).clicked() && !busy {
            self.page = Page::Overview;
            self.smart_scan();
        }

        let p = ui.painter();
        let cy = bar.center().y;
        fx::paint_mark(p, &pal, Rect::from_center_size(pos2(bar.left() + RAIL_WIDTH / 2.0, cy), vec2(24.0, 24.0)), t);
        let x = bar.left() + RAIL_WIDTH + crate::pages::PAD_X;
        let name = p.text(pos2(x, cy), Align2::LEFT_CENTER, "rusty cleaner", theme::display(13.0), pal.text);
        let slash = p.text(pos2(name.right() + 9.0, cy), Align2::LEFT_CENTER, "/", theme::mono(13.0), pal.faint);
        let since = motion::since_shown(&ctx, Id::new(("crumb", self.page)));
        let crumb = p.text(pos2(slash.right() + 9.0, cy), Align2::LEFT_CENTER, fx::decode(&self.page.title().to_lowercase(), since, 0.4), theme::mono(13.0), pal.accent);
        // a terminal cursor after the path
        if (t * 1.1).fract() < 0.55 {
            p.rect_filled(Rect::from_min_size(pos2(crumb.right() + 4.0, cy - 7.0), vec2(7.0, 14.0)), 1.0, pal.accent.gamma_multiply(0.7));
        }
        if ctx.input(|i| i.focused) {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
    }

    /// The icon rail: every page one click away, grouped by what it is for.
    fn rail(&mut self, ui: &mut Ui, rect: Rect) {
        let pal = self.pal;
        let inner = Rect::from_min_max(pos2(rect.left() + 8.0, rect.top() + 10.0), pos2(rect.right() - 8.0, rect.bottom() - 8.0));
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
        let ui = &mut ui;
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut rows = Vec::new();
        let groups: [&[Page]; 3] = [&[Page::Overview, Page::Cleaner, Page::Registry], &[Page::Startup, Page::Programs, Page::Disk, Page::Dupes], &[Page::History]];
        for (gi, pages) in groups.iter().enumerate() {
            if gi > 0 {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 11.0), Sense::hover());
                ui.painter().hline((r.center().x - 10.0)..=(r.center().x + 10.0), r.center().y, Stroke::new(1.0, pal.border_hi));
            }
            for page in pages.iter() {
                rows.push((*page, self.nav_item(ui, *page)));
            }
        }
        let space = ui.available_height() - 50.0;
        if space > 0.0 {
            ui.add_space(space);
        }
        rows.push((Page::Settings, self.nav_item(ui, Page::Settings)));

        for (p, r) in rows {
            if r.clicked() {
                self.page = p;
                self.on_enter(p);
            }
        }
    }

    /// One rail entry: icon over a short label, with a pip when the page has something to say.
    fn nav_item(&self, ui: &mut Ui, page: Page) -> egui::Response {
        let pal = &self.pal;
        let active = self.page == page;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
        let h = motion::hover(ui, &resp);
        let a = motion::toggle(ui.ctx(), resp.id.with("act"), active, motion::MEDIUM);
        let p = ui.painter();
        let hue = pal.accent;
        let on = theme::on(hue);
        p.rect_filled(rect, R_CONTROL + 1.0, motion::mix(pal.hover.gamma_multiply(h), hue, a));
        let ic = Rect::from_center_size(pos2(rect.center().x, rect.top() + 19.0), vec2(18.0, 18.0));
        icons::paint(p, ic, page.icon(), motion::mix(motion::mix(pal.dim, pal.text, h), on, a));
        p.text(pos2(rect.center().x, rect.bottom() - 11.0), Align2::CENTER_CENTER, page.short(), FontId::proportional(10.5), motion::mix(motion::mix(pal.dim, pal.text, h), on, a));
        let n = Page::ALL.iter().position(|p| *p == page).unwrap_or(0) + 1;
        let mut tip = format!("{}  (Ctrl+{})", page.title(), n);
        if let Some((busy, note)) = self.nav_badge(page) {
            let pip = Rect::from_center_size(pos2(ic.right() + 6.0, ic.top() - 1.0), vec2(9.0, 9.0));
            if busy {
                fx::matrix_loader(p, pip, ui.input(|i| i.time), pal.accent, fx::cell_off(pal));
                ui.ctx().request_repaint();
            } else {
                p.rect_filled(pip.shrink(2.0), 1.0, pal.amber);
            }
            if !note.is_empty() {
                tip.push('\n');
                tip.push_str(&note);
            }
        }
        resp.on_hover_text(tip)
    }

    /// What a page wants noticed from the rail: (still working, a line for the tooltip).
    fn nav_badge(&self, page: Page) -> Option<(bool, String)> {
        match page {
            Page::Cleaner => match &self.cleaner.phase {
                CleanPhase::Scanning { .. } => Some((true, "Checking…".into())),
                CleanPhase::Cleaning { .. } => Some((true, "Sweeping…".into())),
                CleanPhase::Results if !self.cleaner.results.is_empty() => Some((false, format!("{} ready to sweep", w::fmt_bytes(self.cleaner.found_bytes())))),
                _ => None,
            },
            Page::Registry => match &self.reg.phase {
                RegPhase::Scanning { .. } => Some((true, "Looking…".into())),
                RegPhase::Fixing { .. } => Some((true, "Removing…".into())),
                RegPhase::Results if !self.reg.issues.is_empty() => Some((false, format!("{} leftovers found", self.reg.issues.len()))),
                _ => None,
            },
            Page::Disk => self.disk.job.as_ref().map(|_| (true, "Working…".into())),
            Page::Dupes => self.dupes.job.as_ref().map(|_| (true, "Looking for copies…".into())),
            _ => None,
        }
    }

    /// The status line: who is running the app, on what, and how the machine is doing.
    fn status_bar(&mut self, ui: &mut Ui, bar: Rect) {
        let pal = self.pal;
        let font = theme::mono(11.0);
        let sep = |ui: &mut Ui| {
            let (r, _) = ui.allocate_exact_size(vec2(1.0, 11.0), Sense::hover());
            ui.painter().rect_filled(r, 0.0, pal.border_hi);
        };
        let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(14.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        lui.spacing_mut().item_spacing.x = 9.0;
        let (lamp, _) = lui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
        lui.painter().rect_filled(lamp, 1.0, if self.admin { pal.green } else { pal.faint });
        let who = lui.label(egui::RichText::new(if self.admin { "administrator" } else { "standard user" }).font(font.clone()).color(pal.dim));
        if !self.admin {
            who.on_hover_text("Some areas (Windows Temp, logs, machine-wide registry) need administrator rights. Use Settings → Restart as administrator.");
        }
        sep(&mut lui);
        lui.label(egui::RichText::new(&self.winver).font(font.clone()).color(pal.faint));

        let mut rui = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(10.0, 0.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
        rui.spacing_mut().item_spacing.x = 9.0;
        let dark = self.pal.dark;
        if w::small_icon_sized(&mut rui, &pal, if dark { Icon::Sun } else { Icon::Moon }, if dark { "Light theme" } else { "Dark theme" }, 22.0).clicked() {
            self.settings.theme = if dark { ThemeChoice::Light } else { ThemeChoice::Dark };
            self.dirty_settings = true;
        }
        sep(&mut rui);
        let (total, free) = self.ram;
        let used = total.saturating_sub(free) as f32 / total.max(1) as f32;
        rui.label(egui::RichText::new(format!("mem {:.0}%", used * 100.0)).font(font.clone()).color(if used > 0.9 { pal.amber } else { pal.dim }));
        // free space on every fixed drive, laid out right to left: the word, then the drives
        let fixed: Vec<&sys::Drive> = self.disk.drives.iter().filter(|d| !d.removable && d.total > 0).take(5).collect();
        if !fixed.is_empty() {
            sep(&mut rui);
            rui.label(egui::RichText::new("free").font(font.clone()).color(pal.faint));
            for d in fixed.iter().rev() {
                let low = (d.free as f64) < d.total as f64 * 0.10;
                let letter = d.root.trim_end_matches(['\\', '/']);
                rui.label(egui::RichText::new(format!("{} {}", letter, w::fmt_bytes(d.free))).font(font.clone()).color(if low { pal.amber } else { pal.dim }))
                    .on_hover_text(format!("{} {}: {} free of {}", d.label, letter, w::fmt_bytes(d.free), w::fmt_bytes(d.total)));
            }
        }
    }

    /// Lazy loads when a page is opened.
    pub fn on_enter(&mut self, p: Page) {
        match p {
            Page::Startup if self.startup.items.is_none() && self.startup.loading.is_none() => self.reload_startup(),
            Page::Programs if self.programs.items.is_none() && self.programs.loading.is_none() => self.programs.loading = Some(load_async(programs::list)),
            Page::Disk => self.disk.drives = sys::drives(),
            Page::Cleaner => {
                self.cleaner.running = sys::running_processes();
                self.cleaner.running_at = now();
            }
            _ => {}
        }
    }

    pub fn reload_startup(&mut self) {
        self.startup.loading = Some(load_async(startup::list));
        self.startup.tasks_loading = Some(load_async(tasks::list));
        self.startup.services_loading = Some(load_async(services::list));
    }
}

/// The smart scan command in the title bar: an outlined accent button that turns into a
/// working indicator while a scan runs.
fn smart_button(ui: &mut Ui, pal: &Palette, busy: bool, t: f64) -> egui::Response {
    let label = if busy { "Working…" } else { "Quick sweep" };
    let g = ui.painter().layout_no_wrap(label.to_string(), theme::semibold(12.5), Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 46.0, 28.0), Sense::click());
    let h = if busy { 0.0 } else { motion::hover(ui, &resp) };
    let p = ui.painter();
    p.rect(rect, R_CONTROL, motion::mix(pal.accent_soft.gamma_multiply(0.55), pal.accent_soft, h), Stroke::new(1.0, pal.accent.gamma_multiply(0.35 + 0.5 * h)), StrokeKind::Inside);
    let ic = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(14.0, 14.0));
    if busy {
        fx::matrix_loader(p, ic.shrink(1.0), t, pal.accent, fx::cell_off(pal));
        ui.ctx().request_repaint();
    } else {
        icons::paint(p, ic, Icon::Bolt, pal.accent);
    }
    p.galley(pos2(rect.left() + 32.0, rect.center().y - g.size().y / 2.0), g, pal.accent);
    resp.on_hover_text("Check for clutter and registry leftovers in one go")
}

pub fn now() -> f64 {
    use std::sync::OnceLock;
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64()
}

fn default_dupe_roots() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(home) = std::env::var("USERPROFILE") {
        for sub in ["Downloads", "Documents", "Pictures"] {
            let p = PathBuf::from(&home).join(sub);
            if p.is_dir() {
                v.push(p);
            }
        }
    }
    v
}

fn save_png(path: &str, img: &egui::ColorImage) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), img.width() as u32, img.height() as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    let mut data = Vec::with_capacity(img.pixels().len() * 4);
    for c in img.pixels() {
        let [r, g, b, a] = c.to_srgba_unmultiplied();
        data.extend_from_slice(&[r, g, b, a]);
    }
    wr.write_image_data(&data).map_err(|e| e.to_string())
}

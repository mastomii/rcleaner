//! The cleaner's worker threads. `start_scan` walks every chosen rule and reports what could
//! go; `start_clean` deletes exactly what the scan found. Both publish live counters the UI
//! reads every frame, and both stop promptly when `cancel` is set.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};

use crate::rules::{self, AgeRule, Rule, Special};

#[derive(Clone, Debug)]
pub struct Found {
    pub path: PathBuf,
    pub size: u64,
}

/// What one rule found.
#[derive(Clone, Debug, Default)]
pub struct RuleScan {
    /// Index into the rule list the scan was started with.
    pub rule: usize,
    pub files: Vec<Found>,
    pub bytes: u64,
    /// Folders to tidy (remove empty subfolders) after cleaning.
    pub prune_roots: Vec<PathBuf>,
    /// Recycle Bin: item count reported by Windows.
    pub special_items: u64,
}

impl RuleScan {
    pub fn count(&self) -> u64 {
        self.files.len() as u64 + self.special_items
    }
}

pub struct ScanOpts {
    pub temp_24h: bool,
    pub exclude: Vec<String>,
}

#[derive(Default)]
pub struct ScanShared {
    pub cancel: AtomicBool,
    pub done: AtomicBool,
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    /// Files looked at (found or not), for the live counter.
    pub seen: AtomicU64,
    pub rules_done: AtomicUsize,
    pub total_rules: AtomicUsize,
    /// Rule index being scanned, usize::MAX when none.
    pub current_rule: AtomicUsize,
    pub current: Mutex<String>,
    pub results: Mutex<Vec<RuleScan>>,
    pub elapsed_ms: AtomicU64,
}

fn excluded(p: &Path, ex: &[String]) -> bool {
    if ex.is_empty() {
        return false;
    }
    let s = p.to_string_lossy().to_lowercase();
    ex.iter().any(|e| {
        let e = e.trim_end_matches(['\\', '/']).to_lowercase();
        !e.is_empty() && (s == e || s.starts_with(&format!("{}\\", e)))
    })
}

fn is_link(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

fn old_enough(meta: &std::fs::Metadata, hours: u32) -> bool {
    if hours == 0 {
        return true;
    }
    match meta.modified().ok().and_then(|m| SystemTime::now().duration_since(m).ok()) {
        Some(age) => age.as_secs() >= hours as u64 * 3600,
        None => false,
    }
}

/// Walk `root` (iteratively), adding matching files. Never follows links or junctions.
fn walk(root: &Path, pattern: &str, recurse: bool, hours: u32, opts: &ScanOpts, sh: &ScanShared, out: &mut Vec<Found>) {
    let mut stack = vec![root.to_path_buf()];
    let mut last_note = Instant::now();
    while let Some(dir) = stack.pop() {
        if sh.cancel.load(SeqCst) {
            return;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let Ok(meta) = e.metadata() else { continue };
            if is_link(&meta) {
                continue;
            }
            let path = e.path();
            if excluded(&path, &opts.exclude) {
                continue;
            }
            if meta.is_dir() {
                if recurse {
                    stack.push(path);
                }
                continue;
            }
            sh.seen.fetch_add(1, SeqCst);
            if !rules::matches_any(pattern, &e.file_name().to_string_lossy()) || !old_enough(&meta, hours) {
                continue;
            }
            let size = meta.len();
            sh.files.fetch_add(1, SeqCst);
            sh.bytes.fetch_add(size, SeqCst);
            if last_note.elapsed().as_millis() > 30 {
                if let Ok(mut c) = sh.current.lock() {
                    *c = path.to_string_lossy().to_string();
                }
                last_note = Instant::now();
            }
            out.push(Found { path, size });
        }
    }
}

/// Scan the rules given as (index, rule) pairs.
pub fn start_scan(rules: Vec<(usize, Rule)>, opts: ScanOpts) -> Arc<ScanShared> {
    let sh = Arc::new(ScanShared { current_rule: AtomicUsize::new(usize::MAX), ..Default::default() });
    sh.total_rules.store(rules.len(), SeqCst);
    let s = sh.clone();
    std::thread::spawn(move || {
        let start = Instant::now();
        for (idx, r) in rules {
            if s.cancel.load(SeqCst) {
                break;
            }
            s.current_rule.store(idx, SeqCst);
            let mut rs = RuleScan { rule: idx, ..Default::default() };
            match r.special {
                Special::RecycleBin => {
                    if let Ok(mut c) = s.current.lock() {
                        *c = "Recycle Bin".into();
                    }
                    let (bytes, items) = crate::sys::recycle_bin_info();
                    rs.bytes = bytes;
                    rs.special_items = items;
                    s.files.fetch_add(items, SeqCst);
                    s.bytes.fetch_add(bytes, SeqCst);
                }
                Special::None => {
                    let mut seen_files = std::collections::HashSet::new();
                    for tg in &r.targets {
                        let hours = match r.age {
                            AgeRule::WindowsTemp => {
                                if opts.temp_24h {
                                    24
                                } else {
                                    0
                                }
                            }
                            AgeRule::Fixed => tg.min_age_hours,
                        };
                        for root in rules::resolve(&tg.path) {
                            if excluded(&root, &opts.exclude) {
                                continue;
                            }
                            if let Ok(mut c) = s.current.lock() {
                                *c = root.to_string_lossy().to_string();
                            }
                            let mut found = Vec::new();
                            walk(&root, &tg.pattern, tg.recurse, hours, &opts, &s, &mut found);
                            for f in found {
                                // two targets may overlap (e.g. %TEMP% patterns); count once
                                if seen_files.insert(f.path.clone()) {
                                    rs.bytes += f.size;
                                    rs.files.push(f);
                                } else {
                                    s.files.fetch_sub(1, SeqCst);
                                    s.bytes.fetch_sub(f.size, SeqCst);
                                }
                            }
                            if tg.prune {
                                rs.prune_roots.push(root);
                            }
                        }
                    }
                    rs.files.sort_by(|a, b| b.size.cmp(&a.size));
                }
            }
            if let Ok(mut res) = s.results.lock() {
                res.push(rs);
            }
            s.rules_done.fetch_add(1, SeqCst);
            s.elapsed_ms.store(start.elapsed().as_millis() as u64, SeqCst);
        }
        s.current_rule.store(usize::MAX, SeqCst);
        s.elapsed_ms.store(start.elapsed().as_millis() as u64, SeqCst);
        s.done.store(true, SeqCst);
    });
    sh
}

// --- cleaning --------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct RuleClean {
    pub rule: usize,
    pub freed: u64,
    pub removed: u64,
    pub failed: u64,
}

#[derive(Default)]
pub struct CleanShared {
    pub cancel: AtomicBool,
    pub done: AtomicBool,
    pub total_bytes: AtomicU64,
    pub total_files: AtomicU64,
    pub freed: AtomicU64,
    pub removed: AtomicU64,
    pub failed: AtomicU64,
    pub current_rule: AtomicUsize,
    pub current: Mutex<String>,
    pub per_rule: Mutex<Vec<RuleClean>>,
    pub elapsed_ms: AtomicU64,
}

fn remove(path: &Path) -> bool {
    match std::fs::remove_file(path) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(_) => {
            // read-only files: clear the flag once and try again
            if let Ok(meta) = std::fs::metadata(path) {
                let mut perm = meta.permissions();
                if perm.readonly() {
                    #[allow(clippy::permissions_set_readonly_false)]
                    perm.set_readonly(false);
                    if std::fs::set_permissions(path, perm).is_ok() {
                        return std::fs::remove_file(path).is_ok();
                    }
                }
            }
            false
        }
    }
}

/// Remove empty folders below `root` (deepest first), never `root` itself.
fn prune(root: &Path) {
    let mut dirs = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                if let Ok(meta) = e.metadata() {
                    if meta.is_dir() && !is_link(&meta) {
                        stack.push(e.path());
                        dirs.push(e.path());
                    }
                }
            }
        }
    }
    dirs.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for d in dirs {
        let _ = std::fs::remove_dir(&d);
    }
}

/// Delete what `scans` found. `rules` is the same list the scan used (indexed by `RuleScan::rule`).
pub fn start_clean(scans: Vec<RuleScan>, rules: Vec<Rule>) -> Arc<CleanShared> {
    let sh = Arc::new(CleanShared { current_rule: AtomicUsize::new(usize::MAX), ..Default::default() });
    sh.total_bytes.store(scans.iter().map(|s| s.bytes).sum(), SeqCst);
    sh.total_files.store(scans.iter().map(|s| s.count()).sum(), SeqCst);
    let s = sh.clone();
    std::thread::spawn(move || {
        let start = Instant::now();
        let mut last_note = Instant::now();
        for rs in scans {
            if s.cancel.load(SeqCst) {
                break;
            }
            s.current_rule.store(rs.rule, SeqCst);
            let mut rc = RuleClean { rule: rs.rule, ..Default::default() };
            let special = rules.get(rs.rule).map(|r| r.special).unwrap_or(Special::None);
            if special == Special::RecycleBin {
                if let Ok(mut c) = s.current.lock() {
                    *c = "Emptying the Recycle Bin".into();
                }
                if rs.special_items > 0 && crate::sys::empty_recycle_bin() {
                    rc.freed = rs.bytes;
                    rc.removed = rs.special_items;
                    s.freed.fetch_add(rs.bytes, SeqCst);
                    s.removed.fetch_add(rs.special_items, SeqCst);
                } else if rs.special_items > 0 {
                    rc.failed = rs.special_items;
                    s.failed.fetch_add(rs.special_items, SeqCst);
                }
            } else {
                for f in &rs.files {
                    if s.cancel.load(SeqCst) {
                        break;
                    }
                    if remove(&f.path) {
                        rc.freed += f.size;
                        rc.removed += 1;
                        s.freed.fetch_add(f.size, SeqCst);
                        s.removed.fetch_add(1, SeqCst);
                    } else {
                        rc.failed += 1;
                        s.failed.fetch_add(1, SeqCst);
                    }
                    if last_note.elapsed().as_millis() > 25 {
                        if let Ok(mut c) = s.current.lock() {
                            *c = f.path.to_string_lossy().to_string();
                        }
                        last_note = Instant::now();
                    }
                }
                for root in &rs.prune_roots {
                    prune(root);
                }
            }
            if let Ok(mut v) = s.per_rule.lock() {
                v.push(rc);
            }
            s.elapsed_ms.store(start.elapsed().as_millis() as u64, SeqCst);
        }
        s.current_rule.store(usize::MAX, SeqCst);
        s.elapsed_ms.store(start.elapsed().as_millis() as u64, SeqCst);
        s.done.store(true, SeqCst);
    });
    sh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{Group, Target};

    fn case(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rusty-cleaner-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub").join("deep")).unwrap();
        std::fs::write(d.join("a.tmp"), vec![0u8; 100]).unwrap();
        std::fs::write(d.join("b.log"), vec![0u8; 50]).unwrap();
        std::fs::write(d.join("sub").join("deep").join("c.tmp"), vec![0u8; 25]).unwrap();
        d
    }

    fn rule_for(dir: &Path, pattern: &str, recurse: bool) -> Rule {
        Rule {
            id: "t".into(),
            group: Group::Custom,
            app: "t".into(),
            name: "t".into(),
            desc: String::new(),
            targets: vec![Target { path: dir.to_string_lossy().to_string(), pattern: pattern.into(), recurse, prune: recurse, min_age_hours: 0 }],
            default_on: true,
            detect: None,
            special: Special::None,
            age: AgeRule::Fixed,
            process: None,
            admin: false,
            caution: None,
        }
    }

    fn wait<T>(f: impl Fn() -> bool, v: T) -> T {
        let t = Instant::now();
        while !f() && t.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        v
    }

    #[test]
    fn scan_then_clean_removes_exactly_what_was_found() {
        let d = case("clean");
        let r = rule_for(&d, "*.tmp", true);
        let sh = start_scan(vec![(0, r.clone())], ScanOpts { temp_24h: false, exclude: vec![] });
        wait(|| sh.done.load(SeqCst), ());
        let res = sh.results.lock().unwrap().clone();
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].files.len(), 2);
        assert_eq!(res[0].bytes, 125);
        let cl = start_clean(res, vec![r]);
        wait(|| cl.done.load(SeqCst), ());
        assert_eq!(cl.freed.load(SeqCst), 125);
        assert!(d.join("b.log").exists());
        assert!(!d.join("a.tmp").exists());
        assert!(!d.join("sub").join("deep").exists(), "empty folders are pruned");
        assert!(d.exists(), "the root stays");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn non_recursive_and_excludes() {
        let d = case("flat");
        let r = rule_for(&d, "*", false);
        let sh = start_scan(vec![(0, r)], ScanOpts { temp_24h: false, exclude: vec![] });
        wait(|| sh.done.load(SeqCst), ());
        assert_eq!(sh.results.lock().unwrap()[0].files.len(), 2);
        let r = rule_for(&d, "*", true);
        let sh = start_scan(vec![(0, r)], ScanOpts { temp_24h: false, exclude: vec![d.join("sub").to_string_lossy().to_string()] });
        wait(|| sh.done.load(SeqCst), ());
        assert_eq!(sh.results.lock().unwrap()[0].files.len(), 2);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn age_rule_keeps_fresh_files() {
        let d = case("age");
        let mut r = rule_for(&d, "*", true);
        r.age = AgeRule::WindowsTemp;
        let sh = start_scan(vec![(0, r)], ScanOpts { temp_24h: true, exclude: vec![] });
        wait(|| sh.done.load(SeqCst), ());
        assert_eq!(sh.results.lock().unwrap()[0].files.len(), 0);
        std::fs::remove_dir_all(&d).unwrap();
    }
}

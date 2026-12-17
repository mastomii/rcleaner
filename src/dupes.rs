//! Duplicate file finder.
//!
//! Pipeline: list files (>= min_size, never 0 bytes, never through reparse
//! points) -> group by size -> partial hash (first + last 16 KiB; for files
//! <= 32 KiB this covers the whole file) -> full content hash (256 KiB chunks)
//! for the survivors. Hash = 128 bits from two independently seeded SipHash
//! streams (std `DefaultHasher`).
//!
//! Progress fields: `files` = files listed; `candidates` = files that share
//! their size with another file. During `Stage::Comparing` `hashed` counts
//! partial hashes (out of `candidates`); when `Stage::Hashing` starts,
//! `hashed` is reset to 0 and counts full hashes out of `to_hash`
//! (`bytes_hashed` / `bytes_to_hash` give a byte-accurate progress bar).

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::fs;
use std::hash::Hasher;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

const PARTIAL: u64 = 16 * 1024;
const CHUNK: usize = 256 * 1024;
/// Partial hashing is latency-bound (open + 2 small reads; AV filters hook
/// every open), so more threads help. Full hashing is throughput-bound.
const PARTIAL_THREADS: usize = 8;
const FULL_THREADS: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Listing,
    Comparing,
    Hashing,
    Done,
}

#[derive(Clone, Debug)]
pub struct DupeFile {
    pub path: PathBuf,
    pub modified_ms: i64,
}

#[derive(Clone, Debug)]
pub struct DupeGroup {
    pub size: u64,
    /// Sorted newest first.
    pub files: Vec<DupeFile>,
    /// All copies sit in one folder and their names differ only by numbers
    /// (`part-f001.bin`, `part-f002.bin`): likely pieces of one whole rather than
    /// copies, so they are never selected automatically.
    pub numbered_set: bool,
}

impl DupeGroup {
    /// Bytes that could be freed by keeping only one copy: size * (n - 1).
    pub fn wasted(&self) -> u64 {
        self.size
            .saturating_mul(self.files.len().saturating_sub(1) as u64)
    }
}

#[derive(Clone, Debug)]
pub struct DupeReport {
    /// Sorted by wasted() desc. Empty if cancelled.
    pub groups: Vec<DupeGroup>,
    /// Files listed (>= min_size).
    pub files_scanned: u64,
    /// Total size of the listed files.
    pub bytes_scanned: u64,
    pub elapsed_ms: u64,
    pub cancelled: bool,
    /// Virtual machine disks and state files that were left out on purpose.
    pub skipped_vm_files: u64,
    /// Files that matched only because they hold nothing but zero bytes
    /// (preallocated or placeholder files), left out on purpose.
    pub skipped_blank: u64,
}

pub struct DupeShared {
    pub cancel: AtomicBool,
    pub done: AtomicBool,
    pub stage: Mutex<Stage>,
    /// Files listed so far.
    pub files: AtomicU64,
    /// Files that share a size with at least one other file.
    pub candidates: AtomicU64,
    /// Comparing: partial hashes done. Hashing: full hashes done (reset to 0).
    pub hashed: AtomicU64,
    /// Number of files that need a full hash (known when Hashing starts).
    pub to_hash: AtomicU64,
    /// Bytes that need full hashing / bytes fully hashed so far.
    pub bytes_to_hash: AtomicU64,
    pub bytes_hashed: AtomicU64,
    /// Unreadable directories / files (access denied, locked, vanished).
    pub errors: AtomicU64,
    /// Virtual machine files left out while listing.
    pub vm_skipped: AtomicU64,
    pub current: Mutex<String>,
    /// Set (SeqCst) before `done` is stored true.
    pub result: Mutex<Option<DupeReport>>,
    started: Instant,
    last_current_ms: AtomicU64,
}

pub struct DupeOptions {
    pub roots: Vec<PathBuf>,
    pub min_size: u64,
    pub skip_hidden_system: bool,
}

impl DupeShared {
    fn new() -> Self {
        DupeShared {
            cancel: AtomicBool::new(false),
            done: AtomicBool::new(false),
            stage: Mutex::new(Stage::Listing),
            files: AtomicU64::new(0),
            candidates: AtomicU64::new(0),
            hashed: AtomicU64::new(0),
            to_hash: AtomicU64::new(0),
            bytes_to_hash: AtomicU64::new(0),
            bytes_hashed: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            vm_skipped: AtomicU64::new(0),
            current: Mutex::new(String::new()),
            result: Mutex::new(None),
            started: Instant::now(),
            last_current_ms: AtomicU64::new(0),
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn set_stage(&self, st: Stage) {
        match self.stage.lock() {
            Ok(mut g) => *g = st,
            Err(p) => *p.into_inner() = st,
        }
    }

    fn set_current(&self, p: &Path) {
        let now = self.started.elapsed().as_millis() as u64;
        let last = self.last_current_ms.load(Ordering::Relaxed);
        if now < last + 5 {
            return;
        }
        if self
            .last_current_ms
            .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
        {
            return;
        }
        if let Ok(mut g) = self.current.try_lock() {
            g.clear();
            g.push_str(&p.to_string_lossy());
        }
    }
}

/// Start the duplicate search on a background thread.
pub fn start(opts: DupeOptions) -> Arc<DupeShared> {
    let shared = Arc::new(DupeShared::new());
    let s = shared.clone();
    let spawned = std::thread::Builder::new()
        .name("dupes".into())
        .spawn(move || {
            let report = run(&opts, &s);
            publish(&s, report);
        });
    if spawned.is_err() {
        publish(
            &shared,
            DupeReport {
                groups: Vec::new(),
                files_scanned: 0,
                bytes_scanned: 0,
                elapsed_ms: 0,
                cancelled: false,
                skipped_vm_files: 0,
                skipped_blank: 0,
            },
        );
    }
    shared
}

fn publish(s: &DupeShared, report: DupeReport) {
    match s.result.lock() {
        Ok(mut g) => *g = Some(report),
        Err(p) => *p.into_inner() = Some(report),
    }
    if let Ok(mut g) = s.current.lock() {
        g.clear();
    }
    s.set_stage(Stage::Done);
    s.done.store(true, Ordering::SeqCst);
}

// ---------------------------------------------------------------------------
// Hash: 128 bits from two differently-seeded SipHash-1-3 streams.
// ---------------------------------------------------------------------------

struct Hash128 {
    a: DefaultHasher,
    b: DefaultHasher,
}

impl Hash128 {
    fn new() -> Self {
        let mut a = DefaultHasher::new();
        a.write(b"RustyCleaner/dupes/stream-A/v1\0");
        a.write_u64(0x243F_6A88_85A3_08D3);
        let mut b = DefaultHasher::new();
        b.write(b"rc:B\x01");
        b.write_u64(0x1319_8A2E_0370_7344);
        b.write_u64(0xA409_3822_299F_31D0);
        Hash128 { a, b }
    }
    fn update(&mut self, d: &[u8]) {
        self.a.write(d);
        self.b.write(d);
    }
    fn finish(mut self, len: u64) -> u128 {
        self.a.write_u64(len);
        self.b.write_u64(!len);
        ((self.a.finish() as u128) << 64) | self.b.finish() as u128
    }
}

// ---------------------------------------------------------------------------
// Files that must never be offered as copies
// ---------------------------------------------------------------------------

/// Virtual machine disks, snapshots and state. Their split extents and
/// preallocated parts are often byte-identical (all zeros) yet each one is a
/// required piece of a disk: removing any of them breaks the VM.
const VM_EXTENSIONS: &[&str] = &[
    "vmdk", "vmem", "vmsn", "vmss", "vmsd", "vmx", "vmxf", "nvram", "scoreboard", // VMware
    "vhd", "vhdx", "avhd", "avhdx", "vmcx", "vmrs", "vmgs",                         // Hyper-V
    "vdi", "vbox", "sav",                                                           // VirtualBox
    "qcow", "qcow2", "hdd", "hds",                                                  // QEMU, Parallels
];

fn is_vm_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| VM_EXTENSIONS.iter().any(|v| v.eq_ignore_ascii_case(e)))
        .unwrap_or(false)
}

/// Stand-in hash for content that is nothing but zero bytes.
const BLANK: u128 = 0;

fn is_blank(d: &[u8]) -> bool {
    d.iter().all(|&b| b == 0)
}

/// A file name with every run of digits replaced by `#`.
fn digit_shape(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut in_digits = false;
    for c in name.chars() {
        if c.is_ascii_digit() {
            if !in_digits {
                out.push('#');
            }
            in_digits = true;
        } else {
            out.push(c);
            in_digits = false;
        }
    }
    out.to_lowercase()
}

/// True when every file is in the same folder and the names differ only by
/// numbers, except the usual copy pattern `name (2).ext`.
fn is_numbered_set(files: &[DupeFile]) -> bool {
    if files.len() < 2 {
        return false;
    }
    let dir = files[0].path.parent();
    let names: Vec<String> = files
        .iter()
        .map(|f| f.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
        .collect();
    let shape = digit_shape(&names[0]);
    shape.contains('#')
        && !shape.contains("(#)")
        && files.iter().all(|f| f.path.parent() == dir)
        && names.iter().all(|n| digit_shape(n) == shape)
        && names.iter().collect::<std::collections::HashSet<_>>().len() == names.len()
}

// ---------------------------------------------------------------------------
// Listing
// ---------------------------------------------------------------------------

struct Item {
    path: PathBuf,
    size: u64,
    modified_ms: i64,
}

fn mtime_ms(md: &fs::Metadata) -> i64 {
    match md.modified() {
        Ok(t) => match t.duration_since(UNIX_EPOCH) {
            Ok(d) => d.as_millis().min(i64::MAX as u128) as i64,
            Err(e) => -(e.duration().as_millis().min(i64::MAX as u128) as i64),
        },
        Err(_) => 0,
    }
}

#[cfg(windows)]
fn attrs(md: &fs::Metadata) -> u32 {
    use std::os::windows::fs::MetadataExt;
    md.file_attributes()
}
#[cfg(not(windows))]
fn attrs(_md: &fs::Metadata) -> u32 {
    0
}

fn is_reparse(ft: &fs::FileType, md: &fs::Metadata) -> bool {
    ft.is_symlink()
        || md.file_type().is_symlink()
        || attrs(md) & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

/// Canonicalize roots and drop any root that equals or lies inside another,
/// so no file is listed twice. The original (non-`\\?\`) spelling is kept for walking.
fn dedup_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut v: Vec<(PathBuf, PathBuf)> = roots
        .iter()
        .filter_map(|r| fs::canonicalize(r).ok().map(|c| (c, r.clone())))
        .collect();
    // Shorter canonical paths first so ancestors are seen before descendants.
    v.sort_by_key(|(c, _)| c.as_os_str().len());
    let mut keep: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (c, r) in v {
        if !keep.iter().any(|(k, _)| c.starts_with(k)) {
            keep.push((c, r));
        }
    }
    keep.into_iter().map(|(_, r)| r).collect()
}

fn list(opts: &DupeOptions, s: &DupeShared) -> (Vec<Item>, u64) {
    let roots = dedup_roots(&opts.roots);
    let missing = opts
        .roots
        .iter()
        .filter(|r| fs::canonicalize(r).is_err())
        .count();
    s.errors.fetch_add(missing as u64, Ordering::Relaxed);

    let q = ListQueue {
        state: Mutex::new((roots, 0)),
        cv: Condvar::new(),
    };
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(2, 8);
    let parts: Vec<Vec<Item>> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads)
            .map(|_| sc.spawn(|| list_worker(&q, opts, s)))
            .collect();
        hs.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    let mut items: Vec<Item> = Vec::with_capacity(parts.iter().map(|p| p.len()).sum());
    for p in parts {
        items.extend(p);
    }
    let bytes = items.iter().map(|i| i.size).fold(0u64, u64::saturating_add);
    (items, bytes)
}

struct ListQueue {
    state: Mutex<(Vec<PathBuf>, usize)>, // (pending dirs, busy workers)
    cv: Condvar,
}

fn list_worker(q: &ListQueue, opts: &DupeOptions, s: &DupeShared) -> Vec<Item> {
    let min = opts.min_size.max(1);
    let mut items = Vec::new();
    let mut subdirs: Vec<PathBuf> = Vec::new();
    loop {
        let job = {
            let mut st = match q.state.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            loop {
                if s.cancelled() {
                    break None;
                }
                if let Some(d) = st.0.pop() {
                    st.1 += 1;
                    break Some(d);
                }
                if st.1 == 0 {
                    break None;
                }
                st = match q.cv.wait_timeout(st, Duration::from_millis(20)) {
                    Ok((g, _)) => g,
                    Err(p) => p.into_inner().0,
                };
            }
        };
        let Some(dir) = job else {
            q.cv.notify_all();
            break;
        };
        s.set_current(&dir);
        let before = items.len();
        match fs::read_dir(&dir) {
            Err(_) => {
                s.errors.fetch_add(1, Ordering::Relaxed);
            }
            Ok(rd) => {
                for (i, ent) in rd.enumerate() {
                    if i & 1023 == 1023 && s.cancelled() {
                        break;
                    }
                    let Ok(ent) = ent else { continue };
                    let Ok(ft) = ent.file_type() else { continue };
                    let Ok(md) = ent.metadata() else { continue };
                    if is_reparse(&ft, &md) {
                        continue;
                    }
                    if opts.skip_hidden_system
                        && attrs(&md) & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0
                    {
                        continue;
                    }
                    if md.is_dir() {
                        subdirs.push(ent.path());
                    } else if md.is_file() {
                        let size = md.len();
                        if size >= min && is_vm_file(&ent.path()) {
                            s.vm_skipped.fetch_add(1, Ordering::Relaxed);
                        } else if size >= min {
                            items.push(Item {
                                path: ent.path(),
                                size,
                                modified_ms: mtime_ms(&md),
                            });
                        }
                    }
                }
            }
        }
        s.files
            .fetch_add((items.len() - before) as u64, Ordering::Relaxed);
        let pushed = subdirs.len();
        let mut st = match q.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        st.0.append(&mut subdirs);
        st.1 -= 1;
        let finished = st.0.is_empty() && st.1 == 0;
        drop(st);
        if finished || pushed > 1 {
            q.cv.notify_all();
        } else if pushed == 1 {
            q.cv.notify_one();
        }
    }
    items
}

// ---------------------------------------------------------------------------
// Hashing helpers
// ---------------------------------------------------------------------------

fn hash_threads(max: usize) -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, max)
}

/// Run `f` over `idx` (indices into `items`) on a few threads.
/// Returns (item index, hash) for every success.
fn par_hash<F>(idx: &[usize], s: &DupeShared, max_threads: usize, f: F) -> Vec<(usize, u128)>
where
    F: Fn(usize, &mut Vec<u8>) -> Option<u128> + Sync,
{
    let next = AtomicUsize::new(0);
    let threads = hash_threads(max_threads).min(idx.len().max(1));
    let work = |out: &mut Vec<(usize, u128)>| {
        let mut buf = vec![0u8; CHUNK];
        loop {
            if s.cancelled() {
                break;
            }
            let k = next.fetch_add(1, Ordering::Relaxed);
            let Some(&i) = idx.get(k) else { break };
            match f(i, &mut buf) {
                Some(h) => out.push((i, h)),
                None => {
                    if !s.cancelled() {
                        s.errors.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
            s.hashed.fetch_add(1, Ordering::Relaxed);
        }
    };
    if threads <= 1 {
        let mut out = Vec::new();
        work(&mut out);
        return out;
    }
    std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads)
            .map(|_| {
                sc.spawn(|| {
                    let mut out = Vec::new();
                    work(&mut out);
                    out
                })
            })
            .collect();
        let mut all = Vec::new();
        for h in hs {
            if let Ok(v) = h.join() {
                all.extend(v);
            }
        }
        all
    })
}

/// First + last 16 KiB (whole file if <= 32 KiB).
fn partial_hash(it: &Item, buf: &mut [u8]) -> Option<u128> {
    let mut f = fs::File::open(&it.path).ok()?;
    let mut h = Hash128::new();
    if it.size <= 2 * PARTIAL {
        let n = it.size as usize;
        f.read_exact(&mut buf[..n]).ok()?;
        h.update(&buf[..n]);
        let blank = is_blank(&buf[..n]);
        // The file must not have grown since listing.
        if f.read(&mut buf[..1]).ok()? != 0 {
            return None;
        }
        if blank {
            return Some(BLANK);
        }
    } else {
        let p = PARTIAL as usize;
        f.read_exact(&mut buf[..p]).ok()?;
        h.update(&buf[..p]);
        f.seek(SeekFrom::Start(it.size - PARTIAL)).ok()?;
        f.read_exact(&mut buf[..p]).ok()?;
        h.update(&buf[..p]);
    }
    Some(h.finish(it.size))
}

fn full_hash(it: &Item, buf: &mut [u8], s: &DupeShared) -> Option<u128> {
    let mut f = fs::File::open(&it.path).ok()?;
    let mut h = Hash128::new();
    let mut total = 0u64;
    let mut blank = true;
    loop {
        if s.cancelled() {
            return None;
        }
        let n = match f.read(buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        };
        h.update(&buf[..n]);
        blank = blank && is_blank(&buf[..n]);
        total += n as u64;
        s.bytes_hashed.fetch_add(n as u64, Ordering::Relaxed);
        if total > it.size {
            return None; // grew while hashing
        }
    }
    if total != it.size {
        return None;
    }
    if blank {
        return Some(BLANK);
    }
    Some(h.finish(it.size))
}

/// Group indices by key, keep only groups with >= 2 members.
fn regroup<K: std::hash::Hash + Eq>(pairs: impl IntoIterator<Item = (K, usize)>) -> Vec<Vec<usize>> {
    let mut m: HashMap<K, Vec<usize>> = HashMap::new();
    for (k, i) in pairs {
        m.entry(k).or_default().push(i);
    }
    m.into_values().filter(|v| v.len() >= 2).collect()
}

// ---------------------------------------------------------------------------
// Main pipeline
// ---------------------------------------------------------------------------

fn run(opts: &DupeOptions, s: &DupeShared) -> DupeReport {
    let t0 = Instant::now();
    let blank_count = AtomicU64::new(0);
    let finish = |groups: Vec<DupeGroup>, files: u64, bytes: u64, cancelled: bool| DupeReport {
        groups,
        files_scanned: files,
        bytes_scanned: bytes,
        elapsed_ms: t0.elapsed().as_millis() as u64,
        cancelled,
        skipped_vm_files: s.vm_skipped.load(Ordering::Relaxed),
        skipped_blank: blank_count.load(Ordering::Relaxed),
    };
    // Files holding only zero bytes match each other without being copies of
    // anything (preallocated disks, reserved space, placeholders): drop them.
    let not_blank = |pairs: Vec<(usize, u128)>| -> Vec<(usize, u128)> {
        let before = pairs.len();
        let kept: Vec<(usize, u128)> = pairs.into_iter().filter(|&(_, h)| h != BLANK).collect();
        blank_count.fetch_add((before - kept.len()) as u64, Ordering::Relaxed);
        kept
    };

    // 1. Listing
    s.set_stage(Stage::Listing);
    let (items, bytes) = list(opts, s);
    let n_files = items.len() as u64;
    s.files.store(n_files, Ordering::Relaxed);
    if s.cancelled() {
        return finish(Vec::new(), n_files, bytes, true);
    }

    // 2. Group by size
    let size_groups = regroup(items.iter().enumerate().map(|(i, it)| (it.size, i)));
    let mut cand: Vec<usize> = size_groups.into_iter().flatten().collect();
    s.candidates.store(cand.len() as u64, Ordering::Relaxed);
    // Path order keeps disk access somewhat local.
    cand.sort_by(|&a, &b| items[a].path.cmp(&items[b].path));

    // 3. Partial hash
    s.set_stage(Stage::Comparing);
    s.hashed.store(0, Ordering::Relaxed);
    let partial = par_hash(&cand, s, PARTIAL_THREADS, |i, buf| {
        s.set_current(&items[i].path);
        partial_hash(&items[i], buf)
    });
    if s.cancelled() {
        return finish(Vec::new(), n_files, bytes, true);
    }
    let partial_groups = regroup(not_blank(partial).into_iter().map(|(i, h)| ((items[i].size, h), i)));

    // Small files (<= 32 KiB) were hashed in full already.
    let mut confirmed: Vec<Vec<usize>> = Vec::new();
    let mut need_full: Vec<usize> = Vec::new();
    for g in partial_groups {
        if items[g[0]].size <= 2 * PARTIAL {
            confirmed.push(g);
        } else {
            need_full.extend(g);
        }
    }

    // 4. Full hash
    s.set_stage(Stage::Hashing);
    need_full.sort_by(|&a, &b| items[a].path.cmp(&items[b].path));
    s.to_hash.store(need_full.len() as u64, Ordering::Relaxed);
    s.bytes_to_hash.store(
        need_full.iter().map(|&i| items[i].size).fold(0u64, u64::saturating_add),
        Ordering::Relaxed,
    );
    s.bytes_hashed.store(0, Ordering::Relaxed);
    s.hashed.store(0, Ordering::Relaxed);
    let full = par_hash(&need_full, s, FULL_THREADS, |i, buf| {
        s.set_current(&items[i].path);
        full_hash(&items[i], buf, s)
    });
    if s.cancelled() {
        return finish(Vec::new(), n_files, bytes, true);
    }
    confirmed.extend(regroup(not_blank(full).into_iter().map(|(i, h)| ((items[i].size, h), i))));

    // 5. Build report
    let mut groups: Vec<DupeGroup> = confirmed
        .into_iter()
        .map(|g| {
            let size = items[g[0]].size;
            let mut files: Vec<DupeFile> = g
                .into_iter()
                .map(|i| DupeFile {
                    path: items[i].path.clone(),
                    modified_ms: items[i].modified_ms,
                })
                .collect();
            files.sort_by(|a, b| {
                b.modified_ms
                    .cmp(&a.modified_ms)
                    .then_with(|| a.path.cmp(&b.path))
            });
            let numbered_set = is_numbered_set(&files);
            DupeGroup { size, files, numbered_set }
        })
        .collect();
    groups.sort_by(|a, b| {
        b.wasted()
            .cmp(&a.wasted())
            .then(b.size.cmp(&a.size))
            .then_with(|| a.files[0].path.cmp(&b.files[0].path))
    });
    finish(groups, n_files, bytes, false)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    static NEXT: AtomicU64 = AtomicU64::new(0);

    fn tmpdir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "dupes-test-{}-{}-{}",
            tag,
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn write(p: &Path, data: &[u8]) {
        if let Some(d) = p.parent() {
            fs::create_dir_all(d).unwrap();
        }
        fs::File::create(p).unwrap().write_all(data).unwrap();
    }

    fn pattern(n: usize, seed: u8) -> Vec<u8> {
        (0..n).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect()
    }

    fn run_opts(roots: Vec<PathBuf>, min_size: u64) -> DupeReport {
        let s = start(DupeOptions {
            roots,
            min_size,
            skip_hidden_system: false,
        });
        while !s.done.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(*s.stage.lock().unwrap(), Stage::Done);
        let r = s.result.lock().unwrap().clone().unwrap();
        r
    }

    fn paths(g: &DupeGroup) -> Vec<String> {
        let mut v: Vec<String> = g
            .files
            .iter()
            .map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn hash_streaming_is_chunk_independent() {
        let data = pattern(100_000, 3);
        let mut a = Hash128::new();
        a.update(&data);
        let mut b = Hash128::new();
        for c in data.chunks(777) {
            b.update(c);
        }
        assert_eq!(a.finish(1), b.finish(1));
        let mut c = Hash128::new();
        c.update(&data[1..]);
        let mut d = Hash128::new();
        d.update(&data);
        assert_ne!(c.finish(1), d.finish(1));
    }

    #[test]
    fn finds_groups() {
        let root = tmpdir("groups");
        // small dupes (whole-file partial path)
        let small = pattern(1000, 1);
        write(&root.join("a/s1.txt"), &small);
        write(&root.join("b/s2.txt"), &small);
        write(&root.join("s3.txt"), &small);
        // same size, different content
        write(&root.join("s4.txt"), &pattern(1000, 2));
        // big dupes (> 32 KiB, needs full hash)
        let big = pattern(300_000, 5);
        write(&root.join("big1.bin"), &big);
        write(&root.join("x/big2.bin"), &big);
        // same size + same head and tail, different middle
        let mut big_mid = big.clone();
        big_mid[150_000] ^= 0xFF;
        write(&root.join("bigmid.bin"), &big_mid);
        // zero-byte files are never dupes
        write(&root.join("z1"), b"");
        write(&root.join("z2"), b"");

        let r = run_opts(vec![root.clone()], 1);
        assert!(!r.cancelled);
        assert_eq!(r.files_scanned, 7);
        assert_eq!(r.groups.len(), 2, "{:?}", r.groups);
        // sorted by wasted desc: big group (300k) first
        assert_eq!(r.groups[0].size, 300_000);
        assert_eq!(paths(&r.groups[0]), vec!["big1.bin", "big2.bin"]);
        assert_eq!(r.groups[0].wasted(), 300_000);
        assert_eq!(paths(&r.groups[1]), vec!["s1.txt", "s2.txt", "s3.txt"]);
        assert_eq!(r.groups[1].wasted(), 2000);
        for g in &r.groups {
            assert!(g.files.windows(2).all(|w| w[0].modified_ms >= w[1].modified_ms));
        }
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn min_size_filters() {
        let root = tmpdir("min");
        write(&root.join("a"), &pattern(100, 1));
        write(&root.join("b"), &pattern(100, 1));
        write(&root.join("c"), &pattern(5000, 1));
        write(&root.join("d"), &pattern(5000, 1));
        let r = run_opts(vec![root.clone()], 1000);
        assert_eq!(r.files_scanned, 2);
        assert_eq!(r.groups.len(), 1);
        assert_eq!(r.groups[0].size, 5000);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn overlapping_roots_not_double_listed() {
        let root = tmpdir("overlap");
        write(&root.join("sub/a.bin"), &pattern(4000, 9));
        write(&root.join("sub/b.bin"), &pattern(4000, 9));
        write(&root.join("c.bin"), &pattern(10, 9));
        let r = run_opts(
            vec![root.join("sub"), root.clone(), root.join("sub"), root.join("nope")],
            1,
        );
        assert_eq!(r.files_scanned, 3);
        assert_eq!(r.groups.len(), 1);
        assert_eq!(r.groups[0].files.len(), 2);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn empty_and_missing() {
        let r = run_opts(vec![], 1);
        assert_eq!(r.files_scanned, 0);
        assert!(r.groups.is_empty());
        let r = run_opts(vec![PathBuf::from("Z:\\no\\such\\dir")], 1);
        assert!(r.groups.is_empty());
    }

    #[test]
    fn cancel_works() {
        let root = tmpdir("cancel");
        for i in 0..20 {
            write(&root.join(format!("f{i}")), &pattern(50_000, 1));
        }
        let s = start(DupeOptions {
            roots: vec![root.clone()],
            min_size: 1,
            skip_hidden_system: true,
        });
        s.cancel.store(true, Ordering::SeqCst);
        while !s.done.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        let r = s.result.lock().unwrap().clone().unwrap();
        assert!(r.cancelled);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn vm_disks_and_blank_files_are_never_copies() {
        let root = tmpdir("vm");
        // Split, preallocated VM disk: identical all-zero extents.
        for i in 1..=4 {
            write(&root.join(format!("vm/Win-f{:03}.vmdk", i)), &vec![0u8; 100_000]);
        }
        // Even with real content, VM files are left out.
        write(&root.join("vm/a.vhdx"), &pattern(50_000, 1));
        write(&root.join("vm/b.vhdx"), &pattern(50_000, 1));
        // Blank placeholder files of any type, small and large.
        write(&root.join("blank/small1.bin"), &[0u8; 4096]);
        write(&root.join("blank/small2.bin"), &[0u8; 4096]);
        write(&root.join("blank/big1.dat"), &vec![0u8; 200_000]);
        write(&root.join("blank/big2.dat"), &vec![0u8; 200_000]);
        // A real pair still shows up.
        write(&root.join("real/one.jpg"), &pattern(70_000, 9));
        write(&root.join("real/two.jpg"), &pattern(70_000, 9));
        let r = run_opts(vec![root.clone()], 1);
        assert_eq!(r.groups.len(), 1, "{:?}", r.groups);
        assert_eq!(paths(&r.groups[0]), vec!["one.jpg", "two.jpg"]);
        assert_eq!(r.skipped_vm_files, 6);
        assert_eq!(r.skipped_blank, 4);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn numbered_sets_are_flagged() {
        let root = tmpdir("numbered");
        for i in 1..=3 {
            write(&root.join(format!("parts/data-{:03}.bin", i)), &pattern(40_000, 5));
        }
        write(&root.join("pics/photo.jpg"), &pattern(40_001, 6));
        write(&root.join("pics/photo (2).jpg"), &pattern(40_001, 6));
        write(&root.join("a/report.pdf"), &pattern(40_002, 7));
        write(&root.join("b/report.pdf"), &pattern(40_002, 7));
        let r = run_opts(vec![root.clone()], 1);
        assert_eq!(r.groups.len(), 3);
        for g in &r.groups {
            let first = paths(g)[0].clone();
            assert_eq!(g.numbered_set, first.starts_with("data-"), "{first}");
        }
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn digit_shapes() {
        assert_eq!(digit_shape("Windows 11 x64-f024.vmdk"), "windows # x#-f#.vmdk");
        assert_eq!(digit_shape("photo (2).JPG"), "photo (#).jpg");
    }

    #[cfg(windows)]
    #[test]
    fn skips_junctions() {
        let root = tmpdir("junc");
        write(&root.join("real/a.bin"), &pattern(5000, 4));
        write(&root.join("real/b.bin"), &pattern(5000, 4));
        let ok = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(root.join("link"))
            .arg(root.join("real"))
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !ok {
            eprintln!("mklink /J failed; skipping");
            return;
        }
        let r = run_opts(vec![root.clone()], 1);
        assert_eq!(r.files_scanned, 2);
        assert_eq!(r.groups.len(), 1);
        assert_eq!(r.groups[0].files.len(), 2);
        fs::remove_dir(root.join("link")).ok();
        fs::remove_dir_all(&root).ok();
    }

    #[cfg(windows)]
    #[test]
    fn skip_hidden() {
        let root = tmpdir("hidden");
        write(&root.join("a.bin"), &pattern(5000, 4));
        write(&root.join("h.bin"), &pattern(5000, 4));
        let _ = std::process::Command::new("attrib")
            .arg("+h")
            .arg(root.join("h.bin"))
            .output();
        let s = start(DupeOptions {
            roots: vec![root.clone()],
            min_size: 1,
            skip_hidden_system: true,
        });
        while !s.done.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        let r = s.result.lock().unwrap().clone().unwrap();
        assert_eq!(r.files_scanned, 1);
        assert!(r.groups.is_empty());
        let _ = std::process::Command::new("attrib")
            .arg("-h")
            .arg(root.join("h.bin"))
            .output();
        fs::remove_dir_all(&root).ok();
    }
}

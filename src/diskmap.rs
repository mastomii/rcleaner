//! Disk usage analyzer: walks a folder tree (never following symlinks,
//! junctions or any other reparse point) and builds a [`DiskReport`] with
//! per-kind totals, the largest files and the size of each top-level folder.
//!
//! Usage: `let s = diskmap::start(root);` then poll `s.files`, `s.bytes`,
//! `s.current` every frame and take `s.result` once `s.done` is true.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

/// Number of largest files kept in [`DiskReport::top_files`].
pub const TOP_FILES: usize = 200;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

// ---------------------------------------------------------------------------
// File kinds
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FileKind {
    Images,
    Videos,
    Audio,
    Documents,
    Archives,
    Programs,
    Code,
    System,
    Other,
}

const ALL_KINDS: [FileKind; 9] = [
    FileKind::Images,
    FileKind::Videos,
    FileKind::Audio,
    FileKind::Documents,
    FileKind::Archives,
    FileKind::Programs,
    FileKind::Code,
    FileKind::System,
    FileKind::Other,
];

impl FileKind {
    pub fn all() -> &'static [FileKind] {
        &ALL_KINDS
    }

    pub fn label(self) -> &'static str {
        match self {
            FileKind::Images => "Images",
            FileKind::Videos => "Videos",
            FileKind::Audio => "Audio",
            FileKind::Documents => "Documents",
            FileKind::Archives => "Archives",
            FileKind::Programs => "Programs",
            FileKind::Code => "Code",
            FileKind::System => "System",
            FileKind::Other => "Other",
        }
    }

    /// Classify a path by its extension (case-insensitive).
    pub fn of(path: &Path) -> FileKind {
        match path.extension() {
            Some(ext) => Self::of_ext(ext),
            None => FileKind::Other,
        }
    }

    fn of_name(name: &OsStr) -> FileKind {
        Self::of(Path::new(name))
    }

    fn of_ext(ext: &OsStr) -> FileKind {
        let Some(ext) = ext.to_str() else {
            return FileKind::Other;
        };
        let bytes = ext.as_bytes();
        if bytes.is_empty() || bytes.len() > 15 {
            return FileKind::Other;
        }
        // Lower-case into a stack buffer (no allocation per file).
        let mut buf = [0u8; 15];
        for (d, s) in buf.iter_mut().zip(bytes) {
            *d = s.to_ascii_lowercase();
        }
        let Ok(e) = std::str::from_utf8(&buf[..bytes.len()]) else {
            return FileKind::Other;
        };
        match e {
            // Images
            "jpg" | "jpeg" | "jpe" | "jfif" | "png" | "gif" | "bmp" | "dib" | "tif" | "tiff"
            | "webp" | "heic" | "heif" | "avif" | "ico" | "cur" | "svg" | "svgz" | "psd"
            | "psb" | "xcf" | "raw" | "cr2" | "cr3" | "nef" | "nrw" | "arw" | "orf" | "rw2"
            | "dng" | "raf" | "srw" | "pef" | "jxl" | "jp2" | "j2k" | "tga" | "dds" | "exr"
            | "hdr" | "ai" | "eps" | "kra" | "afphoto" | "afdesign" | "emf" | "wmf"
            | "pcx" | "qoi" => FileKind::Images,
            // Videos
            "mp4" | "m4v" | "mkv" | "avi" | "mov" | "qt" | "wmv" | "flv" | "f4v" | "webm"
            | "mpg" | "mpeg" | "mpe" | "m2v" | "m2ts" | "mts" | "ts" | "vob" | "3gp" | "3g2"
            | "ogv" | "asf" | "rm" | "rmvb" | "divx" | "braw" | "r3d" | "mxf" | "prproj"
            | "veg" => FileKind::Videos,
            // Audio
            "mp3" | "wav" | "flac" | "aac" | "m4a" | "m4b" | "ogg" | "oga" | "opus" | "wma"
            | "aif" | "aiff" | "aifc" | "alac" | "ape" | "wv" | "mid" | "midi" | "amr"
            | "ac3" | "dts" | "mka" | "au" | "snd" | "caf" | "dsf" | "dff" | "mod" | "xm"
            | "it" | "s3m" | "flp" | "als" | "sf2" => FileKind::Audio,
            // Documents
            "pdf" | "doc" | "docx" | "docm" | "dot" | "dotx" | "odt" | "ott" | "rtf" | "txt"
            | "md" | "markdown" | "rst" | "tex" | "xls" | "xlsx" | "xlsm" | "xlsb" | "ods"
            | "csv" | "tsv" | "ppt" | "pptx" | "pptm" | "pps" | "ppsx" | "odp" | "key"
            | "pages" | "numbers" | "epub" | "mobi" | "azw" | "azw3" | "djvu" | "xps"
            | "oxps" | "one" | "pub" | "vsd" | "vsdx" | "msg" | "eml" | "chm" | "fb2"
            | "cbr" | "cbz" | "wpd" | "wps" | "org" | "nfo" => FileKind::Documents,
            // Archives / disk images
            "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "tbz" | "tbz2" | "xz"
            | "txz" | "zst" | "tzst" | "lz" | "lzma" | "lz4" | "z" | "arj" | "lzh" | "ace"
            | "iso" | "img" | "vhd" | "vhdx" | "vmdk" | "vdi" | "qcow2" | "dmg" | "wim"
            | "esd" | "swm" | "jar" | "war" | "apk" | "aab" | "xapk" | "nupkg" | "crate"
            | "whl" | "gem" | "deb" | "rpm" | "pkg" | "zipx" | "001" | "sfx" => {
                FileKind::Archives
            }
            // Programs / installers
            "exe" | "msi" | "msix" | "msixbundle" | "appx" | "appxbundle" | "msp" | "msu"
            | "com" | "scr" | "appimage" | "app" | "bin" | "run" | "elf" | "xpi" | "crx"
            | "vsix" | "efi" | "lnk" | "url" | "application" | "gadget" | "cpl" => {
                FileKind::Programs
            }
            // Source code / scripts / project files
            "rs" | "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" | "inl" | "cs"
            | "fs" | "fsx" | "vb" | "java" | "kt" | "kts" | "scala" | "groovy" | "gradle"
            | "go" | "py" | "pyw" | "pyi" | "ipynb" | "rb" | "php" | "pl" | "pm" | "lua"
            | "js" | "mjs" | "cjs" | "jsx" | "tsx" | "vue" | "svelte" | "astro"
            | "html" | "htm" | "xhtml" | "css" | "scss" | "sass" | "less" | "json"
            | "jsonc" | "json5" | "yaml" | "yml" | "toml" | "xml" | "xsd" | "xaml" | "ini"
            | "cfg" | "conf" | "sql" | "sh" | "bash" | "zsh" | "fish" | "ps1" | "psm1"
            | "psd1" | "bat" | "cmd" | "vbs" | "swift" | "m" | "mm" | "dart" | "zig"
            | "nim" | "hs" | "ml" | "mli" | "ex" | "exs" | "erl" | "clj" | "cljs" | "elm"
            | "r" | "jl" | "asm" | "s" | "wat" | "wasm" | "glsl" | "hlsl" | "wgsl" | "shader"
            | "cmake" | "mk" | "sln" | "csproj" | "vcxproj" | "fsproj" | "vbproj" | "props"
            | "targets" | "lock" | "pdb" | "o" | "obj" | "a" | "lib" | "rlib" | "rmeta"
            | "class" | "pyc" | "pyo" | "map" | "d" | "ilk" | "exp" | "pch" | "ipch"
            | "gitignore" | "gitattributes" | "editorconfig" | "dockerfile" | "proto"
            | "graphql" | "gql" | "tf" | "nix" | "patch" | "diff" => FileKind::Code,
            // System / temporary / logs / caches
            "dll" | "sys" | "drv" | "ocx" | "ax" | "mui" | "tmp" | "temp" | "log" | "etl"
            | "evtx" | "dmp" | "mdmp" | "hdmp" | "cab" | "cat" | "manifest" | "inf" | "pnf"
            | "dat" | "db" | "db-wal" | "db-shm" | "sqlite" | "sqlite3" | "ldb" | "edb"
            | "jrs" | "chk" | "old" | "bak" | "swp" | "cache" | "pf" | "regtrans-ms" | "blf"
            | "pri" | "nls" | "ttf" | "otf" | "ttc" | "fon" | "fnt" | "woff" | "woff2"
            | "so" | "dylib" | "ds_store" | "thumbs" | "crdownload" | "part" | "partial"
            | "download" | "lck" | "pid" | "hiberfil" | "pagefile" | "swapfile" => {
                FileKind::System
            }
            _ => FileKind::Other,
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

// ---------------------------------------------------------------------------
// Report types
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct FileEntry {
    pub path: PathBuf,
    pub size: u64,
    pub modified_ms: i64,
    pub kind: FileKind,
}

#[derive(Clone, Debug)]
pub struct DirSize {
    pub path: PathBuf,
    pub size: u64,
    pub files: u64,
}

#[derive(Clone, Debug)]
pub struct KindStat {
    pub kind: FileKind,
    pub bytes: u64,
    pub files: u64,
}

#[derive(Clone, Debug)]
pub struct DiskReport {
    pub root: PathBuf,
    pub total_bytes: u64,
    pub total_files: u64,
    /// Sub-directories visited (the root itself is not counted).
    pub total_dirs: u64,
    /// Directories that could not be listed (access denied etc.).
    pub errors: u64,
    /// Sorted by bytes desc; only kinds with files > 0.
    pub by_kind: Vec<KindStat>,
    /// The [`TOP_FILES`] largest files, desc.
    pub top_files: Vec<FileEntry>,
    /// Immediate child folders of root with recursive totals, desc, plus one
    /// pseudo entry (path == root) for files directly in root, if any.
    pub top_dirs: Vec<DirSize>,
    pub elapsed_ms: u64,
    pub cancelled: bool,
}

// ---------------------------------------------------------------------------
// Shared state
// ---------------------------------------------------------------------------

pub struct DiskShared {
    pub cancel: AtomicBool,
    pub done: AtomicBool,
    /// Files counted so far.
    pub files: AtomicU64,
    /// Directories visited so far.
    pub dirs: AtomicU64,
    /// Bytes counted so far.
    pub bytes: AtomicU64,
    /// Directory being read right now (updated at most every ~5 ms).
    pub current: Mutex<String>,
    /// Set (SeqCst) before `done` is stored true.
    pub result: Mutex<Option<DiskReport>>,
    started: Instant,
    last_current_ms: AtomicU64,
}

impl DiskShared {
    fn new() -> Self {
        DiskShared {
            cancel: AtomicBool::new(false),
            done: AtomicBool::new(false),
            files: AtomicU64::new(0),
            dirs: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
            current: Mutex::new(String::new()),
            result: Mutex::new(None),
            started: Instant::now(),
            last_current_ms: AtomicU64::new(0),
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Rate-limited, non-blocking update of `current`.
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

/// Start scanning `root` on a background thread.
pub fn start(root: PathBuf) -> Arc<DiskShared> {
    start_with_threads(root, default_threads())
}

/// Same as [`start`] with an explicit worker count (1 = single-threaded).
pub fn start_with_threads(root: PathBuf, threads: usize) -> Arc<DiskShared> {
    let shared = Arc::new(DiskShared::new());
    let s = shared.clone();
    let spawned = std::thread::Builder::new()
        .name("diskmap".into())
        .spawn(move || {
            let report = scan(&root, &s, threads.max(1));
            publish(&s, report);
        });
    if spawned.is_err() {
        let report = empty_report(PathBuf::new(), 1, false);
        publish(&shared, report);
    }
    shared
}

fn publish(s: &DiskShared, report: DiskReport) {
    match s.result.lock() {
        Ok(mut g) => *g = Some(report),
        Err(p) => *p.into_inner() = Some(report),
    }
    if let Ok(mut g) = s.current.lock() {
        g.clear();
    }
    s.done.store(true, Ordering::SeqCst);
}

fn default_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(2, 8)
}

fn empty_report(root: PathBuf, errors: u64, cancelled: bool) -> DiskReport {
    DiskReport {
        root,
        total_bytes: 0,
        total_files: 0,
        total_dirs: 0,
        errors,
        by_kind: Vec::new(),
        top_files: Vec::new(),
        top_dirs: Vec::new(),
        elapsed_ms: 0,
        cancelled,
    }
}

// ---------------------------------------------------------------------------
// Walk
// ---------------------------------------------------------------------------

fn is_reparse(ft: &fs::FileType, md: &fs::Metadata) -> bool {
    if ft.is_symlink() || md.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if md.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    let _ = FILE_ATTRIBUTE_REPARSE_POINT;
    false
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

/// Per-worker accumulator, merged at the end.
struct Acc {
    files: u64,
    dirs: u64,
    bytes: u64,
    errors: u64,
    kinds: [(u64, u64); 9],
    /// (bytes, files) per top-level child index.
    tops: Vec<(u64, u64)>,
    heap: BinaryHeap<Reverse<(u64, i64, PathBuf)>>,
}

impl Acc {
    fn new(n_tops: usize) -> Self {
        Acc {
            files: 0,
            dirs: 0,
            bytes: 0,
            errors: 0,
            kinds: [(0, 0); 9],
            tops: vec![(0, 0); n_tops],
            heap: BinaryHeap::with_capacity(TOP_FILES + 1),
        }
    }

    #[inline]
    fn add_file(&mut self, dir: &Path, name: &OsStr, size: u64, md: &fs::Metadata) {
        self.files += 1;
        self.bytes = self.bytes.saturating_add(size);
        let k = FileKind::of_name(name).index();
        self.kinds[k].0 = self.kinds[k].0.saturating_add(size);
        self.kinds[k].1 += 1;
        if self.heap.len() < TOP_FILES {
            self.heap.push(Reverse((size, mtime_ms(md), dir.join(name))));
        } else if let Some(Reverse((min, _, _))) = self.heap.peek() {
            if size > *min {
                self.heap.pop();
                self.heap.push(Reverse((size, mtime_ms(md), dir.join(name))));
            }
        }
    }

    fn merge(&mut self, o: Acc) {
        self.files += o.files;
        self.dirs += o.dirs;
        self.bytes = self.bytes.saturating_add(o.bytes);
        self.errors += o.errors;
        for (a, b) in self.kinds.iter_mut().zip(o.kinds.iter()) {
            a.0 = a.0.saturating_add(b.0);
            a.1 += b.1;
        }
        for (a, b) in self.tops.iter_mut().zip(o.tops.iter()) {
            a.0 = a.0.saturating_add(b.0);
            a.1 += b.1;
        }
        for item in o.heap {
            if self.heap.len() < TOP_FILES {
                self.heap.push(item);
            } else if let Some(min) = self.heap.peek() {
                if item.0 .0 > min.0 .0 {
                    self.heap.pop();
                    self.heap.push(item);
                }
            }
        }
    }
}

/// Read one directory. Files are added to `acc` (and to top bucket `top`),
/// sub-directories are pushed to `subdirs`. Returns false if it could not be read.
fn read_one(
    dir: &Path,
    top: usize,
    acc: &mut Acc,
    shared: &DiskShared,
    subdirs: &mut Vec<(PathBuf, usize)>,
) -> bool {
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => {
            acc.errors += 1;
            return false;
        }
    };
    let (f0, b0) = (acc.files, acc.bytes);
    for (i, ent) in rd.enumerate() {
        if i & 1023 == 1023 && shared.cancelled() {
            break;
        }
        let Ok(ent) = ent else { continue };
        let Ok(ft) = ent.file_type() else { continue };
        // On Windows DirEntry::metadata comes from the directory listing
        // itself (no extra open), so this is cheap.
        let Ok(md) = ent.metadata() else { continue };
        if is_reparse(&ft, &md) {
            continue;
        }
        if md.is_dir() {
            subdirs.push((ent.path(), top));
        } else if md.is_file() {
            let size = md.len();
            acc.add_file(dir, &ent.file_name(), size, &md);
            if let Some(t) = acc.tops.get_mut(top) {
                t.0 = t.0.saturating_add(size);
                t.1 += 1;
            }
        }
    }
    shared.files.fetch_add(acc.files - f0, Ordering::Relaxed);
    shared.bytes.fetch_add(acc.bytes - b0, Ordering::Relaxed);
    true
}

struct Queue {
    state: Mutex<(Vec<(PathBuf, usize)>, usize)>, // (pending dirs, busy workers)
    cv: Condvar,
}

fn worker(q: &Queue, shared: &DiskShared, n_tops: usize) -> Acc {
    let mut acc = Acc::new(n_tops);
    let mut subdirs: Vec<(PathBuf, usize)> = Vec::new();
    loop {
        // Take a job.
        let job = {
            let mut st = match q.state.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            loop {
                if shared.cancelled() {
                    break None;
                }
                if let Some(j) = st.0.pop() {
                    st.1 += 1;
                    break Some(j);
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
        let Some((dir, top)) = job else {
            q.cv.notify_all();
            break;
        };
        shared.set_current(&dir);
        subdirs.clear();
        if read_one(&dir, top, &mut acc, shared, &mut subdirs) {
            acc.dirs += 1;
            shared.dirs.fetch_add(1, Ordering::Relaxed);
        }
        let mut st = match q.state.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let pushed = subdirs.len();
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
    acc
}

fn scan(root: &Path, shared: &DiskShared, threads: usize) -> DiskReport {
    let t0 = Instant::now();
    shared.set_current(root);

    // Read the root itself on this thread to learn the top-level children.
    let mut root_acc = Acc::new(1); // bucket 0 = files directly in root
    let mut children: Vec<(PathBuf, usize)> = Vec::new();
    if !read_one(root, 0, &mut root_acc, shared, &mut children) {
        let mut r = empty_report(root.to_path_buf(), root_acc.errors, shared.cancelled());
        r.elapsed_ms = t0.elapsed().as_millis() as u64;
        return r;
    }
    let child_paths: Vec<PathBuf> = children.iter().map(|(p, _)| p.clone()).collect();
    let n_tops = child_paths.len();
    let jobs: Vec<(PathBuf, usize)> = children
        .into_iter()
        .enumerate()
        .map(|(i, (p, _))| (p, i))
        .collect();
    let root_files = root_acc.tops[0];

    let q = Queue {
        state: Mutex::new((jobs, 0)),
        cv: Condvar::new(),
    };

    let mut total = Acc::new(n_tops);
    if threads <= 1 {
        total.merge(worker(&q, shared, n_tops));
    } else {
        let accs: Vec<Acc> = std::thread::scope(|sc| {
            let hs: Vec<_> = (0..threads)
                .map(|_| sc.spawn(|| worker(&q, shared, n_tops)))
                .collect();
            hs.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        for a in accs {
            total.merge(a);
        }
    }
    // Root files: merge stats but not the per-top bucket (different index space).
    root_acc.tops = vec![(0, 0); n_tops];
    total.merge(root_acc);

    let cancelled = shared.cancelled();

    let mut by_kind: Vec<KindStat> = ALL_KINDS
        .iter()
        .map(|&k| KindStat {
            kind: k,
            bytes: total.kinds[k.index()].0,
            files: total.kinds[k.index()].1,
        })
        .filter(|k| k.files > 0)
        .collect();
    by_kind.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(b.files.cmp(&a.files)));

    let mut top_files: Vec<FileEntry> = total
        .heap
        .into_vec()
        .into_iter()
        .map(|Reverse((size, modified_ms, path))| {
            let kind = FileKind::of(&path);
            FileEntry {
                path,
                size,
                modified_ms,
                kind,
            }
        })
        .collect();
    top_files.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));

    let mut top_dirs: Vec<DirSize> = child_paths
        .into_iter()
        .zip(total.tops.iter())
        .map(|(path, &(size, files))| DirSize { path, size, files })
        .collect();
    if root_files.1 > 0 {
        top_dirs.push(DirSize {
            path: root.to_path_buf(),
            size: root_files.0,
            files: root_files.1,
        });
    }
    top_dirs.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));

    DiskReport {
        root: root.to_path_buf(),
        total_bytes: total.bytes,
        total_files: total.files,
        total_dirs: total.dirs,
        errors: total.errors,
        by_kind,
        top_files,
        top_dirs,
        elapsed_ms: t0.elapsed().as_millis() as u64,
        cancelled,
    }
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
            "diskmap-test-{}-{}-{}",
            tag,
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn write(p: &Path, n: usize) {
        if let Some(d) = p.parent() {
            fs::create_dir_all(d).unwrap();
        }
        let mut f = fs::File::create(p).unwrap();
        f.write_all(&vec![7u8; n]).unwrap();
    }

    fn wait(s: &Arc<DiskShared>) -> DiskReport {
        while !s.done.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        let r = s.result.lock().unwrap().clone().unwrap();
        r
    }

    #[test]
    fn kinds() {
        assert_eq!(FileKind::of(Path::new("a/B.JPG")), FileKind::Images);
        assert_eq!(FileKind::of(Path::new("x.mkv")), FileKind::Videos);
        assert_eq!(FileKind::of(Path::new("x.FLAC")), FileKind::Audio);
        assert_eq!(FileKind::of(Path::new("x.docx")), FileKind::Documents);
        assert_eq!(FileKind::of(Path::new("x.7z")), FileKind::Archives);
        assert_eq!(FileKind::of(Path::new("setup.msi")), FileKind::Programs);
        assert_eq!(FileKind::of(Path::new("main.rs")), FileKind::Code);
        assert_eq!(FileKind::of(Path::new("k.dll")), FileKind::System);
        assert_eq!(FileKind::of(Path::new("noext")), FileKind::Other);
        assert_eq!(FileKind::of(Path::new(".hidden")), FileKind::Other);
        assert_eq!(
            FileKind::of(Path::new("x.averyveryverylongextension")),
            FileKind::Other
        );
        assert_eq!(FileKind::all().len(), 9);
        for k in FileKind::all() {
            assert!(!k.label().is_empty());
        }
    }

    #[test]
    fn scan_tree() {
        let root = tmpdir("tree");
        write(&root.join("rootfile.txt"), 10);
        write(&root.join("a/big.mp4"), 5000);
        write(&root.join("a/deep/deeper/x.png"), 300);
        write(&root.join("b/c.zip"), 1000);
        fs::create_dir_all(root.join("empty")).unwrap();
        for threads in [1, 4] {
            let r = wait(&start_with_threads(root.clone(), threads));
            assert!(!r.cancelled);
            assert_eq!(r.total_files, 4);
            assert_eq!(r.total_bytes, 6310);
            assert_eq!(r.total_dirs, 5); // a, a/deep, a/deep/deeper, b, empty
            assert_eq!(r.errors, 0);
            assert_eq!(r.top_files[0].size, 5000);
            assert_eq!(r.top_files[0].kind, FileKind::Videos);
            assert!(r.top_files[0].modified_ms > 0);
            assert_eq!(r.top_files.len(), 4);
            assert_eq!(r.top_dirs[0].path, root.join("a"));
            assert_eq!(r.top_dirs[0].size, 5300);
            assert_eq!(r.top_dirs[0].files, 2);
            assert_eq!(r.top_dirs[1].path, root.join("b"));
            let pseudo = r.top_dirs.iter().find(|d| d.path == root).unwrap();
            assert_eq!((pseudo.size, pseudo.files), (10, 1));
            assert!(r.top_dirs.iter().any(|d| d.path == root.join("empty") && d.size == 0));
            assert_eq!(r.by_kind[0].kind, FileKind::Videos);
            assert_eq!(r.by_kind.len(), 4);
        }
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn top_files_limited_and_sorted() {
        let root = tmpdir("top");
        for i in 0..260usize {
            write(&root.join(format!("d{}/f{}.bin", i % 7, i)), i + 1);
        }
        let r = wait(&start(root.clone()));
        assert_eq!(r.total_files, 260);
        assert_eq!(r.top_files.len(), TOP_FILES);
        assert_eq!(r.top_files[0].size, 260);
        assert_eq!(r.top_files[TOP_FILES - 1].size, 61);
        assert!(r.top_files.windows(2).all(|w| w[0].size >= w[1].size));
        assert!(!r.top_dirs.iter().any(|d| d.path == root)); // no root files
        assert_eq!(r.top_dirs.iter().map(|d| d.files).sum::<u64>(), 260);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn missing_root() {
        let r = wait(&start(PathBuf::from("Z:\\definitely\\not\\here\\xyz")));
        assert_eq!(r.errors, 1);
        assert_eq!(r.total_files, 0);
    }

    #[test]
    fn cancel_gives_partial() {
        let root = tmpdir("cancel");
        for i in 0..50 {
            write(&root.join(format!("d{i}/x.txt")), 1);
        }
        let s = start_with_threads(root.clone(), 2);
        s.cancel.store(true, Ordering::SeqCst);
        let r = wait(&s);
        assert!(r.cancelled);
        fs::remove_dir_all(&root).ok();
    }

    #[cfg(windows)]
    #[test]
    fn skips_junctions() {
        let root = tmpdir("junc");
        write(&root.join("real/file.bin"), 100);
        // A junction pointing back to root would loop forever if followed.
        let ok = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(root.join("loop"))
            .arg(&root)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !ok {
            eprintln!("mklink /J failed; skipping");
            return;
        }
        let r = wait(&start(root.clone()));
        assert_eq!(r.total_files, 1);
        assert_eq!(r.total_bytes, 100);
        assert!(!r.top_dirs.iter().any(|d| d.path == root.join("loop")));
        fs::remove_dir(root.join("loop")).ok();
        fs::remove_dir_all(&root).ok();
    }
}

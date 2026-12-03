#[cfg(not(standalone_test))]
use serde::Serialize;
#[path = "cleanup.rs"]
pub(crate) mod cleanup;
#[path = "filesystem.rs"]
mod filesystem;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Instant;

#[derive(Clone)]
#[cfg_attr(not(standalone_test), derive(Serialize))]
#[cfg_attr(not(standalone_test), serde(rename_all = "camelCase"))]
pub struct FileRow {
    pub path: String,
    pub name: String,
    pub bytes: u64,
    pub can_clean: bool,
    pub cleaned: bool,
}

#[derive(Clone)]
#[cfg_attr(not(standalone_test), derive(Serialize))]
#[cfg_attr(not(standalone_test), serde(rename_all = "camelCase"))]
pub struct DirectoryRow {
    pub path: String,
    pub name: String,
    pub bytes: u64,
    pub files: u64,
}

#[derive(Clone)]
#[cfg_attr(not(standalone_test), derive(Serialize))]
#[cfg_attr(not(standalone_test), serde(rename_all = "camelCase"))]
pub struct Opportunity {
    pub path: String,
    pub name: String,
    pub category: String,
    pub bytes: u64,
    pub risk: &'static str,
    pub rationale: &'static str,
    pub consequence: &'static str,
    pub restoration: &'static str,
    pub complete: bool,
    pub cleanable: bool,
    pub cleaned: bool,
}

#[derive(Clone)]
#[cfg_attr(not(standalone_test), derive(Serialize))]
#[cfg_attr(not(standalone_test), serde(rename_all = "camelCase"))]
pub struct ScanSnapshot {
    pub id: u64,
    pub root: String,
    pub mode: &'static str,
    pub status: &'static str,
    pub elapsed_ms: u64,
    pub files: u64,
    pub directories: u64,
    pub bytes: u64,
    pub errors: u64,
    pub skipped_system: u64,
    pub error_samples: Vec<String>,
    pub largest_files: Vec<FileRow>,
    pub largest_directories: Vec<DirectoryRow>,
    pub opportunities: Vec<Opportunity>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Full,
    Quick,
}

#[derive(Clone)]
struct Candidate {
    path: PathBuf,
    category: &'static str,
    risk: &'static str,
    rationale: &'static str,
    consequence: &'static str,
    restoration: &'static str,
    identity: Option<cleanup::Identity>,
}

#[derive(Clone)]
pub struct CleanupTarget {
    pub path: PathBuf,
    pub identity: cleanup::Identity,
    pub bytes: u64,
    pub category: String,
    pub consequence: String,
}

#[derive(Clone)]
pub struct FileCleanupTarget {
    pub path: PathBuf,
    pub name: String,
    pub identity: cleanup::FileIdentity,
}

#[derive(Default)]
struct ScanData {
    files: u64,
    directories: u64,
    bytes: u64,
    errors: u64,
    skipped_system: u64,
    error_samples: Vec<String>,
    largest_files: Vec<FileRow>,
    file_identities: HashMap<String, (PathBuf, cleanup::FileIdentity)>,
    cleaned_files: HashSet<String>,
    direct: HashMap<PathBuf, (u64, u64)>,
    aggregate: HashMap<PathBuf, (u64, u64)>,
    candidates: Vec<Candidate>,
    incomplete_candidates: HashSet<PathBuf>,
    complete_candidates: HashSet<PathBuf>,
    cleaned_candidates: HashSet<PathBuf>,
}

pub struct ScanJob {
    id: u64,
    root: PathBuf,
    mode: Mode,
    started: Instant,
    cancel: AtomicBool,
    finished: AtomicBool,
    data: Mutex<ScanData>,
}

pub fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(local) = text.strip_prefix(r"\\?\") {
        local.to_owned()
    } else {
        text.into_owned()
    }
}

impl ScanJob {
    #[cfg(test)]
    pub fn new(id: u64, root: PathBuf) -> Self {
        Self::with_mode(id, root, Mode::Full)
    }
    pub fn with_mode(id: u64, root: PathBuf, mode: Mode) -> Self {
        Self {
            id,
            root,
            mode,
            started: Instant::now(),
            cancel: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            data: Mutex::new(ScanData::default()),
        }
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }
    pub fn snapshot(&self) -> ScanSnapshot {
        let data = self.data.lock().unwrap();
        let mut largest_directories = data
            .aggregate
            .iter()
            .filter(|(path, _)| path.parent() == Some(self.root.as_path()))
            .map(|(path, &(bytes, files))| directory_row(path, bytes, files))
            .collect::<Vec<_>>();
        largest_directories.sort_unstable_by_key(|row| std::cmp::Reverse(row.bytes));
        largest_directories.truncate(12);
        let mut opportunities = data
            .candidates
            .iter()
            .map(|c| {
                let (bytes, _) = data.aggregate.get(&c.path).copied().unwrap_or_default();
                Opportunity {
                    path: display_path(&c.path),
                    name: c
                        .path
                        .file_name()
                        .unwrap_or(c.path.as_os_str())
                        .to_string_lossy()
                        .into_owned(),
                    category: c.category.into(),
                    bytes,
                    risk: c.risk,
                    rationale: c.rationale,
                    consequence: c.consequence,
                    restoration: c.restoration,
                    complete: data.complete_candidates.contains(&c.path) && self.is_finished(),
                    cleanable: c.category != "Temporary files"
                        && c.identity.is_some()
                        && data.complete_candidates.contains(&c.path)
                        && self.is_finished()
                        && !data.cleaned_candidates.contains(&c.path),
                    cleaned: data.cleaned_candidates.contains(&c.path),
                }
            })
            .collect::<Vec<_>>();
        opportunities.sort_unstable_by_key(|row| std::cmp::Reverse(row.bytes));
        ScanSnapshot {
            id: self.id,
            root: display_path(&self.root),
            mode: if self.mode == Mode::Quick {
                "quick"
            } else {
                "full"
            },
            status: if self.is_finished() {
                if self.cancel.load(Ordering::Relaxed) {
                    "cancelled"
                } else {
                    "complete"
                }
            } else if self.cancel.load(Ordering::Relaxed) {
                "cancelling"
            } else {
                "scanning"
            },
            elapsed_ms: self.started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64,
            files: data.files,
            directories: data.directories,
            bytes: data.bytes,
            errors: data.errors,
            skipped_system: data.skipped_system,
            error_samples: data.error_samples.clone(),
            largest_files: data
                .largest_files
                .iter()
                .map(|row| {
                    let mut row = row.clone();
                    row.can_clean = data.file_identities.contains_key(&row.path)
                        && !data.cleaned_files.contains(&row.path)
                        && self.is_finished();
                    row.cleaned = data.cleaned_files.contains(&row.path);
                    row
                })
                .collect(),
            largest_directories,
            opportunities,
        }
    }
    pub fn children(
        &self,
        path: &Path,
        offset: usize,
        limit: usize,
    ) -> Result<Vec<DirectoryRow>, String> {
        if !self.is_finished() {
            return Err("Wait for the scan to finish before browsing folders".into());
        }
        let data = self.data.lock().map_err(|error| error.to_string())?;
        if path != self.root && !data.aggregate.contains_key(path) {
            return Err("Folder is not in this scan".into());
        }
        let mut rows = data
            .aggregate
            .iter()
            .filter(|(child, _)| child.parent() == Some(path))
            .map(|(child, &(bytes, files))| directory_row(child, bytes, files))
            .collect::<Vec<_>>();
        rows.sort_unstable_by_key(|row| std::cmp::Reverse(row.bytes));
        Ok(rows.into_iter().skip(offset).take(limit.min(100)).collect())
    }

    pub fn files_in_directory(
        &self,
        path: &Path,
        offset: usize,
        limit: usize,
    ) -> Result<Vec<FileRow>, String> {
        if self.mode != Mode::Full || !self.is_finished() {
            return Err("Finish a Full Scan before browsing files".into());
        }
        {
            let data = self.data.lock().map_err(|error| error.to_string())?;
            if path != self.root && !data.aggregate.contains_key(path) {
                return Err("Folder is not in this scan".into());
            }
        }
        let mut files = filesystem::read_dir(path)
            .map_err(|error| error.to_string())?
            .into_iter()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .metadata()
                    .is_ok_and(|meta| meta.is_file() && !meta.is_reparse())
            })
            .collect::<Vec<_>>();
        files.sort_unstable_by_key(|entry| std::cmp::Reverse(entry.bytes));
        let mut rows = Vec::new();
        let mut identities = Vec::new();
        for entry in files.into_iter().skip(offset).take(limit.min(100)) {
            let display = display_path(&entry.path);
            let identity = fs::canonicalize(&entry.path)
                .ok()
                .and_then(|canonical| {
                    cleanup::file_identity(&canonical)
                        .ok()
                        .map(|identity| (canonical, identity))
                })
                .filter(|(_, identity)| identity.bytes == entry.bytes && identity.links == 1);
            let can_clean = identity.is_some();
            if let Some((canonical, identity)) = identity {
                identities.push((display.clone(), canonical, identity));
            }
            rows.push(FileRow {
                path: display,
                name: entry.name,
                bytes: entry.bytes,
                can_clean,
                cleaned: false,
            });
        }
        let mut data = self.data.lock().map_err(|error| error.to_string())?;
        for (display, canonical, identity) in identities {
            data.file_identities.insert(display, (canonical, identity));
        }
        for row in &mut rows {
            row.cleaned = data.cleaned_files.contains(&row.path);
            if row.cleaned {
                row.can_clean = false;
            }
        }
        Ok(rows)
    }

    pub fn candidate_location(&self, display: &str) -> Result<String, String> {
        let data = self.data.lock().map_err(|error| error.to_string())?;
        let item = data
            .candidates
            .iter()
            .find(|item| display_path(&item.path) == display)
            .ok_or("This location is not a scan recommendation")?;
        Ok(display_path(&item.path))
    }

    pub fn cleanup_target(&self, display: &str) -> Result<CleanupTarget, String> {
        if self.mode != Mode::Quick || !self.is_finished() || self.cancel.load(Ordering::Relaxed) {
            return Err("Finish a Quick Scan before cleaning".into());
        }
        let data = self.data.lock().map_err(|error| error.to_string())?;
        let item = data
            .candidates
            .iter()
            .find(|item| display_path(&item.path) == display)
            .ok_or("This path is not a scan recommendation")?;
        if item.category == "Temporary files" || !data.complete_candidates.contains(&item.path) {
            return Err(
                "This recommendation needs manual review or has an incomplete measurement".into(),
            );
        }
        if data.cleaned_candidates.contains(&item.path) {
            return Err("This candidate was already recycled".into());
        }
        let identity = item
            .identity
            .ok_or("The target's identity could not be verified")?;
        let bytes = data
            .aggregate
            .get(&item.path)
            .ok_or("The target was not scanned")?
            .0;
        Ok(CleanupTarget {
            path: item.path.clone(),
            identity,
            bytes,
            category: item.category.into(),
            consequence: item.consequence.into(),
        })
    }

    pub fn mark_recycled(&self, path: &Path) {
        if let Ok(mut data) = self.data.lock() {
            data.cleaned_candidates.insert(path.to_path_buf());
        }
    }

    pub fn file_cleanup_target(&self, display: &str) -> Result<FileCleanupTarget, String> {
        if self.mode != Mode::Full || !self.is_finished() || self.cancel.load(Ordering::Relaxed) {
            return Err("Finish a Full Scan before selecting a file".into());
        }
        let data = self.data.lock().map_err(|error| error.to_string())?;
        if data.cleaned_files.contains(display) {
            return Err("This file was already cleaned".into());
        }
        let (path, identity) = data
            .file_identities
            .get(display)
            .ok_or("This file is not an eligible scan result")?;
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        Ok(FileCleanupTarget {
            path: path.clone(),
            name,
            identity: *identity,
        })
    }

    pub fn mark_file_cleaned(&self, display: &str) {
        if let Ok(mut data) = self.data.lock() {
            data.cleaned_files.insert(display.to_owned());
        }
    }
}

fn directory_row(path: &Path, bytes: u64, files: u64) -> DirectoryRow {
    DirectoryRow {
        path: display_path(path),
        name: path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned(),
        bytes,
        files,
    }
}

pub fn validate_root(path: &Path) -> Result<PathBuf, String> {
    let metadata = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if !metadata.is_dir() || is_reparse_point(&metadata) {
        return Err("Select a real directory, not a file or reparse point".into());
    }
    fs::canonicalize(path).map_err(|error| error.to_string())
}

#[cfg(windows)]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x400 != 0
}
#[cfg(not(windows))]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

fn is_drive_root(path: &Path) -> bool {
    let text = display_path(path);
    let bytes = text.as_bytes();
    bytes.len() == 3 && bytes[1] == b':' && bytes[2] == b'\\'
}
fn protected_system_directory(root: &Path, child: &Path) -> bool {
    if child.parent() != Some(root) {
        return false;
    }
    let name = child
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    matches!(
        name.as_str(),
        "windows"
            | "program files"
            | "program files (x86)"
            | "programdata"
            | "recovery"
            | "system volume information"
            | "$recycle.bin"
            | "perflogs"
            | "config.msi"
    )
}
fn candidate(
    path: PathBuf,
    category: &'static str,
    risk: &'static str,
    rationale: &'static str,
    consequence: &'static str,
    restoration: &'static str,
) -> Candidate {
    let identity = cleanup::identity(&path).ok();
    Candidate {
        path,
        category,
        risk,
        rationale,
        consequence,
        restoration,
        identity,
    }
}

fn quick_candidates(root: &Path, cancel: &AtomicBool) -> Vec<Candidate> {
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.to_path_buf());
    let home = fs::canonicalize(home).unwrap_or_else(|_| root.to_path_buf());
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .and_then(|path| fs::canonicalize(path).ok())
        .unwrap_or_else(|| home.join("AppData/Local"));
    let mut found = Vec::new();
    for (path, category, risk, rationale, consequence, restoration) in [
        (
            local.join("npm-cache"),
            "npm cache",
            "Low",
            "Known npm download cache location",
            "Packages will be downloaded again when needed",
            "npm will fetch required packages again",
        ),
        (
            local.join("pip/Cache"),
            "pip cache",
            "Low",
            "Known pip download cache location",
            "Packages will be downloaded again when needed",
            "pip will fetch required packages again",
        ),
        (
            home.join(".cargo/registry/cache"),
            "Cargo cache",
            "Low",
            "Cargo's downloaded crate archives",
            "Crates will be downloaded again when needed",
            "Cargo will fetch required crates again",
        ),
        (
            local.join("Temp"),
            "Temporary files",
            "Review",
            "Current user's Windows temporary directory",
            "Active applications may still need some files",
            "No reliable automatic restoration",
        ),
    ] {
        if path.starts_with(root) && path.is_dir() {
            found.push(candidate(
                path,
                category,
                risk,
                rationale,
                consequence,
                restoration,
            ));
        }
    }
    let search_root = if is_drive_root(root) && home.starts_with(root) {
        home
    } else {
        root.to_path_buf()
    };
    let mut queue = VecDeque::from([(search_root, 0usize)]);
    let mut visited = 0usize;
    while let Some((dir, depth)) = queue.pop_front() {
        if cancel.load(Ordering::Relaxed) || visited >= 20_000 || found.len() >= 256 {
            break;
        }
        visited += 1;
        let js = dir.join("package.json").is_file();
        let rust = dir.join("Cargo.toml").is_file();
        let php = dir.join("composer.json").is_file();
        let python = dir.join("pyproject.toml").is_file() || dir.join("requirements.txt").is_file();
        for (enabled, name, category, restoration) in [
            (
                js,
                "node_modules",
                "JavaScript dependencies",
                "Reinstall dependencies using this project's lockfile",
            ),
            (
                js,
                ".next",
                "Next.js build cache",
                "Run the project's build command",
            ),
            (
                rust,
                "target",
                "Rust build output",
                "Rebuild this Rust project",
            ),
            (
                php,
                "vendor",
                "Composer dependencies",
                "Reinstall dependencies from composer.lock",
            ),
            (
                python,
                ".venv",
                "Python virtual environment",
                "Recreate from project dependencies",
            ),
        ] {
            if enabled && dir.join(name).is_dir() {
                found.push(candidate(
                    dir.join(name),
                    category,
                    "Review",
                    "Generated directory verified by adjacent project manifest",
                    "A build or dependency install may be needed again",
                    restoration,
                ));
            }
        }
        if depth >= 5 {
            continue;
        }
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if matches!(
                    name.as_str(),
                    "appdata"
                        | "node_modules"
                        | "vendor"
                        | "target"
                        | ".git"
                        | ".next"
                        | ".venv"
                        | "windows"
                        | "program files"
                        | "program files (x86)"
                ) {
                    continue;
                }
                if let Ok(meta) = fs::symlink_metadata(&path) {
                    if meta.is_dir() && !is_reparse_point(&meta) {
                        queue.push_back((path, depth + 1));
                    }
                }
            }
        }
    }
    found.retain(|item| {
        item.path.starts_with(root)
            && fs::symlink_metadata(&item.path)
                .is_ok_and(|meta| meta.is_dir() && !is_reparse_point(&meta))
    });
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found.dedup_by(|a, b| a.path == b.path);
    let mut unique = Vec::<Candidate>::new();
    for item in found {
        if !unique
            .iter()
            .any(|existing| item.path.starts_with(&existing.path))
        {
            unique.push(item);
        }
    }
    unique
}

struct Queue {
    paths: VecDeque<PathBuf>,
    pending: usize,
}
pub fn run(job: Arc<ScanJob>) {
    let roots = if job.mode == Mode::Quick {
        let candidates = quick_candidates(&job.root, &job.cancel);
        let paths = candidates
            .iter()
            .map(|item| item.path.clone())
            .collect::<Vec<_>>();
        job.data.lock().unwrap().candidates = candidates;
        paths
    } else {
        vec![job.root.clone()]
    };
    let queue = Arc::new((
        Mutex::new(Queue {
            pending: roots.len(),
            paths: roots.into(),
        }),
        Condvar::new(),
    ));
    let workers = thread::available_parallelism()
        .map_or(2, |n| n.get())
        .clamp(2, 8);
    thread::scope(|scope| {
        for _ in 0..workers {
            let queue = Arc::clone(&queue);
            let job = Arc::clone(&job);
            scope.spawn(move || loop {
                let path = {
                    let (lock, wake) = &*queue;
                    let mut state = lock.lock().unwrap();
                    loop {
                        if job.cancel.load(Ordering::Relaxed) || state.pending == 0 {
                            return;
                        }
                        if let Some(path) = state.paths.pop_front() {
                            break path;
                        }
                        state = wake.wait(state).unwrap();
                    }
                };
                let (mut bytes, mut files, mut errors, mut skipped) = (0u64, 0u64, 0u64, 0u64);
                let mut samples = Vec::new();
                let mut top = Vec::<FileRow>::new();
                let mut children = Vec::new();
                match filesystem::read_dir(&path) {
                    Ok(entries) => {
                        for entry in entries {
                            if job.cancel.load(Ordering::Relaxed) {
                                break;
                            }
                            match entry {
                                Ok(entry) => {
                                    let child = entry.path();
                                    match entry.metadata() {
                                        Ok(meta) if meta.is_reparse() => {}
                                        Ok(meta) if meta.is_dir() => {
                                            if job.mode == Mode::Full
                                                && is_drive_root(&job.root)
                                                && protected_system_directory(&job.root, &child)
                                            {
                                                skipped += 1;
                                            } else {
                                                children.push(child);
                                            }
                                        }
                                        Ok(meta) if meta.is_file() => {
                                            files += 1;
                                            bytes = bytes.saturating_add(meta.len());
                                            if top.len() < 20
                                                || meta.len()
                                                    > top.last().map_or(0, |row| row.bytes)
                                            {
                                                top.push(FileRow {
                                                    path: display_path(&child),
                                                    name: entry
                                                        .file_name()
                                                        .to_string_lossy()
                                                        .into_owned(),
                                                    bytes: meta.len(),
                                                    can_clean: false,
                                                    cleaned: false,
                                                });
                                                top.sort_unstable_by_key(|row| {
                                                    std::cmp::Reverse(row.bytes)
                                                });
                                                top.truncate(20);
                                            }
                                        }
                                        Ok(_) => {}
                                        Err(error) => {
                                            errors += 1;
                                            if samples.len() < 8 {
                                                samples.push(format!(
                                                    "{}: {error}",
                                                    display_path(&child)
                                                ));
                                            }
                                        }
                                    }
                                }
                                Err(error) => {
                                    errors += 1;
                                    if samples.len() < 8 {
                                        samples.push(format!("{}: {error}", display_path(&path)));
                                    }
                                }
                            }
                        }
                    }
                    Err(error) => {
                        errors += 1;
                        samples.push(format!("{}: {error}", display_path(&path)));
                    }
                }
                {
                    let mut data = job.data.lock().unwrap();
                    data.directories += 1;
                    data.files += files;
                    data.bytes = data.bytes.saturating_add(bytes);
                    data.errors += errors;
                    data.skipped_system += skipped;
                    if errors > 0 {
                        let affected = data
                            .candidates
                            .iter()
                            .filter(|item| path.starts_with(&item.path))
                            .map(|item| item.path.clone())
                            .collect::<Vec<_>>();
                        data.incomplete_candidates.extend(affected);
                    }
                    data.direct.insert(path.clone(), (bytes, files));
                    for sample in samples {
                        if data.error_samples.len() < 8 {
                            data.error_samples.push(sample);
                        }
                    }
                    data.largest_files.extend(top);
                    data.largest_files
                        .sort_unstable_by_key(|row| std::cmp::Reverse(row.bytes));
                    data.largest_files.truncate(20);
                }
                let (lock, wake) = &*queue;
                let mut state = lock.lock().unwrap();
                state.pending += children.len();
                state.paths.extend(children);
                state.pending -= 1;
                wake.notify_all();
            });
        }
    });
    let mut data = job.data.lock().unwrap();
    let mut paths = data.direct.keys().cloned().collect::<Vec<_>>();
    paths.sort_unstable_by_key(|path| std::cmp::Reverse(path.components().count()));
    data.aggregate = std::mem::take(&mut data.direct);
    for path in paths {
        let (bytes, files) = data.aggregate.get(&path).copied().unwrap_or_default();
        if let Some(parent) = path.parent() {
            let total = data.aggregate.entry(parent.to_path_buf()).or_default();
            total.0 = total.0.saturating_add(bytes);
            total.1 += files;
        }
    }
    if !job.cancel.load(Ordering::Relaxed) {
        data.complete_candidates = data
            .candidates
            .iter()
            .filter(|item| !data.incomplete_candidates.contains(&item.path))
            .map(|item| item.path.clone())
            .collect();
        if job.mode == Mode::Full {
            let files = data
                .largest_files
                .iter()
                .map(|row| (row.path.clone(), row.bytes))
                .collect::<Vec<_>>();
            for (display, bytes) in files {
                if let Ok(path) = fs::canonicalize(&display) {
                    if let Ok(identity) = cleanup::file_identity(&path) {
                        if identity.bytes == bytes && identity.links == 1 {
                            data.file_identities.insert(display, (path, identity));
                        }
                    }
                }
            }
        }
    }
    drop(data);
    job.finished.store(true, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    fn fixture() -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "devsweep-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }
    #[test]
    fn aggregates_nested_fixture_and_browses_children() {
        let root = fixture();
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("a/one"), b"123").unwrap();
        fs::write(root.join("a/b/two"), b"12345").unwrap();
        let job = Arc::new(ScanJob::new(1, validate_root(&root).unwrap()));
        run(Arc::clone(&job));
        let snapshot = job.snapshot();
        assert_eq!(
            (
                snapshot.files,
                snapshot.directories,
                snapshot.bytes,
                snapshot.errors
            ),
            (2, 3, 8, 0)
        );
        assert_eq!(snapshot.largest_directories[0].bytes, 8);
        assert_eq!(snapshot.largest_files[0].bytes, 5);
        assert_eq!(job.children(&job.root, 0, 100).unwrap()[0].name, "a");
        let files = job.files_in_directory(&job.root.join("a"), 0, 100).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].bytes, 3);
        assert!(files[0].can_clean);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn rejects_file_as_root() {
        let root = fixture();
        let file = root.join("file");
        fs::write(&file, b"test").unwrap();
        assert!(validate_root(&file).is_err());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn pre_cancelled_scan_is_safe() {
        let job = Arc::new(ScanJob::new(
            2,
            validate_root(&std::env::temp_dir()).unwrap(),
        ));
        job.cancel();
        run(Arc::clone(&job));
        assert_eq!(job.snapshot().status, "cancelled");
    }
    #[test]
    fn reports_unreadable_directory() {
        let missing = fixture().join("missing");
        let job = Arc::new(ScanJob::new(3, missing.clone()));
        run(Arc::clone(&job));
        assert_eq!(job.snapshot().errors, 1);
        assert_eq!(job.snapshot().error_samples.len(), 1);
        fs::remove_dir_all(missing.parent().unwrap()).unwrap();
    }
    #[test]
    fn display_path_removes_windows_prefix() {
        assert_eq!(
            display_path(Path::new(r"\\?\C:\Users\young")),
            r"C:\Users\young"
        );
    }
    #[test]
    fn quick_scan_requires_manifest_for_project_artifacts() {
        let root = fixture();
        fs::create_dir_all(root.join("project/node_modules")).unwrap();
        assert!(quick_candidates(&root, &AtomicBool::new(false))
            .iter()
            .all(|item| !item.path.ends_with("node_modules")));
        fs::write(root.join("project/package.json"), b"{}").unwrap();
        assert!(quick_candidates(&root, &AtomicBool::new(false))
            .iter()
            .any(|item| item.path.ends_with("node_modules")));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn quick_scan_measures_only_verified_artifacts() {
        let root = fixture();
        fs::create_dir_all(root.join("project/node_modules/package")).unwrap();
        fs::create_dir_all(root.join("other/node_modules")).unwrap();
        fs::write(root.join("project/package.json"), b"{}").unwrap();
        fs::write(root.join("project/node_modules/package/file"), b"12345").unwrap();
        fs::write(root.join("other/node_modules/file"), b"123456789").unwrap();
        let job = Arc::new(ScanJob::with_mode(
            4,
            validate_root(&root).unwrap(),
            Mode::Quick,
        ));
        run(Arc::clone(&job));
        let snapshot = job.snapshot();
        assert_eq!(snapshot.opportunities.len(), 1);
        assert_eq!(snapshot.opportunities[0].bytes, 5);
        assert!(snapshot.opportunities[0].complete);
        assert_eq!(snapshot.bytes, 5);
        assert!(job
            .candidate_location(&snapshot.opportunities[0].path)
            .is_ok());
        assert!(job.candidate_location("C:\\Windows").is_err());
        assert!(job.cleanup_target(&snapshot.opportunities[0].path).is_ok());
        assert!(job.cleanup_target("C:\\Windows").is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "set DEVSWEEP_BENCH_PATH to an existing directory"]
    fn benchmark_selected_directory() {
        let path = std::env::var_os("DEVSWEEP_BENCH_PATH").expect("benchmark path");
        let root = validate_root(Path::new(&path)).unwrap();
        let job = Arc::new(ScanJob::new(99, root));
        run(Arc::clone(&job));
        let result = job.snapshot();
        eprintln!(
            "entries={} elapsed_ms={} errors={}",
            result.files + result.directories,
            result.elapsed_ms,
            result.errors
        );
    }
}

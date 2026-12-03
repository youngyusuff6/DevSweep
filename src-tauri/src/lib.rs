mod platform;
mod scanner;

use scanner::{DirectoryRow, Mode, ScanJob, ScanSnapshot};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{Emitter, State};

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct CleanupStage {
    path: String,
    stage: &'static str,
}

fn emit_cleanup_stage(app: &tauri::AppHandle, path: &str, stage: &'static str) {
    let _ = app.emit(
        "cleanup-stage",
        CleanupStage {
            path: path.to_owned(),
            stage,
        },
    );
}

struct AppState {
    next_id: AtomicU64,
    current: Mutex<Option<Arc<ScanJob>>>,
    next_preview: AtomicU64,
    file_prepared: Mutex<Option<PreparedFile>>,
    cleanup_running: std::sync::atomic::AtomicBool,
}

struct PreparedFile {
    token: u64,
    scan_id: u64,
    target: scanner::FileCleanupTarget,
    permanent: bool,
    expires: std::time::Instant,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct FilePreview {
    token: u64,
    path: String,
    name: String,
    logical_bytes: u64,
    permanent: bool,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct CleanupResult {
    path: String,
    free_before: Option<u64>,
    free_after: Option<u64>,
    actual_free_change: Option<i64>,
}

#[tauri::command]
fn list_drives() -> Vec<platform::DriveInfo> {
    platform::drives()
}

#[tauri::command]
fn start_scan(state: State<'_, AppState>, path: String) -> Result<ScanSnapshot, String> {
    start_scan_with_mode(state, path, Mode::Full)
}

#[tauri::command]
fn start_quick_scan(state: State<'_, AppState>, path: String) -> Result<ScanSnapshot, String> {
    start_scan_with_mode(state, path, Mode::Quick)
}

fn start_scan_with_mode(
    state: State<'_, AppState>,
    path: String,
    mode: Mode,
) -> Result<ScanSnapshot, String> {
    if state.cleanup_running.load(Ordering::Acquire) {
        return Err("Wait for the current cleanup to finish".into());
    }
    let root = scanner::validate_root(Path::new(&path))?;
    let mut current = state.current.lock().map_err(|error| error.to_string())?;
    if state.cleanup_running.load(Ordering::Acquire) {
        return Err("Wait for the current cleanup to finish".into());
    }
    if current.as_ref().is_some_and(|job| !job.is_finished()) {
        return Err("A scan is already running. Cancel it before starting another.".into());
    }
    let id = state.next_id.fetch_add(1, Ordering::Relaxed);
    let job = Arc::new(ScanJob::with_mode(id, root, mode));
    let snapshot = job.snapshot();
    *current = Some(Arc::clone(&job));
    *state
        .file_prepared
        .lock()
        .map_err(|error| error.to_string())? = None;
    std::thread::spawn(move || scanner::run(job));
    Ok(snapshot)
}

#[tauri::command]
fn list_directories(
    state: State<'_, AppState>,
    scan_id: u64,
    path: String,
    offset: usize,
    limit: usize,
) -> Result<Vec<DirectoryRow>, String> {
    let current = state.current.lock().map_err(|error| error.to_string())?;
    let job = current.as_ref().ok_or("No scan is available")?;
    if job.snapshot().id != scan_id {
        return Err("This scan has been replaced".into());
    }
    let canonical = scanner::validate_root(Path::new(&path))?;
    job.children(&canonical, offset, limit)
}

#[tauri::command]
async fn list_files(
    state: State<'_, AppState>,
    scan_id: u64,
    path: String,
    offset: usize,
    limit: usize,
) -> Result<Vec<scanner::FileRow>, String> {
    let job = {
        let current = state.current.lock().map_err(|error| error.to_string())?;
        let job = current.as_ref().ok_or("No scan is available")?;
        if job.snapshot().id != scan_id {
            return Err("This scan has been replaced".into());
        }
        Arc::clone(job)
    };
    let canonical = scanner::validate_root(Path::new(&path))?;
    tauri::async_runtime::spawn_blocking(move || job.files_in_directory(&canonical, offset, limit))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
fn open_opportunity(state: State<'_, AppState>, scan_id: u64, path: String) -> Result<(), String> {
    let current = state.current.lock().map_err(|error| error.to_string())?;
    let job = current.as_ref().ok_or("No scan is available")?;
    if job.snapshot().id != scan_id {
        return Err("This scan has been replaced".into());
    }
    let location = job.candidate_location(&path)?;
    std::process::Command::new("explorer.exe")
        .arg(location)
        .spawn()
        .map_err(|error| error.to_string())?;
    Ok(())
}

#[tauri::command]
async fn recycle_candidate(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    scan_id: u64,
    path: String,
) -> Result<CleanupResult, String> {
    if state.cleanup_running.swap(true, Ordering::AcqRel) {
        return Err("Cleanup is already running".into());
    }
    let outcome = async {
        let job = {
            let current = state.current.lock().map_err(|error| error.to_string())?;
            let job = current.as_ref().ok_or("No Quick Scan is available")?;
            if job.snapshot().id != scan_id {
                return Err("The scan changed before cleanup".into());
            }
            Arc::clone(job)
        };
        let target = job.cleanup_target(&path)?;
        let before = platform::free_space_for(&target.path);
        let path = target.path.clone();
        let display = scanner::display_path(&path);
        tauri::async_runtime::spawn_blocking(move || {
            scanner::cleanup::validate_target_identity(&target.path, target.identity)?;
            scanner::cleanup::confirm_recycle_folder(
                &target.path,
                &target.category,
                target.bytes,
                &target.consequence,
            )?;
            emit_cleanup_stage(&app, &display, "checking");
            scanner::cleanup::validate_target(&target.path, target.identity, &target.category)?;
            emit_cleanup_stage(&app, &display, "removing");
            scanner::cleanup::move_to_recycle_bin(&target.path)
        })
        .await
        .map_err(|error| error.to_string())??;
        job.mark_recycled(&path);
        let after = platform::free_space_for(&path);
        let actual_free_change = before.zip(after).map(|(before, after)| {
            (i128::from(after) - i128::from(before))
                .clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
        });
        Ok(CleanupResult {
            path: scanner::display_path(&path),
            free_before: before,
            free_after: after,
            actual_free_change,
        })
    }
    .await;
    state.cleanup_running.store(false, Ordering::Release);
    outcome
}

#[tauri::command]
async fn preview_file_cleanup(
    state: State<'_, AppState>,
    scan_id: u64,
    path: String,
    permanent: bool,
) -> Result<FilePreview, String> {
    if state.cleanup_running.load(Ordering::Acquire) {
        return Err("Cleanup is already running".into());
    }
    let job = {
        let current = state.current.lock().map_err(|error| error.to_string())?;
        let job = current.as_ref().ok_or("No Full Scan is available")?;
        if job.snapshot().id != scan_id {
            return Err("This scan has been replaced".into());
        }
        Arc::clone(job)
    };
    let target = job.file_cleanup_target(&path)?;
    let check = target.clone();
    tauri::async_runtime::spawn_blocking(move || {
        scanner::cleanup::validate_file_target(&check.path, check.identity)
    })
    .await
    .map_err(|error| error.to_string())??;
    {
        let current = state.current.lock().map_err(|error| error.to_string())?;
        if current
            .as_ref()
            .is_none_or(|current| !Arc::ptr_eq(current, &job))
        {
            return Err("The scan changed during preview".into());
        }
    }
    let token = state.next_preview.fetch_add(1, Ordering::Relaxed);
    let preview = FilePreview {
        token,
        path: scanner::display_path(&target.path),
        name: target.name.clone(),
        logical_bytes: target.identity.bytes,
        permanent,
    };
    *state
        .file_prepared
        .lock()
        .map_err(|error| error.to_string())? = Some(PreparedFile {
        token,
        scan_id,
        target,
        permanent,
        expires: std::time::Instant::now() + std::time::Duration::from_secs(120),
    });
    Ok(preview)
}

#[tauri::command]
async fn execute_file_cleanup(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    token: u64,
    typed_name: String,
) -> Result<CleanupResult, String> {
    if state.cleanup_running.swap(true, Ordering::AcqRel) {
        return Err("Cleanup is already running".into());
    }
    let outcome = async {
        let prepared = state
            .file_prepared
            .lock()
            .map_err(|error| error.to_string())?
            .take()
            .ok_or("File preview has expired or was already used")?;
        if prepared.token != token || prepared.expires < std::time::Instant::now() {
            return Err("File preview has expired or changed".into());
        }
        if prepared.permanent && typed_name != prepared.target.name {
            return Err("Type the exact file name before permanent deletion".into());
        }
        let job = {
            let current = state.current.lock().map_err(|error| error.to_string())?;
            let job = current.as_ref().ok_or("No Full Scan is available")?;
            if job.snapshot().id != prepared.scan_id {
                return Err("The scan changed after preview".into());
            }
            Arc::clone(job)
        };
        let before = platform::free_space_for(&prepared.target.path);
        let target = prepared.target;
        let path = target.path.clone();
        let display = scanner::display_path(&path);
        let permanent = prepared.permanent;
        let event_path = display.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if permanent {
                scanner::cleanup::confirm_permanent_file(&target.path)?;
                emit_cleanup_stage(&app, &event_path, "removing");
                scanner::cleanup::delete_file_permanently(&target.path, target.identity)
            } else {
                scanner::cleanup::confirm_recycle(&target.path)?;
                emit_cleanup_stage(&app, &event_path, "checking");
                scanner::cleanup::validate_file_target(&target.path, target.identity)?;
                emit_cleanup_stage(&app, &event_path, "removing");
                scanner::cleanup::move_to_recycle_bin(&target.path)
            }
        })
        .await
        .map_err(|error| error.to_string())??;
        job.mark_file_cleaned(&display);
        let after = platform::free_space_for(&path);
        let actual_free_change = before.zip(after).map(|(before, after)| {
            (i128::from(after) - i128::from(before))
                .clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
        });
        Ok(CleanupResult {
            path: display,
            free_before: before,
            free_after: after,
            actual_free_change,
        })
    }
    .await;
    state.cleanup_running.store(false, Ordering::Release);
    outcome
}

#[tauri::command]
fn get_scan(state: State<'_, AppState>) -> Option<ScanSnapshot> {
    state
        .current
        .lock()
        .ok()?
        .as_ref()
        .map(|job| job.snapshot())
}

#[tauri::command]
fn cancel_scan(state: State<'_, AppState>) -> Result<(), String> {
    if let Some(job) = state
        .current
        .lock()
        .map_err(|error| error.to_string())?
        .as_ref()
    {
        job.cancel();
    }
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .manage(AppState {
            next_id: AtomicU64::new(1),
            current: Mutex::new(None),
            next_preview: AtomicU64::new(1),
            file_prepared: Mutex::new(None),
            cleanup_running: std::sync::atomic::AtomicBool::new(false),
        })
        .invoke_handler(tauri::generate_handler![
            list_drives,
            start_scan,
            start_quick_scan,
            list_directories,
            list_files,
            open_opportunity,
            recycle_candidate,
            preview_file_cleanup,
            execute_file_cleanup,
            get_scan,
            cancel_scan
        ])
        .run(tauri::generate_context!())
        .expect("failed to start DevSweep");
}

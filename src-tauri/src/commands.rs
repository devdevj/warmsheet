pub use crate::assets::{import_disk_batch_with_progress, ImportProgressEvent};
use crate::assets::{
    cleanup_unsaved_session_assets, compute_relative_path, expand_import_paths,
    refresh_source_links, relink_folder_batch, relink_single_frame,
    relocate_assets_for_project_save, strip_windows_verbatim_prefix, RelinkReport,
};
use crate::catalog::{
    create_catalog_package_at, db_path, delete_sheet as catalog_delete_sheet,
    ensure_library_structure, get_catalog_info_with_config, get_facets as catalog_get_facets,
    has_managed_sheet_entry, import_wsheet_file, is_path_inside_sheets_dir, open_catalog_db,
    open_catalog_package_at, query_sheets as catalog_query_sheets, remove_recent_library,
    rescan_library, resolve_managed_sheet_path, resolve_startup_catalog_status,
    strip_trailing_separators_str, thumb_path_for_sheet, upsert_sheet, CatalogFacets,
    CatalogFilter, CatalogInfo, CatalogSheetEntry, RescanReport, StartupCatalogStatus,
    DEFAULT_CATALOG_PACKAGE_NAME,
};
use crate::exporter::{
    detect_roll_burn_bleed as detect_roll_burn_bleed_impl, export_contact_sheet_with_progress,
    render_catalog_thumbnail, ExportRequest, ExportResult, RollBurnDetection,
};
use crate::model::{FrameItem, WarmscanManifest, WsheetProject};
use crate::presets::{all_presets, find_preset, load_custom_presets, save_custom_presets, FilmStockPreset};
use crate::server::WARMSCAN_BIND_ADDR;
use crate::AppState;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

pub const CUSTOM_EDITORS_FILENAME: &str = "custom_editors.json";
pub const MAX_CUSTOM_EDITORS: usize = 6;
const MISSING_SOURCE_FILE_ERROR: &str =
    "원본 파일을 찾을 수 없습니다. 먼저 파일 다시 연결(Relink)을 진행해 주세요.";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExternalEditorApp {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub is_custom: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReceiverStatus {
    pub listening: bool,
    pub endpoint: String,
    pub version: String,
}

#[tauri::command]
pub fn get_film_presets(state: State<'_, Arc<AppState>>) -> Vec<FilmStockPreset> {
    all_presets(Some(&state.app_config_dir))
}

#[tauri::command]
pub fn save_custom_film_preset(
    state: State<'_, Arc<AppState>>,
    mut preset: FilmStockPreset,
) -> Result<Vec<FilmStockPreset>, String> {
    preset.is_custom = true;
    let mut custom = load_custom_presets(&state.app_config_dir);
    if let Some(existing) = custom.iter_mut().find(|p| p.id == preset.id) {
        *existing = preset;
    } else {
        custom.push(preset);
    }
    save_custom_presets(&state.app_config_dir, &custom)?;
    Ok(all_presets(Some(&state.app_config_dir)))
}

#[tauri::command]
pub fn delete_custom_film_preset(
    state: State<'_, Arc<AppState>>,
    preset_id: String,
) -> Result<Vec<FilmStockPreset>, String> {
    let mut custom = load_custom_presets(&state.app_config_dir);
    custom.retain(|p| p.id != preset_id);
    save_custom_presets(&state.app_config_dir, &custom)?;
    Ok(all_presets(Some(&state.app_config_dir)))
}

#[tauri::command]
pub fn get_project(state: State<'_, Arc<AppState>>) -> Result<WsheetProject, String> {
    let mut proj = state
        .project
        .lock()
        .map_err(|_| "Project lock poisoned".to_string())?;
    refresh_source_links(&mut proj);
    proj.recompute_stats();
    Ok(proj.clone())
}

fn apply_project_update_locked(
    current: &mut WsheetProject,
    unacked_live_frame_ids: &mut Vec<String>,
    mut incoming: WsheetProject,
) -> WsheetProject {
    let incoming_ids: HashSet<String> = incoming.frames.iter().map(|f| f.id.clone()).collect();

    // Remove live frame IDs acknowledged by the frontend snapshot
    unacked_live_frame_ids.retain(|id| !incoming_ids.contains(id));

    // Preserve unacknowledged live frames that arrived after the frontend took its snapshot
    if !unacked_live_frame_ids.is_empty() {
        let unacked_set: HashSet<&str> =
            unacked_live_frame_ids.iter().map(String::as_str).collect();
        let mut preserved_ids: HashSet<String> = HashSet::new();
        for existing_frame in &current.frames {
            if unacked_set.contains(existing_frame.id.as_str())
                && !incoming_ids.contains(&existing_frame.id)
            {
                preserved_ids.insert(existing_frame.id.clone());
                incoming.frames.push(existing_frame.clone());
            }
        }
        unacked_live_frame_ids.retain(|id| preserved_ids.contains(id));
    }

    incoming.recompute_stats();
    *current = incoming.clone();
    incoming
}

#[tauri::command]
pub fn update_project(
    state: State<'_, Arc<AppState>>,
    project: WsheetProject,
) -> Result<WsheetProject, String> {
    let mut guard = state
        .project
        .lock()
        .map_err(|_| "Project lock poisoned".to_string())?;
    let mut unacked = state
        .unacked_live_frame_ids
        .lock()
        .map_err(|_| "Unacked live frame lock poisoned".to_string())?;
    Ok(apply_project_update_locked(&mut guard, &mut unacked, project))
}

#[tauri::command]
pub fn new_project(state: State<'_, Arc<AppState>>) -> Result<WsheetProject, String> {
    let fresh = WsheetProject::default();
    {
        let mut guard = state
            .project
            .lock()
            .map_err(|_| "Project lock poisoned".to_string())?;
        if let Ok(mut unacked) = state.unacked_live_frame_ids.lock() {
            unacked.clear();
        }
        *guard = fresh.clone();
    }
    cleanup_unsaved_session_assets(&state.cache_root_dir);
    Ok(fresh)
}

fn merge_imported_frames(proj: &mut WsheetProject, imported: Vec<FrameItem>) {
    for item in imported {
        if let Some(existing) = proj.frames.iter_mut().find(|f| f.id == item.id) {
            existing.original_filename = item.original_filename;
            existing.source_rel_path = item.source_rel_path;
            existing.source_abs_path = item.source_abs_path;
            existing.cached_preview_path = item.cached_preview_path;
            existing.cached_source_path = item.cached_source_path;
            existing.source_missing = item.source_missing;
            existing.is_live_ingested = item.is_live_ingested;
            existing.width = item.width;
            existing.height = item.height;
            if existing.frame_number.trim().is_empty() {
                existing.frame_number = item.frame_number;
            }
        } else {
            proj.frames.push(item);
        }
    }
    proj.recompute_stats();
}

#[tauri::command]
pub async fn import_images(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    paths: Vec<String>,
) -> Result<WsheetProject, String> {
    let (project_path, start_idx) = {
        let proj = state
            .project
            .lock()
            .map_err(|_| "Project lock poisoned".to_string())?;
        (proj.project_path.clone().map(PathBuf::from), proj.frames.len())
    };
    let cache_root = state.cache_root_dir.clone();

    let imported = tokio::task::spawn_blocking(move || {
        let expanded = expand_import_paths(&paths);
        import_disk_batch_with_progress(
            &expanded,
            project_path.as_deref(),
            &cache_root,
            start_idx,
            |evt| {
                let _ = app.emit("warmsheet://import-progress", evt);
            },
        )
    })
    .await
    .map_err(|e| format!("Import worker error: {e}"))??;

    let mut proj = state
        .project
        .lock()
        .map_err(|_| "Project lock poisoned".to_string())?;
    merge_imported_frames(&mut proj, imported);
    Ok(proj.clone())
}

fn is_catalog_ready(state: &Arc<AppState>) -> bool {
    state
        .catalog_ready
        .lock()
        .map(|g| *g)
        .unwrap_or(false)
}

fn set_catalog_ready(state: &Arc<AppState>, ready: bool) {
    if let Ok(mut guard) = state.catalog_ready.lock() {
        *guard = ready;
    }
}

fn current_library_dir(state: &Arc<AppState>) -> Result<PathBuf, String> {
    state
        .library_dir
        .lock()
        .map(|g| g.clone())
        .map_err(|_| "Library dir lock poisoned".to_string())
}

fn should_skip_external_save_catalog_overwrite(
    conn: &rusqlite::Connection,
    lib_dir: &Path,
    project_id: &str,
    wsheet_path: &Path,
) -> bool {
    !is_path_inside_sheets_dir(lib_dir, wsheet_path)
        && has_managed_sheet_entry(conn, lib_dir, project_id)
}

fn index_saved_project_in_catalog(
    state: &Arc<AppState>,
    project: &WsheetProject,
    wsheet_path: &Path,
) {
    if !is_catalog_ready(state) {
        return;
    }
    if let Ok(lib_dir) = current_library_dir(state) {
        if ensure_library_structure(&lib_dir).is_ok() {
            if let Ok(mut conn) = open_catalog_db(&lib_dir) {
                if should_skip_external_save_catalog_overwrite(
                    &conn,
                    &lib_dir,
                    &project.id,
                    wsheet_path,
                ) {
                    return;
                }
                let presets = all_presets(Some(&state.app_config_dir));
                let preset = find_preset(&presets, &project.film_stock_id);
                let thumb_out = thumb_path_for_sheet(&lib_dir, &project.id);
                let thumb_str = render_catalog_thumbnail(project, &preset, &thumb_out).ok();
                let _ = upsert_sheet(&mut conn, project, wsheet_path, thumb_str.as_deref());
            }
        }
    }
}

#[tauri::command]
pub async fn save_wsheet_project(
    state: State<'_, Arc<AppState>>,
    path: String,
    mut project: WsheetProject,
) -> Result<WsheetProject, String> {
    let state_arc = Arc::clone(&state);
    let saved = tokio::task::spawn_blocking(move || {
        let target = PathBuf::from(&path);
        if let Some(parent) = target.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed creating target directory: {e}"))?;
            }
        }
        relocate_assets_for_project_save(&mut project, &target)?;
        project.recompute_stats();
        let json = serde_json::to_string_pretty(&project)
            .map_err(|e| format!("Failed serializing .wsheet project: {e}"))?;
        fs::write(&target, json).map_err(|e| format!("Failed writing .wsheet file: {e}"))?;
        index_saved_project_in_catalog(&state_arc, &project, &target);
        Ok::<WsheetProject, String>(project)
    })
    .await
    .map_err(|e| format!("Save worker error: {e}"))??;

    let mut guard = state
        .project
        .lock()
        .map_err(|_| "Project lock poisoned".to_string())?;
    *guard = saved.clone();
    Ok(saved)
}

#[tauri::command]
pub fn open_wsheet_project(
    state: State<'_, Arc<AppState>>,
    path: String,
) -> Result<WsheetProject, String> {
    let raw = fs::read_to_string(&path).map_err(|e| format!("Failed reading .wsheet file: {e}"))?;
    let mut project: WsheetProject =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid .wsheet JSON: {e}"))?;
    project.project_path = Some(path);
    refresh_source_links(&mut project);
    project.recompute_stats();

    let mut guard = state
        .project
        .lock()
        .map_err(|_| "Project lock poisoned".to_string())?;
    if let Ok(mut unacked) = state.unacked_live_frame_ids.lock() {
        unacked.clear();
    }
    *guard = project.clone();
    Ok(project)
}

fn patch_relinked_frames(
    current: &mut WsheetProject,
    relinked_source: &WsheetProject,
    frame_ids: &[String],
) {
    let current_proj_parent = current
        .project_path
        .as_deref()
        .and_then(|p| Path::new(p).parent())
        .map(Path::to_path_buf);

    for fid in frame_ids {
        let Some(updated_frame) = relinked_source.frames.iter().find(|f| &f.id == fid) else {
            continue;
        };
        let Some(target_frame) = current.frames.iter_mut().find(|f| &f.id == fid) else {
            continue;
        };
        target_frame.original_filename = updated_frame.original_filename.clone();
        target_frame.source_abs_path = updated_frame.source_abs_path.clone();
        target_frame.source_rel_path = match (&current_proj_parent, &target_frame.source_abs_path) {
            (Some(base), Some(abs)) => compute_relative_path(base, Path::new(abs)),
            _ => updated_frame.source_rel_path.clone(),
        };
        target_frame.cached_preview_path = updated_frame.cached_preview_path.clone();
        target_frame.cached_source_path = updated_frame.cached_source_path.clone();
        target_frame.source_missing = updated_frame.source_missing;
        target_frame.width = updated_frame.width;
        target_frame.height = updated_frame.height;
    }
    refresh_source_links(current);
    current.recompute_stats();
}

#[tauri::command]
pub async fn relink_frame_command(
    state: State<'_, Arc<AppState>>,
    frame_id: String,
    new_path: String,
) -> Result<WsheetProject, String> {
    let mut project_clone = {
        state
            .project
            .lock()
            .map_err(|_| "Project lock poisoned".to_string())?
            .clone()
    };
    let cache_root = state.cache_root_dir.clone();
    let frame_id_for_worker = frame_id.clone();

    let updated = tokio::task::spawn_blocking(move || {
        relink_single_frame(
            &mut project_clone,
            &frame_id_for_worker,
            Path::new(&new_path),
            &cache_root,
        )?;
        Ok::<WsheetProject, String>(project_clone)
    })
    .await
    .map_err(|e| format!("Relink worker error: {e}"))??;

    let mut guard = state
        .project
        .lock()
        .map_err(|_| "Project lock poisoned".to_string())?;
    patch_relinked_frames(&mut guard, &updated, &[frame_id]);
    Ok(guard.clone())
}

#[derive(Debug, Clone, Serialize)]
pub struct FolderRelinkResponse {
    pub project: WsheetProject,
    pub report: RelinkReport,
}

#[tauri::command]
pub async fn relink_folder_command(
    state: State<'_, Arc<AppState>>,
    folder_path: String,
) -> Result<FolderRelinkResponse, String> {
    let mut project_clone = {
        state
            .project
            .lock()
            .map_err(|_| "Project lock poisoned".to_string())?
            .clone()
    };
    let cache_root = state.cache_root_dir.clone();

    let (updated, mut report) = tokio::task::spawn_blocking(move || {
        let report = relink_folder_batch(&mut project_clone, Path::new(&folder_path), &cache_root)?;
        Ok::<(WsheetProject, RelinkReport), String>((project_clone, report))
    })
    .await
    .map_err(|e| format!("Folder relink worker error: {e}"))??;

    let mut guard = state
        .project
        .lock()
        .map_err(|_| "Project lock poisoned".to_string())?;
    patch_relinked_frames(&mut guard, &updated, &report.matched_frame_ids);
    report.still_missing_count = guard.frames.iter().filter(|f| f.source_missing).count();

    Ok(FolderRelinkResponse {
        project: guard.clone(),
        report,
    })
}

#[tauri::command]
pub async fn export_sheet_command(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    project: WsheetProject,
    request: ExportRequest,
) -> Result<ExportResult, String> {
    let presets = all_presets(Some(&state.app_config_dir));
    let preset = find_preset(&presets, &project.film_stock_id);

    tokio::task::spawn_blocking(move || {
        export_contact_sheet_with_progress(&project, &preset, &request, |payload| {
            let _ = app.emit("warmsheet://export-progress", payload);
        })
    })
    .await
    .map_err(|e| format!("Export worker error: {e}"))?
}

#[tauri::command]
pub async fn detect_roll_burn_bleed(
    project: WsheetProject,
) -> Result<RollBurnDetection, String> {
    tokio::task::spawn_blocking(move || detect_roll_burn_bleed_impl(&project))
        .await
        .map_err(|e| format!("Burn detection worker error: {e}"))
}

#[tauri::command]
pub fn get_receiver_status(state: State<'_, Arc<AppState>>) -> ReceiverStatus {
    let listening = state
        .warmscan_server_ready
        .lock()
        .map(|g| *g)
        .unwrap_or(false);
    ReceiverStatus {
        listening,
        endpoint: format!("http://{WARMSCAN_BIND_ADDR}"),
        version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

/// Imports a Warmscan JSON manifest file (used by CLI `--import <path>` and `warmsheet://import?manifest=<path>`).
pub fn import_manifest_file(
    state: &Arc<AppState>,
    manifest_path: &Path,
    app: Option<&AppHandle>,
) -> Result<WsheetProject, String> {
    let raw = fs::read_to_string(manifest_path)
        .map_err(|e| format!("Failed reading manifest '{}': {e}", manifest_path.display()))?;
    let manifest: WarmscanManifest =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid Warmscan manifest JSON: {e}"))?;

    let mut project = WsheetProject::default();
    if let Some(title) = manifest.roll_title {
        project.roll_title = title;
    }
    if let Some(dates) = manifest.shot_dates {
        project.shot_dates = dates;
    } else if let Some(date) = manifest.shot_date {
        project.shot_date = date;
        project.shot_dates.clear();
    }
    if let Some(stock) = manifest.film_stock_id {
        project.film_stock_id = stock;
    }
    if let Some(fmt) = manifest.format {
        project.format = fmt.clone();
        project.layout = fmt.default_layout();
    }
    let has_explicit_cameras = manifest.cameras.is_some();
    let has_explicit_lenses = manifest.lenses.is_some();
    if let Some(cams) = manifest.cameras {
        project.cameras = cams;
    }
    if let Some(lenses) = manifest.lenses {
        project.lenses = lenses;
    }
    if !has_explicit_cameras && !has_explicit_lenses {
        if let Some(cam) = manifest.camera_lens {
            project.camera_lens = cam;
            project.cameras.clear();
            project.lenses.clear();
        }
    }
    if let Some(proc) = manifest.development_process {
        project.development_process = proc;
    }
    if let Some(dev) = manifest.developer_or_lab {
        project.developer_or_lab = dev;
    }
    if let Some(scanner) = manifest.scanner_model {
        project.scanner_model = scanner;
    }
    if let Some(engine) = manifest.negative_engine {
        project.negative_engine = engine;
    }
    if let Some(look) = manifest.lab_look {
        project.lab_look = look;
    }

    let manifest_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));
    let resolved_files: Vec<PathBuf> = manifest
        .files
        .iter()
        .map(|file_str| {
            let p = PathBuf::from(file_str);
            if p.is_absolute() {
                p
            } else {
                manifest_dir.join(p)
            }
        })
        .filter(|p| p.is_file())
        .collect();

    if !resolved_files.is_empty() {
        project.frames = crate::assets::import_disk_batch_with_progress(
            &resolved_files,
            None,
            &state.cache_root_dir,
            0,
            |evt| {
                if let Some(handle) = app {
                    let _ = handle.emit("warmsheet://import-progress", evt);
                }
            },
        )?;
    }
    project.recompute_stats();

    {
        let mut guard = state
            .project
            .lock()
            .map_err(|_| "Project lock poisoned".to_string())?;
        if let Ok(mut unacked) = state.unacked_live_frame_ids.lock() {
            unacked.clear();
        }
        *guard = project.clone();
    }

    if let Some(handle) = app {
        let _ = handle.emit("warmsheet://project-updated", &project);
    }

    Ok(project)
}

// =========================================================================
// SQLITE CATALOG & MANAGED LIBRARY COMMANDS
// =========================================================================

pub fn switch_catalog_for_state(
    state: &Arc<AppState>,
    path: &Path,
    app: Option<&AppHandle>,
) -> Result<CatalogInfo, String> {
    let presets = all_presets(Some(&state.app_config_dir));
    let (target, info) = open_catalog_package_at(path, &state.app_config_dir, &presets)?;
    {
        let mut lib_guard = state
            .library_dir
            .lock()
            .map_err(|_| "Library dir lock poisoned".to_string())?;
        *lib_guard = target;
    }
    set_catalog_ready(state, true);
    {
        let mut proj_guard = state
            .project
            .lock()
            .map_err(|_| "Project lock poisoned".to_string())?;
        if let Ok(mut unacked) = state.unacked_live_frame_ids.lock() {
            unacked.clear();
        }
        *proj_guard = WsheetProject::default();
    }
    if let Some(handle) = app {
        let _ = handle.emit("warmsheet://catalog-switched", &info);
    }
    Ok(info)
}

#[tauri::command]
pub fn get_startup_catalog_status(
    state: State<'_, Arc<AppState>>,
) -> Result<StartupCatalogStatus, String> {
    if is_catalog_ready(&state) {
        let lib_dir = current_library_dir(&state)?;
        if lib_dir.is_dir() {
            let conn = open_catalog_db(&lib_dir)?;
            let info = get_catalog_info_with_config(&conn, &lib_dir, Some(&state.app_config_dir))?;
            return Ok(StartupCatalogStatus {
                status: "ready".into(),
                expected_path: info.library_dir.clone(),
                default_parent_dir: state.default_parent_dir.to_string_lossy().to_string(),
                default_catalog_name: DEFAULT_CATALOG_PACKAGE_NAME.to_string(),
                recent_catalogs: info.recent_catalogs.clone(),
                catalog_info: Some(info),
            });
        } else {
            set_catalog_ready(&state, false);
        }
    }

    let (resolved_dir, status) =
        resolve_startup_catalog_status(&state.app_config_dir, &state.default_parent_dir);
    if status.status == "ready" {
        {
            let mut lib_guard = state
                .library_dir
                .lock()
                .map_err(|_| "Library dir lock poisoned".to_string())?;
            *lib_guard = resolved_dir;
        }
        set_catalog_ready(&state, true);
    }
    Ok(status)
}

#[tauri::command]
pub fn get_catalog_info(state: State<'_, Arc<AppState>>) -> Result<CatalogInfo, String> {
    if !is_catalog_ready(&state) {
        return Err("카탈로그가 아직 열려 있지 않습니다.".to_string());
    }
    let lib_dir = current_library_dir(&state)?;
    ensure_library_structure(&lib_dir)?;
    let conn = open_catalog_db(&lib_dir)?;
    get_catalog_info_with_config(&conn, &lib_dir, Some(&state.app_config_dir))
}

#[tauri::command]
pub async fn create_catalog_package(
    state: State<'_, Arc<AppState>>,
    parent_dir: String,
    name: String,
) -> Result<CatalogInfo, String> {
    let state_arc = Arc::clone(&state);
    tokio::task::spawn_blocking(move || {
        let trimmed_parent = parent_dir.trim();
        if trimmed_parent.is_empty() {
            return Err("카탈로그를 생성할 상위 폴더를 선택해주세요.".to_string());
        }
        let (target, info) = create_catalog_package_at(
            Path::new(trimmed_parent),
            &name,
            &state_arc.app_config_dir,
        )?;
        {
            let mut lib_guard = state_arc
                .library_dir
                .lock()
                .map_err(|_| "Library dir lock poisoned".to_string())?;
            *lib_guard = target;
        }
        set_catalog_ready(&state_arc, true);
        {
            let mut proj_guard = state_arc
                .project
                .lock()
                .map_err(|_| "Project lock poisoned".to_string())?;
            if let Ok(mut unacked) = state_arc.unacked_live_frame_ids.lock() {
                unacked.clear();
            }
            *proj_guard = WsheetProject::default();
        }
        Ok::<CatalogInfo, String>(info)
    })
    .await
    .map_err(|e| format!("Catalog create worker error: {e}"))?
}

#[tauri::command]
pub async fn open_catalog_package(
    state: State<'_, Arc<AppState>>,
    path: String,
) -> Result<CatalogInfo, String> {
    let state_arc = Arc::clone(&state);
    tokio::task::spawn_blocking(move || {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return Err("열 카탈로그 경로를 선택해주세요.".to_string());
        }
        switch_catalog_for_state(&state_arc, Path::new(trimmed), None)
    })
    .await
    .map_err(|e| format!("Catalog open worker error: {e}"))?
}

#[tauri::command]
pub fn remove_recent_catalog(
    state: State<'_, Arc<AppState>>,
    path: String,
) -> Result<CatalogInfo, String> {
    let trimmed = path.trim();
    if !trimmed.is_empty() {
        let _ = remove_recent_library(&state.app_config_dir, Path::new(trimmed))?;
    }
    if !is_catalog_ready(&state) {
        return Err("카탈로그가 아직 열려 있지 않습니다.".to_string());
    }
    let lib_dir = current_library_dir(&state)?;
    ensure_library_structure(&lib_dir)?;
    let conn = open_catalog_db(&lib_dir)?;
    get_catalog_info_with_config(&conn, &lib_dir, Some(&state.app_config_dir))
}

#[tauri::command]
pub fn reveal_catalog_in_finder(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let lib_dir = current_library_dir(&state)?;
    if !lib_dir.exists() {
        return Err(format!(
            "카탈로그 경로가 존재하지 않습니다: {}",
            lib_dir.display()
        ));
    }
    #[cfg(target_os = "macos")]
    {
        let path_str = lib_dir.to_string_lossy().to_string();
        std::process::Command::new("open")
            .args(["-R", &path_str])
            .spawn()
            .map_err(|e| format!("Finder에서 열기에 실패했습니다: {e}"))?;
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let clean_path = strip_windows_verbatim_prefix(lib_dir)
            .to_string_lossy()
            .replace('/', "\\");
        std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", clean_path))
            .spawn()
            .map_err(|e| format!("탐색기에서 열기에 실패했습니다: {e}"))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target_dir = lib_dir.parent().unwrap_or(&lib_dir);
        std::process::Command::new("xdg-open")
            .arg(target_dir)
            .spawn()
            .map_err(|e| format!("파일 관리자에서 열기에 실패했습니다: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
pub async fn save_sheet_to_catalog(
    state: State<'_, Arc<AppState>>,
    mut project: WsheetProject,
) -> Result<WsheetProject, String> {
    if !is_catalog_ready(&state) {
        return Err("카탈로그가 아직 열려 있지 않습니다.".to_string());
    }
    let state_arc = Arc::clone(&state);

    let saved = tokio::task::spawn_blocking(move || {
        let lib_dir = current_library_dir(&state_arc)?;
        ensure_library_structure(&lib_dir)?;

        project.recompute_stats();
        let target = resolve_managed_sheet_path(&lib_dir, &project);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating managed sheet dir: {e}"))?;
        }

        relocate_assets_for_project_save(&mut project, &target)?;
        project.recompute_stats();

        let json = serde_json::to_string_pretty(&project)
            .map_err(|e| format!("Failed serializing managed .wsheet: {e}"))?;
        fs::write(&target, json).map_err(|e| format!("Failed writing managed .wsheet: {e}"))?;

        let presets = all_presets(Some(&state_arc.app_config_dir));
        let preset = find_preset(&presets, &project.film_stock_id);
        let thumb_out = thumb_path_for_sheet(&lib_dir, &project.id);
        let thumb_str = render_catalog_thumbnail(&project, &preset, &thumb_out).ok();

        let mut conn = open_catalog_db(&lib_dir)?;
        upsert_sheet(&mut conn, &project, &target, thumb_str.as_deref())?;
        Ok::<WsheetProject, String>(project)
    })
    .await
    .map_err(|e| format!("Catalog save worker error: {e}"))??;

    let mut guard = state
        .project
        .lock()
        .map_err(|_| "Project lock poisoned".to_string())?;
    *guard = saved.clone();
    Ok(saved)
}

#[tauri::command]
pub fn query_catalog_sheets(
    state: State<'_, Arc<AppState>>,
    filter: CatalogFilter,
) -> Result<Vec<CatalogSheetEntry>, String> {
    if !is_catalog_ready(&state) {
        return Ok(Vec::new());
    }
    let lib_dir = current_library_dir(&state)?;
    if !db_path(&lib_dir).is_file() {
        ensure_library_structure(&lib_dir)?;
    }
    let conn = open_catalog_db(&lib_dir)?;
    catalog_query_sheets(&conn, &filter)
}

#[tauri::command]
pub fn get_catalog_facets(state: State<'_, Arc<AppState>>) -> Result<CatalogFacets, String> {
    if !is_catalog_ready(&state) {
        return Ok(CatalogFacets::default());
    }
    let lib_dir = current_library_dir(&state)?;
    if !db_path(&lib_dir).is_file() {
        ensure_library_structure(&lib_dir)?;
    }
    let conn = open_catalog_db(&lib_dir)?;
    catalog_get_facets(&conn)
}

#[tauri::command]
pub async fn import_wsheet_to_catalog(
    state: State<'_, Arc<AppState>>,
    path: String,
) -> Result<CatalogSheetEntry, String> {
    if !is_catalog_ready(&state) {
        return Err("카탈로그가 아직 열려 있지 않습니다.".to_string());
    }
    let lib_dir = current_library_dir(&state)?;
    let config_dir = state.app_config_dir.clone();

    tokio::task::spawn_blocking(move || {
        ensure_library_structure(&lib_dir)?;
        let presets = all_presets(Some(&config_dir));
        import_wsheet_file(&lib_dir, Path::new(&path), &presets)
    })
    .await
    .map_err(|e| format!("Catalog import worker error: {e}"))?
}

#[tauri::command]
pub async fn rescan_catalog_library(
    state: State<'_, Arc<AppState>>,
) -> Result<RescanReport, String> {
    if !is_catalog_ready(&state) {
        return Err("카탈로그가 아직 열려 있지 않습니다.".to_string());
    }
    let lib_dir = current_library_dir(&state)?;
    let config_dir = state.app_config_dir.clone();

    tokio::task::spawn_blocking(move || {
        let presets = all_presets(Some(&config_dir));
        rescan_library(&lib_dir, &presets)
    })
    .await
    .map_err(|e| format!("Catalog rescan worker error: {e}"))?
}

#[tauri::command]
pub fn delete_catalog_sheet(
    state: State<'_, Arc<AppState>>,
    sheet_id: String,
    delete_files: bool,
) -> Result<bool, String> {
    if !is_catalog_ready(&state) {
        return Err("카탈로그가 아직 열려 있지 않습니다.".to_string());
    }
    let lib_dir = current_library_dir(&state)?;
    let conn = open_catalog_db(&lib_dir)?;
    let deleted = catalog_delete_sheet(&conn, &lib_dir, &sheet_id, delete_files)?;
    if delete_files {
        if let Ok(mut proj) = state.project.lock() {
            if proj.id == sheet_id {
                proj.project_path = None;
            }
        }
    }
    Ok(deleted)
}

// =========================================================================
// EXTERNAL PHOTO EDITORS & OS FILE REVEAL COMMANDS
// =========================================================================

pub fn custom_editors_path(app_config_dir: &Path) -> PathBuf {
    app_config_dir.join(CUSTOM_EDITORS_FILENAME)
}

fn normalize_app_path_key(path: &Path) -> String {
    let raw_lossy = path.to_string_lossy();
    let pre_cleaned = strip_trailing_separators_str(&raw_lossy).to_string();
    let resolved = fs::canonicalize(&pre_cleaned)
        .map(strip_windows_verbatim_prefix)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or(pre_cleaned);
    let cleaned = strip_trailing_separators_str(&resolved);
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        cleaned.to_lowercase()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        cleaned.to_string()
    }
}

fn derive_app_display_name(app_path: &Path) -> String {
    let raw_lossy = app_path.to_string_lossy();
    let cleaned_str = strip_trailing_separators_str(&raw_lossy);
    let cleaned_path = Path::new(cleaned_str);
    if let Some(stem) = cleaned_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return stem.to_string();
    }
    if let Some(name) = cleaned_path
        .file_name()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return name.to_string();
    }
    cleaned_str.to_string()
}

pub fn load_custom_editors(app_config_dir: &Path) -> Vec<ExternalEditorApp> {
    let path = custom_editors_path(app_config_dir);
    let Ok(raw) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(items) = serde_json::from_str::<Vec<ExternalEditorApp>>(&raw) else {
        return Vec::new();
    };

    let mut seen = HashSet::new();
    let mut cleaned = Vec::new();
    for mut item in items {
        let clean_path = strip_trailing_separators_str(&item.path).to_string();
        if clean_path.is_empty() {
            continue;
        }
        let key = normalize_app_path_key(Path::new(&clean_path));
        if seen.insert(key) {
            item.path = clean_path;
            if item.name.trim().is_empty() {
                item.name = derive_app_display_name(Path::new(&item.path));
            }
            item.is_custom = true;
            cleaned.push(item);
            if cleaned.len() >= MAX_CUSTOM_EDITORS {
                break;
            }
        }
    }
    cleaned
}

pub fn save_custom_editor(
    app_config_dir: &Path,
    app_path: &Path,
) -> Result<Vec<ExternalEditorApp>, String> {
    let raw_lossy = app_path.to_string_lossy();
    let clean_path = strip_trailing_separators_str(&raw_lossy).to_string();
    if clean_path.is_empty() {
        return Err("선택한 앱 경로가 비어 있습니다.".to_string());
    }
    let cleaned_ref = Path::new(&clean_path);
    let new_key = normalize_app_path_key(cleaned_ref);
    let new_entry = ExternalEditorApp {
        name: derive_app_display_name(cleaned_ref),
        path: clean_path,
        is_custom: true,
    };

    let existing = load_custom_editors(app_config_dir);
    let mut updated = Vec::with_capacity(MAX_CUSTOM_EDITORS);
    updated.push(new_entry);

    let mut seen = HashSet::new();
    seen.insert(new_key);

    for mut item in existing {
        if updated.len() >= MAX_CUSTOM_EDITORS {
            break;
        }
        let key = normalize_app_path_key(Path::new(&item.path));
        if seen.insert(key) {
            item.is_custom = true;
            updated.push(item);
        }
    }

    fs::create_dir_all(app_config_dir)
        .map_err(|e| format!("Failed creating config dir for custom editors: {e}"))?;
    let json = serde_json::to_string_pretty(&updated)
        .map_err(|e| format!("Failed serializing custom_editors.json: {e}"))?;
    fs::write(custom_editors_path(app_config_dir), json)
        .map_err(|e| format!("Failed writing custom_editors.json: {e}"))?;

    Ok(updated)
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum NatSortPart {
    Char(char),
    Num(u64),
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn natural_sort_key(input: &str) -> Vec<NatSortPart> {
    let mut parts = Vec::new();
    let mut chars = input.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_ascii_digit() {
            let mut val: u64 = 0;
            while let Some(&d) = chars.peek() {
                if let Some(digit) = d.to_digit(10) {
                    val = val.saturating_mul(10).saturating_add(digit as u64);
                    chars.next();
                } else {
                    break;
                }
            }
            parts.push(NatSortPart::Num(val));
        } else {
            chars.next();
            for lower in ch.to_lowercase() {
                parts.push(NatSortPart::Char(lower));
            }
        }
    }
    parts
}

fn push_unique_editor(
    editors: &mut Vec<ExternalEditorApp>,
    seen: &mut HashSet<String>,
    name: String,
    path: PathBuf,
    is_custom: bool,
) {
    if !path.exists() {
        return;
    }
    let raw_lossy = path.to_string_lossy();
    let clean_path = strip_trailing_separators_str(&raw_lossy).to_string();
    if clean_path.is_empty() {
        return;
    }
    let key = normalize_app_path_key(Path::new(&clean_path));
    if seen.insert(key) {
        editors.push(ExternalEditorApp {
            name,
            path: clean_path,
            is_custom,
        });
    }
}

#[cfg(target_os = "macos")]
fn collect_macos_apps_in_dir<F>(dir: &Path, predicate: &F, out: &mut Vec<PathBuf>)
where
    F: Fn(&str) -> bool,
{
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_app = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|ext| ext.eq_ignore_ascii_case("app"))
            .unwrap_or(false);
        if !is_app || !path.exists() {
            continue;
        }
        let stem_lower = derive_app_display_name(&path).to_lowercase();
        if predicate(&stem_lower) {
            out.push(path);
        }
    }
}

#[cfg(target_os = "macos")]
fn scan_macos_category<F>(
    roots: &[PathBuf],
    subfolder_prefix_lower: Option<&str>,
    predicate: F,
    editors: &mut Vec<ExternalEditorApp>,
    seen: &mut HashSet<String>,
) where
    F: Fn(&str) -> bool,
{
    let mut matches = Vec::new();
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        collect_macos_apps_in_dir(root, &predicate, &mut matches);

        if let Some(prefix) = subfolder_prefix_lower {
            if let Ok(entries) = fs::read_dir(root) {
                for entry in entries.flatten() {
                    let sub_path = entry.path();
                    if !sub_path.is_dir() {
                        continue;
                    }
                    let is_app_bundle = sub_path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|ext| ext.eq_ignore_ascii_case("app"))
                        .unwrap_or(false);
                    if is_app_bundle {
                        continue;
                    }
                    let folder_name_lower = sub_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_lowercase();
                    if folder_name_lower.starts_with(prefix) {
                        collect_macos_apps_in_dir(&sub_path, &predicate, &mut matches);
                    }
                }
            }
        }
    }

    // Sort newest version first (descending natural sort by app display name, then path)
    matches.sort_by(|a, b| {
        let name_a = derive_app_display_name(a);
        let name_b = derive_app_display_name(b);
        natural_sort_key(&name_b)
            .cmp(&natural_sort_key(&name_a))
            .then_with(|| a.to_string_lossy().cmp(&b.to_string_lossy()))
    });

    for app_path in matches {
        let display_name = derive_app_display_name(&app_path);
        push_unique_editor(editors, seen, display_name, app_path, false);
    }
}

#[cfg(target_os = "macos")]
fn scan_os_installed_editors(editors: &mut Vec<ExternalEditorApp>, seen: &mut HashSet<String>) {
    let mut roots = vec![PathBuf::from("/Applications")];
    if let Ok(home) = std::env::var("HOME") {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            roots.push(PathBuf::from(trimmed).join("Applications"));
        }
    }
    roots.push(PathBuf::from("/System/Applications"));

    // 1. Adobe Photoshop (direct or versioned subfolders, descending version order)
    scan_macos_category(
        &roots,
        Some("adobe photoshop"),
        |s| {
            (s == "adobe photoshop" || s.starts_with("adobe photoshop "))
                && !s.contains("uninstall")
        },
        editors,
        seen,
    );

    // 2. Adobe Lightroom Classic
    scan_macos_category(
        &roots,
        Some("adobe lightroom"),
        |s| {
            (s == "adobe lightroom classic" || s.starts_with("adobe lightroom classic "))
                && !s.contains("uninstall")
        },
        editors,
        seen,
    );

    // 3. Adobe Lightroom
    scan_macos_category(
        &roots,
        Some("adobe lightroom"),
        |s| {
            (s == "adobe lightroom"
                || (s.starts_with("adobe lightroom ")
                    && !s.starts_with("adobe lightroom classic")))
                && !s.contains("uninstall")
                && !s.contains("downloader")
        },
        editors,
        seen,
    );

    // 4. Capture One
    scan_macos_category(
        &roots,
        None,
        |s| (s == "capture one" || s.starts_with("capture one ")) && !s.contains("uninstall"),
        editors,
        seen,
    );

    // 5. Affinity Photo 2 / Affinity Photo
    scan_macos_category(
        &roots,
        None,
        |s| s == "affinity photo 2" || s == "affinity photo" || s.starts_with("affinity photo "),
        editors,
        seen,
    );

    // 6. Pixelmator Pro
    scan_macos_category(&roots, None, |s| s == "pixelmator pro", editors, seen);

    // 7. GIMP
    scan_macos_category(
        &roots,
        None,
        |s| s == "gimp" || s.starts_with("gimp-") || s.starts_with("gimp "),
        editors,
        seen,
    );

    // 8. Preview
    let preview_candidates = [
        PathBuf::from("/System/Applications/Preview.app"),
        PathBuf::from("/Applications/Preview.app"),
    ];
    for candidate in preview_candidates {
        if candidate.exists() {
            push_unique_editor(
                editors,
                seen,
                "Preview (미리보기)".to_string(),
                candidate,
                false,
            );
            break;
        }
    }
}

#[cfg(target_os = "windows")]
fn scan_os_installed_editors(editors: &mut Vec<ExternalEditorApp>, seen: &mut HashSet<String>) {
    let program_files = std::env::var("ProgramFiles")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));

    let adobe_dir = program_files.join("Adobe");

    // 1. Adobe Photoshop
    if let Ok(entries) = fs::read_dir(&adobe_dir) {
        let mut ps_matches: Vec<(String, PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let folder_name = dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            if folder_name.to_lowercase().starts_with("adobe photoshop") {
                let exe = dir.join("Photoshop.exe");
                if exe.is_file() {
                    ps_matches.push((folder_name, exe));
                }
            }
        }
        ps_matches.sort_by(|a, b| natural_sort_key(&b.0).cmp(&natural_sort_key(&a.0)));
        for (name, exe) in ps_matches {
            push_unique_editor(editors, seen, name, exe, false);
        }
    }

    // 2. Adobe Lightroom Classic
    if let Ok(entries) = fs::read_dir(&adobe_dir) {
        let mut lrc_matches: Vec<(String, PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let folder_name = dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            if folder_name
                .to_lowercase()
                .starts_with("adobe lightroom classic")
            {
                let exe = dir.join("Lightroom.exe");
                if exe.is_file() {
                    lrc_matches.push((folder_name, exe));
                }
            }
        }
        lrc_matches.sort_by(|a, b| natural_sort_key(&b.0).cmp(&natural_sort_key(&a.0)));
        for (name, exe) in lrc_matches {
            push_unique_editor(editors, seen, name, exe, false);
        }
    }

    // 3. Adobe Lightroom
    if let Ok(entries) = fs::read_dir(&adobe_dir) {
        let mut lr_matches: Vec<(String, PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let folder_name = dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            let lower = folder_name.to_lowercase();
            if (lower == "adobe lightroom" || lower.starts_with("adobe lightroom "))
                && !lower.starts_with("adobe lightroom classic")
            {
                for candidate_exe in ["Lightroom.exe", "Adobe Lightroom.exe"] {
                    let exe = dir.join(candidate_exe);
                    if exe.is_file() {
                        lr_matches.push((folder_name.clone(), exe));
                        break;
                    }
                }
            }
        }
        lr_matches.sort_by(|a, b| natural_sort_key(&b.0).cmp(&natural_sort_key(&a.0)));
        for (name, exe) in lr_matches {
            push_unique_editor(editors, seen, name, exe, false);
        }
    }

    // 4. Capture One
    let mut c1_matches: Vec<(String, PathBuf)> = Vec::new();
    for vendor in ["Capture One", "Phase One"] {
        let vendor_dir = program_files.join(vendor);
        if let Ok(entries) = fs::read_dir(&vendor_dir) {
            for entry in entries.flatten() {
                let dir = entry.path();
                if !dir.is_dir() {
                    continue;
                }
                let folder_name = dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string();
                if folder_name.to_lowercase().starts_with("capture one") {
                    let exe = dir.join("CaptureOne.exe");
                    if exe.is_file() {
                        c1_matches.push((folder_name, exe));
                    }
                }
            }
        }
    }
    c1_matches.sort_by(|a, b| natural_sort_key(&b.0).cmp(&natural_sort_key(&a.0)));
    for (name, exe) in c1_matches {
        push_unique_editor(editors, seen, name, exe, false);
    }

    // 5. Affinity Photo 2 / Affinity Photo
    let affinity_candidates = [
        (
            "Affinity Photo 2",
            program_files
                .join("Affinity")
                .join("Photo 2")
                .join("Photo.exe"),
        ),
        (
            "Affinity Photo",
            program_files
                .join("Affinity")
                .join("Photo")
                .join("Photo.exe"),
        ),
    ];
    for (name, exe) in affinity_candidates {
        if exe.is_file() {
            push_unique_editor(editors, seen, name.to_string(), exe, false);
        }
    }
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let msix_affinity = PathBuf::from(local_app_data)
            .join("Microsoft")
            .join("WindowsApps")
            .join("AffinityPhoto2.exe");
        if msix_affinity.is_file() {
            push_unique_editor(
                editors,
                seen,
                "Affinity Photo 2".to_string(),
                msix_affinity,
                false,
            );
        }
    }

    // 6. GIMP
    if let Ok(entries) = fs::read_dir(&program_files) {
        let mut gimp_matches: Vec<(String, PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let folder_name = dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            if folder_name.to_lowercase().starts_with("gimp") {
                let bin_dir = dir.join("bin");
                if let Ok(bins) = fs::read_dir(&bin_dir) {
                    for bin_entry in bins.flatten() {
                        let exe = bin_entry.path();
                        let fname = exe
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("")
                            .to_lowercase();
                        if fname.starts_with("gimp")
                            && fname.ends_with(".exe")
                            && !fname.contains("console")
                            && exe.is_file()
                        {
                            gimp_matches.push((folder_name.clone(), exe));
                            break;
                        }
                    }
                }
            }
        }
        gimp_matches.sort_by(|a, b| natural_sort_key(&b.0).cmp(&natural_sort_key(&a.0)));
        for (name, exe) in gimp_matches {
            push_unique_editor(editors, seen, name, exe, false);
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn scan_os_installed_editors(editors: &mut Vec<ExternalEditorApp>, seen: &mut HashSet<String>) {
    let linux_candidates = [
        ("GIMP", "/usr/bin/gimp"),
        ("Darktable", "/usr/bin/darktable"),
        ("RawTherapee", "/usr/bin/rawtherapee"),
    ];
    for (name, bin_path) in linux_candidates {
        let path = PathBuf::from(bin_path);
        if path.is_file() {
            push_unique_editor(editors, seen, name.to_string(), path, false);
        }
    }
}

pub fn scan_installed_image_editors(app_config_dir: &Path) -> Vec<ExternalEditorApp> {
    let mut editors = Vec::new();
    let mut seen = HashSet::new();

    scan_os_installed_editors(&mut editors, &mut seen);

    for custom in load_custom_editors(app_config_dir) {
        let path = PathBuf::from(&custom.path);
        if path.exists() {
            let name = if custom.name.trim().is_empty() {
                derive_app_display_name(&path)
            } else {
                custom.name
            };
            push_unique_editor(&mut editors, &mut seen, name, path, true);
        }
    }

    editors
}

#[tauri::command]
pub fn reveal_file_in_finder(path: String) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() || !Path::new(trimmed).exists() {
        return Err(MISSING_SOURCE_FILE_ERROR.to_string());
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .args(["-R", trimmed])
            .spawn()
            .map_err(|e| format!("Finder에서 파일 열기에 실패했습니다: {e}"))?;
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let clean_path = strip_windows_verbatim_prefix(PathBuf::from(trimmed))
            .to_string_lossy()
            .replace('/', "\\");
        Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", clean_path))
            .spawn()
            .map_err(|e| format!("탐색기에서 파일 열기에 실패했습니다: {e}"))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = Path::new(trimmed);
        let parent = if target.is_dir() {
            target
        } else {
            target
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(target)
        };
        Command::new("xdg-open")
            .arg(parent)
            .spawn()
            .map_err(|e| format!("파일 관리자에서 열기에 실패했습니다: {e}"))?;
    }

    Ok(())
}

#[tauri::command]
pub fn list_installed_image_editors(state: State<'_, Arc<AppState>>) -> Vec<ExternalEditorApp> {
    scan_installed_image_editors(&state.app_config_dir)
}

pub fn open_file_with_app_impl(
    app_config_dir: &Path,
    file_path: &str,
    app_path: Option<&str>,
    remember_custom: bool,
) -> Result<(), String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty() || !Path::new(trimmed).exists() {
        return Err(MISSING_SOURCE_FILE_ERROR.to_string());
    }

    let cleaned_app = app_path.map(str::trim).filter(|s| !s.is_empty());
    if let Some(app) = cleaned_app {
        if !Path::new(app).exists() {
            return Err(format!("선택한 앱을 찾을 수 없습니다: {app}"));
        }

        #[cfg(target_os = "macos")]
        {
            Command::new("open")
                .args(["-a", app, trimmed])
                .spawn()
                .map_err(|e| format!("앱으로 파일 열기에 실패했습니다: {e}"))?;
        }
        #[cfg(target_os = "windows")]
        {
            Command::new(app)
                .arg(trimmed)
                .spawn()
                .map_err(|e| format!("앱으로 파일 열기에 실패했습니다: {e}"))?;
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            Command::new(app)
                .arg(trimmed)
                .spawn()
                .map_err(|e| format!("앱으로 파일 열기에 실패했습니다: {e}"))?;
        }

        if remember_custom {
            let _ = save_custom_editor(app_config_dir, Path::new(app));
        }
    } else {
        #[cfg(target_os = "macos")]
        {
            Command::new("open")
                .arg(trimmed)
                .spawn()
                .map_err(|e| format!("기본 앱으로 파일 열기에 실패했습니다: {e}"))?;
        }
        #[cfg(target_os = "windows")]
        {
            Command::new("cmd")
                .args(["/C", "start", "", trimmed])
                .spawn()
                .map_err(|e| format!("기본 앱으로 파일 열기에 실패했습니다: {e}"))?;
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            Command::new("xdg-open")
                .arg(trimmed)
                .spawn()
                .map_err(|e| format!("기본 앱으로 파일 열기에 실패했습니다: {e}"))?;
        }
    }

    Ok(())
}

#[tauri::command]
pub fn open_file_with_app(
    state: State<'_, Arc<AppState>>,
    file_path: String,
    app_path: Option<String>,
    remember_custom: Option<bool>,
) -> Result<(), String> {
    open_file_with_app_impl(
        &state.app_config_dir,
        &file_path,
        app_path.as_deref(),
        remember_custom.unwrap_or(false),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgb, RgbImage};
    use std::sync::Mutex;

    fn write_test_png(path: &Path, r: u8, g: u8, b: u8) {
        let img: RgbImage = ImageBuffer::from_fn(64, 48, |_, _| Rgb([r, g, b]));
        img.save(path).unwrap();
    }

    #[test]
    fn import_disk_batch_mixed_valid_and_corrupt_preserves_order_and_emits_error() {
        let tmp = tempfile::tempdir().unwrap();
        let valid_first = tmp.path().join("01_first.png");
        let corrupt_mid = tmp.path().join("02_corrupt.tif");
        let valid_third = tmp.path().join("03_third.png");

        write_test_png(&valid_first, 180, 90, 60);
        fs::write(&corrupt_mid, b"CORRUPTED TIFF PAYLOAD").unwrap();
        write_test_png(&valid_third, 60, 120, 200);

        let events: Mutex<Vec<ImportProgressEvent>> = Mutex::new(Vec::new());
        let expanded = vec![valid_first, corrupt_mid, valid_third];
        let frames = import_disk_batch_with_progress(&expanded, None, tmp.path(), 0, |evt| {
            events.lock().unwrap().push(evt);
        })
        .unwrap();

        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].original_filename, "01_first.png");
        assert_eq!(frames[1].original_filename, "03_third.png");

        let recorded = events.into_inner().unwrap();
        assert_eq!(recorded.len(), 3);
        assert!(recorded.iter().all(|e| e.total == 3));

        let err_events: Vec<&ImportProgressEvent> =
            recorded.iter().filter(|e| e.error.is_some()).collect();
        assert_eq!(err_events.len(), 1);
        assert_eq!(err_events[0].filename, "02_corrupt.tif");
        assert!(err_events[0].frame.is_none());
        assert!(!err_events[0].error.as_deref().unwrap_or("").is_empty());

        let ok_events: Vec<&ImportProgressEvent> = recorded
            .iter()
            .filter(|e| e.frame.is_some() && e.error.is_none())
            .collect();
        assert_eq!(ok_events.len(), 2);
    }

    #[test]
    fn import_disk_batch_all_corrupt_returns_clear_error() {
        let tmp = tempfile::tempdir().unwrap();
        let corrupt_a = tmp.path().join("broken_a.tif");
        let corrupt_b = tmp.path().join("broken_b.png");
        fs::write(&corrupt_a, b"BROKEN A").unwrap();
        fs::write(&corrupt_b, b"BROKEN B").unwrap();

        let events: Mutex<Vec<ImportProgressEvent>> = Mutex::new(Vec::new());
        let expanded = vec![corrupt_a, corrupt_b];
        let err = import_disk_batch_with_progress(&expanded, None, tmp.path(), 0, |evt| {
            events.lock().unwrap().push(evt);
        })
        .unwrap_err();

        assert!(
            err.contains("broken_a.tif"),
            "Expected first failing filename in error summary, got: {err}"
        );
        assert!(
            err.contains("2/2"),
            "Expected failure count summary in error, got: {err}"
        );

        let recorded = events.into_inner().unwrap();
        assert_eq!(recorded.len(), 2);
        assert!(recorded.iter().all(|e| e.frame.is_none() && e.error.is_some()));

        let empty_err =
            import_disk_batch_with_progress(&[], None, tmp.path(), 0, |_| {}).unwrap_err();
        assert_eq!(empty_err, "임포트할 지원 이미지 파일이 없습니다.");
    }

    #[test]
    fn custom_editors_save_deduplicates_and_caps_at_six() {
        let tmp = tempfile::tempdir().unwrap();
        let config_dir = tmp.path().join("config");
        let apps_dir = tmp.path().join("apps");
        fs::create_dir_all(&apps_dir).unwrap();

        let mut app_paths = Vec::new();
        for idx in 1..=8 {
            let app_bundle = apps_dir.join(format!("Custom Editor {idx}.app"));
            fs::create_dir_all(&app_bundle).unwrap();
            app_paths.push(app_bundle);
        }

        let mut saved = Vec::new();
        for path in &app_paths {
            saved = save_custom_editor(&config_dir, path).unwrap();
        }

        // Only the 6 most recent entries remain, newest at index 0
        assert_eq!(saved.len(), MAX_CUSTOM_EDITORS);
        let expected_names_after_eight: Vec<String> = (3..=8)
            .rev()
            .map(|i| format!("Custom Editor {i}"))
            .collect();
        let actual_names: Vec<String> = saved.iter().map(|e| e.name.clone()).collect();
        assert_eq!(actual_names, expected_names_after_eight);
        assert!(saved.iter().all(|e| e.is_custom));

        // Saving a duplicate (including trailing slash) moves it to index 0 without duplicating
        let dup_with_slash = PathBuf::from(format!("{}/", app_paths[4].display()));
        let after_dup = save_custom_editor(&config_dir, &dup_with_slash).unwrap();
        assert_eq!(after_dup.len(), MAX_CUSTOM_EDITORS);
        let expected_mru = vec![
            "Custom Editor 5",
            "Custom Editor 8",
            "Custom Editor 7",
            "Custom Editor 6",
            "Custom Editor 4",
            "Custom Editor 3",
        ];
        let actual_mru: Vec<&str> = after_dup.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(actual_mru, expected_mru);

        // Saving an already-newest duplicate keeps exact order and cap
        let after_second_dup = save_custom_editor(&config_dir, &app_paths[4]).unwrap();
        assert_eq!(after_second_dup, after_dup);

        // Persistence roundtrip via load_custom_editors
        let loaded = load_custom_editors(&config_dir);
        assert_eq!(loaded, after_dup);

        // scan_installed_image_editors merges existing custom editors without duplicates
        let scanned = scan_installed_image_editors(&config_dir);
        let mut seen_keys = HashSet::new();
        for editor in &scanned {
            let key = normalize_app_path_key(Path::new(&editor.path));
            assert!(
                seen_keys.insert(key),
                "Duplicate editor path returned by scanner: {}",
                editor.path
            );
        }
        for name in &expected_mru {
            let matches: Vec<_> = scanned
                .iter()
                .filter(|e| e.name == *name && e.is_custom)
                .collect();
            assert_eq!(
                matches.len(),
                1,
                "Expected existing custom editor '{name}' exactly once"
            );
        }

        // Removing one custom app from disk excludes it from scan_installed_image_editors
        fs::remove_dir_all(&app_paths[2]).unwrap(); // Custom Editor 3
        let scanned_after_delete = scan_installed_image_editors(&config_dir);
        assert!(
            !scanned_after_delete
                .iter()
                .any(|e| e.name == "Custom Editor 3"),
            "Deleted custom editor should not be returned by scanner"
        );

        // If an OS-detected editor is also saved as custom, scanner must not duplicate it
        if let Some(builtin) = scanned_after_delete.iter().find(|e| !e.is_custom) {
            let builtin_path = PathBuf::from(&builtin.path);
            let builtin_key = normalize_app_path_key(&builtin_path);
            save_custom_editor(&config_dir, &builtin_path).unwrap();
            let scanned_dedup = scan_installed_image_editors(&config_dir);
            let count = scanned_dedup
                .iter()
                .filter(|e| normalize_app_path_key(Path::new(&e.path)) == builtin_key)
                .count();
            assert_eq!(
                count, 1,
                "OS-detected editor also in custom_editors.json must appear only once"
            );
        }
    }

    #[test]
    fn open_and_reveal_missing_file_returns_clear_korean_error() {
        let tmp = tempfile::tempdir().unwrap();
        let missing = tmp.path().join("does_not_exist_scan.tif");
        let missing_str = missing.to_string_lossy().to_string();

        let reveal_err = reveal_file_in_finder(missing_str.clone()).unwrap_err();
        assert!(
            reveal_err.contains("원본 파일을 찾을 수 없습니다"),
            "Expected Korean missing-file message from reveal_file_in_finder, got: {reveal_err}"
        );

        let reveal_empty_err = reveal_file_in_finder("   ".to_string()).unwrap_err();
        assert!(
            reveal_empty_err.contains("원본 파일을 찾을 수 없습니다"),
            "Expected Korean missing-file message for empty path, got: {reveal_empty_err}"
        );

        let open_default_err =
            open_file_with_app_impl(tmp.path(), &missing_str, None, false).unwrap_err();
        assert!(
            open_default_err.contains("원본 파일을 찾을 수 없습니다"),
            "Expected Korean missing-file message from open_file_with_app_impl (default), got: {open_default_err}"
        );

        let open_with_app_err = open_file_with_app_impl(
            tmp.path(),
            &missing_str,
            Some("/Applications/Preview.app"),
            true,
        )
        .unwrap_err();
        assert!(
            open_with_app_err.contains("원본 파일을 찾을 수 없습니다"),
            "Expected Korean missing-file message from open_file_with_app_impl (custom), got: {open_with_app_err}"
        );

        // Existing file with nonexistent app should return a clear missing-app error
        let existing_file = tmp.path().join("present.png");
        write_test_png(&existing_file, 100, 120, 140);
        let missing_app = tmp.path().join("NonexistentEditor.app");
        let missing_app_str = missing_app.to_string_lossy().to_string();
        let app_err = open_file_with_app_impl(
            tmp.path(),
            &existing_file.to_string_lossy(),
            Some(&missing_app_str),
            true,
        )
        .unwrap_err();
        assert!(
            app_err.contains("선택한 앱을 찾을 수 없습니다"),
            "Expected Korean missing-app message, got: {app_err}"
        );
    }

    fn make_test_frame(id: &str, filename: &str) -> FrameItem {
        FrameItem {
            id: id.to_string(),
            index: 0,
            frame_number: String::new(),
            original_filename: filename.to_string(),
            source_rel_path: None,
            source_abs_path: None,
            cached_preview_path: None,
            cached_source_path: None,
            source_missing: false,
            is_live_ingested: false,
            width: 1200,
            height: 800,
            crop: crate::model::FrameCrop::default(),
            marker: crate::model::FrameMarker::default(),
            shot_date: None,
            camera: None,
            lens: None,
        }
    }

    #[test]
    fn race_defense_unacked_live_frames_import_dedup_and_relink_patch() {
        // 1. apply_project_update_locked preserves unacked live frames until acked, then allows deletion
        let mut current = WsheetProject::default();
        let f1 = make_test_frame("disk-1", "01.jpg");
        let mut l1 = make_test_frame("live-1", "live_01.jpg");
        l1.is_live_ingested = true;
        let mut l2 = make_test_frame("live-2", "live_02.jpg");
        l2.is_live_ingested = true;
        current.frames = vec![f1.clone(), l1.clone(), l2.clone()];
        current.recompute_stats();
        let mut unacked = vec!["live-1".to_string(), "live-2".to_string()];

        // Frontend snapshot sent after seeing live-1, before seeing live-2
        let mut snap1 = current.clone();
        snap1.roll_title = "EDITED TITLE".to_string();
        snap1.frames = vec![f1.clone(), l1.clone()];
        let after_snap1 = apply_project_update_locked(&mut current, &mut unacked, snap1);
        assert_eq!(after_snap1.roll_title, "EDITED TITLE");
        assert_eq!(after_snap1.frames.len(), 3);
        assert_eq!(after_snap1.frames[2].id, "live-2");
        assert_eq!(unacked, vec!["live-2".to_string()]);

        // Frontend later sends snapshot containing live-2 AND having deleted live-1
        let mut snap2 = after_snap1.clone();
        snap2.frames = vec![f1.clone(), l2.clone()];
        let after_snap2 = apply_project_update_locked(&mut current, &mut unacked, snap2);
        assert_eq!(after_snap2.frames.len(), 2);
        assert_eq!(after_snap2.frames[0].id, "disk-1");
        assert_eq!(after_snap2.frames[1].id, "live-2");
        assert!(unacked.is_empty());

        // 2. merge_imported_frames updates existing frame.id without duplicating and appends new IDs
        let mut proj = WsheetProject::default();
        let mut existing = make_test_frame("imp-1", "old.jpg");
        existing.marker.kind = crate::model::MarkerKind::Pick;
        proj.frames.push(existing);

        let mut imp1 = make_test_frame("imp-1", "01.png");
        imp1.width = 3600;
        imp1.height = 2400;
        let imp2 = make_test_frame("imp-2", "02.png");
        merge_imported_frames(&mut proj, vec![imp1, imp2]);

        assert_eq!(proj.frames.len(), 2);
        assert_eq!(proj.frames[0].id, "imp-1");
        assert_eq!(proj.frames[0].original_filename, "01.png");
        assert_eq!(proj.frames[0].width, 3600);
        assert_eq!(proj.frames[0].marker.kind, crate::model::MarkerKind::Pick);
        assert_eq!(proj.frames[0].index, 0);
        assert_eq!(proj.frames[0].frame_number, "1");
        assert_eq!(proj.frames[1].id, "imp-2");
        assert_eq!(proj.frames[1].index, 1);
        assert_eq!(proj.frames[1].frame_number, "2");

        // 3. patch_relinked_frames patches only relinked frame paths/dims without overwriting concurrent title/frames
        let mut live_state = proj.clone();
        live_state.roll_title = "CONCURRENT TITLE CHANGE".to_string();
        live_state.frames.push(make_test_frame("live-during-relink", "live.jpg"));

        let mut stale_worker_clone = proj.clone();
        stale_worker_clone.roll_title = "STALE TITLE".to_string();
        stale_worker_clone.frames[0].width = 4800;
        stale_worker_clone.frames[0].height = 3200;
        stale_worker_clone.frames[0].cached_preview_path = Some("/tmp/new_prev.jpg".into());

        patch_relinked_frames(&mut live_state, &stale_worker_clone, &["imp-1".to_string()]);
        assert_eq!(live_state.roll_title, "CONCURRENT TITLE CHANGE");
        assert_eq!(live_state.frames.len(), 3);
        assert_eq!(live_state.frames[0].width, 4800);
        assert_eq!(
            live_state.frames[0].cached_preview_path.as_deref(),
            Some("/tmp/new_prev.jpg")
        );
    }

    #[test]
    fn manifest_import_clears_default_leica_for_camera_lens_and_external_save_preserves_managed_db_path() {
        let tmp = tempfile::tempdir().unwrap();
        let config_dir = tmp.path().join("config");
        let cache_dir = tmp.path().join("cache");
        let docs_dir = tmp.path().join("docs");
        let lib_dir = docs_dir.join(DEFAULT_CATALOG_PACKAGE_NAME);
        fs::create_dir_all(&config_dir).unwrap();
        fs::create_dir_all(&cache_dir).unwrap();
        ensure_library_structure(&lib_dir).unwrap();

        let state = Arc::new(AppState {
            project: Mutex::new(WsheetProject::default()),
            unacked_live_frame_ids: Mutex::new(vec!["stale-live-id".into()]),
            app_config_dir: config_dir,
            cache_root_dir: cache_dir,
            default_parent_dir: docs_dir,
            library_dir: Mutex::new(lib_dir.clone()),
            catalog_ready: Mutex::new(true),
            warmscan_server_ready: Mutex::new(false),
        });

        let scan_img = tmp.path().join("manifest_cut_01.png");
        write_test_png(&scan_img, 150, 120, 90);
        let manifest_path = tmp.path().join("warmscan_manifest.json");
        fs::write(
            &manifest_path,
            serde_json::json!({
                "roll_title": "MANIFEST ROLL",
                "camera_lens": "Contax G2 · 45mm f/2 Planar",
                "files": ["manifest_cut_01.png"]
            })
            .to_string(),
        )
        .unwrap();

        let imported = import_manifest_file(&state, &manifest_path, None).unwrap();
        assert_eq!(imported.roll_title, "MANIFEST ROLL");
        assert_eq!(imported.cameras, vec!["Contax G2"]);
        assert_eq!(imported.lenses, vec!["45mm f/2 Planar"]);
        assert_eq!(imported.camera_lens, "Contax G2 · 45mm f/2 Planar");
        assert_eq!(imported.frames.len(), 1);
        assert!(state.unacked_live_frame_ids.lock().unwrap().is_empty());

        // Index as a managed sheet inside <library_dir>/sheets/, then verify external Save As skips DB overwrite
        let managed_path = resolve_managed_sheet_path(&lib_dir, &imported);
        fs::create_dir_all(managed_path.parent().unwrap()).unwrap();
        fs::write(&managed_path, serde_json::to_string_pretty(&imported).unwrap()).unwrap();
        index_saved_project_in_catalog(&state, &imported, &managed_path);

        let external_backup = tmp.path().join("external_backup").join("backup.wsheet");
        fs::create_dir_all(external_backup.parent().unwrap()).unwrap();
        fs::write(&external_backup, serde_json::to_string_pretty(&imported).unwrap()).unwrap();
        index_saved_project_in_catalog(&state, &imported, &external_backup);

        let conn = open_catalog_db(&lib_dir).unwrap();
        let rows = catalog_query_sheets(&conn, &CatalogFilter::default()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            PathBuf::from(&rows[0].wsheet_path),
            managed_path,
            "Managed catalog wsheet_path must not be overwritten by external Save As backup path"
        );
    }
}

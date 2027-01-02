use crate::assets::{assets_dir_for_project, refresh_source_links, strip_windows_verbatim_prefix};
use crate::exporter::render_catalog_thumbnail;
use crate::model::{sanitize_identifier, DateSessionEntry, FilmFormat, WsheetProject};
use crate::presets::{all_presets, find_preset, FilmStockPreset};
use chrono::Utc;
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub const LIBRARY_CONFIG_FILENAME: &str = "library_config.json";
pub const CATALOG_DB_FILENAME: &str = "catalog.db";
pub const MAX_RECENT_CATALOGS: usize = 8;
pub const DEFAULT_CATALOG_PACKAGE_NAME: &str = "WarmSheet Library.wcat";
pub const LEGACY_CATALOG_DIR_NAME: &str = "WarmSheet Library";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LibraryConfig {
    #[serde(default)]
    pub library_dir: String,
    #[serde(default)]
    pub recent_libraries: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecentCatalogEntry {
    pub path: String,
    pub name: String,
    pub exists: bool,
    pub is_package: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogInfo {
    pub library_dir: String,
    pub catalog_name: String,
    pub total_sheets: usize,
    pub years: Vec<i32>,
    #[serde(default)]
    pub recent_catalogs: Vec<RecentCatalogEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StartupCatalogStatus {
    pub status: String, // "ready" | "first_run" | "missing"
    pub expected_path: String,
    pub default_parent_dir: String,
    pub default_catalog_name: String, // "WarmSheet Library.wcat"
    pub catalog_info: Option<CatalogInfo>,
    pub recent_catalogs: Vec<RecentCatalogEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CatalogFilter {
    pub year: Option<i32>,
    pub month: Option<u32>,
    pub date: Option<String>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub film_stock_id: Option<String>,
    pub development_process: Option<String>,
    pub developer_or_lab: Option<String>,
    pub search_query: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CatalogSheetEntry {
    pub id: String,
    pub roll_title: String,
    pub primary_date: String,
    pub dates_display: String,
    pub shot_dates: Vec<String>,
    #[serde(default)]
    pub date_entries: BTreeMap<String, DateSessionEntry>,
    pub cameras: Vec<String>,
    pub lenses: Vec<String>,
    pub film_stock_id: String,
    pub format: String,
    pub development_process: String,
    pub developer_or_lab: String,
    pub cut_count: usize,
    pub picked_count: usize,
    pub rejected_count: usize,
    pub wsheet_path: String,
    pub thumb_path: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct CatalogFacets {
    pub years: Vec<i32>,
    pub cameras: Vec<String>,
    pub lenses: Vec<String>,
    pub film_stock_ids: Vec<String>,
    pub development_processes: Vec<String>,
    pub developers_or_labs: Vec<String>,
    #[serde(default)]
    pub date_notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RescanReport {
    pub indexed_count: usize,
    pub removed_count: usize,
}

pub fn library_config_path(app_config_dir: &Path) -> PathBuf {
    app_config_dir.join(LIBRARY_CONFIG_FILENAME)
}

pub fn is_wcat_package_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("wcat"))
        .unwrap_or(false)
}

pub fn catalog_display_name(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}

pub(crate) fn strip_trailing_separators_str(s: &str) -> &str {
    let trimmed_ws = s.trim();
    if trimmed_ws.len() <= 1 {
        return trimmed_ws;
    }
    let trimmed = trimmed_ws.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        &trimmed_ws[..1]
    } else if trimmed.len() == 2 && trimmed.ends_with(':') && trimmed_ws.len() >= 3 {
        &trimmed_ws[..3]
    } else {
        trimmed
    }
}

fn normalize_catalog_path_str(path: &Path) -> String {
    if let Ok(canon) = fs::canonicalize(path) {
        return canon.to_string_lossy().to_string();
    }
    strip_trailing_separators_str(&path.to_string_lossy()).to_string()
}

fn canonical_match_key(path: &Path) -> String {
    if let Ok(canon) = fs::canonicalize(path) {
        return canon.to_string_lossy().to_string();
    }
    let raw_lossy = path.to_string_lossy();
    let stripped = strip_trailing_separators_str(&raw_lossy);
    let stripped_path = Path::new(stripped);
    if let (Some(parent), Some(name)) = (stripped_path.parent(), stripped_path.file_name()) {
        if !parent.as_os_str().is_empty() {
            if let Ok(canon_parent) = fs::canonicalize(parent) {
                return canon_parent.join(name).to_string_lossy().to_string();
            }
        }
    }
    stripped.to_string()
}

pub fn load_library_config(app_config_dir: &Path) -> LibraryConfig {
    let cfg_path = library_config_path(app_config_dir);
    fs::read_to_string(&cfg_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<LibraryConfig>(&raw).ok())
        .unwrap_or_default()
}

pub fn save_library_config(app_config_dir: &Path, cfg: &LibraryConfig) -> Result<(), String> {
    fs::create_dir_all(app_config_dir).map_err(|e| format!("Failed creating config dir: {e}"))?;
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| format!("Failed serializing library_config.json: {e}"))?;
    fs::write(library_config_path(app_config_dir), json)
        .map_err(|e| format!("Failed writing library_config.json: {e}"))
}

pub fn resolve_default_library_dir(docs_root: &Path) -> PathBuf {
    let legacy = docs_root.join(LEGACY_CATALOG_DIR_NAME);
    if legacy.exists() {
        legacy
    } else {
        docs_root.join(DEFAULT_CATALOG_PACKAGE_NAME)
    }
}

pub fn record_recent_library(
    app_config_dir: &Path,
    library_dir: &Path,
) -> Result<LibraryConfig, String> {
    let mut cfg = load_library_config(app_config_dir);
    let normalized = normalize_catalog_path_str(library_dir);
    let active_key = canonical_match_key(library_dir);

    let mut deduped: Vec<String> = Vec::with_capacity(MAX_RECENT_CATALOGS);
    let mut seen_keys: HashSet<String> = HashSet::new();

    if !normalized.is_empty() {
        seen_keys.insert(active_key);
        deduped.push(normalized.clone());
    }

    for entry in cfg.recent_libraries {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            continue;
        }
        let p = Path::new(trimmed);
        let key = canonical_match_key(p);
        if seen_keys.insert(key) {
            deduped.push(normalize_catalog_path_str(p));
        }
        if deduped.len() >= MAX_RECENT_CATALOGS {
            break;
        }
    }

    deduped.truncate(MAX_RECENT_CATALOGS);
    cfg.library_dir = normalized;
    cfg.recent_libraries = deduped;
    save_library_config(app_config_dir, &cfg)?;
    Ok(cfg)
}

pub fn remove_recent_library(
    app_config_dir: &Path,
    target_path: &Path,
) -> Result<LibraryConfig, String> {
    let mut cfg = load_library_config(app_config_dir);
    let target_norm = normalize_catalog_path_str(target_path);
    let target_key = canonical_match_key(target_path);
    cfg.recent_libraries.retain(|entry| {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            return false;
        }
        let p = Path::new(trimmed);
        let norm = normalize_catalog_path_str(p);
        let key = canonical_match_key(p);
        norm != target_norm && key != target_key
    });
    save_library_config(app_config_dir, &cfg)?;
    Ok(cfg)
}

pub fn build_recent_catalog_entries_readonly(app_config_dir: &Path) -> Vec<RecentCatalogEntry> {
    if !library_config_path(app_config_dir).is_file() {
        return Vec::new();
    }
    let cfg = load_library_config(app_config_dir);
    let mut ordered: Vec<String> = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();

    for raw in cfg.recent_libraries {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let p = Path::new(trimmed);
        let key = canonical_match_key(p);
        if seen_keys.insert(key) {
            ordered.push(normalize_catalog_path_str(p));
        }
        if ordered.len() >= MAX_RECENT_CATALOGS {
            break;
        }
    }

    ordered
        .into_iter()
        .map(|path_str| {
            let p = Path::new(&path_str);
            RecentCatalogEntry {
                name: catalog_display_name(p),
                exists: p.is_dir(),
                is_package: is_wcat_package_path(p),
                path: path_str,
            }
        })
        .collect()
}

fn catalog_has_missing_wsheet_paths(conn: &Connection) -> bool {
    let Ok(mut stmt) = conn.prepare("SELECT wsheet_path FROM sheets") else {
        return false;
    };
    let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) else {
        return false;
    };
    for path_str in rows.flatten() {
        if !Path::new(&path_str).is_file() {
            return true;
        }
    }
    false
}

fn build_ready_startup_status(
    target: PathBuf,
    app_config_dir: &Path,
    default_parent_dir: String,
    default_catalog_name: String,
) -> (PathBuf, StartupCatalogStatus) {
    if let Err(err) = ensure_library_structure(&target) {
        eprintln!(
            "[WarmSheet] Failed ensuring existing catalog structure '{}': {err}",
            target.display()
        );
    }
    let needs_rescan = open_catalog_db(&target)
        .ok()
        .map(|c| catalog_has_missing_wsheet_paths(&c))
        .unwrap_or(false);
    if needs_rescan {
        let presets = all_presets(Some(app_config_dir));
        if let Err(err) = rescan_library(&target, &presets) {
            eprintln!(
                "[WarmSheet] Auto-rescan on moved catalog '{}' failed: {err}",
                target.display()
            );
        }
    }
    let info = open_catalog_db(&target)
        .ok()
        .and_then(|c| get_catalog_info_with_config(&c, &target, Some(app_config_dir)).ok());
    let recent = info
        .as_ref()
        .map(|i| i.recent_catalogs.clone())
        .unwrap_or_else(|| build_recent_catalog_entries_readonly(app_config_dir));
    let expected_path = target.to_string_lossy().to_string();
    (
        target,
        StartupCatalogStatus {
            status: "ready".into(),
            expected_path,
            default_parent_dir,
            default_catalog_name,
            catalog_info: info,
            recent_catalogs: recent,
        },
    )
}

pub fn resolve_startup_catalog_status(
    app_config_dir: &Path,
    docs_root: &Path,
) -> (PathBuf, StartupCatalogStatus) {
    let default_parent_dir = docs_root.to_string_lossy().to_string();
    let default_catalog_name = DEFAULT_CATALOG_PACKAGE_NAME.to_string();

    if library_config_path(app_config_dir).is_file() {
        let cfg = load_library_config(app_config_dir);
        let saved = cfg.library_dir.trim();
        if !saved.is_empty() {
            let target = PathBuf::from(saved);
            if target.is_dir() {
                return build_ready_startup_status(
                    target,
                    app_config_dir,
                    default_parent_dir,
                    default_catalog_name,
                );
            } else {
                return (
                    target.clone(),
                    StartupCatalogStatus {
                        status: "missing".into(),
                        expected_path: target.to_string_lossy().to_string(),
                        default_parent_dir,
                        default_catalog_name,
                        catalog_info: None,
                        recent_catalogs: build_recent_catalog_entries_readonly(app_config_dir),
                    },
                );
            }
        }
    }

    let legacy = docs_root.join(LEGACY_CATALOG_DIR_NAME);
    let pkg = docs_root.join(DEFAULT_CATALOG_PACKAGE_NAME);

    if legacy.is_dir() {
        build_ready_startup_status(
            legacy,
            app_config_dir,
            default_parent_dir,
            default_catalog_name,
        )
    } else if pkg.is_dir() {
        build_ready_startup_status(
            pkg,
            app_config_dir,
            default_parent_dir,
            default_catalog_name,
        )
    } else {
        (
            pkg.clone(),
            StartupCatalogStatus {
                status: "first_run".into(),
                expected_path: pkg.to_string_lossy().to_string(),
                default_parent_dir,
                default_catalog_name,
                catalog_info: None,
                recent_catalogs: build_recent_catalog_entries_readonly(app_config_dir),
            },
        )
    }
}

pub fn build_recent_catalog_entries(
    app_config_dir: &Path,
    active_library_dir: &Path,
) -> Vec<RecentCatalogEntry> {
    let cfg = load_library_config(app_config_dir);
    let mut ordered: Vec<String> = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();

    for raw in cfg.recent_libraries {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let p = Path::new(trimmed);
        let key = canonical_match_key(p);
        if seen_keys.insert(key) {
            ordered.push(normalize_catalog_path_str(p));
        }
    }

    ordered.truncate(MAX_RECENT_CATALOGS);

    let active_norm = normalize_catalog_path_str(active_library_dir);
    let active_key = canonical_match_key(active_library_dir);
    if !active_norm.is_empty()
        && !ordered
            .iter()
            .any(|p| canonical_match_key(Path::new(p)) == active_key)
    {
        ordered.insert(0, active_norm);
        ordered.truncate(MAX_RECENT_CATALOGS);
    }

    ordered
        .into_iter()
        .map(|path_str| {
            let p = Path::new(&path_str);
            RecentCatalogEntry {
                name: catalog_display_name(p),
                exists: p.is_dir(),
                is_package: is_wcat_package_path(p),
                path: path_str,
            }
        })
        .collect()
}

pub fn sheets_dir(library_dir: &Path) -> PathBuf {
    library_dir.join("sheets")
}

pub fn thumbs_dir(library_dir: &Path) -> PathBuf {
    library_dir.join("thumbs")
}

pub fn thumb_path_for_sheet(library_dir: &Path, sheet_id: &str) -> PathBuf {
    thumbs_dir(library_dir).join(format!("{sheet_id}.jpg"))
}

pub fn db_path(library_dir: &Path) -> PathBuf {
    library_dir.join(CATALOG_DB_FILENAME)
}

fn normalize_path_for_containment(path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(path) {
        return strip_windows_verbatim_prefix(canon);
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
        if !parent.as_os_str().is_empty() {
            if let Ok(canon_parent) = fs::canonicalize(parent) {
                return strip_windows_verbatim_prefix(canon_parent).join(name);
            }
        }
    }
    strip_windows_verbatim_prefix(path.to_path_buf())
}

pub fn is_path_inside_sheets_dir(library_dir: &Path, candidate: &Path) -> bool {
    let norm_sheets = normalize_path_for_containment(&sheets_dir(library_dir));
    let norm_cand = normalize_path_for_containment(candidate);
    #[cfg(windows)]
    {
        let s_comps: Vec<String> = norm_sheets
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
            .collect();
        let c_comps: Vec<String> = norm_cand
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
            .collect();
        c_comps.len() > s_comps.len() && c_comps[..s_comps.len()] == s_comps[..]
    }
    #[cfg(not(windows))]
    {
        norm_cand.starts_with(&norm_sheets) && norm_cand != norm_sheets
    }
}

pub fn has_managed_sheet_entry(conn: &Connection, library_dir: &Path, sheet_id: &str) -> bool {
    let existing: Option<String> = conn
        .query_row(
            "SELECT wsheet_path FROM sheets WHERE id = ?1",
            params![sheet_id],
            |row| row.get::<_, String>(0),
        )
        .ok();
    match existing {
        Some(path_str) => is_path_inside_sheets_dir(library_dir, Path::new(&path_str)),
        None => false,
    }
}

#[cfg(target_os = "macos")]
mod macos_finder_ext {
    use std::ffi::c_void;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFURLHasHiddenExtensionKey: *const c_void;
        static kCFBooleanTrue: *const c_void;

        fn CFURLCreateFromFileSystemRepresentation(
            allocator: *const c_void,
            buffer: *const u8,
            buf_len: isize,
            is_directory: u8,
        ) -> *const c_void;

        fn CFURLSetResourcePropertyForKey(
            url: *const c_void,
            key: *const c_void,
            property_value: *const c_void,
            error: *mut *const c_void,
        ) -> u8;

        #[cfg(test)]
        fn CFURLCopyResourcePropertyForKey(
            url: *const c_void,
            key: *const c_void,
            property_value_type_ref_ptr: *mut *const c_void,
            error: *mut *const c_void,
        ) -> u8;

        #[cfg(test)]
        fn CFBooleanGetValue(boolean: *const c_void) -> u8;

        fn CFRelease(cf: *const c_void);
    }

    pub fn set_extension_hidden(path: &Path) {
        let bytes = path.as_os_str().as_bytes();
        if bytes.is_empty() {
            return;
        }
        unsafe {
            let url = CFURLCreateFromFileSystemRepresentation(
                std::ptr::null(),
                bytes.as_ptr(),
                bytes.len() as isize,
                u8::from(path.is_dir()),
            );
            if url.is_null() {
                return;
            }
            let mut err: *const c_void = std::ptr::null();
            let _ok = CFURLSetResourcePropertyForKey(
                url,
                kCFURLHasHiddenExtensionKey,
                kCFBooleanTrue,
                &mut err,
            );
            if !err.is_null() {
                CFRelease(err);
            }
            CFRelease(url);
        }
    }

    #[cfg(test)]
    pub fn is_extension_hidden(path: &Path) -> Option<bool> {
        let bytes = path.as_os_str().as_bytes();
        if bytes.is_empty() {
            return None;
        }
        unsafe {
            let url = CFURLCreateFromFileSystemRepresentation(
                std::ptr::null(),
                bytes.as_ptr(),
                bytes.len() as isize,
                u8::from(path.is_dir()),
            );
            if url.is_null() {
                return None;
            }
            let mut value: *const c_void = std::ptr::null();
            let mut err: *const c_void = std::ptr::null();
            let ok = CFURLCopyResourcePropertyForKey(
                url,
                kCFURLHasHiddenExtensionKey,
                &mut value,
                &mut err,
            );
            let result = if ok != 0 && !value.is_null() {
                let hidden = CFBooleanGetValue(value) != 0;
                CFRelease(value);
                Some(hidden)
            } else {
                None
            };
            if !err.is_null() {
                CFRelease(err);
            }
            CFRelease(url);
            result
        }
    }
}

/// Best-effort macOS Finder extension hiding for `.wcat` catalog packages via
/// Foundation/CoreFoundation `NSURLHasHiddenExtensionKey` (`kCFURLHasHiddenExtensionKey`).
/// No-op on non-macOS platforms and never fails catalog creation or opening.
#[cfg(target_os = "macos")]
pub fn hide_wcat_extension_on_macos(path: &Path) {
    if is_wcat_package_path(path) && path.exists() {
        macos_finder_ext::set_extension_hidden(path);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn hide_wcat_extension_on_macos(_path: &Path) {}

pub fn ensure_library_structure(library_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(sheets_dir(library_dir))
        .map_err(|e| format!("Failed creating library sheets dir: {e}"))?;
    fs::create_dir_all(thumbs_dir(library_dir))
        .map_err(|e| format!("Failed creating library thumbs dir: {e}"))?;
    hide_wcat_extension_on_macos(library_dir);
    let _conn = open_catalog_db(library_dir)?;
    Ok(())
}

/// Opens (and initializes if needed) `<library_dir>/catalog.db` with FK & WAL enabled.
pub fn open_catalog_db(library_dir: &Path) -> Result<Connection, String> {
    fs::create_dir_all(library_dir)
        .map_err(|e| format!("Failed creating library directory: {e}"))?;
    let path = db_path(library_dir);
    let conn = Connection::open(&path)
        .map_err(|e| format!("Failed opening SQLite catalog '{}': {e}", path.display()))?;

    conn.execute_batch(
        "
        PRAGMA foreign_keys = ON;
        PRAGMA journal_mode = WAL;

        CREATE TABLE IF NOT EXISTS sheets (
            id TEXT PRIMARY KEY,
            roll_title TEXT NOT NULL,
            primary_date TEXT NOT NULL,
            dates_display TEXT NOT NULL,
            film_stock_id TEXT NOT NULL,
            format TEXT NOT NULL,
            development_process TEXT NOT NULL,
            developer_or_lab TEXT NOT NULL,
            camera_lens_display TEXT NOT NULL,
            cut_count INTEGER NOT NULL,
            picked_count INTEGER NOT NULL,
            rejected_count INTEGER NOT NULL,
            wsheet_path TEXT NOT NULL,
            thumb_path TEXT,
            updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS sheet_dates (
            sheet_id TEXT NOT NULL,
            shot_date TEXT NOT NULL,
            note TEXT NOT NULL DEFAULT '',
            lat REAL,
            lng REAL,
            PRIMARY KEY (sheet_id, shot_date),
            FOREIGN KEY(sheet_id) REFERENCES sheets(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS sheet_cameras (
            sheet_id TEXT NOT NULL,
            camera_name TEXT NOT NULL,
            PRIMARY KEY (sheet_id, camera_name),
            FOREIGN KEY(sheet_id) REFERENCES sheets(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS sheet_lenses (
            sheet_id TEXT NOT NULL,
            lens_name TEXT NOT NULL,
            PRIMARY KEY (sheet_id, lens_name),
            FOREIGN KEY(sheet_id) REFERENCES sheets(id) ON DELETE CASCADE
        );

        CREATE INDEX IF NOT EXISTS idx_sheet_dates_shot_date ON sheet_dates(shot_date);
        CREATE INDEX IF NOT EXISTS idx_sheet_cameras_camera_name ON sheet_cameras(camera_name);
        CREATE INDEX IF NOT EXISTS idx_sheet_lenses_lens_name ON sheet_lenses(lens_name);
        CREATE INDEX IF NOT EXISTS idx_sheets_film_stock_id ON sheets(film_stock_id);
        CREATE INDEX IF NOT EXISTS idx_sheets_development_process ON sheets(development_process);
        ",
    )
    .map_err(|e| format!("Failed initializing catalog schema: {e}"))?;

    // Safe auto-migration for pre-existing catalog.db files missing note/lat/lng on sheet_dates
    let existing_cols: HashSet<String> = {
        let mut stmt = conn
            .prepare("PRAGMA table_info(sheet_dates)")
            .map_err(|e| format!("Failed inspecting sheet_dates schema: {e}"))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|e| format!("Failed reading sheet_dates table_info: {e}"))?;
        rows.filter_map(|r| r.ok())
            .map(|c| c.to_ascii_lowercase())
            .collect()
    };

    if !existing_cols.contains("note") {
        conn.execute(
            "ALTER TABLE sheet_dates ADD COLUMN note TEXT NOT NULL DEFAULT ''",
            [],
        )
        .map_err(|e| format!("Failed migrating sheet_dates.note column: {e}"))?;
    }
    if !existing_cols.contains("lat") {
        conn.execute("ALTER TABLE sheet_dates ADD COLUMN lat REAL", [])
            .map_err(|e| format!("Failed migrating sheet_dates.lat column: {e}"))?;
    }
    if !existing_cols.contains("lng") {
        conn.execute("ALTER TABLE sheet_dates ADD COLUMN lng REAL", [])
            .map_err(|e| format!("Failed migrating sheet_dates.lng column: {e}"))?;
    }

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_sheet_dates_note ON sheet_dates(note)",
        [],
    )
    .map_err(|e| format!("Failed creating idx_sheet_dates_note index: {e}"))?;

    Ok(conn)
}

fn format_to_code(fmt: &FilmFormat) -> &'static str {
    match fmt {
        FilmFormat::Format135 => "135",
        FilmFormat::Format135Xpan => "135_xpan",
        FilmFormat::Format120_6x45 => "120_6x45",
        FilmFormat::Format120_6x6 => "120_6x6",
        FilmFormat::Format120_6x7 => "120_6x7",
        FilmFormat::Format120_6x9 => "120_6x9",
        FilmFormat::Format120_6x12 => "120_6x12",
        FilmFormat::Format120_6x17 => "120_6x17",
        FilmFormat::Format120P27 => "120_p27",
        FilmFormat::Format120P27Ccw => "120_p27_ccw",
    }
}

fn slugify_title(title: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 36 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "roll".to_string()
    } else {
        trimmed
    }
}

fn sanitize_date_for_filename(raw: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 24 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        Utc::now().format("%Y-%m-%d").to_string()
    } else {
        trimmed
    }
}

/// Computes the managed `.wsheet` path inside `<library_dir>/sheets/<YYYY>/<YYYY-MM-DD>_<slug>_<short_id>.wsheet`.
/// If `project.project_path` is already inside `library_dir`, keeps that path in place.
pub fn resolve_managed_sheet_path(library_dir: &Path, project: &WsheetProject) -> PathBuf {
    let lib_canon = fs::canonicalize(library_dir).unwrap_or_else(|_| library_dir.to_path_buf());
    if let Some(existing) = project.project_path.as_deref() {
        let existing_path = PathBuf::from(existing);
        let existing_parent = existing_path
            .parent()
            .and_then(|p| fs::canonicalize(p).ok())
            .unwrap_or_else(|| existing_path.parent().unwrap_or_else(|| Path::new("")).to_path_buf());
        if existing_parent.starts_with(&lib_canon) || existing_path.starts_with(library_dir) {
            return existing_path;
        }
    }

    let raw_primary_date = project
        .shot_dates
        .first()
        .cloned()
        .filter(|d| !d.trim().is_empty())
        .unwrap_or_else(|| Utc::now().format("%Y-%m-%d").to_string());
    let primary_date = sanitize_date_for_filename(&raw_primary_date);

    let year = primary_date
        .get(0..4)
        .filter(|y| y.chars().all(|c| c.is_ascii_digit()))
        .map(|s| s.to_string())
        .unwrap_or_else(|| Utc::now().format("%Y").to_string());

    let slug = slugify_title(&project.roll_title);
    let short_id: String = project
        .id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .collect();
    let short_id = if short_id.is_empty() {
        "00000000".to_string()
    } else {
        short_id
    };

    sheets_dir(library_dir)
        .join(year)
        .join(format!("{primary_date}_{slug}_{short_id}.wsheet"))
}

/// Upserts a normalized `WsheetProject` and its child date/camera/lens tags into `catalog.db`.
pub fn upsert_sheet(
    conn: &mut Connection,
    project: &WsheetProject,
    wsheet_path: &Path,
    thumb_path: Option<&str>,
) -> Result<CatalogSheetEntry, String> {
    let mut normalized = project.clone();
    normalized.recompute_stats();

    let primary_date = normalized
        .shot_dates
        .first()
        .cloned()
        .unwrap_or_default();
    let dates_display = normalized.dates_display();
    let camera_lens_display = normalized.camera_lens_display();
    let format_code = format_to_code(&normalized.format).to_string();
    let wsheet_path_str = wsheet_path.to_string_lossy().to_string();
    let updated_at = Utc::now().to_rfc3339();

    let tx = conn
        .transaction()
        .map_err(|e| format!("Failed starting catalog transaction: {e}"))?;

    tx.execute(
        "
        INSERT INTO sheets (
            id, roll_title, primary_date, dates_display, film_stock_id, format,
            development_process, developer_or_lab, camera_lens_display,
            cut_count, picked_count, rejected_count, wsheet_path, thumb_path, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
        ON CONFLICT(id) DO UPDATE SET
            roll_title = excluded.roll_title,
            primary_date = excluded.primary_date,
            dates_display = excluded.dates_display,
            film_stock_id = excluded.film_stock_id,
            format = excluded.format,
            development_process = excluded.development_process,
            developer_or_lab = excluded.developer_or_lab,
            camera_lens_display = excluded.camera_lens_display,
            cut_count = excluded.cut_count,
            picked_count = excluded.picked_count,
            rejected_count = excluded.rejected_count,
            wsheet_path = excluded.wsheet_path,
            thumb_path = COALESCE(excluded.thumb_path, sheets.thumb_path),
            updated_at = excluded.updated_at
        ",
        params![
            normalized.id,
            normalized.roll_title,
            primary_date,
            dates_display,
            normalized.film_stock_id,
            format_code,
            normalized.development_process,
            normalized.developer_or_lab,
            camera_lens_display,
            normalized.cut_count as i64,
            normalized.picked_count as i64,
            normalized.rejected_count as i64,
            wsheet_path_str,
            thumb_path,
            updated_at,
        ],
    )
    .map_err(|e| format!("Failed upserting sheet row: {e}"))?;

    tx.execute("DELETE FROM sheet_dates WHERE sheet_id = ?1", params![normalized.id])
        .map_err(|e| format!("Failed clearing sheet_dates: {e}"))?;
    let mut date_entries: BTreeMap<String, DateSessionEntry> = BTreeMap::new();
    for d in &normalized.shot_dates {
        let (note, lat, lng) = if let Some(entry) = normalized.date_entries.get(d) {
            if !entry.is_empty() {
                date_entries.insert(d.clone(), entry.clone());
            }
            (entry.note.as_str(), entry.lat, entry.lng)
        } else {
            ("", None, None)
        };
        tx.execute(
            "INSERT OR IGNORE INTO sheet_dates (sheet_id, shot_date, note, lat, lng) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![normalized.id, d, note, lat, lng],
        )
        .map_err(|e| format!("Failed inserting sheet_date: {e}"))?;
    }

    tx.execute("DELETE FROM sheet_cameras WHERE sheet_id = ?1", params![normalized.id])
        .map_err(|e| format!("Failed clearing sheet_cameras: {e}"))?;
    for c in &normalized.cameras {
        tx.execute(
            "INSERT OR IGNORE INTO sheet_cameras (sheet_id, camera_name) VALUES (?1, ?2)",
            params![normalized.id, c],
        )
        .map_err(|e| format!("Failed inserting sheet_camera: {e}"))?;
    }

    tx.execute("DELETE FROM sheet_lenses WHERE sheet_id = ?1", params![normalized.id])
        .map_err(|e| format!("Failed clearing sheet_lenses: {e}"))?;
    for l in &normalized.lenses {
        tx.execute(
            "INSERT OR IGNORE INTO sheet_lenses (sheet_id, lens_name) VALUES (?1, ?2)",
            params![normalized.id, l],
        )
        .map_err(|e| format!("Failed inserting sheet_lens: {e}"))?;
    }

    tx.commit()
        .map_err(|e| format!("Failed committing catalog upsert: {e}"))?;

    Ok(CatalogSheetEntry {
        id: normalized.id,
        roll_title: normalized.roll_title,
        primary_date,
        dates_display,
        shot_dates: normalized.shot_dates,
        date_entries,
        cameras: normalized.cameras,
        lenses: normalized.lenses,
        film_stock_id: normalized.film_stock_id,
        format: format_code,
        development_process: normalized.development_process,
        developer_or_lab: normalized.developer_or_lab,
        cut_count: normalized.cut_count,
        picked_count: normalized.picked_count,
        rejected_count: normalized.rejected_count,
        wsheet_path: wsheet_path_str,
        thumb_path: thumb_path.map(|s| s.to_string()),
        updated_at,
    })
}

fn fetch_child_strings(conn: &Connection, sql: &str, sheet_id: &str) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(sql)
        .map_err(|e| format!("Failed preparing child query: {e}"))?;
    let rows = stmt
        .query_map(params![sheet_id], |row| row.get::<_, String>(0))
        .map_err(|e| format!("Failed querying child rows: {e}"))?;
    let mut out = Vec::new();
    for r in rows {
        if let Ok(v) = r {
            out.push(v);
        }
    }
    Ok(out)
}

fn fetch_sheet_dates_and_entries(
    conn: &Connection,
    sheet_id: &str,
) -> Result<(Vec<String>, BTreeMap<String, DateSessionEntry>), String> {
    let mut stmt = conn
        .prepare(
            "SELECT shot_date, note, lat, lng FROM sheet_dates WHERE sheet_id = ?1 ORDER BY shot_date ASC",
        )
        .map_err(|e| format!("Failed preparing sheet_dates query: {e}"))?;
    let rows = stmt
        .query_map(params![sheet_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<f64>>(2)?,
                row.get::<_, Option<f64>>(3)?,
            ))
        })
        .map_err(|e| format!("Failed querying sheet_dates rows: {e}"))?;

    let mut dates = Vec::new();
    let mut date_entries = BTreeMap::new();
    for r in rows {
        if let Ok((shot_date, note, lat, lng)) = r {
            let entry = DateSessionEntry {
                note: note.trim().to_string(),
                lat,
                lng,
            };
            if !entry.is_empty() {
                date_entries.insert(shot_date.clone(), entry);
            }
            dates.push(shot_date);
        }
    }
    Ok((dates, date_entries))
}

/// Queries catalog sheets with multi-date, camera, lens, stock, development, and text search filters.
pub fn query_sheets(
    conn: &Connection,
    filter: &CatalogFilter,
) -> Result<Vec<CatalogSheetEntry>, String> {
    let mut clauses: Vec<String> = Vec::new();
    let mut values: Vec<Value> = Vec::new();

    if let Some(date) = filter.date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        clauses.push(
            "(EXISTS (SELECT 1 FROM sheet_dates sd WHERE sd.sheet_id = s.id AND sd.shot_date = ?) OR s.primary_date = ?)".to_string(),
        );
        values.push(Value::Text(date.to_string()));
        values.push(Value::Text(date.to_string()));
    } else if let (Some(y), Some(m)) = (filter.year, filter.month) {
        let prefix = format!("{y:04}-{m:02}-%");
        clauses.push(
            "(EXISTS (SELECT 1 FROM sheet_dates sd WHERE sd.sheet_id = s.id AND sd.shot_date LIKE ?) OR s.primary_date LIKE ?)".to_string(),
        );
        values.push(Value::Text(prefix.clone()));
        values.push(Value::Text(prefix));
    } else if let Some(y) = filter.year {
        let prefix = format!("{y:04}-%");
        clauses.push(
            "(EXISTS (SELECT 1 FROM sheet_dates sd WHERE sd.sheet_id = s.id AND sd.shot_date LIKE ?) OR s.primary_date LIKE ?)".to_string(),
        );
        values.push(Value::Text(prefix.clone()));
        values.push(Value::Text(prefix));
    } else if let Some(m) = filter.month {
        let pattern = format!("____-{m:02}-%");
        clauses.push(
            "(EXISTS (SELECT 1 FROM sheet_dates sd WHERE sd.sheet_id = s.id AND sd.shot_date LIKE ?) OR s.primary_date LIKE ?)".to_string(),
        );
        values.push(Value::Text(pattern.clone()));
        values.push(Value::Text(pattern));
    }

    if let Some(cam) = filter.camera.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        clauses.push(
            "EXISTS (SELECT 1 FROM sheet_cameras sc WHERE sc.sheet_id = s.id AND sc.camera_name = ?)".to_string(),
        );
        values.push(Value::Text(cam.to_string()));
    }

    if let Some(lens) = filter.lens.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        clauses.push(
            "EXISTS (SELECT 1 FROM sheet_lenses sl WHERE sl.sheet_id = s.id AND sl.lens_name = ?)".to_string(),
        );
        values.push(Value::Text(lens.to_string()));
    }

    if let Some(stock) = filter
        .film_stock_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        clauses.push("s.film_stock_id = ?".to_string());
        values.push(Value::Text(stock.to_string()));
    }

    if let Some(proc_name) = filter
        .development_process
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        clauses.push("s.development_process = ?".to_string());
        values.push(Value::Text(proc_name.to_string()));
    }

    if let Some(dev_lab) = filter
        .developer_or_lab
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        clauses.push("s.developer_or_lab = ?".to_string());
        values.push(Value::Text(dev_lab.to_string()));
    }

    if let Some(q) = filter
        .search_query
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let pat = format!("%{}%", q.to_lowercase());
        clauses.push(
            "(LOWER(s.roll_title) LIKE ? OR LOWER(s.film_stock_id) LIKE ? OR LOWER(s.camera_lens_display) LIKE ? OR LOWER(s.developer_or_lab) LIKE ? OR LOWER(s.dates_display) LIKE ? OR EXISTS (SELECT 1 FROM sheet_dates sd WHERE sd.sheet_id = s.id AND LOWER(sd.note) LIKE ?))".to_string(),
        );
        for _ in 0..6 {
            values.push(Value::Text(pat.clone()));
        }
    }

    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };

    let sql = format!(
        "
        SELECT
            s.id, s.roll_title, s.primary_date, s.dates_display, s.film_stock_id,
            s.format, s.development_process, s.developer_or_lab,
            s.cut_count, s.picked_count, s.rejected_count,
            s.wsheet_path, s.thumb_path, s.updated_at
        FROM sheets s
        {where_sql}
        ORDER BY s.primary_date DESC, s.updated_at DESC
        "
    );

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("Failed preparing catalog query: {e}"))?;

    let rows = stmt
        .query_map(params_from_iter(values.iter()), |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, i64>(8)?,
                row.get::<_, i64>(9)?,
                row.get::<_, i64>(10)?,
                row.get::<_, String>(11)?,
                row.get::<_, Option<String>>(12)?,
                row.get::<_, String>(13)?,
            ))
        })
        .map_err(|e| format!("Failed executing catalog query: {e}"))?;

    let mut entries = Vec::new();
    for r in rows {
        let (
            id,
            roll_title,
            primary_date,
            dates_display,
            film_stock_id,
            format,
            development_process,
            developer_or_lab,
            cut_count,
            picked_count,
            rejected_count,
            wsheet_path,
            thumb_path,
            updated_at,
        ) = r.map_err(|e| format!("Failed reading catalog row: {e}"))?;

        let (shot_dates, date_entries) = fetch_sheet_dates_and_entries(conn, &id)?;
        let cameras = fetch_child_strings(
            conn,
            "SELECT camera_name FROM sheet_cameras WHERE sheet_id = ?1 ORDER BY camera_name ASC",
            &id,
        )?;
        let lenses = fetch_child_strings(
            conn,
            "SELECT lens_name FROM sheet_lenses WHERE sheet_id = ?1 ORDER BY lens_name ASC",
            &id,
        )?;

        entries.push(CatalogSheetEntry {
            id,
            roll_title,
            primary_date,
            dates_display,
            shot_dates,
            date_entries,
            cameras,
            lenses,
            film_stock_id,
            format,
            development_process,
            developer_or_lab,
            cut_count: cut_count.max(0) as usize,
            picked_count: picked_count.max(0) as usize,
            rejected_count: rejected_count.max(0) as usize,
            wsheet_path,
            thumb_path,
            updated_at,
        });
    }

    Ok(entries)
}

fn query_distinct_strings(conn: &Connection, sql: &str) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(sql)
        .map_err(|e| format!("Failed preparing facet query: {e}"))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| format!("Failed running facet query: {e}"))?;
    let mut out = Vec::new();
    for r in rows {
        if let Ok(s) = r {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_string());
            }
        }
    }
    Ok(out)
}

/// Returns deduplicated, sorted filter facets across the entire SQLite catalog.
pub fn get_facets(conn: &Connection) -> Result<CatalogFacets, String> {
    let mut year_set: BTreeSet<i32> = BTreeSet::new();
    for sql in [
        "SELECT DISTINCT substr(shot_date, 1, 4) FROM sheet_dates WHERE length(shot_date) >= 4",
        "SELECT DISTINCT substr(primary_date, 1, 4) FROM sheets WHERE length(primary_date) >= 4",
    ] {
        for y_str in query_distinct_strings(conn, sql)? {
            if let Ok(y) = y_str.parse::<i32>() {
                year_set.insert(y);
            }
        }
    }
    let years: Vec<i32> = year_set.into_iter().rev().collect();

    let cameras = query_distinct_strings(
        conn,
        "SELECT DISTINCT camera_name FROM sheet_cameras ORDER BY camera_name COLLATE NOCASE ASC",
    )?;
    let lenses = query_distinct_strings(
        conn,
        "SELECT DISTINCT lens_name FROM sheet_lenses ORDER BY lens_name COLLATE NOCASE ASC",
    )?;
    let film_stock_ids = query_distinct_strings(
        conn,
        "SELECT DISTINCT film_stock_id FROM sheets WHERE film_stock_id != '' ORDER BY film_stock_id ASC",
    )?;
    let development_processes = query_distinct_strings(
        conn,
        "SELECT DISTINCT development_process FROM sheets WHERE development_process != '' ORDER BY development_process ASC",
    )?;
    let developers_or_labs = query_distinct_strings(
        conn,
        "SELECT DISTINCT developer_or_lab FROM sheets WHERE developer_or_lab != '' ORDER BY developer_or_lab COLLATE NOCASE ASC",
    )?;
    let date_notes = query_distinct_strings(
        conn,
        "SELECT DISTINCT TRIM(note) FROM sheet_dates WHERE TRIM(note) != '' ORDER BY TRIM(note) COLLATE NOCASE ASC",
    )?;

    Ok(CatalogFacets {
        years,
        cameras,
        lenses,
        film_stock_ids,
        development_processes,
        developers_or_labs,
        date_notes,
    })
}

pub fn get_catalog_info_with_config(
    conn: &Connection,
    library_dir: &Path,
    app_config_dir: Option<&Path>,
) -> Result<CatalogInfo, String> {
    let total: i64 = conn
        .query_row("SELECT COUNT(*) FROM sheets", [], |row| row.get(0))
        .map_err(|e| format!("Failed counting catalog sheets: {e}"))?;
    let facets = get_facets(conn)?;
    let normalized_dir = normalize_catalog_path_str(library_dir);
    let catalog_name = catalog_display_name(Path::new(&normalized_dir));
    let recent_catalogs = match app_config_dir {
        Some(cfg_dir) => build_recent_catalog_entries(cfg_dir, library_dir),
        None => Vec::new(),
    };
    Ok(CatalogInfo {
        library_dir: normalized_dir,
        catalog_name,
        total_sheets: total.max(0) as usize,
        years: facets.years,
        recent_catalogs,
    })
}

fn has_forbidden_catalog_name_char(c: char) -> bool {
    matches!(
        c,
        '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*'
    ) || c.is_control()
}

pub fn create_catalog_package_at(
    parent_dir: &Path,
    raw_name: &str,
    app_config_dir: &Path,
) -> Result<(PathBuf, CatalogInfo), String> {
    if raw_name.trim().is_empty() {
        return Err("카탈로그 이름을 입력해주세요.".to_string());
    }
    let cleaned_leading = raw_name.trim_start();
    if cleaned_leading == "."
        || cleaned_leading == ".."
        || cleaned_leading.chars().any(has_forbidden_catalog_name_char)
    {
        return Err(
            "카탈로그 이름에 사용할 수 없는 문자(/, \\, :, *, ?, \", <, >, |) 또는 제어문자가 포함되어 있습니다."
                .to_string(),
        );
    }
    if cleaned_leading.ends_with('.') || cleaned_leading.ends_with(char::is_whitespace) {
        return Err("카탈로그 이름 끝에 공백이나 마침표를 사용할 수 없습니다.".to_string());
    }

    let has_wcat_ext = cleaned_leading.as_bytes().len() >= 5
        && cleaned_leading.as_bytes()[cleaned_leading.as_bytes().len() - 5..]
            .eq_ignore_ascii_case(b".wcat");

    let final_name = if has_wcat_ext {
        let raw_stem = &cleaned_leading[..cleaned_leading.len() - 5];
        if raw_stem.trim().is_empty() {
            return Err("카탈로그 이름을 입력해주세요.".to_string());
        }
        if raw_stem == "." || raw_stem == ".." {
            return Err(
                "카탈로그 이름에 사용할 수 없는 문자(/, \\, :, *, ?, \", <, >, |) 또는 제어문자가 포함되어 있습니다."
                    .to_string(),
            );
        }
        if raw_stem.ends_with('.') || raw_stem.ends_with(char::is_whitespace) {
            return Err("카탈로그 이름 끝에 공백이나 마침표를 사용할 수 없습니다.".to_string());
        }
        cleaned_leading.to_string()
    } else {
        format!("{cleaned_leading}.wcat")
    };

    if !parent_dir.is_dir() {
        return Err(format!(
            "카탈로그를 생성할 상위 폴더가 존재하지 않습니다: {}",
            parent_dir.display()
        ));
    }

    let target = parent_dir.join(&final_name);
    if target.exists() {
        let blocked = if target.is_dir() {
            fs::read_dir(&target)
                .map(|mut it| it.next().is_some())
                .unwrap_or(true)
        } else {
            true
        };
        if blocked {
            return Err("이미 같은 이름의 카탈로그가 존재합니다.".to_string());
        }
    }

    ensure_library_structure(&target)?;
    hide_wcat_extension_on_macos(&target);
    let canonical_target = fs::canonicalize(&target).unwrap_or(target);
    record_recent_library(app_config_dir, &canonical_target)?;
    let conn = open_catalog_db(&canonical_target)?;
    let info = get_catalog_info_with_config(&conn, &canonical_target, Some(app_config_dir))?;
    Ok((canonical_target, info))
}

pub fn resolve_and_validate_catalog_path(raw_path: &Path) -> Result<PathBuf, String> {
    let dir = if raw_path.is_file() {
        let is_catalog_db = raw_path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.eq_ignore_ascii_case(CATALOG_DB_FILENAME))
            .unwrap_or(false);
        if is_catalog_db {
            match raw_path.parent() {
                Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
                _ => PathBuf::from("."),
            }
        } else {
            return Err(
                "선택한 파일은 WarmSheet 카탈로그가 아닙니다 (.wcat 패키지, 카탈로그 폴더, 또는 catalog.db 파일을 선택해주세요)."
                    .to_string(),
            );
        }
    } else {
        raw_path.to_path_buf()
    };

    if !dir.is_dir() {
        return Err(format!(
            "카탈로그 폴더를 찾을 수 없습니다: {}",
            raw_path.display()
        ));
    }

    let is_valid = is_wcat_package_path(&dir)
        || dir.join(CATALOG_DB_FILENAME).is_file()
        || dir.join("sheets").is_dir();
    if !is_valid {
        return Err(
            "유효한 WarmSheet 카탈로그가 아닙니다 (.wcat 패키지이거나 catalog.db 또는 sheets 폴더가 포함되어야 합니다)."
                .to_string(),
        );
    }

    Ok(fs::canonicalize(&dir).unwrap_or(dir))
}

pub fn open_catalog_package_at(
    raw_path: &Path,
    app_config_dir: &Path,
    presets: &[FilmStockPreset],
) -> Result<(PathBuf, CatalogInfo), String> {
    let target = resolve_and_validate_catalog_path(raw_path)?;
    ensure_library_structure(&target)?;
    let _ = rescan_library(&target, presets)?;
    record_recent_library(app_config_dir, &target)?;
    let conn = open_catalog_db(&target)?;
    let info = get_catalog_info_with_config(&conn, &target, Some(app_config_dir))?;
    Ok((target, info))
}

/// Imports an external `.wsheet` file into `catalog.db`, generating its catalog thumbnail.
pub fn import_wsheet_file(
    library_dir: &Path,
    wsheet_path: &Path,
    presets: &[FilmStockPreset],
) -> Result<CatalogSheetEntry, String> {
    let raw = fs::read_to_string(wsheet_path)
        .map_err(|e| format!("Failed reading .wsheet '{}': {e}", wsheet_path.display()))?;
    let mut project: WsheetProject =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid .wsheet JSON: {e}"))?;
    let canonical = fs::canonicalize(wsheet_path).unwrap_or_else(|_| wsheet_path.to_path_buf());
    project.project_path = Some(canonical.to_string_lossy().to_string());
    refresh_source_links(&mut project);
    project.recompute_stats();

    let preset = find_preset(presets, &project.film_stock_id);
    let thumb_out = thumb_path_for_sheet(library_dir, &project.id);
    let thumb_str = render_catalog_thumbnail(&project, &preset, &thumb_out).ok();

    let mut conn = open_catalog_db(library_dir)?;
    upsert_sheet(&mut conn, &project, &canonical, thumb_str.as_deref())
}

/// Recursively rescans `<library_dir>/sheets` for `*.wsheet` files, rebuilding `catalog.db`
/// and removing entries whose `.wsheet` files no longer exist on disk.
pub fn rescan_library(
    library_dir: &Path,
    presets: &[FilmStockPreset],
) -> Result<RescanReport, String> {
    ensure_library_structure(library_dir)?;
    let mut conn = open_catalog_db(library_dir)?;

    let mut indexed_count = 0usize;
    let mut seen_ids: HashSet<String> = HashSet::new();

    for entry in WalkDir::new(sheets_dir(library_dir))
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
    {
        let path = entry.into_path();
        let is_wsheet = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.eq_ignore_ascii_case("wsheet"))
            .unwrap_or(false);
        if !is_wsheet {
            continue;
        }
        let raw = match fs::read_to_string(&path) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let mut project: WsheetProject = match serde_json::from_str(&raw) {
            Ok(p) => p,
            Err(_) => continue,
        };
        project.project_path = Some(path.to_string_lossy().to_string());
        refresh_source_links(&mut project);
        project.recompute_stats();

        let thumb_out = thumb_path_for_sheet(library_dir, &project.id);
        let thumb_str = if thumb_out.is_file() {
            Some(thumb_out.to_string_lossy().to_string())
        } else {
            let preset = find_preset(presets, &project.film_stock_id);
            render_catalog_thumbnail(&project, &preset, &thumb_out).ok()
        };

        if upsert_sheet(&mut conn, &project, &path, thumb_str.as_deref()).is_ok() {
            seen_ids.insert(project.id.clone());
            indexed_count += 1;
        }
    }

    // Prune DB entries whose .wsheet file no longer exists on disk
    let existing_rows: Vec<(String, String)> = {
        let mut stmt = conn
            .prepare("SELECT id, wsheet_path FROM sheets")
            .map_err(|e| format!("Failed listing catalog rows for prune: {e}"))?;
        let rows = stmt
            .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
            .map_err(|e| format!("Failed reading catalog rows for prune: {e}"))?;
        rows.filter_map(|r| r.ok()).collect()
    };

    let mut removed_count = 0usize;
    for (id, path_str) in existing_rows {
        if !seen_ids.contains(&id) && !Path::new(&path_str).is_file() {
            if conn.execute("DELETE FROM sheets WHERE id = ?1", params![id]).is_ok() {
                if sanitize_identifier(&id).is_some() {
                    let orphan_thumb = thumb_path_for_sheet(library_dir, &id);
                    if orphan_thumb.is_file() {
                        let _ = fs::remove_file(&orphan_thumb);
                    }
                }
                removed_count += 1;
            }
        }
    }

    Ok(RescanReport {
        indexed_count,
        removed_count,
    })
}

/// Deletes a sheet from `catalog.db` (cascading child tags), cleans up its catalog thumbnail cache,
/// and optionally deletes its `.wsheet` and `<stem>_assets/` files on disk.
pub fn delete_sheet(
    conn: &Connection,
    library_dir: &Path,
    sheet_id: &str,
    delete_files: bool,
) -> Result<bool, String> {
    let paths: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT wsheet_path, thumb_path FROM sheets WHERE id = ?1",
            params![sheet_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
        )
        .ok();

    let deleted = conn
        .execute("DELETE FROM sheets WHERE id = ?1", params![sheet_id])
        .map_err(|e| format!("Failed deleting sheet from catalog: {e}"))?;

    if sanitize_identifier(sheet_id).is_some() {
        let managed_thumb = thumb_path_for_sheet(library_dir, sheet_id);
        if managed_thumb.is_file() {
            let _ = fs::remove_file(&managed_thumb);
        }
    }

    if delete_files {
        if let Some((wsheet_str, thumb_opt)) = paths {
            let wsheet_p = PathBuf::from(&wsheet_str);
            if wsheet_p.is_file() {
                let _ = fs::remove_file(&wsheet_p);
            }
            if let Some(parent) = wsheet_p.parent() {
                let assets_dir = assets_dir_for_project(Some(&wsheet_p), parent);
                if assets_dir.is_dir() {
                    let _ = fs::remove_dir_all(&assets_dir);
                }
            }
            if let Some(thumb_str) = thumb_opt {
                let thumb_p = PathBuf::from(thumb_str);
                if thumb_p.is_file() {
                    let _ = fs::remove_file(&thumb_p);
                }
            }
        }
    }

    Ok(deleted > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::builtin_presets;

    fn make_sheet(
        id: &str,
        title: &str,
        dates: &[&str],
        cameras: &[&str],
        lenses: &[&str],
        stock: &str,
        process: &str,
        lab: &str,
    ) -> WsheetProject {
        let mut p = WsheetProject::default();
        p.id = id.to_string();
        p.roll_title = title.to_string();
        p.shot_dates = dates.iter().map(|s| s.to_string()).collect();
        p.cameras = cameras.iter().map(|s| s.to_string()).collect();
        p.lenses = lenses.iter().map(|s| s.to_string()).collect();
        p.film_stock_id = stock.to_string();
        p.development_process = process.to_string();
        p.developer_or_lab = lab.to_string();
        p.recompute_stats();
        p
    }

    #[test]
    fn catalog_upsert_filters_and_facets_for_multi_metadata_sheets() {
        let tmp = tempfile::tempdir().unwrap();
        let mut conn = open_catalog_db(tmp.path()).unwrap();

        let s1 = make_sheet(
            "sheet-001",
            "SEOUL WINTER WALK",
            &["2026-11-10", "2026-11-18"],
            &["Leica M6", "Nikon FM2"],
            &["35mm f/2 Summicron", "50mm f/1.4"],
            "kodak-portra-400",
            "C-41",
            "Chungmuro Lab",
        );
        let s2 = make_sheet(
            "sheet-002",
            "BUSAN COAST B&W",
            &["2026-12-03", "2026-12-20"],
            &["Leica M6"],
            &["28mm Elmarit"],
            "ilford-hp5-plus-400",
            "B&W",
            "Rodinal 1+50",
        );
        let s3 = make_sheet(
            "sheet-003",
            "JEJU SLIDES",
            &["2025-08-15"],
            &["Hasselblad 500C/M"],
            &["80mm Planar"],
            "fuji-velvia-50",
            "E-6",
            "Chungmuro Lab",
        );

        let p1 = tmp.path().join("s1.wsheet");
        let p2 = tmp.path().join("s2.wsheet");
        let p3 = tmp.path().join("s3.wsheet");
        upsert_sheet(&mut conn, &s1, &p1, None).unwrap();
        upsert_sheet(&mut conn, &s2, &p2, None).unwrap();
        upsert_sheet(&mut conn, &s3, &p3, None).unwrap();

        // Filter by camera shared across s1 & s2
        let leica = query_sheets(
            &conn,
            &CatalogFilter {
                camera: Some("Leica M6".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(leica.len(), 2);
        assert_eq!(leica[0].id, "sheet-002"); // 2026-12-03 DESC first
        assert_eq!(leica[1].id, "sheet-001");
        assert_eq!(leica[1].cameras, vec!["Leica M6", "Nikon FM2"]);

        // Filter by lens unique to s1
        let nikon_lens = query_sheets(
            &conn,
            &CatalogFilter {
                lens: Some("50mm f/1.4".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(nikon_lens.len(), 1);
        assert_eq!(nikon_lens[0].id, "sheet-001");

        // Filter by development process
        let bw = query_sheets(
            &conn,
            &CatalogFilter {
                development_process: Some("B&W".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(bw.len(), 1);
        assert_eq!(bw[0].id, "sheet-002");

        // Filter by year + month
        let nov_2026 = query_sheets(
            &conn,
            &CatalogFilter {
                year: Some(2026),
                month: Some(11),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(nov_2026.len(), 1);
        assert_eq!(nov_2026[0].id, "sheet-001");

        // Filter by exact second date of multi-date sheet
        let exact_second = query_sheets(
            &conn,
            &CatalogFilter {
                date: Some("2026-12-20".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(exact_second.len(), 1);
        assert_eq!(exact_second[0].id, "sheet-002");

        // Filter by developer_or_lab + search_query
        let chungmuro = query_sheets(
            &conn,
            &CatalogFilter {
                developer_or_lab: Some("Chungmuro Lab".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(chungmuro.len(), 2);

        let search_jeju = query_sheets(
            &conn,
            &CatalogFilter {
                search_query: Some("jeju".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(search_jeju.len(), 1);
        assert_eq!(search_jeju[0].id, "sheet-003");

        // Verify facets
        let facets = get_facets(&conn).unwrap();
        assert_eq!(facets.years, vec![2026, 2025]);
        assert_eq!(
            facets.cameras,
            vec!["Hasselblad 500C/M", "Leica M6", "Nikon FM2"]
        );
        assert_eq!(
            facets.lenses,
            vec!["28mm Elmarit", "35mm f/2 Summicron", "50mm f/1.4", "80mm Planar"]
        );
        assert_eq!(facets.development_processes, vec!["B&W", "C-41", "E-6"]);
        assert_eq!(facets.developers_or_labs, vec!["Chungmuro Lab", "Rodinal 1+50"]);
        assert_eq!(facets.film_stock_ids.len(), 3);
    }

    #[test]
    fn catalog_rescan_rebuilds_from_wsheet_files_after_db_wipe() {
        let tmp = tempfile::tempdir().unwrap();
        let lib_dir = tmp.path();
        ensure_library_structure(lib_dir).unwrap();
        let presets = builtin_presets();

        let s1 = make_sheet(
            "rescan-01",
            "TOKYO NIGHT",
            &["2026-05-01"],
            &["Contax G2"],
            &["45mm Planar"],
            "kodak-vision3-500t",
            "ECN-2",
            "Silbersalz",
        );
        let s2 = make_sheet(
            "rescan-02",
            "KYOTO MORNING",
            &["2026-05-03"],
            &["Leica M6"],
            &["35mm Summicron"],
            "kodak-portra-400",
            "C-41",
            "Silbersalz",
        );

        let path1 = resolve_managed_sheet_path(lib_dir, &s1);
        let path2 = resolve_managed_sheet_path(lib_dir, &s2);
        fs::create_dir_all(path1.parent().unwrap()).unwrap();
        fs::create_dir_all(path2.parent().unwrap()).unwrap();
        fs::write(&path1, serde_json::to_string_pretty(&s1).unwrap()).unwrap();
        fs::write(&path2, serde_json::to_string_pretty(&s2).unwrap()).unwrap();

        // Wipe catalog.db completely
        let _ = fs::remove_file(db_path(lib_dir));
        assert!(!db_path(lib_dir).exists());

        // Rescan rebuilds 100% of catalog + generates thumbs
        let report = rescan_library(lib_dir, &presets).unwrap();
        assert_eq!(report.indexed_count, 2);
        assert_eq!(report.removed_count, 0);

        let conn = open_catalog_db(lib_dir).unwrap();
        let all = query_sheets(&conn, &CatalogFilter::default()).unwrap();
        assert_eq!(all.len(), 2);
        assert!(thumb_path_for_sheet(lib_dir, "rescan-01").is_file());
        assert!(thumb_path_for_sheet(lib_dir, "rescan-02").is_file());

        // Delete one file from disk and verify rescan prunes stale row + orphan thumbnail
        fs::remove_file(&path1).unwrap();
        drop(conn);
        let report2 = rescan_library(lib_dir, &presets).unwrap();
        assert_eq!(report2.indexed_count, 1);
        assert_eq!(report2.removed_count, 1);
        assert!(
            !thumb_path_for_sheet(lib_dir, "rescan-01").exists(),
            "Orphan thumbnail for removed sheet must be cleaned up during rescan"
        );
        assert!(thumb_path_for_sheet(lib_dir, "rescan-02").is_file());

        let conn2 = open_catalog_db(lib_dir).unwrap();
        let remaining = query_sheets(&conn2, &CatalogFilter::default()).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, "rescan-02");
    }

    #[test]
    fn legacy_catalog_db_migrates_sheet_dates_columns_safely() {
        let tmp = tempfile::tempdir().unwrap();
        let db_file = db_path(tmp.path());

        // Manually construct a legacy catalog.db without note/lat/lng on sheet_dates
        {
            let legacy_conn = Connection::open(&db_file).unwrap();
            legacy_conn
                .execute_batch(
                    "
                    PRAGMA foreign_keys = ON;
                    CREATE TABLE sheets (
                        id TEXT PRIMARY KEY,
                        roll_title TEXT NOT NULL,
                        primary_date TEXT NOT NULL,
                        dates_display TEXT NOT NULL,
                        film_stock_id TEXT NOT NULL,
                        format TEXT NOT NULL,
                        development_process TEXT NOT NULL,
                        developer_or_lab TEXT NOT NULL,
                        camera_lens_display TEXT NOT NULL,
                        cut_count INTEGER NOT NULL,
                        picked_count INTEGER NOT NULL,
                        rejected_count INTEGER NOT NULL,
                        wsheet_path TEXT NOT NULL,
                        thumb_path TEXT,
                        updated_at TEXT NOT NULL
                    );
                    CREATE TABLE sheet_dates (
                        sheet_id TEXT NOT NULL,
                        shot_date TEXT NOT NULL,
                        PRIMARY KEY (sheet_id, shot_date),
                        FOREIGN KEY(sheet_id) REFERENCES sheets(id) ON DELETE CASCADE
                    );
                    INSERT INTO sheets VALUES (
                        'legacy-01', 'LEGACY ROLL', '2025-05-01', '2025-05-01',
                        'kodak-portra-400', '135', 'C-41', 'Lab', 'Leica M6',
                        12, 2, 0, '/tmp/legacy.wsheet', NULL, '2025-05-01T00:00:00Z'
                    );
                    INSERT INTO sheet_dates (sheet_id, shot_date) VALUES ('legacy-01', '2025-05-01');
                    ",
                )
                .unwrap();
        }

        // open_catalog_db must safely migrate without error
        let mut conn = open_catalog_db(tmp.path()).unwrap();

        let cols: HashSet<String> = {
            let mut stmt = conn.prepare("PRAGMA table_info(sheet_dates)").unwrap();
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(1))
                .unwrap();
            rows.filter_map(|r| r.ok()).collect()
        };
        assert!(cols.contains("note"), "migrated sheet_dates must have note column");
        assert!(cols.contains("lat"), "migrated sheet_dates must have lat column");
        assert!(cols.contains("lng"), "migrated sheet_dates must have lng column");

        // Pre-existing legacy row remains readable with empty date_entries
        let legacy_rows = query_sheets(
            &conn,
            &CatalogFilter {
                search_query: Some("LEGACY ROLL".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(legacy_rows.len(), 1);
        assert_eq!(legacy_rows[0].shot_dates, vec!["2025-05-01"]);
        assert!(legacy_rows[0].date_entries.is_empty());

        // Upsert sheets with Korean date_entries (including lat/lng & shared note)
        let mut s_jeju = make_sheet(
            "roll-jeju",
            "ROLL 010",
            &["2026-10-12", "2026-10-13"],
            &["Leica M6"],
            &["35mm Summicron"],
            "kodak-portra-400",
            "C-41",
            "Chungmuro Lab",
        );
        s_jeju.date_entries.insert(
            "2026-10-12".into(),
            DateSessionEntry {
                note: "제주 협재 해변".into(),
                lat: Some(33.3941),
                lng: Some(126.2397),
            },
        );
        s_jeju.date_entries.insert(
            "2026-10-13".into(),
            DateSessionEntry {
                note: "성수동 카페".into(),
                lat: None,
                lng: None,
            },
        );

        let mut s_wedding = make_sheet(
            "roll-wedding",
            "ROLL 011",
            &["2026-10-20", "2026-10-21"],
            &["Nikon FM2"],
            &["50mm f/1.4"],
            "ilford-hp5-plus-400",
            "B&W",
            "Self",
        );
        s_wedding.date_entries.insert(
            "2026-10-20".into(),
            DateSessionEntry {
                note: "민수 결혼식 본식".into(),
                lat: Some(37.5172),
                lng: Some(127.0473),
            },
        );
        s_wedding.date_entries.insert(
            "2026-10-21".into(),
            DateSessionEntry {
                note: "성수동 카페".into(), // intentional duplicate across rolls for facet dedup test
                lat: None,
                lng: None,
            },
        );

        let p_jeju = tmp.path().join("roll-jeju.wsheet");
        let p_wedding = tmp.path().join("roll-wedding.wsheet");
        let upserted = upsert_sheet(&mut conn, &s_jeju, &p_jeju, None).unwrap();
        assert_eq!(upserted.date_entries.len(), 2);
        assert_eq!(
            upserted.date_entries.get("2026-10-12"),
            Some(&DateSessionEntry {
                note: "제주 협재 해변".into(),
                lat: Some(33.3941),
                lng: Some(126.2397),
            })
        );
        upsert_sheet(&mut conn, &s_wedding, &p_wedding, None).unwrap();

        // Keyword search via sheet_dates.note
        let found_jeju = query_sheets(
            &conn,
            &CatalogFilter {
                search_query: Some("제주".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(found_jeju.len(), 1);
        assert_eq!(found_jeju[0].id, "roll-jeju");
        assert_eq!(
            found_jeju[0].date_entries.get("2026-10-12"),
            Some(&DateSessionEntry {
                note: "제주 협재 해변".into(),
                lat: Some(33.3941),
                lng: Some(126.2397),
            })
        );

        let found_seongsu = query_sheets(
            &conn,
            &CatalogFilter {
                search_query: Some("성수동".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(found_seongsu.len(), 2);

        let found_wedding = query_sheets(
            &conn,
            &CatalogFilter {
                search_query: Some("결혼식".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(found_wedding.len(), 1);
        assert_eq!(found_wedding[0].id, "roll-wedding");
        assert_eq!(
            found_wedding[0].date_entries.get("2026-10-20"),
            Some(&DateSessionEntry {
                note: "민수 결혼식 본식".into(),
                lat: Some(37.5172),
                lng: Some(127.0473),
            })
        );

        // Facets date_notes returns deduplicated non-empty notes
        let facets = get_facets(&conn).unwrap();
        assert_eq!(facets.date_notes.len(), 3);
        assert!(facets.date_notes.contains(&"제주 협재 해변".to_string()));
        assert!(facets.date_notes.contains(&"성수동 카페".to_string()));
        assert!(facets.date_notes.contains(&"민수 결혼식 본식".to_string()));
    }

    #[test]
    fn create_catalog_package_initializes_structure_and_validates_inputs() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg_dir = tmp.path().join("config");
        let parent_dir = tmp.path().join("archives");
        fs::create_dir_all(&parent_dir).unwrap();

        // Auto-appends .wcat when omitted
        let (created, info) =
            create_catalog_package_at(&parent_dir, "2026 Seoul", &cfg_dir).unwrap();
        assert_eq!(created.file_name().and_then(|n| n.to_str()), Some("2026 Seoul.wcat"));
        assert!(created.join(CATALOG_DB_FILENAME).is_file());
        assert!(created.join("sheets").is_dir());
        assert!(created.join("thumbs").is_dir());
        assert_eq!(info.catalog_name, "2026 Seoul.wcat");
        assert_eq!(info.total_sheets, 0);
        assert_eq!(info.recent_catalogs.len(), 1);
        assert!(info.recent_catalogs[0].is_package);
        assert!(info.recent_catalogs[0].exists);
        assert_eq!(info.recent_catalogs[0].path, info.library_dir);

        // Keeps explicit .wcat extension without doubling
        let (created_explicit, info_explicit) =
            create_catalog_package_at(&parent_dir, "제주 필름.wcat", &cfg_dir).unwrap();
        assert_eq!(
            created_explicit.file_name().and_then(|n| n.to_str()),
            Some("제주 필름.wcat")
        );
        assert_eq!(info_explicit.catalog_name, "제주 필름.wcat");
        assert_eq!(info_explicit.recent_catalogs.len(), 2);

        // Rejects empty name and empty stem before .wcat
        assert_eq!(
            create_catalog_package_at(&parent_dir, "   ", &cfg_dir).unwrap_err(),
            "카탈로그 이름을 입력해주세요."
        );
        assert_eq!(
            create_catalog_package_at(&parent_dir, ".wcat", &cfg_dir).unwrap_err(),
            "카탈로그 이름을 입력해주세요."
        );

        // Rejects forbidden chars (/, \, :, Windows <, >, ", |, ?, *, control chars) and . / ..
        for bad in [
            "a/b", "a\\b", "a:b", "a\0b", "a<b", "a>b", "a\"b", "a|b", "a?b", "a*b", "a\nb",
            "a\x1fb", ".", "..", "..wcat",
        ] {
            let err = create_catalog_package_at(&parent_dir, bad, &cfg_dir).unwrap_err();
            assert_eq!(
                err,
                "카탈로그 이름에 사용할 수 없는 문자(/, \\, :, *, ?, \", <, >, |) 또는 제어문자가 포함되어 있습니다.",
                "Expected forbidden char error for '{bad:?}'"
            );
        }

        // Rejects trailing space or trailing period (including stem before .wcat)
        for bad_trailing in [
            "Seoul ",
            "Seoul.",
            "Seoul .wcat",
            "Seoul..wcat",
            "Seoul.wcat ",
            "Seoul.wcat.",
        ] {
            let err = create_catalog_package_at(&parent_dir, bad_trailing, &cfg_dir).unwrap_err();
            assert_eq!(
                err,
                "카탈로그 이름 끝에 공백이나 마침표를 사용할 수 없습니다.",
                "Expected trailing space/dot error for '{bad_trailing:?}'"
            );
        }

        // Rejects existing non-empty catalog with clear Korean error
        let dup_err = create_catalog_package_at(&parent_dir, "2026 Seoul", &cfg_dir).unwrap_err();
        assert_eq!(dup_err, "이미 같은 이름의 카탈로그가 존재합니다.");

        // Rejects existing regular file with same name
        let blocking_file = parent_dir.join("FileClash.wcat");
        fs::write(&blocking_file, b"not a dir").unwrap();
        let file_err = create_catalog_package_at(&parent_dir, "FileClash", &cfg_dir).unwrap_err();
        assert_eq!(file_err, "이미 같은 이름의 카탈로그가 존재합니다.");

        // Rejects missing parent directory
        let missing_parent = tmp.path().join("does-not-exist");
        assert!(create_catalog_package_at(&missing_parent, "Test", &cfg_dir).is_err());
    }

    #[test]
    fn open_catalog_package_supports_wcat_legacy_folders_and_catalog_db_and_rejects_unrelated() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg_dir = tmp.path().join("config");
        let presets = builtin_presets();

        // 1. Valid .wcat package with a sheet inside
        let wcat_dir = tmp.path().join("Studio2026.wcat");
        ensure_library_structure(&wcat_dir).unwrap();
        let sheet = make_sheet(
            "open-01",
            "DAEGU WALK",
            &["2026-04-10"],
            &["Leica M6"],
            &["35mm Summicron"],
            "kodak-portra-400",
            "C-41",
            "Lab",
        );
        let sheet_path = resolve_managed_sheet_path(&wcat_dir, &sheet);
        fs::create_dir_all(sheet_path.parent().unwrap()).unwrap();
        fs::write(&sheet_path, serde_json::to_string_pretty(&sheet).unwrap()).unwrap();

        let (opened_wcat, info_wcat) =
            open_catalog_package_at(&wcat_dir, &cfg_dir, &presets).unwrap();
        assert_eq!(
            opened_wcat,
            fs::canonicalize(&wcat_dir).unwrap()
        );
        assert_eq!(info_wcat.total_sheets, 1);
        assert_eq!(info_wcat.catalog_name, "Studio2026.wcat");
        assert!(info_wcat.recent_catalogs[0].is_package);

        // 2. Legacy folder with catalog.db
        let legacy_db_dir = tmp.path().join("Legacy With DB");
        fs::create_dir_all(&legacy_db_dir).unwrap();
        let _ = open_catalog_db(&legacy_db_dir).unwrap();
        let (opened_legacy_db, info_legacy_db) =
            open_catalog_package_at(&legacy_db_dir, &cfg_dir, &presets).unwrap();
        assert_eq!(opened_legacy_db, fs::canonicalize(&legacy_db_dir).unwrap());
        assert_eq!(info_legacy_db.catalog_name, "Legacy With DB");
        assert!(!info_legacy_db.recent_catalogs[0].is_package);

        // 3. Legacy folder with only sheets/ directory
        let legacy_sheets_dir = tmp.path().join("Legacy Sheets Only");
        fs::create_dir_all(legacy_sheets_dir.join("sheets")).unwrap();
        let (opened_sheets, info_sheets) =
            open_catalog_package_at(&legacy_sheets_dir, &cfg_dir, &presets).unwrap();
        assert_eq!(opened_sheets, fs::canonicalize(&legacy_sheets_dir).unwrap());
        assert!(opened_sheets.join(CATALOG_DB_FILENAME).is_file());
        assert_eq!(info_sheets.catalog_name, "Legacy Sheets Only");

        // 4. Passing catalog.db file path resolves to parent folder
        let db_file = legacy_db_dir.join(CATALOG_DB_FILENAME);
        let (opened_from_db, info_from_db) =
            open_catalog_package_at(&db_file, &cfg_dir, &presets).unwrap();
        assert_eq!(opened_from_db, fs::canonicalize(&legacy_db_dir).unwrap());
        assert_eq!(info_from_db.catalog_name, "Legacy With DB");

        // 5. Rejects unrelated empty folder
        let unrelated_dir = tmp.path().join("RandomEmptyFolder");
        fs::create_dir_all(&unrelated_dir).unwrap();
        let err = open_catalog_package_at(&unrelated_dir, &cfg_dir, &presets).unwrap_err();
        assert_eq!(
            err,
            "유효한 WarmSheet 카탈로그가 아닙니다 (.wcat 패키지이거나 catalog.db 또는 sheets 폴더가 포함되어야 합니다)."
        );

        // 6. Rejects unrelated regular file
        let random_file = tmp.path().join("readme.txt");
        fs::write(&random_file, b"hello").unwrap();
        assert!(open_catalog_package_at(&random_file, &cfg_dir, &presets).is_err());
    }

    #[test]
    fn recent_libraries_deduplicates_maintains_mru_caps_at_8_removes_and_loads_legacy() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg_dir = tmp.path().join("config");
        fs::create_dir_all(&cfg_dir).unwrap();

        // 1. Loads legacy library_config.json lacking recent_libraries
        let legacy_lib = tmp.path().join("WarmSheet Library");
        fs::create_dir_all(&legacy_lib).unwrap();
        fs::write(
            library_config_path(&cfg_dir),
            serde_json::json!({ "library_dir": legacy_lib.to_string_lossy() }).to_string(),
        )
        .unwrap();

        let loaded_legacy = load_library_config(&cfg_dir);
        assert_eq!(loaded_legacy.library_dir, legacy_lib.to_string_lossy());
        assert!(loaded_legacy.recent_libraries.is_empty());

        let legacy_entries = build_recent_catalog_entries(&cfg_dir, &legacy_lib);
        assert_eq!(legacy_entries.len(), 1);
        assert_eq!(legacy_entries[0].name, "WarmSheet Library");
        assert!(legacy_entries[0].exists);
        assert!(!legacy_entries[0].is_package);

        // 2. Record 10 distinct catalogs -> capped at MAX_RECENT_CATALOGS (8) in MRU order
        let mut dirs: Vec<PathBuf> = Vec::new();
        for i in 1..=10 {
            let d = tmp.path().join(format!("Cat{i:02}.wcat"));
            fs::create_dir_all(&d).unwrap();
            record_recent_library(&cfg_dir, &d).unwrap();
            dirs.push(d);
        }

        let cfg = load_library_config(&cfg_dir);
        assert_eq!(cfg.recent_libraries.len(), MAX_RECENT_CATALOGS);
        assert_eq!(
            cfg.recent_libraries[0],
            fs::canonicalize(&dirs[9]).unwrap().to_string_lossy()
        );
        assert_eq!(
            cfg.recent_libraries[7],
            fs::canonicalize(&dirs[2]).unwrap().to_string_lossy()
        );

        // 3. Re-recording an existing entry (with trailing slash) deduplicates and moves it to front
        let with_trailing = PathBuf::from(format!("{}/", dirs[4].to_string_lossy()));
        let cfg_reopened = record_recent_library(&cfg_dir, &with_trailing).unwrap();
        assert_eq!(cfg_reopened.recent_libraries.len(), MAX_RECENT_CATALOGS);
        assert_eq!(
            cfg_reopened.recent_libraries[0],
            fs::canonicalize(&dirs[4]).unwrap().to_string_lossy()
        );
        let unique_count: HashSet<&String> = cfg_reopened.recent_libraries.iter().collect();
        assert_eq!(unique_count.len(), MAX_RECENT_CATALOGS);

        // 4. Delete one catalog from disk, verify exists=false, then remove it cleanly
        let deleted_dir = dirs[6].clone();
        fs::remove_dir_all(&deleted_dir).unwrap();
        let entries_before_remove = build_recent_catalog_entries(&cfg_dir, &dirs[4]);
        let deleted_entry = entries_before_remove
            .iter()
            .find(|e| e.name == "Cat07.wcat")
            .unwrap();
        assert!(!deleted_entry.exists);
        assert!(deleted_entry.is_package);

        let cfg_after_remove = remove_recent_library(&cfg_dir, &deleted_dir).unwrap();
        assert_eq!(cfg_after_remove.recent_libraries.len(), MAX_RECENT_CATALOGS - 1);
        assert!(
            !cfg_after_remove
                .recent_libraries
                .iter()
                .any(|p| p.ends_with("Cat07.wcat"))
        );
    }

    #[test]
    fn resolve_default_library_dir_uses_wcat_on_fresh_root_and_preserves_legacy() {
        let tmp = tempfile::tempdir().unwrap();
        let fresh_root = tmp.path().join("fresh_docs");
        fs::create_dir_all(&fresh_root).unwrap();

        assert_eq!(
            resolve_default_library_dir(&fresh_root),
            fresh_root.join("WarmSheet Library.wcat")
        );

        let existing_root = tmp.path().join("existing_docs");
        let legacy_folder = existing_root.join("WarmSheet Library");
        fs::create_dir_all(&legacy_folder).unwrap();

        assert_eq!(resolve_default_library_dir(&existing_root), legacy_folder);
    }

    #[test]
    fn resolve_startup_catalog_status_first_run_does_not_create_anything() {
        let tmp = tempfile::tempdir().unwrap();
        let config_dir = tmp.path().join("config");
        let docs_root = tmp.path().join("Documents");
        fs::create_dir_all(&config_dir).unwrap();
        fs::create_dir_all(&docs_root).unwrap();

        let (resolved_dir, status) = resolve_startup_catalog_status(&config_dir, &docs_root);

        let expected_pkg = docs_root.join(DEFAULT_CATALOG_PACKAGE_NAME);
        let legacy_dir = docs_root.join(LEGACY_CATALOG_DIR_NAME);

        assert_eq!(status.status, "first_run");
        assert_eq!(resolved_dir, expected_pkg);
        assert_eq!(status.expected_path, expected_pkg.to_string_lossy());
        assert_eq!(status.default_parent_dir, docs_root.to_string_lossy());
        assert_eq!(status.default_catalog_name, DEFAULT_CATALOG_PACKAGE_NAME);
        assert!(status.catalog_info.is_none());
        assert!(status.recent_catalogs.is_empty());

        // Non-destructive guard: nothing was auto-created on disk
        assert!(
            !legacy_dir.exists(),
            "Legacy WarmSheet Library must not be auto-created on first_run"
        );
        assert!(
            !expected_pkg.exists(),
            "WarmSheet Library.wcat must not be auto-created on first_run"
        );
        assert!(
            !library_config_path(&config_dir).exists(),
            "library_config.json must not be auto-created on first_run"
        );

        // Also verify empty library_dir inside an existing library_config.json yields first_run without creating folders
        fs::write(
            library_config_path(&config_dir),
            serde_json::json!({ "library_dir": "   ", "recent_libraries": [] }).to_string(),
        )
        .unwrap();
        let (_, empty_cfg_status) = resolve_startup_catalog_status(&config_dir, &docs_root);
        assert_eq!(empty_cfg_status.status, "first_run");
        assert!(empty_cfg_status.catalog_info.is_none());
        assert!(!legacy_dir.exists());
        assert!(!expected_pkg.exists());
    }

    #[test]
    fn resolve_startup_catalog_status_ready_for_legacy_default_pkg_and_configured_wcat() {
        // 1. Existing legacy "WarmSheet Library" without library_config.json -> ready, preserves legacy, does not create .wcat
        let tmp_legacy = tempfile::tempdir().unwrap();
        let cfg_legacy = tmp_legacy.path().join("config");
        let docs_legacy = tmp_legacy.path().join("Documents");
        let legacy_dir = docs_legacy.join(LEGACY_CATALOG_DIR_NAME);
        fs::create_dir_all(&cfg_legacy).unwrap();
        fs::create_dir_all(&legacy_dir).unwrap();

        let (resolved_legacy, status_legacy) =
            resolve_startup_catalog_status(&cfg_legacy, &docs_legacy);
        assert_eq!(status_legacy.status, "ready");
        assert_eq!(resolved_legacy, legacy_dir);
        assert_eq!(status_legacy.expected_path, legacy_dir.to_string_lossy());
        assert_eq!(
            status_legacy.default_parent_dir,
            docs_legacy.to_string_lossy()
        );
        assert_eq!(
            status_legacy.default_catalog_name,
            DEFAULT_CATALOG_PACKAGE_NAME
        );
        let legacy_info = status_legacy
            .catalog_info
            .as_ref()
            .expect("legacy ready status must include catalog_info");
        assert_eq!(legacy_info.catalog_name, LEGACY_CATALOG_DIR_NAME);
        assert!(legacy_dir.join(CATALOG_DB_FILENAME).is_file());
        assert!(
            !docs_legacy.join(DEFAULT_CATALOG_PACKAGE_NAME).exists(),
            "Must not create .wcat when legacy folder exists"
        );
        assert!(
            !library_config_path(&cfg_legacy).exists(),
            "Should not create library_config.json during readonly startup detection"
        );

        // 2. Existing default "WarmSheet Library.wcat" without library_config.json -> ready
        let tmp_pkg = tempfile::tempdir().unwrap();
        let cfg_pkg = tmp_pkg.path().join("config");
        let docs_pkg = tmp_pkg.path().join("Documents");
        let default_pkg_dir = docs_pkg.join(DEFAULT_CATALOG_PACKAGE_NAME);
        fs::create_dir_all(&cfg_pkg).unwrap();
        fs::create_dir_all(&default_pkg_dir).unwrap();

        let (resolved_pkg, status_pkg) = resolve_startup_catalog_status(&cfg_pkg, &docs_pkg);
        assert_eq!(status_pkg.status, "ready");
        assert_eq!(resolved_pkg, default_pkg_dir);
        assert!(status_pkg.catalog_info.is_some());
        assert!(!docs_pkg.join(LEGACY_CATALOG_DIR_NAME).exists());

        // 3. Existing library_config.json pointing to an existing .wcat -> ready with catalog_info
        let tmp_cfg = tempfile::tempdir().unwrap();
        let cfg_dir = tmp_cfg.path().join("config");
        let docs_root = tmp_cfg.path().join("Documents");
        let archive_parent = tmp_cfg.path().join("Archives");
        fs::create_dir_all(&docs_root).unwrap();
        fs::create_dir_all(&archive_parent).unwrap();

        let (created_wcat, _) =
            create_catalog_package_at(&archive_parent, "Studio 2026", &cfg_dir).unwrap();

        let (resolved_wcat, status_wcat) = resolve_startup_catalog_status(&cfg_dir, &docs_root);
        assert_eq!(status_wcat.status, "ready");
        assert_eq!(resolved_wcat, created_wcat);
        assert_eq!(status_wcat.expected_path, created_wcat.to_string_lossy());
        let wcat_info = status_wcat
            .catalog_info
            .as_ref()
            .expect("configured .wcat ready status must include catalog_info");
        assert_eq!(wcat_info.catalog_name, "Studio 2026.wcat");
        assert_eq!(status_wcat.recent_catalogs.len(), 1);
        assert!(status_wcat.recent_catalogs[0].exists);
        assert!(status_wcat.recent_catalogs[0].is_package);
        assert!(!docs_root.join(DEFAULT_CATALOG_PACKAGE_NAME).exists());
    }

    #[test]
    fn resolve_startup_catalog_status_missing_preserves_disk_and_reports_recent_catalogs() {
        let tmp = tempfile::tempdir().unwrap();
        let config_dir = tmp.path().join("config");
        let docs_root = tmp.path().join("Documents");
        fs::create_dir_all(&config_dir).unwrap();
        fs::create_dir_all(&docs_root).unwrap();

        // An existing local catalog and an unmounted/deleted external SSD catalog
        let existing_recent = tmp.path().join("LocalBackup.wcat");
        ensure_library_structure(&existing_recent).unwrap();
        let existing_canon = fs::canonicalize(&existing_recent).unwrap();

        let unmounted_volume = tmp.path().join("UnmountedSSD");
        let missing_wcat = unmounted_volume.join("External Archive.wcat");
        let missing_str = missing_wcat.to_string_lossy().to_string();
        let missing_with_slash = format!("{missing_str}/");

        let cfg = LibraryConfig {
            library_dir: missing_str.clone(),
            recent_libraries: vec![
                missing_str.clone(),
                missing_with_slash, // duplicate with trailing slash should dedup
                existing_canon.to_string_lossy().to_string(),
            ],
        };
        save_library_config(&config_dir, &cfg).unwrap();

        let (resolved_dir, status) = resolve_startup_catalog_status(&config_dir, &docs_root);

        assert_eq!(status.status, "missing");
        assert_eq!(resolved_dir, missing_wcat);
        assert_eq!(status.expected_path, missing_str);
        assert_eq!(status.default_parent_dir, docs_root.to_string_lossy());
        assert_eq!(status.default_catalog_name, DEFAULT_CATALOG_PACKAGE_NAME);
        assert!(status.catalog_info.is_none());

        // Recent catalogs must deduplicate and accurately flag exists vs missing
        assert_eq!(status.recent_catalogs.len(), 2);
        let missing_entry = status
            .recent_catalogs
            .iter()
            .find(|e| e.name == "External Archive.wcat")
            .expect("missing catalog should be listed in recent_catalogs");
        assert!(!missing_entry.exists);
        assert!(missing_entry.is_package);

        let existing_entry = status
            .recent_catalogs
            .iter()
            .find(|e| e.name == "LocalBackup.wcat")
            .expect("existing catalog should be listed in recent_catalogs");
        assert!(existing_entry.exists);
        assert!(existing_entry.is_package);
        assert_eq!(existing_entry.path, existing_canon.to_string_lossy());

        // Non-destructive guard: missing path and default docs dirs must NOT be auto-created
        assert!(
            !missing_wcat.exists(),
            "Missing external catalog path must NOT be auto-created on disk"
        );
        assert!(
            !unmounted_volume.exists(),
            "Missing parent volume directory must NOT be auto-created on disk"
        );
        assert!(!docs_root.join(DEFAULT_CATALOG_PACKAGE_NAME).exists());
        assert!(!docs_root.join(LEGACY_CATALOG_DIR_NAME).exists());
    }

    #[test]
    fn managed_date_sanitization_delete_thumb_cleanup_and_moved_catalog_auto_rescan() {
        let tmp = tempfile::tempdir().unwrap();
        let presets = builtin_presets();

        // 1. resolve_managed_sheet_path sanitizes slashes & special chars in primary_date
        let mut slash_date_proj = WsheetProject::default();
        slash_date_proj.id = "abcd1234-5678".to_string();
        slash_date_proj.roll_title = "WINTER ROLL".to_string();
        slash_date_proj.shot_dates = vec!["2026/12/27".to_string()];

        let managed_path = resolve_managed_sheet_path(tmp.path(), &slash_date_proj);
        assert_eq!(
            managed_path,
            sheets_dir(tmp.path())
                .join("2026")
                .join("2026-12-27_winter-roll_abcd1234.wsheet")
        );

        // 2. delete_sheet cleans up catalog thumbnail regardless of delete_files
        let dir_a = tmp.path().join("loc_a").join("Studio.wcat");
        ensure_library_structure(&dir_a).unwrap();
        let s1 = make_sheet(
            "del-keep-files",
            "KEEP WSHEET",
            &["2026-06-10"],
            &["Leica M6"],
            &["35mm Summicron"],
            "kodak-portra-400",
            "C-41",
            "Lab",
        );
        let s1_path = resolve_managed_sheet_path(&dir_a, &s1);
        fs::create_dir_all(s1_path.parent().unwrap()).unwrap();
        fs::write(&s1_path, serde_json::to_string_pretty(&s1).unwrap()).unwrap();

        let s2 = make_sheet(
            "moved-sheet-01",
            "MOVED CATALOG SHEET",
            &["2026-07-15"],
            &["Nikon FM2"],
            &["50mm f/1.4"],
            "ilford-hp5-plus-400",
            "B&W",
            "Self",
        );
        let s2_path = resolve_managed_sheet_path(&dir_a, &s2);
        fs::create_dir_all(s2_path.parent().unwrap()).unwrap();
        fs::write(&s2_path, serde_json::to_string_pretty(&s2).unwrap()).unwrap();

        rescan_library(&dir_a, &presets).unwrap();
        assert!(thumb_path_for_sheet(&dir_a, "del-keep-files").is_file());
        assert!(thumb_path_for_sheet(&dir_a, "moved-sheet-01").is_file());

        {
            let conn = open_catalog_db(&dir_a).unwrap();
            let deleted = delete_sheet(&conn, &dir_a, "del-keep-files", false).unwrap();
            assert!(deleted);
        }
        assert!(
            !thumb_path_for_sheet(&dir_a, "del-keep-files").exists(),
            "Catalog thumb must be deleted even when delete_files=false"
        );
        assert!(
            s1_path.is_file(),
            "delete_files=false must preserve the .wsheet file on disk"
        );
        // Remove s1_path before moving catalog so only moved-sheet-01 remains
        fs::remove_file(&s1_path).unwrap();

        // 3. Move entire .wcat folder to a new location and verify startup status auto-rescans paths
        let dir_b_parent = tmp.path().join("loc_b");
        fs::create_dir_all(&dir_b_parent).unwrap();
        let dir_b = dir_b_parent.join("Studio.wcat");
        fs::rename(&dir_a, &dir_b).unwrap();
        assert!(!s2_path.exists(), "Old wsheet_path must no longer exist");

        let cfg_dir = tmp.path().join("cfg_moved");
        save_library_config(
            &cfg_dir,
            &LibraryConfig {
                library_dir: dir_b.to_string_lossy().to_string(),
                recent_libraries: vec![dir_b.to_string_lossy().to_string()],
            },
        )
        .unwrap();

        let docs_root = tmp.path().join("docs");
        fs::create_dir_all(&docs_root).unwrap();
        let (_, startup) = resolve_startup_catalog_status(&cfg_dir, &docs_root);
        assert_eq!(startup.status, "ready");
        assert_eq!(startup.catalog_info.as_ref().unwrap().total_sheets, 1);

        let conn_b = open_catalog_db(&dir_b).unwrap();
        let rows_b = query_sheets(&conn_b, &CatalogFilter::default()).unwrap();
        assert_eq!(rows_b.len(), 1);
        assert_eq!(rows_b[0].id, "moved-sheet-01");
        assert!(
            Path::new(&rows_b[0].wsheet_path).is_file(),
            "Auto-rescan should update wsheet_path to new moved location"
        );
        assert!(rows_b[0].wsheet_path.starts_with(&*dir_b.to_string_lossy()));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn hide_wcat_extension_on_macos_sets_extension_hidden_flag_for_wcat_packages_only() {
        let tmp = tempfile::tempdir().unwrap();

        // 1. Direct call on a .wcat package with spaces & quotes in filename
        let wcat_dir = tmp.path().join("My 'Summer' Roll 2026.wcat");
        fs::create_dir_all(&wcat_dir).unwrap();
        hide_wcat_extension_on_macos(&wcat_dir);
        assert_eq!(
            macos_finder_ext::is_extension_hidden(&wcat_dir),
            Some(true),
            "Expected kCFURLHasHiddenExtensionKey / NSURLHasHiddenExtensionKey to be true for .wcat package"
        );

        // 2. Non-.wcat directory must NOT be marked extension-hidden
        let plain_dir = tmp.path().join("WarmSheet Library");
        fs::create_dir_all(&plain_dir).unwrap();
        hide_wcat_extension_on_macos(&plain_dir);
        assert_ne!(macos_finder_ext::is_extension_hidden(&plain_dir), Some(true));

        // 3. Non-existent .wcat path is safely ignored without creating directory
        let missing_wcat = tmp.path().join("DoesNotExist.wcat");
        hide_wcat_extension_on_macos(&missing_wcat);
        assert!(!missing_wcat.exists());

        // 4. create_catalog_package_at automatically hides .wcat extension on creation
        let cfg_dir = tmp.path().join("cfg");
        fs::create_dir_all(&cfg_dir).unwrap();
        let (created_path, _) =
            create_catalog_package_at(tmp.path(), "Archive 2026", &cfg_dir).unwrap();
        assert_eq!(
            macos_finder_ext::is_extension_hidden(&created_path),
            Some(true),
            "create_catalog_package_at should automatically hide .wcat extension on macOS"
        );
    }
}

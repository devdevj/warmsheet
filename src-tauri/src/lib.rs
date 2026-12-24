pub mod assets;
pub mod catalog;
pub mod commands;
pub mod exporter;
pub mod model;
pub mod presets;
pub mod server;

use crate::catalog::{
    is_wcat_package_path, resolve_startup_catalog_status, DEFAULT_CATALOG_PACKAGE_NAME,
};
use crate::commands::{import_manifest_file, switch_catalog_for_state};
use crate::model::WsheetProject;
use crate::server::spawn_warmscan_server;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::menu::{MenuBuilder, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder};
use tauri::{Emitter, Manager};
use tauri_plugin_deep_link::DeepLinkExt;

pub struct AppState {
    pub project: Mutex<WsheetProject>,
    pub app_config_dir: PathBuf,
    pub cache_root_dir: PathBuf,
    pub default_parent_dir: PathBuf,
    pub library_dir: Mutex<PathBuf>,
    pub catalog_ready: Mutex<bool>,
    pub warmscan_server_ready: Mutex<bool>,
}

fn extract_manifest_from_args<I: IntoIterator<Item = String>>(args: I) -> Option<PathBuf> {
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        if arg == "--import" {
            if let Some(path) = iter.next() {
                return Some(PathBuf::from(path));
            }
        } else if let Some(rest) = arg.strip_prefix("--import=") {
            return Some(PathBuf::from(rest));
        } else if arg.starts_with("warmsheet://") {
            if let Some(path) = extract_manifest_from_url(&arg) {
                return Some(path);
            }
        }
    }
    None
}

fn parse_cli_import_manifest() -> Option<PathBuf> {
    extract_manifest_from_args(std::env::args().skip(1))
}

pub fn extract_manifest_from_url(raw_url: &str) -> Option<PathBuf> {
    let parsed = url::Url::parse(raw_url).ok()?;
    if parsed.scheme() != "warmsheet" {
        return None;
    }
    for (k, v) in parsed.query_pairs() {
        if k == "manifest" && !v.trim().is_empty() {
            return Some(PathBuf::from(v.as_ref()));
        }
    }
    None
}

fn strip_trailing_path_separators(path: PathBuf) -> PathBuf {
    let s = path.to_string_lossy();
    if s.len() <= 1 {
        return path;
    }
    let trimmed = s.trim_end_matches(|c| c == '/' || c == '\\');
    if trimmed.is_empty() {
        path
    } else if trimmed.len() == 2 && trimmed.ends_with(':') {
        PathBuf::from(format!("{trimmed}\\"))
    } else {
        PathBuf::from(trimmed)
    }
}

pub fn extract_wcat_from_url(raw_url: &str) -> Option<PathBuf> {
    let parsed = url::Url::parse(raw_url.trim()).ok()?;
    if parsed.scheme() != "file" {
        return None;
    }
    let path = strip_trailing_path_separators(parsed.to_file_path().ok()?);
    if is_wcat_package_path(&path) {
        Some(path)
    } else {
        None
    }
}

pub fn extract_wcat_from_args<I: IntoIterator<Item = String>>(args: I) -> Option<PathBuf> {
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let trimmed = arg.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == "--import" {
            let _ = iter.next();
            continue;
        }
        if trimmed.starts_with('-') {
            continue;
        }
        if let Some(path) = extract_wcat_from_url(trimmed) {
            return Some(path);
        }
        if trimmed.contains("://") {
            continue;
        }
        let candidate = strip_trailing_path_separators(PathBuf::from(trimmed));
        if is_wcat_package_path(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn parse_cli_wcat_path() -> Option<PathBuf> {
    extract_wcat_from_args(std::env::args().skip(1))
}

fn build_app_menu<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
) -> tauri::Result<tauri::menu::Menu<R>> {
    let about_item = MenuItemBuilder::with_id("about_warmsheet", "About WarmSheet").build(app)?;
    let manual_item = MenuItemBuilder::with_id("open_manual", "WarmSheet Manual").build(app)?;

    #[cfg(target_os = "macos")]
    let app_menu = SubmenuBuilder::new(app, "WarmSheet")
        .item(&about_item)
        .item(&PredefinedMenuItem::separator(app)?)
        .item(&PredefinedMenuItem::services(app, None)?)
        .item(&PredefinedMenuItem::separator(app)?)
        .item(&PredefinedMenuItem::hide(app, None)?)
        .item(&PredefinedMenuItem::hide_others(app, None)?)
        .item(&PredefinedMenuItem::show_all(app, None)?)
        .item(&PredefinedMenuItem::separator(app)?)
        .item(&PredefinedMenuItem::quit(app, None)?)
        .build()?;

    let edit_menu = SubmenuBuilder::new(app, "Edit")
        .item(&PredefinedMenuItem::undo(app, None)?)
        .item(&PredefinedMenuItem::redo(app, None)?)
        .item(&PredefinedMenuItem::separator(app)?)
        .item(&PredefinedMenuItem::cut(app, None)?)
        .item(&PredefinedMenuItem::copy(app, None)?)
        .item(&PredefinedMenuItem::paste(app, None)?)
        .item(&PredefinedMenuItem::select_all(app, None)?)
        .build()?;

    let window_menu = SubmenuBuilder::new(app, "Window")
        .item(&PredefinedMenuItem::minimize(app, None)?)
        .item(&PredefinedMenuItem::maximize(app, None)?)
        .item(&PredefinedMenuItem::close_window(app, None)?)
        .build()?;

    #[cfg(target_os = "macos")]
    let menu = {
        let help_menu = SubmenuBuilder::new(app, "Help")
            .item(&manual_item)
            .build()?;
        MenuBuilder::new(app)
            .item(&app_menu)
            .item(&edit_menu)
            .item(&window_menu)
            .item(&help_menu)
            .build()?
    };

    #[cfg(not(target_os = "macos"))]
    let menu = {
        let help_menu = SubmenuBuilder::new(app, "Help")
            .item(&manual_item)
            .item(&PredefinedMenuItem::separator(app)?)
            .item(&about_item)
            .build()?;
        MenuBuilder::new(app)
            .item(&edit_menu)
            .item(&window_menu)
            .item(&help_menu)
            .build()?
    };

    Ok(menu)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default();

    #[cfg(desktop)]
    {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.show();
                let _ = win.set_focus();
            }
            let args: Vec<String> = argv.into_iter().skip(1).collect();
            if let Some(wcat_path) = extract_wcat_from_args(args.clone()) {
                if let Some(state_ref) = app.try_state::<Arc<AppState>>() {
                    let st = Arc::clone(state_ref.inner());
                    let handle = app.clone();
                    tauri::async_runtime::spawn_blocking(move || {
                        if let Err(err) = switch_catalog_for_state(&st, &wcat_path, Some(&handle)) {
                            eprintln!("[WarmSheet] Single-instance .wcat open failed: {err}");
                        }
                    });
                }
            }
            if let Some(manifest_path) = extract_manifest_from_args(args) {
                if let Some(state_ref) = app.try_state::<Arc<AppState>>() {
                    let st = Arc::clone(state_ref.inner());
                    let handle = app.clone();
                    tauri::async_runtime::spawn_blocking(move || {
                        if let Err(err) = import_manifest_file(&st, &manifest_path, Some(&handle)) {
                            eprintln!(
                                "[WarmSheet] Single-instance manifest import failed: {err}"
                            );
                        }
                    });
                }
            }
        }));
    }

    let main_destroyed = Arc::new(AtomicBool::new(false));
    let main_destroyed_win = Arc::clone(&main_destroyed);
    let main_destroyed_exit = Arc::clone(&main_destroyed);

    builder
        .menu(build_app_menu)
        .on_menu_event(|app, event| {
            match event.id().as_ref() {
                "about_warmsheet" => {
                    if let Some(win) = app.get_webview_window("main") {
                        let _ = win.unminimize();
                        let _ = win.show();
                        let _ = win.set_focus();
                    }
                    let _ = app.emit("warmsheet://open-about", ());
                }
                "open_manual" => {
                    if let Some(win) = app.get_webview_window("main") {
                        let _ = win.unminimize();
                        let _ = win.show();
                        let _ = win.set_focus();
                    }
                    let _ = app.emit("warmsheet://open-manual", ());
                }
                _ => {}
            }
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_deep_link::init())
        .setup(|app| {
            let app_config_dir = app
                .path()
                .app_config_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("warmsheet_config"));
            let cache_root_dir = app
                .path()
                .app_cache_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("warmsheet_cache"));

            let _ = std::fs::create_dir_all(&app_config_dir);
            let _ = std::fs::create_dir_all(&cache_root_dir);

            let docs_root = app
                .path()
                .document_dir()
                .or_else(|_| app.path().app_data_dir())
                .unwrap_or_else(|_| std::env::temp_dir());

            let state = Arc::new(AppState {
                project: Mutex::new(WsheetProject::default()),
                app_config_dir,
                cache_root_dir,
                default_parent_dir: docs_root.clone(),
                library_dir: Mutex::new(docs_root.join(DEFAULT_CATALOG_PACKAGE_NAME)),
                catalog_ready: Mutex::new(false),
                warmscan_server_ready: Mutex::new(false),
            });

            app.manage(state.clone());

            // Handle CLI .wcat package path on startup (e.g. Windows/Linux double-click or CLI arg)
            let mut switched_on_startup = false;
            if let Some(wcat_path) = parse_cli_wcat_path() {
                match switch_catalog_for_state(&state, &wcat_path, Some(app.handle())) {
                    Ok(_) => {
                        switched_on_startup = true;
                    }
                    Err(err) => {
                        eprintln!(
                            "[WarmSheet] CLI .wcat open failed for '{}': {err}",
                            wcat_path.display()
                        );
                    }
                }
            }
            if !switched_on_startup {
                let (resolved_dir, startup) = resolve_startup_catalog_status(
                    &state.app_config_dir,
                    &state.default_parent_dir,
                );
                if let Ok(mut lib_guard) = state.library_dir.lock() {
                    *lib_guard = resolved_dir;
                }
                if let Ok(mut ready_guard) = state.catalog_ready.lock() {
                    *ready_guard = startup.status == "ready";
                }
            }

            // Spawn Warmscan loopback HTTP receiver on 127.0.0.1:47891
            spawn_warmscan_server(state.clone(), app.handle().clone());

            // Handle CLI --import <manifest_json_path>
            if let Some(manifest_path) = parse_cli_import_manifest() {
                let state_cli = state.clone();
                let handle_cli = app.handle().clone();
                tauri::async_runtime::spawn_blocking(move || {
                    if let Err(err) =
                        import_manifest_file(&state_cli, &manifest_path, Some(&handle_cli))
                    {
                        eprintln!("[WarmSheet] CLI manifest import failed: {err}");
                    }
                });
            }

            // Handle custom URL scheme warmsheet://import?manifest=<path>
            let state_dl = state.clone();
            let handle_dl = app.handle().clone();
            app.deep_link().on_open_url(move |event| {
                for url in event.urls() {
                    if let Some(manifest_path) = extract_manifest_from_url(url.as_str()) {
                        let st = state_dl.clone();
                        let h = handle_dl.clone();
                        tauri::async_runtime::spawn_blocking(move || {
                            if let Err(err) = import_manifest_file(&st, &manifest_path, Some(&h)) {
                                eprintln!("[WarmSheet] Deep-link manifest import failed: {err}");
                            }
                        });
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_film_presets,
            commands::save_custom_film_preset,
            commands::delete_custom_film_preset,
            commands::get_project,
            commands::update_project,
            commands::new_project,
            commands::import_images,
            commands::save_wsheet_project,
            commands::open_wsheet_project,
            commands::relink_frame_command,
            commands::relink_folder_command,
            commands::export_sheet_command,
            commands::detect_roll_burn_bleed,
            commands::get_receiver_status,
            commands::import_manifest_command,
            commands::get_startup_catalog_status,
            commands::get_catalog_info,
            commands::set_catalog_library_dir,
            commands::create_catalog_package,
            commands::open_catalog_package,
            commands::remove_recent_catalog,
            commands::reveal_catalog_in_finder,
            commands::reveal_file_in_finder,
            commands::list_installed_image_editors,
            commands::open_file_with_app,
            commands::save_sheet_to_catalog,
            commands::query_catalog_sheets,
            commands::get_catalog_facets,
            commands::import_wsheet_to_catalog,
            commands::rescan_catalog_library,
            commands::delete_catalog_sheet,
        ])
        .on_window_event(move |window, event| {
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                main_destroyed_win.store(true, Ordering::SeqCst);
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building WarmSheet")
        .run(move |app, event| match event {
            tauri::RunEvent::ExitRequested { api, code, .. } => {
                if code.is_none() && !main_destroyed_exit.load(Ordering::SeqCst) {
                    if let Some(win) = app.get_webview_window("main") {
                        api.prevent_exit();
                        let _ = win.close();
                    }
                }
            }
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            tauri::RunEvent::Opened { urls } => {
                if let Some(wcat_path) = urls
                    .iter()
                    .find_map(|u| extract_wcat_from_url(u.as_str()))
                {
                    if let Some(win) = app.get_webview_window("main") {
                        let _ = win.unminimize();
                        let _ = win.show();
                        let _ = win.set_focus();
                    }
                    if let Some(state_ref) = app.try_state::<Arc<AppState>>() {
                        let st = Arc::clone(state_ref.inner());
                        let handle = app.clone();
                        tauri::async_runtime::spawn_blocking(move || {
                            if let Err(err) =
                                switch_catalog_for_state(&st, &wcat_path, Some(&handle))
                            {
                                eprintln!("[WarmSheet] macOS Opened .wcat switch failed: {err}");
                            }
                        });
                    }
                }
            }
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deep_link_url_extracts_manifest_path() {
        let p = extract_manifest_from_url("warmsheet://import?manifest=%2Ftmp%2Froll_manifest.json");
        assert_eq!(p, Some(PathBuf::from("/tmp/roll_manifest.json")));
    }

    #[test]
    fn wcat_url_extraction_handles_file_urls_encoding_and_trailing_slash() {
        #[cfg(windows)]
        {
            assert_eq!(
                extract_wcat_from_url("file:///C:/tmp/My%20Roll.wcat"),
                Some(PathBuf::from(r"C:\tmp\My Roll.wcat"))
            );
            assert_eq!(
                extract_wcat_from_url("file:///C:/tmp/My%20Roll.wcat/"),
                Some(PathBuf::from(r"C:\tmp\My Roll.wcat"))
            );
            assert_eq!(
                extract_wcat_from_url("file:///C:/tmp/Archive.WCAT/"),
                Some(PathBuf::from(r"C:\tmp\Archive.WCAT"))
            );
            assert_eq!(extract_wcat_from_url("file:///C:/tmp/roll.wsheet"), None);
        }

        #[cfg(not(windows))]
        {
            assert_eq!(
                extract_wcat_from_url("file:///tmp/My%20Roll.wcat"),
                Some(PathBuf::from("/tmp/My Roll.wcat"))
            );
            assert_eq!(
                extract_wcat_from_url("file:///tmp/My%20Roll.wcat/"),
                Some(PathBuf::from("/tmp/My Roll.wcat"))
            );
            assert_eq!(
                extract_wcat_from_url("file:///tmp/Archive.WCAT/"),
                Some(PathBuf::from("/tmp/Archive.WCAT"))
            );
            assert_eq!(extract_wcat_from_url("file:///tmp/roll.wsheet"), None);
        }

        assert_eq!(
            extract_wcat_from_url("warmsheet://import?manifest=%2Ftmp%2Farchive.wcat"),
            None
        );
    }

    #[test]
    fn wcat_arg_extraction_supports_paths_and_file_urls_and_ignores_flags() {
        assert_eq!(
            extract_wcat_from_args(vec!["/tmp/WarmSheet Library.wcat".to_string()]),
            Some(PathBuf::from("/tmp/WarmSheet Library.wcat"))
        );
        assert_eq!(
            extract_wcat_from_args(vec![
                "-psn_0_12345".to_string(),
                "/tmp/Studio.wcat/".to_string(),
            ]),
            Some(PathBuf::from("/tmp/Studio.wcat"))
        );

        #[cfg(windows)]
        assert_eq!(
            extract_wcat_from_args(vec!["file:///C:/tmp/Film%202026.wcat/".to_string()]),
            Some(PathBuf::from(r"C:\tmp\Film 2026.wcat"))
        );

        #[cfg(not(windows))]
        assert_eq!(
            extract_wcat_from_args(vec!["file:///tmp/Film%202026.wcat/".to_string()]),
            Some(PathBuf::from("/tmp/Film 2026.wcat"))
        );

        assert_eq!(
            extract_wcat_from_args(vec![
                "warmsheet://import?manifest=%2Ftmp%2Farchive.wcat".to_string(),
            ]),
            None
        );
        assert_eq!(
            extract_wcat_from_args(vec![
                "--import".to_string(),
                "/tmp/not_a_catalog.wcat".to_string(),
            ]),
            None
        );
        assert_eq!(
            extract_wcat_from_args(vec![
                "--import".to_string(),
                "/tmp/manifest.json".to_string(),
                "/tmp/real.wcat".to_string(),
            ]),
            Some(PathBuf::from("/tmp/real.wcat"))
        );
        assert_eq!(
            extract_wcat_from_args(vec!["/tmp/roll.wsheet".to_string()]),
            None
        );
    }
}

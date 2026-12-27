use crate::assets::ingest_live_frame;
use crate::model::{FrameItem, WarmscanIngestPayload, WarmscanSessionPayload, WsheetProject};
use crate::AppState;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};
use tower_http::cors::{Any, CorsLayer};

pub const WARMSCAN_BIND_ADDR: &str = "127.0.0.1:47891";
pub const WARMSCAN_MAX_BODY_BYTES: usize = 128 * 1024 * 1024;

#[derive(Clone)]
struct ServerContext {
    state: Arc<AppState>,
    app: AppHandle,
    active_warmscan_session_id: Arc<Mutex<Option<String>>>,
}

#[derive(Debug, Clone)]
struct SessionStartOutcome {
    project: WsheetProject,
    resumed: bool,
    session_id: Option<String>,
}

#[derive(Debug, Clone)]
enum IngestCommitOutcome {
    Inserted {
        frame: FrameItem,
        project: WsheetProject,
    },
    Duplicate {
        existing: FrameItem,
        cut_count: usize,
    },
}

fn normalize_non_empty(opt: Option<&str>) -> Option<String> {
    opt.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn apply_session_start_locked(
    proj: &mut WsheetProject,
    active_session_id: &mut Option<String>,
    unacked_live_frame_ids: &mut Vec<String>,
    payload: &WarmscanSessionPayload,
) -> SessionStartOutcome {
    let req_session_id = normalize_non_empty(payload.session_id.as_deref());
    let is_same_session = match (&req_session_id, active_session_id.as_ref()) {
        (Some(req_id), Some(cur_id)) => req_id == cur_id,
        _ => false,
    };

    let clear_requested = payload.clear_existing.unwrap_or(false);
    let should_clear = clear_requested && !is_same_session;
    let had_existing_cuts = !proj.frames.is_empty();

    if should_clear {
        let mut next = WsheetProject::default();
        apply_session_metadata(&mut next, payload);
        *proj = next;
        unacked_live_frame_ids.clear();
    } else {
        apply_session_metadata(proj, payload);
    }

    if let Some(ref sid) = req_session_id {
        *active_session_id = Some(sid.clone());
    } else if should_clear {
        *active_session_id = None;
    }

    proj.recompute_stats();
    let resumed = is_same_session || (!should_clear && had_existing_cuts);

    SessionStartOutcome {
        project: proj.clone(),
        resumed,
        session_id: active_session_id.clone(),
    }
}

fn find_duplicate_frame<'a>(
    proj: &'a WsheetProject,
    source_abs_path: Option<&str>,
    explicit_filename: Option<&str>,
) -> Option<&'a FrameItem> {
    if let Some(abs) = source_abs_path.map(str::trim).filter(|s| !s.is_empty()) {
        return proj
            .frames
            .iter()
            .find(|f| f.source_abs_path.as_deref() == Some(abs));
    }
    if let Some(name) = explicit_filename.map(str::trim).filter(|s| !s.is_empty()) {
        return proj
            .frames
            .iter()
            .find(|f| f.source_abs_path.is_none() && f.original_filename == name);
    }
    None
}

fn commit_ingested_frame_locked(
    proj: &mut WsheetProject,
    unacked_live_frame_ids: &mut Vec<String>,
    mut frame: FrameItem,
    explicit_filename: Option<&str>,
    explicit_frame_number: Option<&str>,
) -> IngestCommitOutcome {
    if let Some(existing) = find_duplicate_frame(
        proj,
        frame.source_abs_path.as_deref(),
        explicit_filename,
    )
    .cloned()
    {
        return IngestCommitOutcome::Duplicate {
            existing,
            cut_count: proj.frames.len(),
        };
    }

    frame.index = proj.frames.len();
    if let Some(num) = explicit_frame_number.map(str::trim).filter(|s| !s.is_empty()) {
        frame.frame_number = num.to_string();
    } else {
        frame.frame_number = (frame.index + 1).to_string();
    }
    if frame.source_abs_path.is_none() && explicit_filename.is_none() {
        frame.original_filename = format!("warmscan_{:03}.jpg", frame.index + 1);
    }

    proj.frames.push(frame.clone());
    proj.recompute_stats();
    let committed_frame = proj.frames.last().cloned().unwrap_or(frame);
    if !unacked_live_frame_ids
        .iter()
        .any(|existing_id| existing_id == &committed_frame.id)
    {
        unacked_live_frame_ids.push(committed_frame.id.clone());
    }

    IngestCommitOutcome::Inserted {
        frame: committed_frame,
        project: proj.clone(),
    }
}

fn cleanup_discarded_live_frame_files(discarded: &FrameItem, kept: &FrameItem) {
    for path_opt in [
        discarded.cached_preview_path.as_deref(),
        discarded.cached_source_path.as_deref(),
    ] {
        if let Some(path) = path_opt {
            if kept.cached_preview_path.as_deref() != Some(path)
                && kept.cached_source_path.as_deref() != Some(path)
            {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

async fn health_handler() -> Json<Value> {
    Json(json!({
        "app": "warmsheet",
        "version": env!("CARGO_PKG_VERSION"),
        "status": "ok"
    }))
}

async fn session_start_handler(
    State(ctx): State<ServerContext>,
    Json(payload): Json<WarmscanSessionPayload>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let outcome = {
        let mut proj = ctx
            .state
            .project
            .lock()
            .map_err(|_| internal_err("Failed acquiring project lock"))?;
        let mut active_sid = ctx
            .active_warmscan_session_id
            .lock()
            .map_err(|_| internal_err("Failed acquiring session lock"))?;
        let mut unacked = ctx
            .state
            .unacked_live_frame_ids
            .lock()
            .map_err(|_| internal_err("Failed acquiring unacked live frame lock"))?;
        apply_session_start_locked(&mut proj, &mut active_sid, &mut unacked, &payload)
    };

    let _ = ctx.app.emit("warmsheet://session-started", &outcome.project);
    let _ = ctx.app.emit("warmsheet://project-updated", &outcome.project);

    Ok(Json(json!({
        "status": "ok",
        "roll_title": outcome.project.roll_title,
        "film_stock_id": outcome.project.film_stock_id,
        "cut_count": outcome.project.cut_count,
        "resumed": outcome.resumed,
        "session_id": outcome.session_id
    })))
}

async fn ingest_handler(
    State(ctx): State<ServerContext>,
    Json(payload): Json<WarmscanIngestPayload>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let explicit_file_path = normalize_non_empty(payload.file_path.as_deref());
    let explicit_filename = normalize_non_empty(payload.filename.as_deref());
    let explicit_frame_number = normalize_non_empty(payload.frame_number.as_deref());

    let (project_path, next_index, precheck_duplicate) = {
        let proj = ctx
            .state
            .project
            .lock()
            .map_err(|_| internal_err("Failed acquiring project lock"))?;
        let dup = find_duplicate_frame(
            &proj,
            explicit_file_path.as_deref(),
            if explicit_file_path.is_none() {
                explicit_filename.as_deref()
            } else {
                None
            },
        )
        .cloned()
        .map(|existing| (existing, proj.frames.len()));
        (
            proj.project_path.clone().map(PathBuf::from),
            proj.frames.len(),
            dup,
        )
    };

    if let Some((existing, cut_count)) = precheck_duplicate {
        return Ok(Json(json!({
            "status": "ok",
            "frame_id": existing.id,
            "frame_index": existing.index,
            "cut_count": cut_count,
            "duplicate": true
        })));
    }

    let cache_root = ctx.state.cache_root_dir.clone();
    let file_path_for_worker = explicit_file_path.clone();
    let filename_for_worker = explicit_filename.clone();
    let frame_num_for_worker = explicit_frame_number.clone();
    let frame = tokio::task::spawn_blocking(move || {
        ingest_live_frame(
            file_path_for_worker.as_deref(),
            payload.image_base64.as_deref(),
            filename_for_worker.as_deref(),
            frame_num_for_worker.as_deref(),
            project_path.as_deref(),
            &cache_root,
            next_index,
        )
    })
    .await
    .map_err(|e| internal_err(&format!("Worker join error: {e}")))?
    .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))))?;

    let outcome = {
        let mut proj = ctx
            .state
            .project
            .lock()
            .map_err(|_| internal_err("Failed acquiring project lock"))?;
        let mut unacked = ctx
            .state
            .unacked_live_frame_ids
            .lock()
            .map_err(|_| internal_err("Failed acquiring unacked live frame lock"))?;
        commit_ingested_frame_locked(
            &mut proj,
            &mut unacked,
            frame.clone(),
            explicit_filename.as_deref(),
            explicit_frame_number.as_deref(),
        )
    };

    match outcome {
        IngestCommitOutcome::Duplicate {
            existing,
            cut_count,
        } => {
            cleanup_discarded_live_frame_files(&frame, &existing);
            Ok(Json(json!({
                "status": "ok",
                "frame_id": existing.id,
                "frame_index": existing.index,
                "cut_count": cut_count,
                "duplicate": true
            })))
        }
        IngestCommitOutcome::Inserted { frame, project } => {
            let _ = ctx.app.emit("warmsheet://frame-ingested", &frame);
            let _ = ctx.app.emit("warmsheet://project-updated", &project);

            Ok(Json(json!({
                "status": "ok",
                "frame_id": frame.id,
                "frame_index": frame.index,
                "cut_count": project.cut_count,
                "duplicate": false
            })))
        }
    }
}

fn apply_session_metadata(proj: &mut WsheetProject, payload: &WarmscanSessionPayload) {
    if let Some(title) = &payload.roll_title {
        proj.roll_title = title.clone();
    }
    if let Some(dates) = &payload.shot_dates {
        proj.shot_dates = dates.clone();
    } else if let Some(date) = &payload.shot_date {
        proj.shot_date = date.clone();
        proj.shot_dates.clear();
    }
    if let Some(stock) = &payload.film_stock_id {
        proj.film_stock_id = stock.clone();
    }
    if let Some(fmt) = &payload.format {
        if proj.format != *fmt {
            proj.format = fmt.clone();
            proj.layout = fmt.default_layout();
        }
    }
    if let Some(cams) = &payload.cameras {
        proj.cameras = cams.clone();
    }
    if let Some(lenses) = &payload.lenses {
        proj.lenses = lenses.clone();
    }
    if payload.cameras.is_none() && payload.lenses.is_none() {
        if let Some(cam) = &payload.camera_lens {
            proj.camera_lens = cam.clone();
            proj.cameras.clear();
            proj.lenses.clear();
        }
    }
    if let Some(proc) = &payload.development_process {
        proj.development_process = proc.clone();
    }
    if let Some(dev) = &payload.developer_or_lab {
        proj.developer_or_lab = dev.clone();
    }
    if let Some(scanner) = &payload.scanner_model {
        proj.scanner_model = scanner.clone();
    }
    if let Some(engine) = &payload.negative_engine {
        proj.negative_engine = engine.clone();
    }
    if let Some(look) = &payload.lab_look {
        proj.lab_look = look.clone();
    }
}

fn internal_err(msg: &str) -> (StatusCode, Json<Value>) {
    (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": msg })))
}

fn build_warmscan_router(ctx: ServerContext) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        .route("/api/v1/health", get(health_handler))
        .route("/api/v1/session/start", post(session_start_handler))
        .route("/api/v1/ingest", post(ingest_handler))
        .layer(DefaultBodyLimit::max(WARMSCAN_MAX_BODY_BYTES))
        .layer(cors)
        .with_state(ctx)
}

pub fn spawn_warmscan_server(state: Arc<AppState>, app: AppHandle) {
    let ctx = ServerContext {
        state: state.clone(),
        app,
        active_warmscan_session_id: Arc::new(Mutex::new(None)),
    };

    tauri::async_runtime::spawn(async move {
        let router = build_warmscan_router(ctx);

        match tokio::net::TcpListener::bind(WARMSCAN_BIND_ADDR).await {
            Ok(listener) => {
                if let Ok(mut ready) = state.warmscan_server_ready.lock() {
                    *ready = true;
                }
                let _ = axum::serve(listener, router).await;
            }
            Err(err) => {
                eprintln!("[WarmSheet] Could not bind Warmscan server on {WARMSCAN_BIND_ADDR}: {err}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FrameCrop, FrameMarker};

    fn make_session_payload(
        session_id: Option<&str>,
        clear_existing: Option<bool>,
        title: Option<&str>,
    ) -> WarmscanSessionPayload {
        WarmscanSessionPayload {
            session_id: session_id.map(str::to_string),
            roll_title: title.map(str::to_string),
            shot_date: None,
            shot_dates: None,
            film_stock_id: None,
            format: None,
            camera_lens: None,
            cameras: None,
            lenses: None,
            development_process: None,
            developer_or_lab: None,
            scanner_model: None,
            negative_engine: None,
            lab_look: None,
            clear_existing,
        }
    }

    fn make_frame(id: &str, abs_path: Option<&str>, filename: &str) -> FrameItem {
        FrameItem {
            id: id.to_string(),
            index: 0,
            frame_number: "1".to_string(),
            original_filename: filename.to_string(),
            source_rel_path: None,
            source_abs_path: abs_path.map(str::to_string),
            cached_preview_path: None,
            cached_source_path: None,
            source_missing: false,
            is_live_ingested: true,
            width: 1200,
            height: 800,
            crop: FrameCrop::default(),
            marker: FrameMarker::default(),
            shot_date: None,
            camera: None,
            lens: None,
        }
    }

    #[test]
    fn session_start_preserves_cuts_by_default_and_on_same_session_reconnect() {
        let mut proj = WsheetProject::default();
        let mut active_sid = None;
        let mut unacked = Vec::new();

        // Initial session start
        let initial = apply_session_start_locked(
            &mut proj,
            &mut active_sid,
            &mut unacked,
            &make_session_payload(Some("sess-001"), Some(true), Some("ROLL A")),
        );
        assert!(!initial.resumed);
        assert_eq!(initial.session_id.as_deref(), Some("sess-001"));
        assert_eq!(proj.roll_title, "ROLL A");

        proj.frames
            .push(make_frame("f1", Some("/tmp/scan_01.jpg"), "scan_01.jpg"));
        unacked.push("f1".to_string());
        proj.recompute_stats();
        assert_eq!(proj.cut_count, 1);

        // Reconnect with same session_id AND explicit clear_existing=true -> MUST NOT clear cuts or unacked IDs
        let reconnect = apply_session_start_locked(
            &mut proj,
            &mut active_sid,
            &mut unacked,
            &make_session_payload(Some("sess-001"), Some(true), Some("ROLL A UPDATED")),
        );
        assert!(reconnect.resumed);
        assert_eq!(reconnect.session_id.as_deref(), Some("sess-001"));
        assert_eq!(proj.cut_count, 1);
        assert_eq!(unacked, vec!["f1".to_string()]);
        assert_eq!(proj.roll_title, "ROLL A UPDATED");

        // Reconnect without clear_existing (defaults to false) and different/no session_id -> preserves cuts
        let default_keep = apply_session_start_locked(
            &mut proj,
            &mut active_sid,
            &mut unacked,
            &make_session_payload(None, None, Some("ROLL A KEEP")),
        );
        assert!(default_keep.resumed);
        assert_eq!(default_keep.session_id.as_deref(), Some("sess-001"));
        assert_eq!(proj.cut_count, 1);
        assert_eq!(unacked, vec!["f1".to_string()]);

        // Explicit new session with different session_id and clear_existing=true -> clears cleanly
        let fresh = apply_session_start_locked(
            &mut proj,
            &mut active_sid,
            &mut unacked,
            &make_session_payload(Some("sess-002"), Some(true), Some("ROLL B")),
        );
        assert!(!fresh.resumed);
        assert_eq!(fresh.session_id.as_deref(), Some("sess-002"));
        assert_eq!(proj.cut_count, 0);
        assert!(unacked.is_empty());
        assert_eq!(proj.roll_title, "ROLL B");
    }

    #[test]
    fn commit_ingested_frame_deduplicates_and_assigns_final_concurrent_indices() {
        let mut proj = WsheetProject::default();
        let mut unacked = Vec::new();

        // First file-based ingest
        let f1 = make_frame("id-1", Some("/scans/cut_01.jpg"), "cut_01.jpg");
        match commit_ingested_frame_locked(&mut proj, &mut unacked, f1, Some("cut_01.jpg"), None) {
            IngestCommitOutcome::Inserted { frame, project } => {
                assert_eq!(frame.index, 0);
                assert_eq!(frame.frame_number, "1");
                assert_eq!(project.cut_count, 1);
            }
            IngestCommitOutcome::Duplicate { .. } => panic!("first frame should be inserted"),
        }
        assert_eq!(unacked, vec!["id-1".to_string()]);

        // Retried identical file_path -> duplicate
        let f1_retry = make_frame("id-1-dup", Some("/scans/cut_01.jpg"), "cut_01.jpg");
        match commit_ingested_frame_locked(
            &mut proj,
            &mut unacked,
            f1_retry,
            Some("cut_01.jpg"),
            None,
        ) {
            IngestCommitOutcome::Duplicate {
                existing,
                cut_count,
            } => {
                assert_eq!(existing.id, "id-1");
                assert_eq!(cut_count, 1);
            }
            IngestCommitOutcome::Inserted { .. } => panic!("duplicate file_path must be skipped"),
        }
        assert_eq!(unacked, vec!["id-1".to_string()]);

        // Concurrent second frame built with stale index=0 / frame_number="1" -> finalized to index=1 / "2"
        let f2 = make_frame("id-2", Some("/scans/cut_02.jpg"), "cut_02.jpg");
        match commit_ingested_frame_locked(&mut proj, &mut unacked, f2, Some("cut_02.jpg"), None) {
            IngestCommitOutcome::Inserted { frame, project } => {
                assert_eq!(frame.index, 1);
                assert_eq!(frame.frame_number, "2");
                assert_eq!(project.cut_count, 2);
            }
            IngestCommitOutcome::Duplicate { .. } => panic!("second distinct frame should insert"),
        }
        assert_eq!(unacked, vec!["id-1".to_string(), "id-2".to_string()]);

        // Base64 ingest without file_path (deduplicated by filename)
        let f3 = make_frame("id-3", None, "live_b64_03.jpg");
        match commit_ingested_frame_locked(
            &mut proj,
            &mut unacked,
            f3,
            Some("live_b64_03.jpg"),
            Some("3A"),
        ) {
            IngestCommitOutcome::Inserted { frame, project } => {
                assert_eq!(frame.index, 2);
                assert_eq!(frame.frame_number, "3A");
                assert_eq!(project.cut_count, 3);
            }
            IngestCommitOutcome::Duplicate { .. } => panic!("base64 frame should insert"),
        }
        assert_eq!(
            unacked,
            vec!["id-1".to_string(), "id-2".to_string(), "id-3".to_string()]
        );

        let f3_retry = make_frame("id-3-dup", None, "live_b64_03.jpg");
        match commit_ingested_frame_locked(
            &mut proj,
            &mut unacked,
            f3_retry,
            Some("live_b64_03.jpg"),
            Some("3A"),
        ) {
            IngestCommitOutcome::Duplicate {
                existing,
                cut_count,
            } => {
                assert_eq!(existing.id, "id-3");
                assert_eq!(cut_count, 3);
            }
            IngestCommitOutcome::Inserted { .. } => {
                panic!("duplicate base64 filename must be skipped")
            }
        }
        assert_eq!(
            unacked,
            vec!["id-1".to_string(), "id-2".to_string(), "id-3".to_string()]
        );
    }
}

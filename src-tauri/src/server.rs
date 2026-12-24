use crate::assets::ingest_live_frame;
use crate::model::{WarmscanIngestPayload, WarmscanSessionPayload, WsheetProject};
use crate::AppState;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tower_http::cors::{Any, CorsLayer};

pub const WARMSCAN_BIND_ADDR: &str = "127.0.0.1:47891";

#[derive(Clone)]
struct ServerContext {
    state: Arc<AppState>,
    app: AppHandle,
}

async fn health_handler() -> Json<Value> {
    Json(json!({
        "app": "warmsheet",
        "version": "0.1.0",
        "status": "ok"
    }))
}

async fn session_start_handler(
    State(ctx): State<ServerContext>,
    Json(payload): Json<WarmscanSessionPayload>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let updated_project = {
        let mut proj = ctx
            .state
            .project
            .lock()
            .map_err(|_| internal_err("Failed acquiring project lock"))?;

        if payload.clear_existing.unwrap_or(true) {
            let mut next = WsheetProject::default();
            apply_session_metadata(&mut next, &payload);
            *proj = next;
        } else {
            apply_session_metadata(&mut proj, &payload);
        }
        proj.recompute_stats();
        proj.clone()
    };

    let _ = ctx.app.emit("warmsheet://session-started", &updated_project);
    let _ = ctx.app.emit("warmsheet://project-updated", &updated_project);

    Ok(Json(json!({
        "status": "ok",
        "roll_title": updated_project.roll_title,
        "film_stock_id": updated_project.film_stock_id,
        "cut_count": updated_project.cut_count
    })))
}

async fn ingest_handler(
    State(ctx): State<ServerContext>,
    Json(payload): Json<WarmscanIngestPayload>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let (project_path, next_index) = {
        let proj = ctx
            .state
            .project
            .lock()
            .map_err(|_| internal_err("Failed acquiring project lock"))?;
        (proj.project_path.clone().map(PathBuf::from), proj.frames.len())
    };

    let cache_root = ctx.state.cache_root_dir.clone();
    let frame = tokio::task::spawn_blocking(move || {
        ingest_live_frame(
            payload.file_path.as_deref(),
            payload.image_base64.as_deref(),
            payload.filename.as_deref(),
            payload.frame_number.as_deref(),
            project_path.as_deref(),
            &cache_root,
            next_index,
        )
    })
    .await
    .map_err(|e| internal_err(&format!("Worker join error: {e}")))?
    .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))))?;

    let updated_project = {
        let mut proj = ctx
            .state
            .project
            .lock()
            .map_err(|_| internal_err("Failed acquiring project lock"))?;
        proj.frames.push(frame.clone());
        proj.recompute_stats();
        proj.clone()
    };

    let _ = ctx.app.emit("warmsheet://frame-ingested", &frame);
    let _ = ctx.app.emit("warmsheet://project-updated", &updated_project);

    Ok(Json(json!({
        "status": "ok",
        "frame_id": frame.id,
        "frame_index": frame.index,
        "cut_count": updated_project.cut_count
    })))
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
        proj.format = fmt.clone();
        proj.layout = fmt.default_layout();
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

pub fn spawn_warmscan_server(state: Arc<AppState>, app: AppHandle) {
    let ctx = ServerContext {
        state: state.clone(),
        app,
    };

    tauri::async_runtime::spawn(async move {
        let cors = CorsLayer::new()
            .allow_origin(Any)
            .allow_methods(Any)
            .allow_headers(Any);

        let router = Router::new()
            .route("/api/v1/health", get(health_handler))
            .route("/api/v1/session/start", post(session_start_handler))
            .route("/api/v1/ingest", post(ingest_handler))
            .layer(cors)
            .with_state(ctx);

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

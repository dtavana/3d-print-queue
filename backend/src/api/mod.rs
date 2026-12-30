use std::convert::Infallible;
use std::path::PathBuf;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, FromRequest, Multipart, Path, Query, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use futures_util::stream::{self, Stream};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;
use uuid::Uuid;

use crate::config::AppConfig;
use crate::db;
use crate::error::AppError;
use crate::models::{
    ArchivedFilter, CreateItemRequest, CreatePrinterRequest, ListItemsQuery, ReorderItemRequest,
    ServerEvent, StudioLinkResponse, UpdateItemRequest, UpdatePlateRequest, UpdatePrinterRequest,
    UploadUrlResponse,
};
use crate::mqtt::{test_printer_connection, MqttManager};
use crate::retention;
use crate::scraper;
use crate::storage::{safe_blob_key, BlobStore};
use crate::studio::{
    build_bambu_studio_mac_url, build_bambu_studio_url, sign_file_url, sign_upload_url,
    verify_signature, verify_upload_signature,
};
use crate::threemf::parse_3mf_bytes;

const MULTIPART_OVERHEAD_BYTES: usize = 1024 * 1024;
pub(crate) const SIGNED_UPLOAD_TTL_SECS: i64 = 900;

#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub pool: PgPool,
    pub storage: BlobStore,
    pub mqtt: MqttManager,
    pub events_tx: broadcast::Sender<ServerEvent>,
}

pub fn build_router(state: AppState) -> Router {
    let index_file = state.config.frontend_dir.join("index.html");
    let spa_service =
        ServeDir::new(&state.config.frontend_dir).not_found_service(ServeFile::new(index_file));
    let upload_body_limit = state
        .config
        .max_upload_bytes
        .saturating_add(MULTIPART_OVERHEAD_BYTES);

    Router::new()
        .route("/api/health", get(health))
        .route("/api/events", get(events_sse))
        .route("/api/items", get(list_items).post(create_item))
        .route(
            "/api/items/{id}",
            get(get_item).patch(update_item).delete(delete_item),
        )
        .route("/api/items/{id}/archive", post(archive_item))
        .route("/api/items/{id}/unarchive", post(unarchive_item))
        .route("/api/items/{id}/reprint", post(reprint_item))
        .route("/api/items/reorder", post(reorder_item))
        .route(
            "/api/items/{id}/files",
            post(upload_file).layer(DefaultBodyLimit::max(upload_body_limit)),
        )
        .route("/api/items/{id}/plates/{plate_id}", patch(update_plate))
        .route("/api/items/{id}/studio-link", post(create_studio_link))
        .route("/api/scrape-url", post(scrape_url_preview))
        .route("/api/printers", get(list_printers).post(create_printer))
        .route(
            "/api/printers/{id}",
            patch(update_printer).delete(delete_printer),
        )
        .route("/api/printers/{id}/test", post(test_printer))
        .route(
            "/api/public/files/{file_id}/{filename}",
            get(public_signed_download),
        )
        .route(
            "/api/public/uploads/{item_id}/{filename}",
            put(public_signed_upload)
                .post(public_signed_upload)
                .layer(DefaultBodyLimit::max(upload_body_limit)),
        )
        .route("/api/files/{file_id}/download", get(download_file))
        .route("/api/thumbnails/{filename}", get(get_thumbnail))
        .route(
            "/mcp",
            post(crate::mcp::handle_mcp_post)
                .get(crate::mcp::handle_mcp_get)
                .layer(DefaultBodyLimit::max(64 * 1024 * 1024)),
        )
        .fallback_service(spa_service)
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn health(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(json!({
        "status": "ok",
        "database": "postgres",
        "storage": state.storage.backend_name(),
    }))
}

async fn events_sse(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let snapshot_printers: Vec<_> = state.mqtt.get_states().await.into_values().collect();
    let initial = ServerEvent::Snapshot {
        printers: snapshot_printers,
    };
    let initial_stream = stream::once(async move {
        Ok(Event::default()
            .event("snapshot")
            .data(serde_json::to_string(&initial).unwrap_or_default()))
    });

    let rx = state.events_tx.subscribe();
    let live_stream = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(ev) => {
            let name = match &ev {
                ServerEvent::Snapshot { .. } => "snapshot",
                ServerEvent::PrinterState { .. } => "printer_state",
                ServerEvent::QueueUpdated { .. } => "queue_updated",
            };
            Some(Ok(Event::default()
                .event(name)
                .data(serde_json::to_string(&ev).unwrap_or_default())))
        }
        Err(_) => None,
    });

    Sse::new(initial_stream.chain(live_stream)).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    )
}

#[derive(Deserialize)]
struct ListItemsParams {
    archived: Option<String>,
    q: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

async fn list_items(
    State(state): State<AppState>,
    Query(params): Query<ListItemsParams>,
) -> Result<impl IntoResponse, AppError> {
    let archived = match params.archived.as_deref() {
        Some(raw) => ArchivedFilter::parse(raw).ok_or_else(|| {
            AppError::BadRequest(format!(
                "invalid archived filter '{raw}'; expected exclude, only, or include"
            ))
        })?,
        None => ArchivedFilter::Exclude,
    };
    let query = ListItemsQuery {
        archived,
        q: params.q,
        limit: params.limit,
        offset: params.offset,
        disable_default_limit: false,
    };
    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let items = if query.archived == ArchivedFilter::Exclude
        && query.q.is_none()
        && query.limit.is_none()
        && query.offset.is_none()
    {
        db::list_items(&state.pool, &trays, ext.as_ref()).await?
    } else {
        db::list_items_filtered(&state.pool, &query, &trays, ext.as_ref()).await?
    };
    Ok(Json(items))
}

async fn get_item(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let item = db::get_item(&state.pool, &id, &trays, ext.as_ref())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("item {id} not found")))?;
    Ok(Json(item))
}

async fn create_item(
    State(state): State<AppState>,
    Json(req): Json<CreateItemRequest>,
) -> Result<impl IntoResponse, AppError> {
    if req.title.trim().is_empty() {
        return Err(AppError::BadRequest("title is required".to_string()));
    }

    let downloaded_thumb = if let Some(ref url) = req.thumbnail_url {
        if url.starts_with("http://") || url.starts_with("https://") {
            match scraper::download_thumbnail(url).await {
                Ok((filename, bytes)) => state
                    .storage
                    .put(&format!("thumbnails/{filename}"), bytes)
                    .await
                    .ok()
                    .map(|()| filename),
                Err(_) => None,
            }
        } else {
            None
        }
    } else {
        None
    };

    let id = db::create_item(&state.pool, req, downloaded_thumb).await?;
    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let item = db::get_item(&state.pool, &id, &trays, ext.as_ref())
        .await?
        .ok_or_else(|| AppError::Internal("created item missing".to_string()))?;

    let _ = state.events_tx.send(ServerEvent::QueueUpdated {
        reason: "item_created".to_string(),
    });
    Ok((StatusCode::CREATED, Json(item)))
}

async fn update_item(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateItemRequest>,
) -> Result<impl IntoResponse, AppError> {
    let updated = db::update_item(&state.pool, &id, req).await?;
    if !updated {
        return Err(AppError::NotFound(format!("item {id} not found")));
    }
    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let item = db::get_item(&state.pool, &id, &trays, ext.as_ref())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("item {id} not found")))?;
    let _ = state.events_tx.send(ServerEvent::QueueUpdated {
        reason: "item_updated".to_string(),
    });
    Ok(Json(item))
}

async fn delete_item(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let deleted = retention::delete_item_with_blobs(&state.pool, &state.storage, &id).await?;
    if !deleted {
        return Err(AppError::NotFound(format!("item {id} not found")));
    }
    let _ = state.events_tx.send(ServerEvent::QueueUpdated {
        reason: "item_deleted".to_string(),
    });
    Ok(StatusCode::NO_CONTENT)
}

async fn archive_item(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    match db::archive_item(&state.pool, &id).await? {
        db::ArchiveOutcome::NotFound => {
            return Err(AppError::NotFound(format!("item {id} not found")));
        }
        db::ArchiveOutcome::NotDone => {
            return Err(AppError::BadRequest(
                "only items in 'done' stage can be archived".to_string(),
            ));
        }
        db::ArchiveOutcome::Archived => {}
    }

    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let item = db::get_item(&state.pool, &id, &trays, ext.as_ref())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("item {id} not found")))?;
    let _ = state.events_tx.send(ServerEvent::QueueUpdated {
        reason: "item_archived".to_string(),
    });
    Ok(Json(item))
}

async fn unarchive_item(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let ok = db::unarchive_item(&state.pool, &id).await?;
    if !ok {
        return Err(AppError::NotFound(format!("item {id} not found")));
    }
    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let item = db::get_item(&state.pool, &id, &trays, ext.as_ref())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("item {id} not found")))?;
    let _ = state.events_tx.send(ServerEvent::QueueUpdated {
        reason: "item_unarchived".to_string(),
    });
    Ok(Json(item))
}

async fn reprint_item(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let ok = db::reprint_item(&state.pool, &id).await?;
    if !ok {
        return Err(AppError::NotFound(format!("item {id} not found")));
    }
    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let item = db::get_item(&state.pool, &id, &trays, ext.as_ref())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("item {id} not found")))?;
    let _ = state.events_tx.send(ServerEvent::QueueUpdated {
        reason: "item_reprinted".to_string(),
    });
    Ok(Json(item))
}

async fn reorder_item(
    State(state): State<AppState>,
    Json(req): Json<ReorderItemRequest>,
) -> Result<impl IntoResponse, AppError> {
    let ok = db::reorder_item(&state.pool, req).await?;
    if !ok {
        return Err(AppError::BadRequest("invalid item or stage".to_string()));
    }
    let _ = state.events_tx.send(ServerEvent::QueueUpdated {
        reason: "item_reordered".to_string(),
    });
    Ok(Json(json!({ "ok": true })))
}

async fn update_plate(
    State(state): State<AppState>,
    Path((item_id, plate_id)): Path<(String, String)>,
    Json(req): Json<UpdatePlateRequest>,
) -> Result<impl IntoResponse, AppError> {
    let ok = db::update_plate(&state.pool, &item_id, &plate_id, req).await?;
    if !ok {
        return Err(AppError::NotFound("plate not found".to_string()));
    }
    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let item = db::get_item(&state.pool, &item_id, &trays, ext.as_ref())
        .await?
        .ok_or_else(|| AppError::NotFound("item not found".to_string()))?;
    let _ = state.events_tx.send(ServerEvent::QueueUpdated {
        reason: "plate_updated".to_string(),
    });
    Ok(Json(item))
}

pub(crate) fn validate_upload_filename(
    orig_name: &str,
) -> Result<(String, String, &'static str), AppError> {
    let leaf = orig_name.trim().rsplit(['/', '\\']).next().unwrap_or("");
    if leaf.is_empty() || leaf == "." || leaf == ".." {
        return Err(AppError::BadRequest(
            "file_name must not be empty".to_string(),
        ));
    }
    let safe_orig = leaf.to_string();

    let ext = PathBuf::from(&safe_orig)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let file_type = match ext.as_str() {
        "3mf" => "3mf",
        "stl" => "stl",
        "step" | "stp" => "step",
        "png" | "jpg" | "jpeg" | "webp" => "image",
        _ => {
            return Err(AppError::BadRequest(format!(
                "unsupported file extension '.{ext}'; expected .3mf, .stl, .step, or image"
            )));
        }
    };

    Ok((safe_orig, ext, file_type))
}

pub(crate) async fn store_uploaded_bytes(
    state: &AppState,
    item_id: &str,
    orig_name: &str,
    bytes: Vec<u8>,
) -> Result<String, AppError> {
    let (safe_orig, ext, file_type) = validate_upload_filename(orig_name)?;
    if bytes.is_empty() {
        return Err(AppError::BadRequest("uploaded file is empty".to_string()));
    }
    if bytes.len() > state.config.max_upload_bytes {
        return Err(AppError::PayloadTooLarge(format!(
            "uploaded file exceeds maximum size of {} bytes",
            state.config.max_upload_bytes
        )));
    }

    let file_id = Uuid::new_v4().to_string();
    let stored_name = format!("{file_id}.{ext}");
    let object_key = if file_type == "image" {
        format!("thumbnails/{stored_name}")
    } else {
        format!("files/{stored_name}")
    };
    let byte_len = bytes.len() as i64;
    state
        .storage
        .put(&object_key, bytes.clone())
        .await
        .map_err(|e| AppError::Internal(format!("failed to store file: {e}")))?;

    let parsed_3mf = if file_type == "3mf" {
        match parse_3mf_bytes(&bytes, &file_id) {
            Ok(parsed) => {
                for (thumb_name, thumb_bytes) in &parsed.extracted_thumbnails {
                    if let Err(err) = state
                        .storage
                        .put(&format!("thumbnails/{thumb_name}"), thumb_bytes.clone())
                        .await
                    {
                        tracing::warn!(thumbnail = %thumb_name, error = %err, "failed to persist extracted thumbnail");
                    }
                }
                Some(parsed)
            }
            Err(err) => {
                tracing::warn!(file = %safe_orig, error = %err, "3MF parse failed; storing raw file");
                None
            }
        }
    } else {
        None
    };

    db::record_uploaded_file(
        &state.pool,
        &file_id,
        item_id,
        &safe_orig,
        &stored_name,
        file_type,
        byte_len,
        parsed_3mf.as_ref(),
    )
    .await?;

    Ok(file_id)
}

async fn upload_file(
    State(state): State<AppState>,
    Path(item_id): Path<String>,
    mut multipart: Multipart,
) -> Result<impl IntoResponse, AppError> {
    let exists = db::get_item(&state.pool, &item_id, &[], None).await?;
    if exists.is_none() {
        return Err(AppError::NotFound(format!("item {item_id} not found")));
    }

    let mut uploaded = false;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("invalid multipart upload: {e}")))?
    {
        let Some(orig_name) = field.file_name().map(str::to_string) else {
            continue;
        };
        let bytes = field
            .bytes()
            .await
            .map_err(|e| AppError::BadRequest(format!("failed reading file bytes: {e}")))?;
        store_uploaded_bytes(&state, &item_id, &orig_name, bytes.to_vec()).await?;
        uploaded = true;
    }

    if !uploaded {
        return Err(AppError::BadRequest(
            "no file found in multipart body".to_string(),
        ));
    }

    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let item = db::get_item(&state.pool, &item_id, &trays, ext.as_ref())
        .await?
        .ok_or_else(|| AppError::NotFound("item not found".to_string()))?;

    let _ = state.events_tx.send(ServerEvent::QueueUpdated {
        reason: "file_uploaded".to_string(),
    });
    Ok(Json(item))
}

#[derive(Deserialize)]
struct ScrapeRequest {
    url: String,
}

async fn scrape_url_preview(Json(req): Json<ScrapeRequest>) -> Result<impl IntoResponse, AppError> {
    let meta = scraper::scrape_url(&req.url)
        .await
        .map_err(|e| AppError::BadRequest(format!("failed to fetch link metadata: {e}")))?;
    Ok(Json(meta))
}

pub(crate) fn resolve_base_url(state: &AppState, headers: &HeaderMap) -> String {
    resolve_upload_base_url(state, headers)
}

pub(crate) async fn create_studio_link_for_item(
    state: &AppState,
    item_id: &str,
    base_url: &str,
) -> Result<StudioLinkResponse, AppError> {
    let item = db::get_item(&state.pool, item_id, &[], None)
        .await?
        .ok_or_else(|| AppError::NotFound("item not found".to_string()))?;

    if let Some((file_id, filename)) = db::get_latest_3mf_for_item(&state.pool, item_id).await? {
        let (signed_url, exp) = sign_file_url(
            base_url,
            &file_id,
            &filename,
            &state.config.signing_secret,
            900,
        );
        let studio_url = build_bambu_studio_url(&signed_url, Some(&filename));
        let studio_url_mac = build_bambu_studio_mac_url(&signed_url, Some(&filename));
        return Ok(StudioLinkResponse {
            studio_url,
            studio_url_mac,
            download_url: Some(format!("/api/files/{file_id}/download")),
            filename: Some(filename),
            expires_at: Some(exp),
        });
    }

    if let Some(source_url) = item.source_url {
        let studio_url = build_bambu_studio_url(&source_url, None);
        let studio_url_mac = build_bambu_studio_mac_url(&source_url, None);
        return Ok(StudioLinkResponse {
            studio_url,
            studio_url_mac,
            download_url: None,
            filename: None,
            expires_at: None,
        });
    }

    Err(AppError::BadRequest(
        "item has no .3mf file or source URL to open in Bambu Studio".to_string(),
    ))
}

async fn create_studio_link(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(item_id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let base_url = resolve_base_url(&state, &headers);
    let resp = create_studio_link_for_item(&state, &item_id, &base_url).await?;
    Ok(Json(resp))
}

#[derive(Deserialize)]
struct SignedQuery {
    exp: i64,
    sig: String,
}

fn is_valid_host_authority(host: &str) -> bool {
    !host.is_empty()
        && !host
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '/' | '\\' | '?' | '#' | '@'))
}

/// Resolves the origin used for signed download and upload URLs.
///
/// Intentionally prefers the incoming request's `X-Forwarded-Host` / `Host`
/// (and `X-Forwarded-Proto`) over `PUBLIC_BASE_URL` so both signed uploads and
/// Bambu Studio handoff downloads hit the same origin the client connected on
/// (e.g., an internal LAN/Tailscale host to avoid public proxy auth/limits, or
/// the public host automatically when off-LAN). Falls back to `PUBLIC_BASE_URL`
/// when request host headers are absent or invalid.
pub(crate) fn resolve_upload_base_url(state: &AppState, headers: &HeaderMap) -> String {
    let forwarded_host = headers
        .get("x-forwarded-host")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .map(str::trim)
        .filter(|h| is_valid_host_authority(h));
    let host_header = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|h| is_valid_host_authority(h));

    if let Some(host) = forwarded_host.or(host_header) {
        let proto = headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(',').next())
            .map(|p| p.trim().to_ascii_lowercase())
            .filter(|p| p == "http" || p == "https")
            .unwrap_or_else(|| "http".to_string());
        return format!("{proto}://{host}");
    }

    state
        .config
        .public_base_url
        .clone()
        .unwrap_or_else(|| "http://127.0.0.1:8080".to_string())
}

pub(crate) fn mint_upload_url(
    state: &AppState,
    item_id: &str,
    file_name: &str,
    base_url: &str,
) -> Result<UploadUrlResponse, AppError> {
    let trimmed_item_id = item_id.trim();
    if trimmed_item_id.is_empty() {
        return Err(AppError::BadRequest("item_id is required".to_string()));
    }
    let (safe_orig, _ext, _file_type) = validate_upload_filename(file_name)?;
    let (upload_url, expires_at) = sign_upload_url(
        base_url,
        trimmed_item_id,
        &safe_orig,
        &state.config.signing_secret,
        SIGNED_UPLOAD_TTL_SECS,
    );
    Ok(UploadUrlResponse {
        item_id: trimmed_item_id.to_string(),
        file_name: safe_orig,
        upload_url,
        method: "PUT".to_string(),
        accepted_methods: vec!["PUT".to_string(), "POST".to_string()],
        max_upload_bytes: state.config.max_upload_bytes,
        expires_at,
    })
}

pub(crate) async fn create_file_upload_url_for_item(
    state: &AppState,
    item_id: &str,
    file_name: &str,
    base_url: &str,
) -> Result<UploadUrlResponse, AppError> {
    let trimmed_item_id = item_id.trim();
    if trimmed_item_id.is_empty() {
        return Err(AppError::BadRequest("item_id is required".to_string()));
    }
    let (safe_orig, _ext, _file_type) = validate_upload_filename(file_name)?;
    let exists = db::get_item(&state.pool, trimmed_item_id, &[], None).await?;
    if exists.is_none() {
        return Err(AppError::NotFound(format!(
            "item {trimmed_item_id} not found"
        )));
    }
    mint_upload_url(state, trimmed_item_id, &safe_orig, base_url)
}

fn is_body_limit_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("length limit exceeded") || lower.contains("body limit")
}

async fn read_body_with_limit(body: Body, max_bytes: usize) -> Result<Vec<u8>, AppError> {
    let mut stream = body.into_data_stream();
    let mut buf = Vec::new();
    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| {
            let msg = e.to_string();
            if is_body_limit_error(&msg) {
                AppError::PayloadTooLarge(format!(
                    "uploaded file exceeds maximum size of {max_bytes} bytes"
                ))
            } else {
                AppError::BadRequest(format!("failed reading request body: {msg}"))
            }
        })?;
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(AppError::PayloadTooLarge(format!(
                "uploaded file exceeds maximum size of {max_bytes} bytes"
            )));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

pub(crate) async fn extract_signed_upload_bytes(
    state: &AppState,
    request: Request,
    safe_orig: &str,
    expected_file_type: &str,
) -> Result<Vec<u8>, AppError> {
    let max_bytes = state.config.max_upload_bytes;
    let is_multipart = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|ct| {
            ct.trim_start()
                .to_ascii_lowercase()
                .starts_with("multipart/form-data")
        })
        .unwrap_or(false);

    let header_limit = if is_multipart {
        max_bytes.saturating_add(MULTIPART_OVERHEAD_BYTES)
    } else {
        max_bytes
    };
    if let Some(content_length) = request
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<usize>().ok())
    {
        if content_length > header_limit {
            return Err(AppError::PayloadTooLarge(format!(
                "uploaded file exceeds maximum size of {max_bytes} bytes"
            )));
        }
    }

    if is_multipart {
        let mut multipart = Multipart::from_request(request, state)
            .await
            .map_err(|e| AppError::BadRequest(format!("invalid multipart upload: {e}")))?;

        let mut extracted: Option<Vec<u8>> = None;
        while let Some(mut field) = multipart.next_field().await.map_err(|e| {
            let msg = e.to_string();
            if is_body_limit_error(&msg) {
                AppError::PayloadTooLarge(format!(
                    "uploaded file exceeds maximum size of {max_bytes} bytes"
                ))
            } else {
                AppError::BadRequest(format!("invalid multipart upload: {msg}"))
            }
        })? {
            if field.file_name().is_none() && field.name() != Some("file") {
                continue;
            }
            if let Some(fname) = field.file_name() {
                let leaf = fname.trim().rsplit(['/', '\\']).next().unwrap_or("");
                if PathBuf::from(leaf).extension().is_some() {
                    let (_, _, field_file_type) = validate_upload_filename(leaf)?;
                    if field_file_type != expected_file_type {
                        return Err(AppError::BadRequest(format!(
                            "uploaded file extension does not match signed upload filename '{safe_orig}'"
                        )));
                    }
                }
            }
            let mut buf = Vec::new();
            while let Some(chunk) = field.chunk().await.map_err(|e| {
                let msg = e.to_string();
                if is_body_limit_error(&msg) {
                    AppError::PayloadTooLarge(format!(
                        "uploaded file exceeds maximum size of {max_bytes} bytes"
                    ))
                } else {
                    AppError::BadRequest(format!("failed reading file bytes: {msg}"))
                }
            })? {
                if buf.len().saturating_add(chunk.len()) > max_bytes {
                    return Err(AppError::PayloadTooLarge(format!(
                        "uploaded file exceeds maximum size of {max_bytes} bytes"
                    )));
                }
                buf.extend_from_slice(&chunk);
            }
            extracted = Some(buf);
            break;
        }

        let bytes = extracted
            .ok_or_else(|| AppError::BadRequest("no file found in multipart body".to_string()))?;
        if bytes.is_empty() {
            return Err(AppError::BadRequest("uploaded file is empty".to_string()));
        }
        Ok(bytes)
    } else {
        let bytes = read_body_with_limit(request.into_body(), max_bytes).await?;
        if bytes.is_empty() {
            return Err(AppError::BadRequest("uploaded file is empty".to_string()));
        }
        Ok(bytes)
    }
}

async fn public_signed_upload(
    State(state): State<AppState>,
    Path((item_id, filename)): Path<(String, String)>,
    Query(query): Query<SignedQuery>,
    request: Request,
) -> Result<impl IntoResponse, AppError> {
    if !verify_upload_signature(
        &item_id,
        &filename,
        query.exp,
        &query.sig,
        &state.config.signing_secret,
    ) {
        return Err(AppError::Forbidden(
            "invalid or expired upload signature".to_string(),
        ));
    }

    let (safe_orig, _ext, expected_file_type) = validate_upload_filename(&filename)?;
    let bytes =
        extract_signed_upload_bytes(&state, request, &safe_orig, expected_file_type).await?;

    let exists = db::get_item(&state.pool, &item_id, &[], None).await?;
    if exists.is_none() {
        return Err(AppError::NotFound(format!("item {item_id} not found")));
    }

    store_uploaded_bytes(&state, &item_id, &safe_orig, bytes).await?;

    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let item = db::get_item(&state.pool, &item_id, &trays, ext.as_ref())
        .await?
        .ok_or_else(|| AppError::NotFound("item not found".to_string()))?;

    let _ = state.events_tx.send(ServerEvent::QueueUpdated {
        reason: "signed_file_uploaded".to_string(),
    });
    Ok((StatusCode::OK, Json(item)))
}

async fn public_signed_download(
    State(state): State<AppState>,
    Path((file_id, filename)): Path<(String, String)>,
    Query(query): Query<SignedQuery>,
) -> Result<Response, AppError> {
    if !verify_signature(
        &file_id,
        &filename,
        query.exp,
        &query.sig,
        &state.config.signing_secret,
    ) {
        return Err(AppError::Forbidden(
            "invalid or expired download signature".to_string(),
        ));
    }
    serve_stored_file(&state, &file_id).await
}

async fn download_file(
    State(state): State<AppState>,
    Path(file_id): Path<String>,
) -> Result<Response, AppError> {
    serve_stored_file(&state, &file_id).await
}

async fn serve_stored_file(state: &AppState, file_id: &str) -> Result<Response, AppError> {
    let (orig_name, stored_path, file_type, pruned_at) = db::get_file_record(&state.pool, file_id)
        .await?
        .ok_or_else(|| AppError::NotFound("file not found".to_string()))?;

    if pruned_at.is_some() {
        return Err(AppError::NotFound(
            "file blob has been pruned by retention policy".to_string(),
        ));
    }

    let default_prefix = if file_type == "image" {
        "thumbnails"
    } else {
        "files"
    };
    let object_key = safe_blob_key(&stored_path, default_prefix)
        .ok_or_else(|| AppError::NotFound("file not found".to_string()))?;
    let bytes = state
        .storage
        .get(&object_key)
        .await
        .map_err(|e| AppError::Internal(format!("storage read failed: {e}")))?
        .ok_or_else(|| AppError::NotFound("stored file missing in object storage".to_string()))?;

    let content_type = match file_type.as_str() {
        "3mf" => "model/3mf",
        "stl" => "model/stl",
        "step" => "application/step",
        _ => "application/octet-stream",
    };

    let safe_name = orig_name.replace('"', "");
    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{safe_name}\""),
        )
        .body(Body::from(bytes))
        .unwrap())
}

async fn get_thumbnail(
    State(state): State<AppState>,
    Path(filename): Path<String>,
) -> Result<Response, AppError> {
    if filename.contains('/') || filename.contains('\\') || filename.contains("..") {
        return Err(AppError::BadRequest("invalid thumbnail name".to_string()));
    }
    let bytes = state
        .storage
        .get(&format!("thumbnails/{filename}"))
        .await
        .map_err(|e| AppError::Internal(format!("storage read failed: {e}")))?
        .ok_or_else(|| AppError::NotFound("thumbnail not found".to_string()))?;
    let ct = if filename.ends_with(".webp") {
        "image/webp"
    } else if filename.ends_with(".jpg") || filename.ends_with(".jpeg") {
        "image/jpeg"
    } else {
        "image/png"
    };
    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, ct)
        .header(header::CACHE_CONTROL, "public, max-age=86400")
        .body(Body::from(bytes))
        .unwrap())
}

async fn list_printers(State(state): State<AppState>) -> Result<impl IntoResponse, AppError> {
    let printers = db::list_printers(&state.pool).await?;
    let live_map = state.mqtt.get_states().await;
    let out: Vec<_> = printers
        .into_iter()
        .map(|p| {
            let live = live_map.get(&p.id).cloned();
            db::to_printer_response(p, live)
        })
        .collect();
    Ok(Json(out))
}

async fn create_printer(
    State(state): State<AppState>,
    Json(req): Json<CreatePrinterRequest>,
) -> Result<impl IntoResponse, AppError> {
    if req.name.trim().is_empty() || req.serial.trim().is_empty() || req.lan_ip.trim().is_empty() {
        return Err(AppError::BadRequest(
            "name, serial, and lan_ip are required".to_string(),
        ));
    }
    let rec = db::create_printer(&state.pool, req).await?;
    state.mqtt.restart_printer(rec.clone()).await;
    Ok((
        StatusCode::CREATED,
        Json(db::to_printer_response(rec, None)),
    ))
}

async fn update_printer(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdatePrinterRequest>,
) -> Result<impl IntoResponse, AppError> {
    let rec = db::update_printer(&state.pool, &id, req)
        .await?
        .ok_or_else(|| AppError::NotFound("printer not found".to_string()))?;
    state.mqtt.restart_printer(rec.clone()).await;
    let live = state.mqtt.get_states().await.get(&id).cloned();
    Ok(Json(db::to_printer_response(rec, live)))
}

async fn delete_printer(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    state.mqtt.stop_printer(&id).await;
    let deleted = db::delete_printer(&state.pool, &id).await?;
    if !deleted {
        return Err(AppError::NotFound("printer not found".to_string()));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn test_printer(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let rec = db::get_printer(&state.pool, &id)
        .await?
        .ok_or_else(|| AppError::NotFound("printer not found".to_string()))?;
    match test_printer_connection(&rec).await {
        Ok(live) => Ok(Json(json!({ "ok": true, "state": live }))),
        Err(msg) => Ok(Json(json!({ "ok": false, "error": msg }))),
    }
}

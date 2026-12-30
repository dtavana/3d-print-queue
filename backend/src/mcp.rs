use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::api::{
    create_file_upload_url_for_item, create_studio_link_for_item, mint_upload_url,
    resolve_base_url, resolve_upload_base_url, store_uploaded_bytes, validate_upload_filename,
    AppState,
};
use crate::db;
use crate::error::AppError;
use crate::models::{
    ArchivedFilter, CreateItemRequest, FilamentInput, ListItemsQuery, PrinterLiveState,
    PrinterRecord, ServerEvent, UpdateItemRequest,
};
use crate::retention;

const PROTOCOL_VERSION: &str = "2025-03-26";
const SERVER_INSTRUCTIONS: &str = "PrintQueue manages a personal Bambu Lab 3D print queue over a remote HTTP MCP server (no access to client local disks). Use get_printers_status to inspect live printer telemetry and loaded AMS filaments (serials are masked; LAN IPs and access codes are omitted), list_queue / get_print_item to check queued prints, update_print_item / delete_print_item to organize the queue, and create_studio_link to generate a signed bambustudio:// handoff URL. For attaching .3mf/.stl/.step/image files larger than ~30 KB, do NOT pass file_base64: call queue_print with upload_file_name (metadata only) or create_file_upload_url on an existing item to mint an expiring signed HTTP PUT/POST upload URL, then upload directly from your shell via `curl -fsS -X PUT --data-binary @/path/to/file \"<upload_url>\"` (or `curl -fsS -X POST -F \"file=@/path/to/file\" \"<upload_url>\"`, or PowerShell `Invoke-RestMethod -Method Put -InFile /path/to/file \"<upload_url>\"`). Uploading a .3mf automatically parses plates, thumbnails, and filaments and promotes stage from 'idea' to 'ready'. Reserve file_base64 for small files (<= ~30 KB) or clients without shell/HTTP access.";

#[derive(Debug, Clone)]
struct McpBaseUrls {
    studio: String,
    upload: String,
}

const ERR_PARSE: i64 = -32700;
const ERR_INVALID_REQUEST: i64 = -32600;
const ERR_METHOD_NOT_FOUND: i64 = -32601;
const ERR_INVALID_PARAMS: i64 = -32602;

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    jsonrpc: String,
    #[serde(default)]
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Option<Value>,
}

fn constant_time_eq_token(expected: &str, provided: &str) -> bool {
    let expected_hash = Sha256::digest(expected.as_bytes());
    let provided_hash = Sha256::digest(provided.as_bytes());
    let mut diff = 0u8;
    for (a, b) in expected_hash.iter().zip(provided_hash.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn is_authorized(expected_token: Option<&str>, headers: &HeaderMap) -> bool {
    let Some(expected) = expected_token else {
        return true;
    };
    let Some(auth_header) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    let Some(provided) = auth_header
        .strip_prefix("Bearer ")
        .or_else(|| auth_header.strip_prefix("bearer "))
        .map(str::trim)
    else {
        return false;
    };
    if provided.is_empty() {
        return false;
    }
    constant_time_eq_token(expected, provided)
}

fn unauthorized_response() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, "Bearer")],
        Json(json!({
            "jsonrpc": "2.0",
            "id": null,
            "error": {
                "code": -32001,
                "message": "Unauthorized: valid Bearer token required"
            }
        })),
    )
        .into_response()
}

fn jsonrpc_ok(id: Value, result: Value) -> Response {
    (
        StatusCode::OK,
        Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result,
        })),
    )
        .into_response()
}

fn jsonrpc_error(id: Value, code: i64, message: impl Into<String>) -> Response {
    (
        StatusCode::OK,
        Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": code,
                "message": message.into(),
            }
        })),
    )
        .into_response()
}

pub async fn handle_mcp_get() -> Response {
    (
        StatusCode::METHOD_NOT_ALLOWED,
        [(header::ALLOW, "POST")],
        Json(json!({
            "error": "Method Not Allowed: use POST /mcp for Streamable HTTP MCP requests"
        })),
    )
        .into_response()
}

pub async fn handle_mcp_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !is_authorized(state.config.mcp_api_token.as_deref(), &headers) {
        return unauthorized_response();
    }

    let req: JsonRpcRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(err) => {
            return jsonrpc_error(Value::Null, ERR_PARSE, format!("parse error: {err}"));
        }
    };

    if req.jsonrpc != "2.0" {
        return jsonrpc_error(
            req.id.unwrap_or(Value::Null),
            ERR_INVALID_REQUEST,
            "invalid jsonrpc version; expected '2.0'",
        );
    }

    // Notifications (no id), including notifications/initialized, return 202 Accepted.
    let Some(id) = req.id else {
        return StatusCode::ACCEPTED.into_response();
    };

    let base_urls = McpBaseUrls {
        studio: resolve_base_url(&state, &headers),
        upload: resolve_upload_base_url(&state, &headers),
    };
    dispatch_request(&state, &base_urls, id, &req.method, req.params).await
}

fn initialize_result() -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "capabilities": {
            "tools": {
                "listChanged": false
            }
        },
        "serverInfo": {
            "name": "printqueue",
            "version": env!("CARGO_PKG_VERSION")
        },
        "instructions": SERVER_INSTRUCTIONS
    })
}

async fn dispatch_request(
    state: &AppState,
    base_urls: &McpBaseUrls,
    id: Value,
    method: &str,
    params: Option<Value>,
) -> Response {
    match method {
        "initialize" => jsonrpc_ok(id, initialize_result()),
        "ping" => jsonrpc_ok(id, json!({})),
        "tools/list" => jsonrpc_ok(id, json!({ "tools": tool_definitions() })),
        "tools/call" => {
            let Some(params) = params else {
                return jsonrpc_error(id, ERR_INVALID_PARAMS, "missing params for tools/call");
            };
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return jsonrpc_error(id, ERR_INVALID_PARAMS, "missing tool 'name'");
            };
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match call_tool(state, base_urls, name, args).await {
                Ok(payload) => {
                    let text = serde_json::to_string_pretty(&payload)
                        .unwrap_or_else(|_| payload.to_string());
                    jsonrpc_ok(
                        id,
                        json!({
                            "content": [{ "type": "text", "text": text }],
                            "isError": false
                        }),
                    )
                }
                Err(msg) => jsonrpc_ok(
                    id,
                    json!({
                        "content": [{ "type": "text", "text": msg }],
                        "isError": true
                    }),
                ),
            }
        }
        _ => jsonrpc_error(
            id,
            ERR_METHOD_NOT_FOUND,
            format!("method not found: {method}"),
        ),
    }
}

pub(crate) fn decode_and_validate_attachment(
    file_name: &str,
    file_base64: &str,
    max_upload_bytes: usize,
) -> Result<(String, Vec<u8>), String> {
    let trimmed_name = file_name.trim();
    if trimmed_name.is_empty() {
        return Err("file_name must not be empty".to_string());
    }
    let (safe_orig, _ext, _file_type) =
        validate_upload_filename(trimmed_name).map_err(|e| e.to_string())?;
    let cleaned: String = file_base64.chars().filter(|c| !c.is_whitespace()).collect();
    if cleaned.is_empty() {
        return Err("file_base64 must not be empty".to_string());
    }
    let bytes = BASE64_STANDARD
        .decode(cleaned)
        .map_err(|e| format!("invalid file_base64 payload: {e}"))?;
    if bytes.is_empty() {
        return Err("decoded file attachment is empty".to_string());
    }
    if bytes.len() > max_upload_bytes {
        return Err(format!(
            "decoded file attachment exceeds maximum size of {max_upload_bytes} bytes; use create_file_upload_url to upload via signed HTTP URL"
        ));
    }
    Ok((safe_orig, bytes))
}

fn format_app_error(err: AppError) -> String {
    match err {
        AppError::Database(db_err) => {
            tracing::error!(error = %db_err, "mcp database error");
            "database error".to_string()
        }
        other => other.to_string(),
    }
}

async fn call_tool(
    state: &AppState,
    base_urls: &McpBaseUrls,
    name: &str,
    args: Value,
) -> Result<Value, String> {
    match name {
        "list_queue" => tool_list_queue(state, args).await,
        "get_print_item" => tool_get_print_item(state, args).await,
        "queue_print" => tool_queue_print(state, &base_urls.upload, args).await,
        "attach_print_file" => tool_attach_print_file(state, args).await,
        "create_file_upload_url" => {
            tool_create_file_upload_url(state, &base_urls.upload, args).await
        }
        "update_print_item" => tool_update_print_item(state, args).await,
        "delete_print_item" => tool_delete_print_item(state, args).await,
        "get_printers_status" => tool_get_printers_status(state).await,
        "create_studio_link" => tool_create_studio_link(state, &base_urls.studio, args).await,
        _ => Err(format!("unknown tool: {name}")),
    }
}

#[derive(Debug, Default, Deserialize)]
struct ListQueueArgs {
    stage: Option<String>,
    printer_id: Option<String>,
    search: Option<String>,
    archived: Option<String>,
    limit: Option<usize>,
}

fn build_mcp_list_items_query(parsed: &ListQueueArgs, archived: ArchivedFilter) -> ListItemsQuery {
    ListItemsQuery {
        archived,
        q: parsed
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        limit: None,
        offset: None,
        disable_default_limit: true,
    }
}

async fn tool_list_queue(state: &AppState, args: Value) -> Result<Value, String> {
    let parsed: ListQueueArgs =
        serde_json::from_value(args).map_err(|e| format!("invalid arguments: {e}"))?;
    let archived = match parsed.archived.as_deref() {
        Some(raw) => ArchivedFilter::parse(raw).ok_or_else(|| {
            format!("invalid archived filter '{raw}'; expected exclude, only, or include")
        })?,
        None => ArchivedFilter::Exclude,
    };
    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let query = build_mcp_list_items_query(&parsed, archived);
    let mut items = db::list_items_filtered(&state.pool, &query, &trays, ext.as_ref())
        .await
        .map_err(|e| format_app_error(e.into()))?;

    if let Some(stage) = parsed
        .stage
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        items.retain(|i| i.stage == stage);
    }
    if let Some(printer_id) = parsed
        .printer_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        items.retain(|i| i.printer_id.as_deref() == Some(printer_id));
    }
    if let Some(search) = parsed
        .search
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
    {
        items.retain(|i| {
            i.title.to_ascii_lowercase().contains(&search)
                || i.notes.to_ascii_lowercase().contains(&search)
                || i.tags
                    .iter()
                    .any(|t| t.to_ascii_lowercase().contains(&search))
        });
    }

    let limit = parsed.limit.unwrap_or(50).min(200);
    let total = items.len();
    items.truncate(limit);

    Ok(json!({
        "total": total,
        "returned": items.len(),
        "items": items
    }))
}

#[derive(Debug, Deserialize)]
struct ItemIdArgs {
    #[serde(alias = "id")]
    item_id: String,
}

async fn tool_get_print_item(state: &AppState, args: Value) -> Result<Value, String> {
    let parsed: ItemIdArgs =
        serde_json::from_value(args).map_err(|e| format!("invalid arguments: {e}"))?;
    let item_id = parsed.item_id.trim();
    if item_id.is_empty() {
        return Err("item_id is required".to_string());
    }
    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let item = db::get_item(&state.pool, item_id, &trays, ext.as_ref())
        .await
        .map_err(|e| format_app_error(e.into()))?
        .ok_or_else(|| format!("item {item_id} not found"))?;
    serde_json::to_value(item).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
struct QueuePrintArgs {
    title: String,
    #[serde(default)]
    notes: String,
    stage: Option<String>,
    priority: Option<String>,
    source_url: Option<String>,
    source_site: Option<String>,
    quantity_target: Option<i64>,
    printer_id: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    estimated_print_seconds: Option<i64>,
    #[serde(default)]
    filaments: Vec<FilamentInput>,
    external_session_id: Option<String>,
    external_session_provider: Option<String>,
    file_name: Option<String>,
    file_base64: Option<String>,
    upload_file_name: Option<String>,
    file_path: Option<String>,
}

enum QueueAttachment {
    None,
    Inline(String, Vec<u8>),
    SignedUpload(String),
}

async fn tool_queue_print(
    state: &AppState,
    upload_base_url: &str,
    args: Value,
) -> Result<Value, String> {
    let parsed: QueuePrintArgs =
        serde_json::from_value(args).map_err(|e| format!("invalid arguments: {e}"))?;

    if parsed.title.trim().is_empty() {
        return Err("title is required".to_string());
    }

    if parsed.file_path.is_some() {
        let conflict = if parsed.file_base64.is_some()
            || parsed.file_name.is_some()
            || parsed.upload_file_name.is_some()
        {
            " Conflicting file inputs were also provided."
        } else {
            ""
        };
        return Err(format!(
            "file_path is not supported because PrintQueue MCP is a remote HTTP server without access to your local filesystem.{conflict} Pass upload_file_name to queue_print (or call create_file_upload_url) and upload via curl/Invoke-RestMethod, or use file_base64 for small files (<= ~30 KB)."
        ));
    }

    let attachment = match (
        parsed.upload_file_name.as_deref(),
        parsed.file_name.as_deref(),
        parsed.file_base64.as_deref(),
    ) {
        (Some(_), Some(_), _) | (Some(_), _, Some(_)) => {
            return Err(
                "upload_file_name cannot be combined with file_name or file_base64; choose either signed upload (upload_file_name) or inline base64 (file_name + file_base64)"
                    .to_string(),
            );
        }
        (Some(upload_name), None, None) => {
            let (safe_orig, _ext, _file_type) =
                validate_upload_filename(upload_name).map_err(|e| e.to_string())?;
            QueueAttachment::SignedUpload(safe_orig)
        }
        (None, Some(name), Some(data)) => {
            let (safe_orig, bytes) =
                decode_and_validate_attachment(name, data, state.config.max_upload_bytes)?;
            QueueAttachment::Inline(safe_orig, bytes)
        }
        (None, None, None) => QueueAttachment::None,
        (None, Some(_), None) | (None, None, Some(_)) => {
            return Err(
                "file_name and file_base64 must both be provided when attaching inline base64; for files larger than ~30 KB, pass upload_file_name instead to get a signed HTTP upload URL"
                    .to_string(),
            );
        }
    };

    let is_inline = matches!(attachment, QueueAttachment::Inline(_, _));
    let stage = parsed
        .stage
        .or_else(|| Some(if is_inline { "ready" } else { "idea" }.to_string()));

    let create_req = CreateItemRequest {
        title: parsed.title,
        notes: parsed.notes,
        stage,
        priority: parsed.priority,
        source_url: parsed.source_url,
        source_site: parsed.source_site,
        thumbnail_url: None,
        quantity_target: parsed.quantity_target,
        printer_id: parsed.printer_id,
        tags: parsed.tags,
        estimated_print_seconds: parsed.estimated_print_seconds,
        filaments: parsed.filaments,
    };

    let id = db::create_item(&state.pool, create_req, None)
        .await
        .map_err(|e| format_app_error(e.into()))?;

    if parsed.external_session_id.is_some() || parsed.external_session_provider.is_some() {
        let patch = UpdateItemRequest {
            title: None,
            notes: None,
            stage: None,
            position: None,
            priority: None,
            source_url: None,
            source_site: None,
            quantity_target: None,
            quantity_printed: None,
            printer_id: None,
            tags: None,
            estimated_print_seconds: None,
            filaments: None,
            external_session_id: parsed.external_session_id,
            external_session_provider: parsed.external_session_provider,
        };
        db::update_item(&state.pool, &id, patch)
            .await
            .map_err(|e| format_app_error(e.into()))?;
    }

    let pending_upload_name = match attachment {
        QueueAttachment::Inline(file_name, bytes) => {
            store_uploaded_bytes(state, &id, &file_name, bytes)
                .await
                .map_err(format_app_error)?;
            None
        }
        QueueAttachment::SignedUpload(safe_upload_name) => Some(safe_upload_name),
        QueueAttachment::None => None,
    };

    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let item = db::get_item(&state.pool, &id, &trays, ext.as_ref())
        .await
        .map_err(|e| format_app_error(e.into()))?
        .ok_or_else(|| "created item missing".to_string())?;

    let _ = state.events_tx.send(ServerEvent::QueueUpdated {
        reason: "mcp_queue_print".to_string(),
    });

    let mut out = serde_json::to_value(item).map_err(|e| e.to_string())?;
    if let Some(safe_upload_name) = pending_upload_name {
        let upload_resp = mint_upload_url(state, &id, &safe_upload_name, upload_base_url)
            .map_err(format_app_error)?;
        if let Some(obj) = out.as_object_mut() {
            obj.insert(
                "upload".to_string(),
                serde_json::to_value(upload_resp).map_err(|e| e.to_string())?,
            );
        }
    }
    Ok(out)
}

#[derive(Debug, Deserialize)]
struct AttachFileArgs {
    #[serde(alias = "id")]
    item_id: String,
    file_name: Option<String>,
    file_base64: Option<String>,
    file_path: Option<String>,
}

async fn tool_attach_print_file(state: &AppState, args: Value) -> Result<Value, String> {
    let parsed: AttachFileArgs =
        serde_json::from_value(args).map_err(|e| format!("invalid arguments: {e}"))?;

    if parsed.file_path.is_some() {
        let conflict = if parsed.file_base64.is_some() || parsed.file_name.is_some() {
            " Conflicting file inputs were also provided."
        } else {
            ""
        };
        return Err(format!(
            "file_path is not supported because PrintQueue MCP is a remote HTTP server without access to your local filesystem.{conflict} Call create_file_upload_url to get a signed HTTP PUT/POST upload URL, or pass file_name + file_base64 for small files (<= ~30 KB)."
        ));
    }

    let (file_name, bytes) = match (parsed.file_name.as_deref(), parsed.file_base64.as_deref()) {
        (Some(name), Some(data)) => {
            decode_and_validate_attachment(name, data, state.config.max_upload_bytes)?
        }
        _ => {
            return Err(
                "file_name and file_base64 must both be provided; for files larger than ~30 KB, call create_file_upload_url instead to get a signed HTTP upload URL"
                    .to_string(),
            );
        }
    };

    let item_id = parsed.item_id.trim();
    if item_id.is_empty() {
        return Err("item_id is required".to_string());
    }

    let exists = db::get_item(&state.pool, item_id, &[], None)
        .await
        .map_err(|e| format_app_error(e.into()))?;
    if exists.is_none() {
        return Err(format!("item {} not found", parsed.item_id));
    }

    store_uploaded_bytes(state, item_id, &file_name, bytes)
        .await
        .map_err(format_app_error)?;

    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let item = db::get_item(&state.pool, item_id, &trays, ext.as_ref())
        .await
        .map_err(|e| format_app_error(e.into()))?
        .ok_or_else(|| "item not found".to_string())?;

    let _ = state.events_tx.send(ServerEvent::QueueUpdated {
        reason: "mcp_file_attached".to_string(),
    });

    serde_json::to_value(item).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
struct CreateFileUploadUrlArgs {
    #[serde(alias = "id")]
    item_id: String,
    file_name: String,
}

async fn tool_create_file_upload_url(
    state: &AppState,
    upload_base_url: &str,
    args: Value,
) -> Result<Value, String> {
    let parsed: CreateFileUploadUrlArgs =
        serde_json::from_value(args).map_err(|e| format!("invalid arguments: {e}"))?;
    let resp = create_file_upload_url_for_item(
        state,
        parsed.item_id.trim(),
        &parsed.file_name,
        upload_base_url,
    )
    .await
    .map_err(format_app_error)?;
    serde_json::to_value(resp).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
struct UpdatePrintItemArgs {
    item_id: Option<String>,
    id: Option<String>,
    #[serde(flatten)]
    patch: UpdateItemRequest,
}

async fn tool_update_print_item(state: &AppState, args: Value) -> Result<Value, String> {
    let parsed: UpdatePrintItemArgs =
        serde_json::from_value(args).map_err(|e| format!("invalid arguments: {e}"))?;
    let raw_id = parsed.item_id.or(parsed.id).unwrap_or_default();
    let item_id = raw_id.trim();
    if item_id.is_empty() {
        return Err("item_id is required".to_string());
    }
    let updated = db::update_item(&state.pool, item_id, parsed.patch)
        .await
        .map_err(|e| format_app_error(e.into()))?;
    if !updated {
        return Err(format!("item {item_id} not found"));
    }

    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let item = db::get_item(&state.pool, item_id, &trays, ext.as_ref())
        .await
        .map_err(|e| format_app_error(e.into()))?
        .ok_or_else(|| format!("item {item_id} not found"))?;

    let _ = state.events_tx.send(ServerEvent::QueueUpdated {
        reason: "mcp_item_updated".to_string(),
    });

    serde_json::to_value(item).map_err(|e| e.to_string())
}

async fn tool_delete_print_item(state: &AppState, args: Value) -> Result<Value, String> {
    let parsed: ItemIdArgs =
        serde_json::from_value(args).map_err(|e| format!("invalid arguments: {e}"))?;
    let id = parsed.item_id.trim().to_string();
    if id.is_empty() {
        return Err("item_id is required".to_string());
    }
    let deleted = retention::delete_item_with_blobs(&state.pool, &state.storage, &id)
        .await
        .map_err(|e| format_app_error(e.into()))?;
    if !deleted {
        return Err(format!("item {id} not found"));
    }

    let _ = state.events_tx.send(ServerEvent::QueueUpdated {
        reason: "mcp_item_deleted".to_string(),
    });

    Ok(json!({ "deleted": true, "id": id }))
}

#[derive(Debug, Clone, Serialize)]
struct McpPrinterStatus {
    id: String,
    name: String,
    model: String,
    serial_masked: String,
    has_access_code: bool,
    enabled: bool,
    created_at: String,
    updated_at: String,
    live: Option<PrinterLiveState>,
}

fn mask_serial(serial: &str) -> String {
    let trimmed = serial.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 4 {
        "****".to_string()
    } else {
        let tail: String = chars[chars.len() - 4..].iter().collect();
        format!("***{tail}")
    }
}

fn to_mcp_printer_status(rec: PrinterRecord, live: Option<PrinterLiveState>) -> McpPrinterStatus {
    let serial_masked = mask_serial(&rec.serial);
    let sanitized_live = live.map(|mut st| {
        if let Some(ref mut err) = st.last_error {
            let trimmed_ip = rec.lan_ip.trim();
            if !trimmed_ip.is_empty() {
                *err = err.replace(trimmed_ip, "[redacted-ip]");
            }
            let trimmed_serial = rec.serial.trim();
            if !trimmed_serial.is_empty() {
                *err = err.replace(trimmed_serial, &serial_masked);
            }
        }
        st
    });

    McpPrinterStatus {
        id: rec.id,
        name: rec.name,
        model: rec.model,
        serial_masked,
        has_access_code: !rec.access_code.is_empty(),
        enabled: rec.enabled,
        created_at: rec.created_at,
        updated_at: rec.updated_at,
        live: sanitized_live,
    }
}

async fn tool_get_printers_status(state: &AppState) -> Result<Value, String> {
    let printers = db::list_printers(&state.pool)
        .await
        .map_err(|e| format_app_error(e.into()))?;
    let live_map = state.mqtt.get_states().await;
    let out: Vec<_> = printers
        .into_iter()
        .map(|p| {
            let live = live_map.get(&p.id).cloned();
            to_mcp_printer_status(p, live)
        })
        .collect();
    serde_json::to_value(out).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
struct StudioLinkArgs {
    #[serde(alias = "id")]
    item_id: String,
}

async fn tool_create_studio_link(
    state: &AppState,
    base_url: &str,
    args: Value,
) -> Result<Value, String> {
    let parsed: StudioLinkArgs =
        serde_json::from_value(args).map_err(|e| format!("invalid arguments: {e}"))?;
    let resp = create_studio_link_for_item(state, parsed.item_id.trim(), base_url)
        .await
        .map_err(format_app_error)?;
    serde_json::to_value(resp).map_err(|e| e.to_string())
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "list_queue",
            "description": "List 3D print queue items with live AMS filament match status.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "stage": {
                        "type": "string",
                        "enum": ["idea", "ready", "printing", "done"],
                        "description": "Filter items by queue stage."
                    },
                    "printer_id": {
                        "type": "string",
                        "description": "Filter items assigned to a specific printer ID."
                    },
                    "search": {
                        "type": "string",
                        "description": "Case-insensitive substring match against title, notes, or tags."
                    },
                    "archived": {
                        "type": "string",
                        "enum": ["exclude", "only", "include"],
                        "default": "exclude",
                        "description": "Filter by archive status: 'exclude' (default, active queue), 'only' (archived items), or 'include' (both)."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 200,
                        "default": 50,
                        "description": "Maximum number of items to return."
                    }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "get_print_item",
            "description": "Fetch full details for a single print queue item, including attached files, plates, filaments, and live AMS match status.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "item_id": { "type": "string", "description": "Print item UUID." }
                },
                "required": ["item_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "queue_print",
            "description": "Create a new print queue item. For files larger than ~30 KB (.3mf, .stl, .step/.stp, or image), call queue_print with metadata only and upload_file_name (do NOT pass file_base64): the response includes an expiring signed HTTP PUT/POST URL under 'upload.upload_url' that you upload to via curl (`curl -fsS -X PUT --data-binary @/path/to/file \"<upload_url>\"` or `POST -F \"file=@...\"`) or PowerShell Invoke-RestMethod. Uploading a .3mf automatically parses plates, thumbnails, and filaments and promotes stage from 'idea' to 'ready'. Inline file_name + file_base64 remain supported for small files (<= ~30 KB) or clients without shell/HTTP access and default stage to 'ready' (otherwise 'idea').",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "Short descriptive name for the print." },
                    "notes": { "type": "string", "description": "Design notes, print settings, or usage context." },
                    "stage": { "type": "string", "enum": ["idea", "ready", "printing", "done"] },
                    "priority": { "type": "string", "enum": ["low", "normal", "high"] },
                    "source_url": { "type": "string", "description": "Original model URL (e.g. MakerWorld, Printables)." },
                    "source_site": { "type": "string" },
                    "quantity_target": { "type": "integer", "minimum": 1 },
                    "printer_id": { "type": "string" },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "estimated_print_seconds": { "type": "integer", "minimum": 0 },
                    "filaments": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "material": { "type": "string" },
                                "color_hex": { "type": "string" },
                                "color_name": { "type": "string" },
                                "grams": { "type": "number" }
                            },
                            "required": ["material"]
                        }
                    },
                    "external_session_id": { "type": "string", "description": "Optional AI CAD session identifier." },
                    "external_session_provider": { "type": "string", "description": "Optional AI CAD provider name." },
                    "upload_file_name": { "type": "string", "description": "Recommended for files > ~30 KB: filename with supported extension (.3mf, .stl, .step, .stp, .png, .jpg, .jpeg, .webp) to mint an expiring signed HTTP upload URL in the response under upload.upload_url. Mutually exclusive with file_name and file_base64." },
                    "file_name": { "type": "string", "description": "Filename with extension (.3mf, .stl, .step, .stp, .png, .jpg, .jpeg, .webp). Must be paired with file_base64; mutually exclusive with upload_file_name." },
                    "file_base64": { "type": "string", "description": "Standard base64-encoded file bytes for small files (<= ~30 KB) or clients without shell/HTTP access. Must be paired with file_name; mutually exclusive with upload_file_name." }
                },
                "required": ["title"],
                "additionalProperties": false
            }
        },
        {
            "name": "attach_print_file",
            "description": "Attach a small (<= ~30 KB) base64-encoded .3mf, .stl, .step/.stp, or image file to an existing print queue item. For files larger than ~30 KB, call create_file_upload_url instead and upload the binary directly via curl or Invoke-RestMethod so you do not emit large base64 payloads through tool arguments.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "item_id": { "type": "string", "description": "Target print item UUID." },
                    "file_name": { "type": "string", "description": "Filename with supported extension (.3mf, .stl, .step, .stp, .png, .jpg, .jpeg, .webp)." },
                    "file_base64": { "type": "string", "description": "Standard base64-encoded file bytes (best for <= ~30 KB)." }
                },
                "required": ["item_id", "file_name", "file_base64"],
                "additionalProperties": false
            }
        },
        {
            "name": "create_file_upload_url",
            "description": "Mint an expiring HMAC-signed HTTP PUT/POST upload URL for attaching a .3mf, .stl, .step/.stp, or image file to an existing print queue item. Recommended for files larger than ~30 KB: upload raw bytes with `curl -fsS -X PUT --data-binary @/path/to/file \"<upload_url>\"` (or `curl -fsS -X POST -F \"file=@/path/to/file\" \"<upload_url>\"`, or PowerShell `Invoke-RestMethod -Method Put -InFile /path/to/file \"<upload_url>\"`). Uploading a .3mf automatically parses plates, thumbnails, and filaments and promotes stage from 'idea' to 'ready'.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "item_id": { "type": "string", "description": "Target print item UUID." },
                    "file_name": { "type": "string", "description": "Filename with supported extension (.3mf, .stl, .step, .stp, .png, .jpg, .jpeg, .webp)." }
                },
                "required": ["item_id", "file_name"],
                "additionalProperties": false
            }
        },
        {
            "name": "update_print_item",
            "description": "Update fields on an existing print queue item (stage, notes, priority, quantity, tags, printer_id, filaments, etc.).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "item_id": { "type": "string", "description": "Print item UUID." },
                    "title": { "type": "string" },
                    "notes": { "type": "string" },
                    "stage": { "type": "string", "enum": ["idea", "ready", "printing", "done"] },
                    "position": { "type": "number" },
                    "priority": { "type": "string", "enum": ["low", "normal", "high"] },
                    "source_url": { "type": "string" },
                    "source_site": { "type": "string" },
                    "quantity_target": { "type": "integer", "minimum": 1 },
                    "quantity_printed": { "type": "integer", "minimum": 0 },
                    "printer_id": { "type": "string" },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "estimated_print_seconds": { "type": "integer", "minimum": 0 },
                    "external_session_id": { "type": "string" },
                    "external_session_provider": { "type": "string" },
                    "filaments": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "material": { "type": "string" },
                                "color_hex": { "type": "string" },
                                "color_name": { "type": "string" },
                                "grams": { "type": "number" }
                            },
                            "required": ["material"]
                        }
                    }
                },
                "required": ["item_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "delete_print_item",
            "description": "Delete a print queue item by ID.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "item_id": { "type": "string", "description": "Print item UUID." }
                },
                "required": ["item_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "get_printers_status",
            "description": "Return configured printers and their live local MQTT telemetry and loaded AMS trays (serials are masked; LAN IPs and access codes are omitted).",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        },
        {
            "name": "create_studio_link",
            "description": "Generate expiring HMAC-signed Bambu Studio handoff URLs for a print item's latest .3mf file (or source URL fallback), returning both studio_url (bambustudio://open?file=...&name=... for Windows/Linux) and studio_url_mac (bambustudioopen://...&name=... for macOS).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "item_id": { "type": "string", "description": "Print item UUID." }
                },
                "required": ["item_id"],
                "additionalProperties": false
            }
        }
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    async fn response_json(resp: Response) -> (StatusCode, Value) {
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let json = serde_json::from_slice(&bytes).unwrap();
        (status, json)
    }

    #[test]
    fn bearer_auth_checks() {
        let mut headers = HeaderMap::new();
        assert!(is_authorized(None, &headers));
        assert!(!is_authorized(Some("secret-token"), &headers));

        headers.insert(header::AUTHORIZATION, "Basic abc".parse().unwrap());
        assert!(!is_authorized(Some("secret-token"), &headers));

        headers.insert(header::AUTHORIZATION, "Bearer wrong".parse().unwrap());
        assert!(!is_authorized(Some("secret-token"), &headers));

        headers.insert(
            header::AUTHORIZATION,
            "Bearer secret-token".parse().unwrap(),
        );
        assert!(is_authorized(Some("secret-token"), &headers));

        headers.insert(
            header::AUTHORIZATION,
            "bearer secret-token".parse().unwrap(),
        );
        assert!(is_authorized(Some("secret-token"), &headers));
    }

    use axum::body::Body;
    use axum::http::Request;
    use chrono::Utc;
    use sqlx::postgres::PgPoolOptions;
    use tokio::sync::broadcast;
    use tower::ServiceExt;

    use crate::api::{build_router, extract_signed_upload_bytes, resolve_upload_base_url};
    use crate::config::AppConfig;
    use crate::models::{CreatePrinterRequest, PrinterLiveState};
    use crate::mqtt::MqttManager;
    use crate::storage::BlobStore;
    use crate::studio::{compute_signature, compute_upload_signature, sign_upload_url};
    use crate::threemf::{build_sample_sliced_3mf, parse_3mf_bytes};

    fn make_test_state(
        dir: &std::path::Path,
        pool: sqlx::PgPool,
        max_upload_bytes: usize,
    ) -> AppState {
        let storage = BlobStore::local(dir).unwrap();
        let (events_tx, _) = broadcast::channel::<ServerEvent>(8);
        let mqtt = MqttManager::new(pool.clone(), events_tx.clone());
        AppState {
            config: AppConfig {
                port: 0,
                database_url: "postgres://localhost/printqueue_unused".to_string(),
                data_dir: dir.to_path_buf(),
                frontend_dir: dir.to_path_buf(),
                public_base_url: Some("https://prints.example.test".to_string()),
                s3: None,
                signing_secret: b"test-signing-secret".to_vec(),
                mcp_api_token: Some("mcp-secret-123".to_string()),
                max_upload_bytes,
                demo_mode: false,
                archive_after_days: Some(30),
                prune_blobs_after_days: None,
                retention_sweep_interval_secs: 3600,
            },
            pool,
            storage,
            mqtt,
            events_tx,
        }
    }

    fn build_multipart_body(
        boundary: &str,
        field_name: &str,
        file_name: Option<&str>,
        content_type: &str,
        data: &[u8],
    ) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        match file_name {
            Some(name) => out.extend_from_slice(
                format!(
                    "Content-Disposition: form-data; name=\"{field_name}\"; filename=\"{name}\"\r\nContent-Type: {content_type}\r\n\r\n"
                )
                .as_bytes(),
            ),
            None => out.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"{field_name}\"\r\n\r\n").as_bytes(),
            ),
        }
        out.extend_from_slice(data);
        out.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        out
    }

    fn signed_path_and_query(url_str: &str) -> String {
        let parsed = url::Url::parse(url_str).unwrap();
        match parsed.query() {
            Some(q) => format!("{}?{q}", parsed.path()),
            None => parsed.path().to_string(),
        }
    }

    async fn mcp_tool_call(
        app: axum::Router,
        id: i64,
        name: &str,
        arguments: Value,
        extra_headers: &[(&str, &str)],
    ) -> (StatusCode, Value) {
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {
                "name": name,
                "arguments": arguments,
            }
        });
        let mut builder = Request::builder()
            .method("POST")
            .uri("/mcp")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, "Bearer mcp-secret-123");
        for (k, v) in extra_headers {
            builder = builder.header(*k, *v);
        }
        let resp = app
            .oneshot(builder.body(Body::from(payload.to_string())).unwrap())
            .await
            .unwrap();
        response_json(resp).await
    }

    #[test]
    fn attachment_validation_works() {
        let b64 = BASE64_STANDARD.encode(b"solid test");
        let (name, bytes) =
            decode_and_validate_attachment("/tmp/exports/bracket.stl", &b64, 1024).unwrap();
        assert_eq!(name, "bracket.stl");
        assert_eq!(bytes, b"solid test");

        let with_ws = format!("  {b64}\n");
        assert!(decode_and_validate_attachment("model.3mf", &with_ws, 1024).is_ok());

        assert!(decode_and_validate_attachment("evil.exe", &b64, 1024).is_err());
        assert!(decode_and_validate_attachment("model.3mf", "!!!not-base64!!!", 1024).is_err());
        assert!(decode_and_validate_attachment("model.3mf", "   ", 1024).is_err());
        assert!(decode_and_validate_attachment("   ", &b64, 1024).is_err());

        let err = decode_and_validate_attachment("model.3mf", &b64, 4).unwrap_err();
        assert!(err.contains("create_file_upload_url"));
    }

    #[test]
    fn mask_serial_and_sanitize_printer_status() {
        assert_eq!(mask_serial("01P00A000000001"), "***0001");
        assert_eq!(mask_serial("  01P00A000000001  "), "***0001");
        assert_eq!(mask_serial("1234"), "****");
        assert_eq!(mask_serial("ab"), "****");
        assert_eq!(mask_serial(""), "****");

        let rec = PrinterRecord {
            id: "printer-1".to_string(),
            name: "Bench P2S".to_string(),
            model: "P2S".to_string(),
            serial: "01P00A000000001".to_string(),
            lan_ip: "192.168.1.50".to_string(),
            access_code: "12345678".to_string(),
            enabled: true,
            created_at: "2026-01-01T00:00:00Z".to_string(),
            updated_at: "2026-01-01T00:00:00Z".to_string(),
        };
        let mut live = PrinterLiveState::offline(rec.id.clone());
        live.last_error = Some(
            "MQTT failed connecting to 192.168.1.50:8883 for device 01P00A000000001".to_string(),
        );

        let sanitized = to_mcp_printer_status(rec, Some(live));
        let json = serde_json::to_value(sanitized).unwrap();
        assert_eq!(json["serial_masked"], "***0001");
        assert_eq!(json["has_access_code"], true);
        assert!(json.get("serial").is_none());
        assert!(json.get("lan_ip").is_none());
        assert!(json.get("access_code").is_none());
        let last_err = json["live"]["last_error"].as_str().unwrap();
        assert!(!last_err.contains("192.168.1.50"));
        assert!(!last_err.contains("01P00A000000001"));
        assert!(last_err.contains("[redacted-ip]"));
        assert!(last_err.contains("***0001"));
    }

    #[tokio::test]
    async fn resolve_upload_base_url_cases() {
        let dir = tempfile::tempdir().unwrap();
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://localhost/printqueue_unused")
            .unwrap();
        let state = make_test_state(dir.path(), pool, 1024);

        let mut headers = HeaderMap::new();
        assert_eq!(
            resolve_upload_base_url(&state, &headers),
            "https://prints.example.test"
        );

        headers.insert(
            header::HOST,
            "prints.internal.example.test".parse().unwrap(),
        );
        headers.insert("x-forwarded-proto", "https, http".parse().unwrap());
        assert_eq!(
            resolve_upload_base_url(&state, &headers),
            "https://prints.internal.example.test"
        );

        headers.insert(
            "x-forwarded-host",
            "proxy.internal.example.test:8443, other.example.test"
                .parse()
                .unwrap(),
        );
        assert_eq!(
            resolve_upload_base_url(&state, &headers),
            "https://proxy.internal.example.test:8443"
        );

        // Invalid forwarded host falls back to Host header.
        headers.insert(
            "x-forwarded-host",
            "evil.example.test/path".parse().unwrap(),
        );
        assert_eq!(
            resolve_upload_base_url(&state, &headers),
            "https://prints.internal.example.test"
        );

        // Invalid both falls back to configured public_base_url.
        headers.insert(header::HOST, "bad host@example".parse().unwrap());
        assert_eq!(
            resolve_upload_base_url(&state, &headers),
            "https://prints.example.test"
        );
    }

    #[tokio::test]
    async fn resolve_base_url_prefers_request_host_over_public_base_url() {
        let dir = tempfile::tempdir().unwrap();
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://localhost/printqueue_unused")
            .unwrap();
        let state = make_test_state(dir.path(), pool, 1024);

        let mut headers = HeaderMap::new();
        assert_eq!(
            resolve_base_url(&state, &headers),
            "https://prints.example.test"
        );

        headers.insert(
            header::HOST,
            "prints.internal.example.test".parse().unwrap(),
        );
        headers.insert("x-forwarded-proto", "https".parse().unwrap());
        assert_eq!(
            resolve_base_url(&state, &headers),
            "https://prints.internal.example.test"
        );

        headers.insert(
            "x-forwarded-host",
            "lan.internal.example.test:8443".parse().unwrap(),
        );
        assert_eq!(
            resolve_base_url(&state, &headers),
            "https://lan.internal.example.test:8443"
        );

        // Invalid headers fall back to configured public_base_url.
        headers.insert(
            "x-forwarded-host",
            "evil.example.test/path".parse().unwrap(),
        );
        headers.insert(header::HOST, "bad host@example".parse().unwrap());
        assert_eq!(
            resolve_base_url(&state, &headers),
            "https://prints.example.test"
        );
    }

    #[tokio::test]
    async fn extract_signed_upload_bytes_parses_raw_and_multipart_3mf() {
        let dir = tempfile::tempdir().unwrap();
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://localhost/printqueue_unused")
            .unwrap();
        let state = make_test_state(dir.path(), pool, 1024 * 1024);
        let sample = build_sample_sliced_3mf();

        // Raw PUT
        let req_put = Request::builder()
            .method("PUT")
            .uri("/api/public/uploads/item-1/bracket.3mf")
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(Body::from(sample.clone()))
            .unwrap();
        let extracted_put = extract_signed_upload_bytes(&state, req_put, "bracket.3mf", "3mf")
            .await
            .unwrap();
        assert_eq!(extracted_put, sample);

        // Raw POST with curl's default application/x-www-form-urlencoded header
        let req_post_raw = Request::builder()
            .method("POST")
            .uri("/api/public/uploads/item-1/bracket.3mf")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(sample.clone()))
            .unwrap();
        let extracted_post_raw =
            extract_signed_upload_bytes(&state, req_post_raw, "bracket.3mf", "3mf")
                .await
                .unwrap();
        assert_eq!(extracted_post_raw, sample);

        // Multipart POST
        let boundary = "----printqueue-test-boundary";
        let mp_body =
            build_multipart_body(boundary, "file", Some("bracket.3mf"), "model/3mf", &sample);
        let req_mp = Request::builder()
            .method("POST")
            .uri("/api/public/uploads/item-1/bracket.3mf")
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(mp_body))
            .unwrap();
        let extracted_mp = extract_signed_upload_bytes(&state, req_mp, "bracket.3mf", "3mf")
            .await
            .unwrap();
        assert_eq!(extracted_mp, sample);

        let parsed = parse_3mf_bytes(&extracted_mp, "file-1").unwrap();
        assert!(parsed.is_sliced);
        assert_eq!(parsed.plates.len(), 1);
        assert_eq!(parsed.plates[0].name, "Main Bracket");
        assert_eq!(parsed.extracted_thumbnails.len(), 1);
        assert_eq!(parsed.filaments.len(), 2);
    }

    #[tokio::test]
    async fn get_returns_405_allow_post() {
        let resp = handle_mcp_get().await;
        assert_eq!(resp.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(resp.headers().get(header::ALLOW).unwrap(), "POST");
    }

    #[tokio::test]
    async fn unauthorized_response_has_bearer_challenge() {
        let resp = unauthorized_response();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            resp.headers().get(header::WWW_AUTHENTICATE).unwrap(),
            "Bearer"
        );
    }

    #[test]
    fn initialize_payload_matches_spec() {
        let init = initialize_result();
        assert_eq!(init["protocolVersion"], PROTOCOL_VERSION);
        assert_eq!(init["serverInfo"]["name"], "printqueue");
        assert!(init["capabilities"]["tools"].is_object());
        let instructions = init["instructions"].as_str().unwrap();
        assert!(instructions.contains("create_file_upload_url"));
        assert!(instructions.contains("30 KB"));
        assert!(instructions.contains("curl"));
    }

    #[test]
    fn tools_list_contains_all_nine_tools() {
        let tools = tool_definitions();
        let arr = tools.as_array().unwrap();
        assert_eq!(arr.len(), 9);
        let names: Vec<_> = arr.iter().map(|t| t["name"].as_str().unwrap()).collect();
        for expected in [
            "list_queue",
            "get_print_item",
            "queue_print",
            "attach_print_file",
            "create_file_upload_url",
            "update_print_item",
            "delete_print_item",
            "get_printers_status",
            "create_studio_link",
        ] {
            assert!(names.contains(&expected), "missing tool {expected}");
        }

        let queue_print = arr.iter().find(|t| t["name"] == "queue_print").unwrap();
        assert!(queue_print["inputSchema"]["properties"]["upload_file_name"].is_object());
        assert!(queue_print["description"]
            .as_str()
            .unwrap()
            .contains("30 KB"));

        let attach = arr
            .iter()
            .find(|t| t["name"] == "attach_print_file")
            .unwrap();
        assert!(attach["description"]
            .as_str()
            .unwrap()
            .contains("create_file_upload_url"));

        let upload_tool = arr
            .iter()
            .find(|t| t["name"] == "create_file_upload_url")
            .unwrap();
        assert!(upload_tool["description"]
            .as_str()
            .unwrap()
            .contains("curl"));
        assert!(upload_tool["description"]
            .as_str()
            .unwrap()
            .contains("Invoke-RestMethod"));

        for item_tool in [
            "get_print_item",
            "attach_print_file",
            "create_file_upload_url",
            "update_print_item",
            "delete_print_item",
            "create_studio_link",
        ] {
            let def = arr.iter().find(|t| t["name"] == item_tool).unwrap();
            assert!(
                def["inputSchema"]["properties"]["item_id"].is_object(),
                "{item_tool} missing item_id property"
            );
            assert!(
                def["inputSchema"]["properties"].get("id").is_none(),
                "{item_tool} should not declare id property"
            );
            let required = def["inputSchema"]["required"].as_array().unwrap();
            assert!(
                required.iter().any(|v| v == "item_id"),
                "{item_tool} must require item_id"
            );
        }
    }

    #[test]
    fn item_id_and_legacy_id_alias_deserialize() {
        let a: ItemIdArgs = serde_json::from_value(json!({ "item_id": "u1" })).unwrap();
        assert_eq!(a.item_id, "u1");
        let a_legacy: ItemIdArgs = serde_json::from_value(json!({ "id": "u2" })).unwrap();
        assert_eq!(a_legacy.item_id, "u2");

        let att: AttachFileArgs = serde_json::from_value(json!({ "item_id": "u1" })).unwrap();
        assert_eq!(att.item_id, "u1");
        let att_legacy: AttachFileArgs = serde_json::from_value(json!({ "id": "u2" })).unwrap();
        assert_eq!(att_legacy.item_id, "u2");

        let up: CreateFileUploadUrlArgs =
            serde_json::from_value(json!({ "item_id": "u1", "file_name": "a.3mf" })).unwrap();
        assert_eq!(up.item_id, "u1");
        let up_legacy: CreateFileUploadUrlArgs =
            serde_json::from_value(json!({ "id": "u2", "file_name": "a.3mf" })).unwrap();
        assert_eq!(up_legacy.item_id, "u2");

        let sl: StudioLinkArgs = serde_json::from_value(json!({ "item_id": "u1" })).unwrap();
        assert_eq!(sl.item_id, "u1");
        let sl_legacy: StudioLinkArgs = serde_json::from_value(json!({ "id": "u2" })).unwrap();
        assert_eq!(sl_legacy.item_id, "u2");

        let upd: UpdatePrintItemArgs = serde_json::from_value(json!({
            "item_id": "u1",
            "stage": "ready",
            "notes": "updated"
        }))
        .unwrap();
        assert_eq!(upd.item_id.as_deref(), Some("u1"));
        assert_eq!(upd.id, None);
        assert_eq!(upd.patch.stage.as_deref(), Some("ready"));
        assert_eq!(upd.patch.notes.as_deref(), Some("updated"));

        let upd_legacy: UpdatePrintItemArgs = serde_json::from_value(json!({
            "id": "u2",
            "stage": "done",
            "notes": "legacy"
        }))
        .unwrap();
        assert_eq!(upd_legacy.item_id, None);
        assert_eq!(upd_legacy.id.as_deref(), Some("u2"));
        assert_eq!(upd_legacy.patch.stage.as_deref(), Some("done"));
        assert_eq!(upd_legacy.patch.notes.as_deref(), Some("legacy"));
    }

    #[tokio::test]
    async fn router_mcp_end_to_end_without_postgres() {
        let dir = tempfile::tempdir().unwrap();
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://localhost/printqueue_unused")
            .unwrap();
        let state = make_test_state(dir.path(), pool, 1024);
        let secret = state.config.signing_secret.clone();
        let app = build_router(state);

        // GET /mcp -> 405 Allow: POST
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/mcp")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(resp.headers().get(header::ALLOW).unwrap(), "POST");

        // Missing Bearer token -> 401
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/mcp")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

        // initialize -> 200
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/mcp")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::AUTHORIZATION, "Bearer mcp-secret-123")
                    .body(Body::from(
                        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let (status, body) = response_json(resp).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["result"]["protocolVersion"], PROTOCOL_VERSION);

        // notification -> 202 Accepted
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/mcp")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::AUTHORIZATION, "Bearer mcp-secret-123")
                    .body(Body::from(
                        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::ACCEPTED);

        // tools/list -> 9 tools
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/mcp")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::AUTHORIZATION, "Bearer mcp-secret-123")
                    .body(Body::from(
                        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let (status, body) = response_json(resp).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["result"]["tools"].as_array().unwrap().len(), 9);

        // invalid JSON -> -32700
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/mcp")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::AUTHORIZATION, "Bearer mcp-secret-123")
                    .body(Body::from("{not-json"))
                    .unwrap(),
            )
            .await
            .unwrap();
        let (status, body) = response_json(resp).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["error"]["code"], ERR_PARSE);

        // unknown method -> -32601
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/mcp")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::AUTHORIZATION, "Bearer mcp-secret-123")
                    .body(Body::from(
                        r#"{"jsonrpc":"2.0","id":3,"method":"does/not/exist"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let (status, body) = response_json(resp).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["error"]["code"], ERR_METHOD_NOT_FOUND);

        // queue_print validation & mutual-exclusion errors (all rejected before DB hit)
        let small_b64 = BASE64_STANDARD.encode(b"solid test");
        let oversize_b64 = BASE64_STANDARD.encode(vec![b'x'; 1025]);
        for (id, args) in [
            (4, json!({ "title": "Clip", "file_name": "clip.3mf" })),
            (5, json!({ "title": "Clip", "file_base64": small_b64 })),
            (
                6,
                json!({ "title": "Clip", "upload_file_name": "clip.3mf", "file_name": "clip.3mf", "file_base64": small_b64 }),
            ),
            (
                7,
                json!({ "title": "Clip", "upload_file_name": "clip.3mf", "file_name": "clip.3mf" }),
            ),
            (8, json!({ "title": "Clip", "file_path": "/tmp/clip.3mf" })),
            (
                9,
                json!({ "title": "Clip", "upload_file_name": "malware.exe" }),
            ),
            (
                10,
                json!({ "title": "Clip", "file_name": "big.stl", "file_base64": oversize_b64 }),
            ),
        ] {
            let (status, body) = mcp_tool_call(app.clone(), id, "queue_print", args, &[]).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body["result"]["isError"], true, "case {id} should fail");
        }

        // attach_print_file validation errors
        for (id, args) in [
            (
                11,
                json!({ "item_id": "item-1", "file_path": "/tmp/clip.3mf" }),
            ),
            (
                12,
                json!({ "item_id": "item-1", "file_path": "/tmp/clip.3mf", "file_base64": small_b64 }),
            ),
            (
                13,
                json!({ "item_id": "item-1", "file_name": "bad.exe", "file_base64": small_b64 }),
            ),
            (
                14,
                json!({ "item_id": "item-1", "file_name": "big.stl", "file_base64": oversize_b64 }),
            ),
        ] {
            let (status, body) =
                mcp_tool_call(app.clone(), id, "attach_print_file", args, &[]).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body["result"]["isError"], true, "case {id} should fail");
        }

        // create_file_upload_url invalid extension rejected before DB hit
        let (status, body) = mcp_tool_call(
            app.clone(),
            15,
            "create_file_upload_url",
            json!({ "item_id": "item-1", "file_name": "bad.exe" }),
            &[],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["result"]["isError"], true);

        // Signed upload endpoint validation checks (PUT & POST)
        let now = Utc::now().timestamp();
        let (valid_url, valid_exp) = sign_upload_url(
            "https://prints.example.test",
            "item-1",
            "bracket.3mf",
            &secret,
            900,
        );
        let valid_uri = signed_path_and_query(&valid_url);
        let valid_sig = url::Url::parse(&valid_url)
            .unwrap()
            .query_pairs()
            .find(|(k, _)| k == "sig")
            .unwrap()
            .1
            .into_owned();
        let expired_exp = now - 10;
        let expired_sig = compute_upload_signature("item-1", "bracket.3mf", expired_exp, &secret);
        let download_sig = compute_signature("item-1", "bracket.3mf", valid_exp, &secret);

        // Invalid signature -> 403
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!(
                        "/api/public/uploads/item-1/bracket.3mf?exp={valid_exp}&sig=deadbeef"
                    ))
                    .body(Body::from(vec![1u8; 8]))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);

        // Expired signature -> 403
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/public/uploads/item-1/bracket.3mf?exp={expired_exp}&sig={expired_sig}"
                    ))
                    .body(Body::from(vec![1u8; 8]))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);

        // Replayed download signature -> 403
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!(
                        "/api/public/uploads/item-1/bracket.3mf?exp={valid_exp}&sig={download_sig}"
                    ))
                    .body(Body::from(vec![1u8; 8]))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);

        // Tampered item_id / filename -> 403
        for tampered_uri in [
            format!("/api/public/uploads/item-2/bracket.3mf?exp={valid_exp}&sig={valid_sig}"),
            format!("/api/public/uploads/item-1/other.3mf?exp={valid_exp}&sig={valid_sig}"),
        ] {
            let resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("PUT")
                        .uri(tampered_uri)
                        .body(Body::from(vec![1u8; 8]))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::FORBIDDEN);
        }

        // Valid sig + invalid extension -> 400
        let (bad_ext_url, _) = sign_upload_url(
            "https://prints.example.test",
            "item-1",
            "evil.exe",
            &secret,
            900,
        );
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(signed_path_and_query(&bad_ext_url))
                    .body(Body::from(vec![1u8; 8]))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

        // Valid sig + empty body -> 400
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(&valid_uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

        // Valid sig + raw binary > max_upload_bytes (1024) -> 413
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(&valid_uri)
                    .body(Body::from(vec![b'a'; 1025]))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);

        // Valid sig + multipart > max_upload_bytes (1024) -> 413
        let boundary = "----pq-limit";
        let oversize_mp = build_multipart_body(
            boundary,
            "file",
            Some("bracket.3mf"),
            "model/3mf",
            &vec![b'a'; 1025],
        );
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(&valid_uri)
                    .header(
                        header::CONTENT_TYPE,
                        format!("multipart/form-data; boundary={boundary}"),
                    )
                    .body(Body::from(oversize_mp))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);

        // Valid sig + multipart without file -> 400
        let no_file_mp = build_multipart_body(boundary, "note", None, "text/plain", b"hello");
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(&valid_uri)
                    .header(
                        header::CONTENT_TYPE,
                        format!("multipart/form-data; boundary={boundary}"),
                    )
                    .body(Body::from(no_file_mp))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

        // Valid sig + multipart mismatched extension -> 400
        let wrong_ext_mp =
            build_multipart_body(boundary, "file", Some("part.stl"), "model/stl", b"solid x");
        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(&valid_uri)
                    .header(
                        header::CONTENT_TYPE,
                        format!("multipart/form-data; boundary={boundary}"),
                    )
                    .body(Body::from(wrong_ext_mp))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn signed_upload_and_mcp_e2e_with_postgres() {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("Skipping Postgres integration test (TEST_DATABASE_URL not set)");
            return;
        };
        let pool = db::init_pool(&url).await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let state = make_test_state(dir.path(), pool.clone(), 10 * 1024 * 1024);
        let app = build_router(state);
        let sample_3mf = build_sample_sliced_3mf();

        let mcp_headers = [
            ("host", "prints.internal.example.test"),
            ("x-forwarded-proto", "https"),
        ];

        // 1. queue_print with upload_file_name creates item in 'idea' and returns signed upload URL
        let (status, body) = mcp_tool_call(
            app.clone(),
            1,
            "queue_print",
            json!({
                "title": "MCP Signed Upload Bracket",
                "upload_file_name": "my bracket.3mf",
                "filaments": [
                    {
                        "material": "PLA",
                        "color_hex": "#112233",
                        "color_name": "Deep Navy",
                        "grams": 30.0
                    }
                ]
            }),
            &mcp_headers,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["result"]["isError"], false);
        let item_payload: Value =
            serde_json::from_str(body["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        let item_id = item_payload["id"].as_str().unwrap().to_string();
        assert_eq!(item_payload["stage"], "idea");
        let upload_url = item_payload["upload"]["upload_url"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(upload_url.starts_with("https://prints.internal.example.test/api/public/uploads/"));
        assert_eq!(item_payload["upload"]["method"], "PUT");

        // 2. Raw PUT of real sliced .3mf parses metadata, extracts thumbnail, promotes stage to 'ready'
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(signed_path_and_query(&upload_url))
                    .header(header::CONTENT_TYPE, "application/octet-stream")
                    .body(Body::from(sample_3mf.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let (status, uploaded_item) = response_json(resp).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(uploaded_item["stage"], "ready");
        assert_eq!(uploaded_item["files"][0]["is_sliced"], true);
        assert_eq!(uploaded_item["plates"][0]["name"], "Main Bracket");
        assert_eq!(uploaded_item["plates"][0]["estimated_print_seconds"], 5400);
        let filaments = uploaded_item["filaments"].as_array().unwrap();
        assert_eq!(filaments.len(), 2);
        assert!(filaments.iter().all(|f| f["plate_id"].is_null()));
        assert!(filaments.iter().all(|f| f["source"] == "3mf"));
        assert!(filaments.iter().all(|f| f["source"] != "manual"));
        let pla_row = filaments.iter().find(|f| f["material"] == "PLA").unwrap();
        assert_eq!(pla_row["color_name"], "Deep Navy");
        let matched_slots = uploaded_item["ams_match"]["matched_slots"]
            .as_array()
            .unwrap();
        assert_eq!(matched_slots.len(), 2);

        let thumb_url = uploaded_item["thumbnail_url"].as_str().unwrap().to_string();
        let thumb_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(thumb_url)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(thumb_resp.status(), StatusCode::OK);
        let thumb_bytes = thumb_resp.into_body().collect().await.unwrap().to_bytes();
        assert!(thumb_bytes.starts_with(b"\x89PNG"));

        let file_id = uploaded_item["files"][0]["id"].as_str().unwrap();
        let dl_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/files/{file_id}/download"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dl_resp.status(), StatusCode::OK);
        let dl_bytes = dl_resp.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(dl_bytes.as_ref(), sample_3mf.as_slice());

        // 3. create_file_upload_url on existing item + multipart POST upload
        let (status, body) = mcp_tool_call(
            app.clone(),
            2,
            "create_file_upload_url",
            json!({
                "item_id": item_id,
                "file_name": "revised bracket.3mf"
            }),
            &mcp_headers,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["result"]["isError"], false);
        let upload_resp: Value =
            serde_json::from_str(body["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        let mp_url = upload_resp["upload_url"].as_str().unwrap();
        let boundary = "----pq-e2e-boundary";
        let mp_body = build_multipart_body(
            boundary,
            "file",
            Some("revised bracket.3mf"),
            "model/3mf",
            &sample_3mf,
        );
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(signed_path_and_query(mp_url))
                    .header(
                        header::CONTENT_TYPE,
                        format!("multipart/form-data; boundary={boundary}"),
                    )
                    .body(Body::from(mp_body))
                    .unwrap(),
            )
            .await
            .unwrap();
        let (status, mp_item) = response_json(resp).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(mp_item["files"].as_array().unwrap().len(), 2);
        assert_eq!(mp_item["plates"][0]["name"], "Main Bracket");

        // 4. Backwards-compatible inline file_base64 via attach_print_file
        let (status, body) = mcp_tool_call(
            app.clone(),
            3,
            "attach_print_file",
            json!({
                "item_id": item_id,
                "file_name": "inline.3mf",
                "file_base64": BASE64_STANDARD.encode(&sample_3mf),
            }),
            &mcp_headers,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["result"]["isError"], false);
        let inline_item: Value =
            serde_json::from_str(body["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(inline_item["files"].as_array().unwrap().len(), 3);

        // 5. get_printers_status masks serial and omits raw serial / lan_ip
        let printer = db::create_printer(
            &pool,
            CreatePrinterRequest {
                name: "Test P2S".to_string(),
                model: Some("P2S".to_string()),
                serial: "01P00A000000001".to_string(),
                lan_ip: "192.168.1.50".to_string(),
                access_code: "12345678".to_string(),
                enabled: Some(false),
            },
        )
        .await
        .unwrap();

        let (status, body) =
            mcp_tool_call(app, 4, "get_printers_status", json!({}), &mcp_headers).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["result"]["isError"], false);
        let printers_json: Value =
            serde_json::from_str(body["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        let entry = printers_json
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == printer.id)
            .unwrap();
        assert_eq!(entry["serial_masked"], "***0001");
        assert!(entry.get("serial").is_none());
        assert!(entry.get("lan_ip").is_none());

        let _ = db::delete_item(&pool, &item_id).await;
        let _ = db::delete_printer(&pool, &printer.id).await;
    }

    #[tokio::test]
    async fn jsonrpc_ping_and_unknown_method() {
        // Test pure JSON-RPC response helpers and dispatch paths that don't touch DB.
        let (status, body) = response_json(jsonrpc_ok(json!(1), json!({}))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["jsonrpc"], "2.0");
        assert_eq!(body["id"], 1);
        assert_eq!(body["result"], json!({}));

        let (status, body) = response_json(jsonrpc_error(
            json!(2),
            ERR_METHOD_NOT_FOUND,
            "method not found: bogus",
        ))
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["error"]["code"], ERR_METHOD_NOT_FOUND);
        assert_eq!(body["id"], 2);
    }

    #[tokio::test]
    async fn mcp_queue_print_manual_filaments_then_signed_3mf_upload_deduplicates() {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("Skipping Postgres integration test (TEST_DATABASE_URL not set)");
            return;
        };
        let pool = db::init_pool(&url).await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let state = make_test_state(dir.path(), pool.clone(), 10 * 1024 * 1024);
        let app = build_router(state);
        let sample_3mf = build_sample_sliced_3mf();

        let mcp_headers = [
            ("host", "prints.internal.example.test"),
            ("x-forwarded-proto", "https"),
        ];

        // 1. queue_print with manual filaments and upload_file_name
        let (status, body) = mcp_tool_call(
            app.clone(),
            1,
            "queue_print",
            json!({
                "title": "MCP Dedupe Bracket",
                "upload_file_name": "bracket.3mf",
                "filaments": [
                    { "material": "PLA", "color_hex": "#112233", "color_name": "Navy", "grams": 40.0 },
                    { "material": "petg", "color_hex": "ffffff" },
                    { "material": "PLA Basic" },
                    { "material": "TPU", "color_hex": "#FF0000", "grams": 10.0 }
                ]
            }),
            &mcp_headers,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["result"]["isError"], false);
        let pre_payload: Value =
            serde_json::from_str(body["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        let item_id = pre_payload["id"].as_str().unwrap().to_string();
        let pre_filaments = pre_payload["filaments"].as_array().unwrap();
        assert_eq!(pre_filaments.len(), 4);
        assert!(pre_filaments
            .iter()
            .all(|f| f["plate_id"].is_null() && f["source"] == "manual"));

        let upload_url = pre_payload["upload"]["upload_url"]
            .as_str()
            .unwrap()
            .to_string();

        // 2. Raw PUT of sample sliced .3mf
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(signed_path_and_query(&upload_url))
                    .header(header::CONTENT_TYPE, "application/octet-stream")
                    .body(Body::from(sample_3mf))
                    .unwrap(),
            )
            .await
            .unwrap();
        let (status, uploaded_item) = response_json(resp).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(uploaded_item["stage"], "ready");

        let filaments = uploaded_item["filaments"].as_array().unwrap();
        assert_eq!(filaments.len(), 2);
        assert!(filaments
            .iter()
            .all(|f| f["plate_id"].is_null() && f["source"] == "3mf"));
        let pla = filaments
            .iter()
            .find(|f| f["material"] == "PLA" && f["color_hex"] == "#112233")
            .unwrap();
        assert_eq!(pla["color_name"], "Navy");
        assert!(filaments
            .iter()
            .any(|f| f["material"] == "PETG" && f["color_hex"] == "#FFFFFF"));
        assert_eq!(
            uploaded_item["ams_match"]["matched_slots"]
                .as_array()
                .unwrap()
                .len(),
            2
        );

        // 3. Legacy duplicate + distinct manual rows in DB are deduplicated on read
        for (mat, hex) in [("PLA", "#112233"), ("TPU", "#FF0000")] {
            sqlx::query(
                "INSERT INTO item_filaments (id, item_id, plate_id, material, color_hex, color_name, grams, source)
                 VALUES ($1, $2, NULL, $3, $4, NULL, NULL, 'manual')",
            )
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(&item_id)
            .bind(mat)
            .bind(hex)
            .execute(&pool)
            .await
            .unwrap();
        }

        let (status, get_body) = mcp_tool_call(
            app,
            2,
            "get_print_item",
            json!({ "item_id": item_id }),
            &mcp_headers,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(get_body["result"]["isError"], false);
        let fetched: Value =
            serde_json::from_str(get_body["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        let fetched_item_level: Vec<_> = fetched["filaments"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["plate_id"].is_null())
            .collect();
        assert_eq!(fetched_item_level.len(), 3);
        assert_eq!(
            fetched_item_level
                .iter()
                .filter(|f| f["material"] == "PLA")
                .count(),
            1
        );
        assert_eq!(
            fetched["ams_match"]["matched_slots"]
                .as_array()
                .unwrap()
                .len(),
            3
        );

        let _ = db::delete_item(&pool, &item_id).await;
    }

    #[test]
    fn build_mcp_list_items_query_forwards_search_and_disables_default_limit() {
        let args = ListQueueArgs {
            stage: None,
            printer_id: None,
            search: Some("  bracket  ".to_string()),
            archived: Some("only".to_string()),
            limit: Some(150),
        };
        let q = build_mcp_list_items_query(&args, ArchivedFilter::Only);
        assert_eq!(q.archived, ArchivedFilter::Only);
        assert_eq!(q.q.as_deref(), Some("bracket"));
        assert_eq!(q.limit, None);
        assert!(q.disable_default_limit);
    }

    #[tokio::test]
    async fn mcp_list_queue_archived_beyond_50_rows() {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("Skipping Postgres integration test (TEST_DATABASE_URL not set)");
            return;
        };
        let admin_pool = PgPoolOptions::new()
            .max_connections(2)
            .connect(&url)
            .await
            .unwrap();
        let schema = format!("mcp_archive_test_{}", uuid::Uuid::new_v4().simple());
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA \"{schema}\"")))
            .execute(&admin_pool)
            .await
            .unwrap();
        let separator = if url.contains('?') { '&' } else { '?' };
        let scoped_url = format!("{url}{separator}options=-c%20search_path%3D{schema}");
        let pool = db::init_pool(&scoped_url).await.unwrap();

        let dir = tempfile::tempdir().unwrap();
        let state = make_test_state(dir.path(), pool.clone(), 1024 * 1024);
        let app = build_router(state);
        let mcp_headers = [("host", "prints.example.test")];

        for i in 0..55 {
            let id = uuid::Uuid::new_v4().to_string();
            let archived_at = format!("2026-11-{:02}T00:{:02}:00Z", 1 + (i / 24), i % 24);
            let title = if i == 0 {
                "Oldest Needle-00 Bracket".to_string()
            } else {
                format!("Archived Part {i:02}")
            };
            sqlx::query(
                "INSERT INTO print_items (id, title, stage, position, priority, created_at, updated_at, completed_at, archived_at)
                 VALUES ($1, $2, 'done', $3, 'normal', $4, $4, $4, $4)",
            )
            .bind(&id)
            .bind(&title)
            .bind((i as f64) * 1000.0)
            .bind(&archived_at)
            .execute(&pool)
            .await
            .unwrap();
        }

        // Default list_queue excludes archived
        let (status, active_body) =
            mcp_tool_call(app.clone(), 1, "list_queue", json!({}), &mcp_headers).await;
        assert_eq!(status, StatusCode::OK);
        let active_payload: Value = serde_json::from_str(
            active_body["result"]["content"][0]["text"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(active_payload["total"], 0);

        // archived: "only" with limit 75 returns all 55 rows instead of truncating at 50
        let (status, arch_body) = mcp_tool_call(
            app.clone(),
            2,
            "list_queue",
            json!({ "archived": "only", "limit": 75 }),
            &mcp_headers,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let arch_payload: Value =
            serde_json::from_str(arch_body["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(arch_payload["total"], 55);
        assert_eq!(arch_payload["returned"], 55);

        // Search finds the oldest archived item beyond row 50
        let (status, search_body) = mcp_tool_call(
            app,
            3,
            "list_queue",
            json!({ "archived": "only", "search": "needle-00" }),
            &mcp_headers,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let search_payload: Value = serde_json::from_str(
            search_body["result"]["content"][0]["text"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(search_payload["total"], 1);
        assert_eq!(
            search_payload["items"][0]["title"],
            "Oldest Needle-00 Bracket"
        );

        pool.close().await;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP SCHEMA \"{schema}\" CASCADE"
        )))
        .execute(&admin_pool)
        .await
        .unwrap();
    }
}

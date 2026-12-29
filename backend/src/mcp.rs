use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::api::{
    create_studio_link_for_item, resolve_base_url, store_uploaded_bytes, validate_upload_filename,
    AppState,
};
use crate::db;
use crate::error::AppError;
use crate::models::{CreateItemRequest, FilamentInput, ServerEvent, UpdateItemRequest};

const PROTOCOL_VERSION: &str = "2025-03-26";
const SERVER_INSTRUCTIONS: &str = "PrintQueue manages a personal Bambu Lab 3D print queue. Use get_printers_status to inspect live printer telemetry and loaded AMS filaments, list_queue / get_print_item to check queued prints, queue_print (with optional base64 .3mf/.stl/.step attachment) to add new designs from AI CAD workflows, attach_print_file to attach exports later, update_print_item / delete_print_item to organize the queue, and create_studio_link to generate a signed bambustudio:// handoff URL.";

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

    let base_url = resolve_base_url(&state, &headers);
    dispatch_request(&state, &base_url, id, &req.method, req.params).await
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
    base_url: &str,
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
            match call_tool(state, base_url, name, args).await {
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
) -> Result<(String, Vec<u8>), String> {
    let trimmed_name = file_name.trim();
    if trimmed_name.is_empty() {
        return Err("file_name must not be empty".to_string());
    }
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
    Ok((trimmed_name.to_string(), bytes))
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
    base_url: &str,
    name: &str,
    args: Value,
) -> Result<Value, String> {
    match name {
        "list_queue" => tool_list_queue(state, args).await,
        "get_print_item" => tool_get_print_item(state, args).await,
        "queue_print" => tool_queue_print(state, args).await,
        "attach_print_file" => tool_attach_print_file(state, args).await,
        "update_print_item" => tool_update_print_item(state, args).await,
        "delete_print_item" => tool_delete_print_item(state, args).await,
        "get_printers_status" => tool_get_printers_status(state).await,
        "create_studio_link" => tool_create_studio_link(state, base_url, args).await,
        _ => Err(format!("unknown tool: {name}")),
    }
}

#[derive(Debug, Default, Deserialize)]
struct ListQueueArgs {
    stage: Option<String>,
    printer_id: Option<String>,
    search: Option<String>,
    limit: Option<usize>,
}

async fn tool_list_queue(state: &AppState, args: Value) -> Result<Value, String> {
    let parsed: ListQueueArgs =
        serde_json::from_value(args).map_err(|e| format!("invalid arguments: {e}"))?;
    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let mut items = db::list_items(&state.pool, &trays, ext.as_ref())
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
    id: String,
}

async fn tool_get_print_item(state: &AppState, args: Value) -> Result<Value, String> {
    let parsed: ItemIdArgs =
        serde_json::from_value(args).map_err(|e| format!("invalid arguments: {e}"))?;
    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let item = db::get_item(&state.pool, parsed.id.trim(), &trays, ext.as_ref())
        .await
        .map_err(|e| format_app_error(e.into()))?
        .ok_or_else(|| format!("item {} not found", parsed.id))?;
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
}

async fn tool_queue_print(state: &AppState, args: Value) -> Result<Value, String> {
    let parsed: QueuePrintArgs =
        serde_json::from_value(args).map_err(|e| format!("invalid arguments: {e}"))?;

    if parsed.title.trim().is_empty() {
        return Err("title is required".to_string());
    }

    let attachment = match (parsed.file_name.as_deref(), parsed.file_base64.as_deref()) {
        (Some(name), Some(data)) => Some(decode_and_validate_attachment(name, data)?),
        (None, None) => None,
        _ => {
            return Err(
                "file_name and file_base64 must both be provided when attaching a file".to_string(),
            );
        }
    };

    let stage = parsed.stage.or_else(|| {
        Some(
            if attachment.is_some() {
                "ready"
            } else {
                "idea"
            }
            .to_string(),
        )
    });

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

    if let Some((file_name, bytes)) = attachment {
        store_uploaded_bytes(state, &id, &file_name, bytes)
            .await
            .map_err(format_app_error)?;
    }

    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let item = db::get_item(&state.pool, &id, &trays, ext.as_ref())
        .await
        .map_err(|e| format_app_error(e.into()))?
        .ok_or_else(|| "created item missing".to_string())?;

    let _ = state.events_tx.send(ServerEvent::QueueUpdated {
        reason: "mcp_queue_print".to_string(),
    });

    serde_json::to_value(item).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
struct AttachFileArgs {
    item_id: String,
    file_name: String,
    file_base64: String,
}

async fn tool_attach_print_file(state: &AppState, args: Value) -> Result<Value, String> {
    let parsed: AttachFileArgs =
        serde_json::from_value(args).map_err(|e| format!("invalid arguments: {e}"))?;
    let (file_name, bytes) =
        decode_and_validate_attachment(&parsed.file_name, &parsed.file_base64)?;

    let exists = db::get_item(&state.pool, parsed.item_id.trim(), &[], None)
        .await
        .map_err(|e| format_app_error(e.into()))?;
    if exists.is_none() {
        return Err(format!("item {} not found", parsed.item_id));
    }

    store_uploaded_bytes(state, parsed.item_id.trim(), &file_name, bytes)
        .await
        .map_err(format_app_error)?;

    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let item = db::get_item(&state.pool, parsed.item_id.trim(), &trays, ext.as_ref())
        .await
        .map_err(|e| format_app_error(e.into()))?
        .ok_or_else(|| "item not found".to_string())?;

    let _ = state.events_tx.send(ServerEvent::QueueUpdated {
        reason: "mcp_file_attached".to_string(),
    });

    serde_json::to_value(item).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
struct UpdatePrintItemArgs {
    id: String,
    #[serde(flatten)]
    patch: UpdateItemRequest,
}

async fn tool_update_print_item(state: &AppState, args: Value) -> Result<Value, String> {
    let parsed: UpdatePrintItemArgs =
        serde_json::from_value(args).map_err(|e| format!("invalid arguments: {e}"))?;
    let updated = db::update_item(&state.pool, parsed.id.trim(), parsed.patch)
        .await
        .map_err(|e| format_app_error(e.into()))?;
    if !updated {
        return Err(format!("item {} not found", parsed.id));
    }

    let (trays, ext) = state.mqtt.get_primary_ams().await;
    let item = db::get_item(&state.pool, parsed.id.trim(), &trays, ext.as_ref())
        .await
        .map_err(|e| format_app_error(e.into()))?
        .ok_or_else(|| format!("item {} not found", parsed.id))?;

    let _ = state.events_tx.send(ServerEvent::QueueUpdated {
        reason: "mcp_item_updated".to_string(),
    });

    serde_json::to_value(item).map_err(|e| e.to_string())
}

async fn tool_delete_print_item(state: &AppState, args: Value) -> Result<Value, String> {
    let parsed: ItemIdArgs =
        serde_json::from_value(args).map_err(|e| format!("invalid arguments: {e}"))?;
    let id = parsed.id.trim().to_string();
    let deleted = db::delete_item(&state.pool, &id)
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

async fn tool_get_printers_status(state: &AppState) -> Result<Value, String> {
    let printers = db::list_printers(&state.pool)
        .await
        .map_err(|e| format_app_error(e.into()))?;
    let live_map = state.mqtt.get_states().await;
    let out: Vec<_> = printers
        .into_iter()
        .map(|p| {
            let live = live_map.get(&p.id).cloned();
            db::to_printer_response(p, live)
        })
        .collect();
    serde_json::to_value(out).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
struct StudioLinkArgs {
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
                    "id": { "type": "string", "description": "Print item UUID." }
                },
                "required": ["id"],
                "additionalProperties": false
            }
        },
        {
            "name": "queue_print",
            "description": "Create a new print queue item. Supports optional one-shot base64 attachment (.3mf, .stl, .step/.stp, or image); .3mf files are parsed automatically for plates, thumbnails, and filaments. Defaults stage to 'ready' when a file is attached, otherwise 'idea'.",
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
                    "file_name": { "type": "string", "description": "Filename with extension (.3mf, .stl, .step, .stp, .png, .jpg, .jpeg, .webp). Must be paired with file_base64." },
                    "file_base64": { "type": "string", "description": "Standard base64-encoded file bytes. Must be paired with file_name." }
                },
                "required": ["title"],
                "additionalProperties": false
            }
        },
        {
            "name": "attach_print_file",
            "description": "Attach a base64-encoded .3mf, .stl, .step/.stp, or image file to an existing print queue item.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "item_id": { "type": "string", "description": "Target print item UUID." },
                    "file_name": { "type": "string", "description": "Filename with supported extension." },
                    "file_base64": { "type": "string", "description": "Standard base64-encoded file bytes." }
                },
                "required": ["item_id", "file_name", "file_base64"],
                "additionalProperties": false
            }
        },
        {
            "name": "update_print_item",
            "description": "Update fields on an existing print queue item (stage, notes, priority, quantity, tags, printer_id, filaments, etc.).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Print item UUID." },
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
                "required": ["id"],
                "additionalProperties": false
            }
        },
        {
            "name": "delete_print_item",
            "description": "Delete a print queue item by ID.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Print item UUID." }
                },
                "required": ["id"],
                "additionalProperties": false
            }
        },
        {
            "name": "get_printers_status",
            "description": "Return configured printers and their live local MQTT telemetry and loaded AMS trays (never exposes access codes).",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        },
        {
            "name": "create_studio_link",
            "description": "Generate an expiring HMAC-signed bambustudio://open?file=... handoff URL for a print item's latest .3mf file (or source URL fallback).",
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

    #[test]
    fn attachment_validation_works() {
        let b64 = BASE64_STANDARD.encode(b"solid test");
        let (name, bytes) = decode_and_validate_attachment("bracket.stl", &b64).unwrap();
        assert_eq!(name, "bracket.stl");
        assert_eq!(bytes, b"solid test");

        let with_ws = format!("  {b64}\n");
        assert!(decode_and_validate_attachment("model.3mf", &with_ws).is_ok());

        assert!(decode_and_validate_attachment("evil.exe", &b64).is_err());
        assert!(decode_and_validate_attachment("model.3mf", "!!!not-base64!!!").is_err());
        assert!(decode_and_validate_attachment("model.3mf", "   ").is_err());
        assert!(decode_and_validate_attachment("   ", &b64).is_err());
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
    }

    #[test]
    fn tools_list_contains_all_eight_tools() {
        let tools = tool_definitions();
        let arr = tools.as_array().unwrap();
        assert_eq!(arr.len(), 8);
        let names: Vec<_> = arr.iter().map(|t| t["name"].as_str().unwrap()).collect();
        for expected in [
            "list_queue",
            "get_print_item",
            "queue_print",
            "attach_print_file",
            "update_print_item",
            "delete_print_item",
            "get_printers_status",
            "create_studio_link",
        ] {
            assert!(names.contains(&expected), "missing tool {expected}");
        }
    }

    #[tokio::test]
    async fn router_mcp_end_to_end_without_postgres() {
        use axum::body::Body;
        use axum::http::Request;
        use sqlx::postgres::PgPoolOptions;
        use tokio::sync::broadcast;
        use tower::ServiceExt;

        use crate::api::build_router;
        use crate::config::AppConfig;
        use crate::mqtt::MqttManager;
        use crate::storage::BlobStore;

        let dir = tempfile::tempdir().unwrap();
        let pool = PgPoolOptions::new()
            .connect_lazy("postgres://localhost/printqueue_unused")
            .unwrap();
        let storage = BlobStore::local(dir.path()).unwrap();
        let (events_tx, _) = broadcast::channel::<ServerEvent>(8);
        let mqtt = MqttManager::new(pool.clone(), events_tx.clone());
        let state = AppState {
            config: AppConfig {
                port: 0,
                database_url: "postgres://localhost/printqueue_unused".to_string(),
                data_dir: dir.path().to_path_buf(),
                frontend_dir: dir.path().to_path_buf(),
                public_base_url: Some("https://prints.example.test".to_string()),
                s3: None,
                signing_secret: b"test-signing-secret".to_vec(),
                mcp_api_token: Some("mcp-secret-123".to_string()),
            },
            pool,
            storage,
            mqtt,
            events_tx,
        };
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

        // tools/list -> 8 tools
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
        assert_eq!(body["result"]["tools"].as_array().unwrap().len(), 8);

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

        // queue_print with mismatched file_name/file_base64 -> isError: true (no DB hit)
        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/mcp")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::AUTHORIZATION, "Bearer mcp-secret-123")
                    .body(Body::from(
                        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"queue_print","arguments":{"title":"Clip","file_name":"clip.3mf"}}}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let (status, body) = response_json(resp).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["result"]["isError"], true);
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
}

use std::collections::{BTreeSet, HashMap};

use chrono::Utc;
use sqlx::postgres::{PgPoolOptions, PgRow};
use sqlx::{PgPool, Postgres, QueryBuilder, Row};
use uuid::Uuid;

use crate::matching::{
    deduplicate_filaments, evaluate_item_match, filament_colors_match, match_job_to_item,
    normalize_material, JobMatchCandidate, JobMatchSource,
};
use crate::models::{
    AmsTray, ArchivedFilter, CreateItemRequest, CreatePrinterRequest, FilamentInput,
    ItemFilamentResponse, ItemFileResponse, ItemPlateResponse, ItemPriority, ItemStage,
    ListItemsQuery, PrintItemResponse, PrinterLiveState, PrinterRecord, PrinterResponse,
    ReorderItemRequest, UpdateItemRequest, UpdatePlateRequest, UpdatePrinterRequest,
};
use crate::scraper::detect_site;
use crate::storage::safe_blob_key;
use crate::threemf::ParsedThreeMf;

pub async fn init_pool(database_url: &str) -> anyhow::Result<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(database_url)
        .await?;

    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(pool)
}

pub async fn list_printers(pool: &PgPool) -> sqlx::Result<Vec<PrinterRecord>> {
    let rows = sqlx::query(
        "SELECT id, name, model, serial, lan_ip, access_code, enabled, created_at, updated_at
         FROM printers ORDER BY created_at ASC",
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|r| PrinterRecord {
            id: r.get("id"),
            name: r.get("name"),
            model: r.get("model"),
            serial: r.get("serial"),
            lan_ip: r.get("lan_ip"),
            access_code: r.get("access_code"),
            enabled: r.get("enabled"),
            created_at: r.get("created_at"),
            updated_at: r.get("updated_at"),
        })
        .collect())
}

pub async fn get_printer(pool: &PgPool, id: &str) -> sqlx::Result<Option<PrinterRecord>> {
    let row = sqlx::query(
        "SELECT id, name, model, serial, lan_ip, access_code, enabled, created_at, updated_at
         FROM printers WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|r| PrinterRecord {
        id: r.get("id"),
        name: r.get("name"),
        model: r.get("model"),
        serial: r.get("serial"),
        lan_ip: r.get("lan_ip"),
        access_code: r.get("access_code"),
        enabled: r.get("enabled"),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    }))
}

pub fn to_printer_response(rec: PrinterRecord, live: Option<PrinterLiveState>) -> PrinterResponse {
    PrinterResponse {
        id: rec.id,
        name: rec.name,
        model: rec.model,
        serial: rec.serial,
        lan_ip: rec.lan_ip,
        has_access_code: !rec.access_code.is_empty(),
        enabled: rec.enabled,
        created_at: rec.created_at,
        updated_at: rec.updated_at,
        live,
    }
}

pub fn normalize_serial(raw: &str) -> String {
    raw.trim().to_ascii_uppercase()
}

pub async fn create_printer(
    pool: &PgPool,
    req: CreatePrinterRequest,
) -> sqlx::Result<PrinterRecord> {
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let model = req.model.unwrap_or_else(|| "P2S".to_string());
    let serial = normalize_serial(&req.serial);
    let enabled = req.enabled.unwrap_or(true);

    sqlx::query(
        "INSERT INTO printers (id, name, model, serial, lan_ip, access_code, enabled, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(&id)
    .bind(req.name.trim())
    .bind(model.trim())
    .bind(&serial)
    .bind(req.lan_ip.trim())
    .bind(req.access_code.trim())
    .bind(enabled)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    Ok(PrinterRecord {
        id,
        name: req.name.trim().to_string(),
        model: model.trim().to_string(),
        serial,
        lan_ip: req.lan_ip.trim().to_string(),
        access_code: req.access_code.trim().to_string(),
        enabled,
        created_at: now.clone(),
        updated_at: now,
    })
}

pub async fn update_printer(
    pool: &PgPool,
    id: &str,
    req: UpdatePrinterRequest,
) -> sqlx::Result<Option<PrinterRecord>> {
    let Some(mut rec) = get_printer(pool, id).await? else {
        return Ok(None);
    };
    if let Some(v) = req.name {
        rec.name = v.trim().to_string();
    }
    if let Some(v) = req.model {
        rec.model = v.trim().to_string();
    }
    if let Some(v) = req.serial {
        rec.serial = normalize_serial(&v);
    }
    if let Some(v) = req.lan_ip {
        rec.lan_ip = v.trim().to_string();
    }
    if let Some(v) = req.access_code {
        let trimmed = v.trim();
        if !trimmed.is_empty() {
            rec.access_code = trimmed.to_string();
        }
    }
    if let Some(v) = req.enabled {
        rec.enabled = v;
    }
    rec.updated_at = Utc::now().to_rfc3339();

    sqlx::query(
        "UPDATE printers SET name = $1, model = $2, serial = $3, lan_ip = $4, access_code = $5, enabled = $6, updated_at = $7
         WHERE id = $8",
    )
    .bind(&rec.name)
    .bind(&rec.model)
    .bind(&rec.serial)
    .bind(&rec.lan_ip)
    .bind(&rec.access_code)
    .bind(rec.enabled)
    .bind(&rec.updated_at)
    .bind(&rec.id)
    .execute(pool)
    .await?;

    Ok(Some(rec))
}

pub async fn delete_printer(pool: &PgPool, id: &str) -> sqlx::Result<bool> {
    let res = sqlx::query("DELETE FROM printers WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() > 0)
}

pub fn escape_like_pattern(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveOutcome {
    NotFound,
    NotDone,
    Archived,
}

struct ItemRowData {
    id: String,
    title: String,
    notes: String,
    stage: String,
    position: f64,
    priority: String,
    source_url: Option<String>,
    source_site: Option<String>,
    thumbnail_path: Option<String>,
    quantity_target: i64,
    quantity_printed: i64,
    printer_id: Option<String>,
    tags_json: String,
    estimated_print_seconds: Option<i64>,
    external_session_id: Option<String>,
    external_session_provider: Option<String>,
    created_at: String,
    updated_at: String,
    completed_at: Option<String>,
    archived_at: Option<String>,
    blobs_pruned_at: Option<String>,
}

fn row_to_item_data(r: &PgRow) -> ItemRowData {
    ItemRowData {
        id: r.get("id"),
        title: r.get("title"),
        notes: r.get("notes"),
        stage: r.get("stage"),
        position: r.get("position"),
        priority: r.get("priority"),
        source_url: r.get("source_url"),
        source_site: r.get("source_site"),
        thumbnail_path: r.get("thumbnail_path"),
        quantity_target: r.get("quantity_target"),
        quantity_printed: r.get("quantity_printed"),
        printer_id: r.get("printer_id"),
        tags_json: r.get("tags_json"),
        estimated_print_seconds: r.get("estimated_print_seconds"),
        external_session_id: r.get("external_session_id"),
        external_session_provider: r.get("external_session_provider"),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
        completed_at: r.get("completed_at"),
        archived_at: r.get("archived_at"),
        blobs_pruned_at: r.get("blobs_pruned_at"),
    }
}

fn row_to_file_response(r: &PgRow) -> ItemFileResponse {
    let file_id: String = r.get("id");
    let meta: Option<String> = r.get("parsed_metadata_json");
    ItemFileResponse {
        download_url: format!("/api/files/{file_id}/download"),
        id: file_id,
        item_id: r.get("item_id"),
        original_filename: r.get("original_filename"),
        file_type: r.get("file_type"),
        file_size_bytes: r.get("file_size_bytes"),
        is_sliced: r.get("is_sliced"),
        parsed_metadata: meta.and_then(|s| serde_json::from_str(&s).ok()),
        created_at: r.get("created_at"),
        pruned_at: r.get("pruned_at"),
    }
}

fn row_to_plate_response(r: &PgRow) -> ItemPlateResponse {
    let thumb: Option<String> = r.get("thumbnail_path");
    ItemPlateResponse {
        id: r.get("id"),
        item_id: r.get("item_id"),
        file_id: r.get("file_id"),
        plate_index: r.get("plate_index"),
        name: r.get("name"),
        thumbnail_url: thumb.map(|f| format!("/api/thumbnails/{f}")),
        estimated_print_seconds: r.get("estimated_print_seconds"),
        filament_grams: r.get("filament_grams"),
        quantity_target: r.get("quantity_target"),
        quantity_printed: r.get("quantity_printed"),
        status: r.get("status"),
    }
}

fn row_to_filament_response(r: &PgRow) -> ItemFilamentResponse {
    ItemFilamentResponse {
        id: r.get("id"),
        item_id: r.get("item_id"),
        plate_id: r.get("plate_id"),
        material: r.get("material"),
        color_hex: r.get("color_hex"),
        color_name: r.get("color_name"),
        grams: r.get("grams"),
        source: r.get("source"),
    }
}

fn assemble_print_item(
    row: ItemRowData,
    files: Vec<ItemFileResponse>,
    plates: Vec<ItemPlateResponse>,
    filaments: Vec<ItemFilamentResponse>,
    trays: &[AmsTray],
    external_spool: Option<&AmsTray>,
) -> PrintItemResponse {
    let tags: Vec<String> = serde_json::from_str(&row.tags_json).unwrap_or_default();
    let match_input = select_filaments_for_ams_match(&filaments);
    let ams_match = evaluate_item_match(&match_input, trays, external_spool);
    let (plate_level_filaments, item_level_raw): (Vec<_>, Vec<_>) =
        filaments.into_iter().partition(|f| f.plate_id.is_some());
    let mut response_filaments = plate_level_filaments;
    response_filaments.extend(deduplicate_filaments(&item_level_raw));

    PrintItemResponse {
        id: row.id,
        title: row.title,
        notes: row.notes,
        stage: row.stage,
        position: row.position,
        priority: row.priority,
        source_url: row.source_url,
        source_site: row.source_site,
        thumbnail_url: row.thumbnail_path.map(|f| {
            if f.starts_with("http://") || f.starts_with("https://") {
                f
            } else {
                format!("/api/thumbnails/{f}")
            }
        }),
        quantity_target: row.quantity_target,
        quantity_printed: row.quantity_printed,
        printer_id: row.printer_id,
        tags,
        estimated_print_seconds: row.estimated_print_seconds,
        external_session_id: row.external_session_id,
        external_session_provider: row.external_session_provider,
        created_at: row.created_at,
        updated_at: row.updated_at,
        completed_at: row.completed_at,
        archived_at: row.archived_at,
        blobs_pruned_at: row.blobs_pruned_at,
        files,
        plates,
        filaments: response_filaments,
        ams_match,
    }
}

pub async fn list_items(
    pool: &PgPool,
    trays: &[AmsTray],
    external_spool: Option<&AmsTray>,
) -> sqlx::Result<Vec<PrintItemResponse>> {
    list_items_filtered(pool, &ListItemsQuery::default(), trays, external_spool).await
}

pub async fn list_items_filtered(
    pool: &PgPool,
    query: &ListItemsQuery,
    trays: &[AmsTray],
    external_spool: Option<&AmsTray>,
) -> sqlx::Result<Vec<PrintItemResponse>> {
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
        "SELECT p.id, p.title, p.notes, p.stage, p.position, p.priority, p.source_url, p.source_site,
                p.thumbnail_path, p.quantity_target, p.quantity_printed, p.printer_id, p.tags_json,
                p.estimated_print_seconds, p.external_session_id, p.external_session_provider,
                p.created_at, p.updated_at, p.completed_at, p.archived_at, p.blobs_pruned_at
         FROM print_items p WHERE 1=1",
    );

    match query.archived {
        ArchivedFilter::Exclude => {
            qb.push(" AND p.archived_at IS NULL");
        }
        ArchivedFilter::Only => {
            qb.push(" AND p.archived_at IS NOT NULL");
        }
        ArchivedFilter::Include => {}
    }

    if let Some(q) = query.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let pattern = format!("%{}%", escape_like_pattern(q));
        qb.push(" AND (p.title ILIKE ");
        qb.push_bind(pattern.clone());
        qb.push(" ESCAPE '\\' OR p.notes ILIKE ");
        qb.push_bind(pattern.clone());
        qb.push(" ESCAPE '\\' OR COALESCE(p.source_site, '') ILIKE ");
        qb.push_bind(pattern.clone());
        qb.push(" ESCAPE '\\' OR COALESCE(p.source_url, '') ILIKE ");
        qb.push_bind(pattern.clone());
        qb.push(" ESCAPE '\\' OR p.tags_json ILIKE ");
        qb.push_bind(pattern.clone());
        qb.push(" ESCAPE '\\' OR EXISTS (SELECT 1 FROM item_filaments f WHERE f.item_id = p.id AND (f.material ILIKE ");
        qb.push_bind(pattern.clone());
        qb.push(" ESCAPE '\\' OR COALESCE(f.color_name, '') ILIKE ");
        qb.push_bind(pattern);
        qb.push(" ESCAPE '\\')))");
    }

    match query.archived {
        ArchivedFilter::Only => {
            qb.push(
                " ORDER BY p.archived_at DESC, p.completed_at DESC NULLS LAST, p.updated_at DESC",
            );
        }
        ArchivedFilter::Exclude | ArchivedFilter::Include => {
            qb.push(" ORDER BY p.stage ASC, p.position ASC, p.created_at DESC");
        }
    }

    let effective_limit = if query.disable_default_limit {
        query.limit.map(|l| l.max(1))
    } else {
        match query.archived {
            ArchivedFilter::Only => Some(query.limit.unwrap_or(50).clamp(1, 200)),
            ArchivedFilter::Exclude | ArchivedFilter::Include => {
                query.limit.map(|l| l.clamp(1, 200))
            }
        }
    };
    if let Some(limit) = effective_limit {
        qb.push(" LIMIT ");
        qb.push_bind(limit);
    }
    if let Some(offset) = query.offset.map(|o| o.max(0)).filter(|&o| o > 0) {
        qb.push(" OFFSET ");
        qb.push_bind(offset);
    }

    let item_rows = qb.build().fetch_all(pool).await?;
    if item_rows.is_empty() {
        return Ok(Vec::new());
    }

    let items_data: Vec<ItemRowData> = item_rows.iter().map(row_to_item_data).collect();
    let item_ids: Vec<String> = items_data.iter().map(|i| i.id.clone()).collect();

    let files_rows = sqlx::query(
        "SELECT id, item_id, original_filename, stored_path, file_type, file_size_bytes, is_sliced, parsed_metadata_json, created_at, pruned_at
         FROM item_files WHERE item_id = ANY($1) ORDER BY created_at DESC",
    )
    .bind(&item_ids)
    .fetch_all(pool)
    .await?;

    let mut files_by_item: HashMap<String, Vec<ItemFileResponse>> = HashMap::new();
    for r in &files_rows {
        let f = row_to_file_response(r);
        files_by_item.entry(f.item_id.clone()).or_default().push(f);
    }

    let plates_rows = sqlx::query(
        "SELECT id, item_id, file_id, plate_index, name, thumbnail_path, estimated_print_seconds,
                filament_grams, quantity_target, quantity_printed, status
         FROM item_plates WHERE item_id = ANY($1) ORDER BY plate_index ASC",
    )
    .bind(&item_ids)
    .fetch_all(pool)
    .await?;

    let mut plates_by_item: HashMap<String, Vec<ItemPlateResponse>> = HashMap::new();
    for r in &plates_rows {
        let p = row_to_plate_response(r);
        plates_by_item.entry(p.item_id.clone()).or_default().push(p);
    }

    let fil_rows = sqlx::query(
        "SELECT id, item_id, plate_id, material, color_hex, color_name, grams, source
         FROM item_filaments WHERE item_id = ANY($1) ORDER BY id ASC",
    )
    .bind(&item_ids)
    .fetch_all(pool)
    .await?;

    let mut fils_by_item: HashMap<String, Vec<ItemFilamentResponse>> = HashMap::new();
    for r in &fil_rows {
        let f = row_to_filament_response(r);
        fils_by_item.entry(f.item_id.clone()).or_default().push(f);
    }

    Ok(items_data
        .into_iter()
        .map(|row| {
            let files = files_by_item.remove(&row.id).unwrap_or_default();
            let plates = plates_by_item.remove(&row.id).unwrap_or_default();
            let filaments = fils_by_item.remove(&row.id).unwrap_or_default();
            assemble_print_item(row, files, plates, filaments, trays, external_spool)
        })
        .collect())
}

pub async fn get_item(
    pool: &PgPool,
    id: &str,
    trays: &[AmsTray],
    external_spool: Option<&AmsTray>,
) -> sqlx::Result<Option<PrintItemResponse>> {
    let Some(row) = sqlx::query(
        "SELECT id, title, notes, stage, position, priority, source_url, source_site, thumbnail_path,
                quantity_target, quantity_printed, printer_id, tags_json, estimated_print_seconds,
                external_session_id, external_session_provider, created_at, updated_at, completed_at,
                archived_at, blobs_pruned_at
         FROM print_items WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };

    let files_rows = sqlx::query(
        "SELECT id, item_id, original_filename, stored_path, file_type, file_size_bytes, is_sliced, parsed_metadata_json, created_at, pruned_at
         FROM item_files WHERE item_id = $1 ORDER BY created_at DESC",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;
    let files: Vec<ItemFileResponse> = files_rows.iter().map(row_to_file_response).collect();

    let plates_rows = sqlx::query(
        "SELECT id, item_id, file_id, plate_index, name, thumbnail_path, estimated_print_seconds,
                filament_grams, quantity_target, quantity_printed, status
         FROM item_plates WHERE item_id = $1 ORDER BY plate_index ASC",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;
    let plates: Vec<ItemPlateResponse> = plates_rows.iter().map(row_to_plate_response).collect();

    let fil_rows = sqlx::query(
        "SELECT id, item_id, plate_id, material, color_hex, color_name, grams, source
         FROM item_filaments WHERE item_id = $1 ORDER BY id ASC",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;
    let filaments: Vec<ItemFilamentResponse> =
        fil_rows.iter().map(row_to_filament_response).collect();

    Ok(Some(assemble_print_item(
        row_to_item_data(&row),
        files,
        plates,
        filaments,
        trays,
        external_spool,
    )))
}

pub async fn create_item(
    pool: &PgPool,
    req: CreateItemRequest,
    downloaded_thumbnail: Option<String>,
) -> sqlx::Result<String> {
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let stage = req
        .stage
        .as_deref()
        .and_then(ItemStage::parse)
        .unwrap_or(ItemStage::Idea);
    let priority = req
        .priority
        .as_deref()
        .and_then(ItemPriority::parse)
        .unwrap_or(ItemPriority::Normal);

    let max_pos: Option<f64> =
        sqlx::query_scalar("SELECT MAX(position) FROM print_items WHERE stage = $1")
            .bind(stage.as_str())
            .fetch_one(pool)
            .await?;
    let position = max_pos.unwrap_or(0.0) + 1000.0;

    let source_site = req.source_site.or_else(|| {
        req.source_url
            .as_deref()
            .filter(|u| !u.trim().is_empty())
            .map(detect_site)
    });

    let tags_json = serde_json::to_string(&req.tags).unwrap_or_else(|_| "[]".to_string());
    let quantity_target = req.quantity_target.unwrap_or(1).max(1);
    let thumbnail_path = downloaded_thumbnail.or(req.thumbnail_url);

    sqlx::query(
        "INSERT INTO print_items (
            id, title, notes, stage, position, priority, source_url, source_site, thumbnail_path,
            quantity_target, quantity_printed, printer_id, tags_json, estimated_print_seconds,
            created_at, updated_at
        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, 0, $11, $12, $13, $14, $15)",
    )
    .bind(&id)
    .bind(req.title.trim())
    .bind(req.notes.trim())
    .bind(stage.as_str())
    .bind(position)
    .bind(priority.as_str())
    .bind(
        req.source_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
    )
    .bind(source_site)
    .bind(thumbnail_path)
    .bind(quantity_target)
    .bind(req.printer_id)
    .bind(tags_json)
    .bind(req.estimated_print_seconds)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    insert_manual_filaments(pool, &id, &req.filaments).await?;

    Ok(id)
}

async fn insert_manual_filaments(
    pool: &PgPool,
    item_id: &str,
    filaments: &[FilamentInput],
) -> sqlx::Result<()> {
    for f in filaments {
        if f.material.trim().is_empty() {
            continue;
        }
        sqlx::query(
            "INSERT INTO item_filaments (id, item_id, plate_id, material, color_hex, color_name, grams, source)
             VALUES ($1, $2, NULL, $3, $4, $5, $6, 'manual')",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(item_id)
        .bind(f.material.trim())
        .bind(f.color_hex.as_deref().and_then(crate::matching::normalize_hex_color))
        .bind(f.color_name.as_deref().map(str::trim).filter(|s| !s.is_empty()))
        .bind(f.grams)
        .execute(pool)
        .await?;
    }
    Ok(())
}

pub async fn update_item(pool: &PgPool, id: &str, req: UpdateItemRequest) -> sqlx::Result<bool> {
    let existing = sqlx::query(
        "SELECT title, notes, stage, position, priority, source_url, source_site,
                quantity_target, quantity_printed, printer_id, tags_json, estimated_print_seconds,
                external_session_id, external_session_provider, completed_at, archived_at
         FROM print_items WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = existing else {
        return Ok(false);
    };

    let title = req.title.unwrap_or_else(|| row.get("title"));
    let notes = req.notes.unwrap_or_else(|| row.get("notes"));
    let stage = req
        .stage
        .and_then(|s| ItemStage::parse(&s))
        .map(|s| s.as_str().to_string())
        .unwrap_or_else(|| row.get("stage"));
    let position = req.position.unwrap_or_else(|| row.get("position"));
    let priority = req
        .priority
        .and_then(|p| ItemPriority::parse(&p))
        .map(|p| p.as_str().to_string())
        .unwrap_or_else(|| row.get("priority"));
    let source_url = req.source_url.or_else(|| row.get("source_url"));
    let source_site = req.source_site.or_else(|| row.get("source_site"));
    let quantity_target = req
        .quantity_target
        .unwrap_or_else(|| row.get("quantity_target"))
        .max(1);
    let quantity_printed = req
        .quantity_printed
        .unwrap_or_else(|| row.get("quantity_printed"))
        .max(0);
    let printer_id = req.printer_id.or_else(|| row.get("printer_id"));
    let tags_json = match req.tags {
        Some(tags) => serde_json::to_string(&tags).unwrap_or_else(|_| "[]".to_string()),
        None => row.get("tags_json"),
    };
    let estimated_print_seconds = req
        .estimated_print_seconds
        .or_else(|| row.get("estimated_print_seconds"));
    let external_session_id = req
        .external_session_id
        .or_else(|| row.get("external_session_id"));
    let external_session_provider = req
        .external_session_provider
        .or_else(|| row.get("external_session_provider"));
    let now = Utc::now().to_rfc3339();
    let completed_at: Option<String> = if stage == "done" {
        row.get::<Option<String>, _>("completed_at")
            .or_else(|| Some(now.clone()))
    } else {
        None
    };
    let archived_at: Option<String> = if stage == "done" {
        row.get("archived_at")
    } else {
        None
    };

    sqlx::query(
        "UPDATE print_items
         SET title = $1, notes = $2, stage = $3, position = $4, priority = $5,
             source_url = $6, source_site = $7, quantity_target = $8, quantity_printed = $9,
             printer_id = $10, tags_json = $11, estimated_print_seconds = $12,
             external_session_id = $13, external_session_provider = $14,
             updated_at = $15, completed_at = $16, archived_at = $17
         WHERE id = $18",
    )
    .bind(title.trim())
    .bind(notes)
    .bind(stage)
    .bind(position)
    .bind(priority)
    .bind(source_url)
    .bind(source_site)
    .bind(quantity_target)
    .bind(quantity_printed)
    .bind(printer_id)
    .bind(tags_json)
    .bind(estimated_print_seconds)
    .bind(external_session_id)
    .bind(external_session_provider)
    .bind(&now)
    .bind(completed_at)
    .bind(archived_at)
    .bind(id)
    .execute(pool)
    .await?;

    if let Some(filaments) = req.filaments {
        sqlx::query("DELETE FROM item_filaments WHERE item_id = $1 AND source = 'manual'")
            .bind(id)
            .execute(pool)
            .await?;
        insert_manual_filaments(pool, id, &filaments).await?;
    }

    Ok(true)
}

pub async fn reorder_item(pool: &PgPool, req: ReorderItemRequest) -> sqlx::Result<bool> {
    let Some(stage) = ItemStage::parse(&req.stage) else {
        return Ok(false);
    };
    let now = Utc::now().to_rfc3339();
    let completed_at = if stage == ItemStage::Done {
        Some(now.clone())
    } else {
        None
    };

    let res = sqlx::query(
        "UPDATE print_items
         SET stage = $1,
             position = $2,
             updated_at = $3,
             completed_at = COALESCE($4, completed_at),
             archived_at = CASE WHEN $1 = 'done' THEN archived_at ELSE NULL END
         WHERE id = $5",
    )
    .bind(stage.as_str())
    .bind(req.position)
    .bind(&now)
    .bind(completed_at)
    .bind(&req.item_id)
    .execute(pool)
    .await?;

    Ok(res.rows_affected() > 0)
}

pub async fn delete_item(pool: &PgPool, id: &str) -> sqlx::Result<bool> {
    let res = sqlx::query("DELETE FROM print_items WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() > 0)
}

#[derive(Debug, Clone, Default)]
pub struct BlobPruneSnapshot {
    pub keys: Vec<String>,
    pub file_ids: Vec<String>,
    pub item_thumbnail_path: Option<String>,
    pub plate_thumbnails: Vec<(String, String)>,
}

fn extract_file_blob_keys(
    stored_path: &str,
    file_type: &str,
    meta_raw: Option<&str>,
    keys: &mut BTreeSet<String>,
) {
    let default_prefix = if file_type == "image" {
        "thumbnails"
    } else {
        "files"
    };
    if let Some(key) = safe_blob_key(stored_path, default_prefix) {
        keys.insert(key);
    }

    if let Some(meta_str) = meta_raw {
        if let Ok(meta) = serde_json::from_str::<serde_json::Value>(meta_str) {
            if let Some(primary) = meta
                .get("primary_thumbnail_filename")
                .and_then(|v| v.as_str())
            {
                if let Some(key) = safe_blob_key(primary, "thumbnails") {
                    keys.insert(key);
                }
            }
            if let Some(plates) = meta.get("plates").and_then(|v| v.as_array()) {
                for plate in plates {
                    if let Some(thumb) = plate.get("thumbnail_filename").and_then(|v| v.as_str()) {
                        if let Some(key) = safe_blob_key(thumb, "thumbnails") {
                            keys.insert(key);
                        }
                    }
                }
            }
        }
    }
}

pub async fn collect_item_blob_keys(pool: &PgPool, item_id: &str) -> sqlx::Result<Vec<String>> {
    let mut keys = BTreeSet::new();

    let item_thumb: Option<Option<String>> =
        sqlx::query_scalar("SELECT thumbnail_path FROM print_items WHERE id = $1")
            .bind(item_id)
            .fetch_optional(pool)
            .await?;
    if let Some(Some(thumb)) = item_thumb {
        if let Some(key) = safe_blob_key(&thumb, "thumbnails") {
            keys.insert(key);
        }
    }

    let plate_thumbs: Vec<Option<String>> =
        sqlx::query_scalar("SELECT thumbnail_path FROM item_plates WHERE item_id = $1")
            .bind(item_id)
            .fetch_all(pool)
            .await?;
    for thumb in plate_thumbs.into_iter().flatten() {
        if let Some(key) = safe_blob_key(&thumb, "thumbnails") {
            keys.insert(key);
        }
    }

    let file_rows = sqlx::query(
        "SELECT stored_path, file_type, parsed_metadata_json FROM item_files WHERE item_id = $1",
    )
    .bind(item_id)
    .fetch_all(pool)
    .await?;
    for row in file_rows {
        let stored_path: String = row.get("stored_path");
        let file_type: String = row.get("file_type");
        let meta_raw: Option<String> = row.get("parsed_metadata_json");
        extract_file_blob_keys(&stored_path, &file_type, meta_raw.as_deref(), &mut keys);
    }

    Ok(keys.into_iter().collect())
}

pub async fn collect_item_prune_snapshot(
    pool: &PgPool,
    item_id: &str,
) -> sqlx::Result<Option<BlobPruneSnapshot>> {
    let item_row = sqlx::query(
        "SELECT thumbnail_path, archived_at, blobs_pruned_at FROM print_items WHERE id = $1",
    )
    .bind(item_id)
    .fetch_optional(pool)
    .await?;

    let Some(item_row) = item_row else {
        return Ok(None);
    };
    let archived_at: Option<String> = item_row.get("archived_at");
    let blobs_pruned_at: Option<String> = item_row.get("blobs_pruned_at");
    if archived_at.is_none() || blobs_pruned_at.is_some() {
        return Ok(None);
    }

    let mut keys = BTreeSet::new();
    let mut item_thumbnail_path = None;
    let raw_item_thumb: Option<String> = item_row.get("thumbnail_path");
    if let Some(thumb) = raw_item_thumb {
        if let Some(key) = safe_blob_key(&thumb, "thumbnails") {
            keys.insert(key);
            item_thumbnail_path = Some(thumb);
        }
    }

    let plate_rows = sqlx::query("SELECT id, thumbnail_path FROM item_plates WHERE item_id = $1")
        .bind(item_id)
        .fetch_all(pool)
        .await?;
    let mut plate_thumbnails = Vec::new();
    for row in plate_rows {
        let plate_id: String = row.get("id");
        let raw_thumb: Option<String> = row.get("thumbnail_path");
        if let Some(thumb) = raw_thumb {
            if let Some(key) = safe_blob_key(&thumb, "thumbnails") {
                keys.insert(key);
                plate_thumbnails.push((plate_id, thumb));
            }
        }
    }

    let file_rows = sqlx::query(
        "SELECT id, stored_path, file_type, parsed_metadata_json
         FROM item_files
         WHERE item_id = $1 AND pruned_at IS NULL",
    )
    .bind(item_id)
    .fetch_all(pool)
    .await?;
    let mut file_ids = Vec::with_capacity(file_rows.len());
    for row in file_rows {
        let file_id: String = row.get("id");
        let stored_path: String = row.get("stored_path");
        let file_type: String = row.get("file_type");
        let meta_raw: Option<String> = row.get("parsed_metadata_json");
        file_ids.push(file_id);
        extract_file_blob_keys(&stored_path, &file_type, meta_raw.as_deref(), &mut keys);
    }

    Ok(Some(BlobPruneSnapshot {
        keys: keys.into_iter().collect(),
        file_ids,
        item_thumbnail_path,
        plate_thumbnails,
    }))
}

pub async fn archive_item(pool: &PgPool, id: &str) -> sqlx::Result<ArchiveOutcome> {
    let row = sqlx::query("SELECT stage, archived_at FROM print_items WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?;

    let Some(row) = row else {
        return Ok(ArchiveOutcome::NotFound);
    };
    let stage: String = row.get("stage");
    if stage != "done" {
        return Ok(ArchiveOutcome::NotDone);
    }
    let existing_archived: Option<String> = row.get("archived_at");
    if existing_archived.is_some() {
        return Ok(ArchiveOutcome::Archived);
    }

    let now = Utc::now().to_rfc3339();
    let res = sqlx::query(
        "UPDATE print_items
         SET archived_at = $1, updated_at = $1
         WHERE id = $2 AND stage = 'done' AND archived_at IS NULL",
    )
    .bind(&now)
    .bind(id)
    .execute(pool)
    .await?;

    if res.rows_affected() > 0 {
        return Ok(ArchiveOutcome::Archived);
    }

    let recheck = sqlx::query("SELECT stage, archived_at FROM print_items WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    match recheck {
        None => Ok(ArchiveOutcome::NotFound),
        Some(r) => {
            let st: String = r.get("stage");
            let arch: Option<String> = r.get("archived_at");
            if st != "done" {
                Ok(ArchiveOutcome::NotDone)
            } else if arch.is_some() {
                Ok(ArchiveOutcome::Archived)
            } else {
                Ok(ArchiveOutcome::NotDone)
            }
        }
    }
}

pub async fn unarchive_item(pool: &PgPool, id: &str) -> sqlx::Result<bool> {
    let now = Utc::now().to_rfc3339();
    let res = sqlx::query(
        "UPDATE print_items
         SET archived_at = NULL, updated_at = $1
         WHERE id = $2",
    )
    .bind(&now)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() > 0)
}

pub async fn reprint_item(pool: &PgPool, id: &str) -> sqlx::Result<bool> {
    let now = Utc::now().to_rfc3339();
    let res = sqlx::query(
        "UPDATE print_items
         SET stage = 'ready',
             quantity_printed = 0,
             completed_at = NULL,
             archived_at = NULL,
             position = COALESCE((SELECT MAX(position) FROM print_items WHERE stage = 'ready'), 0) + 1000,
             updated_at = $1
         WHERE id = $2",
    )
    .bind(&now)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() > 0)
}

pub async fn list_archive_candidates(
    pool: &PgPool,
) -> sqlx::Result<Vec<(String, Option<String>, String)>> {
    let rows = sqlx::query(
        "SELECT id, completed_at, updated_at
         FROM print_items
         WHERE stage = 'done' AND archived_at IS NULL",
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|r| (r.get("id"), r.get("completed_at"), r.get("updated_at")))
        .collect())
}

pub async fn mark_items_archived(pool: &PgPool, ids: &[String], now: &str) -> sqlx::Result<u64> {
    if ids.is_empty() {
        return Ok(0);
    }
    let res = sqlx::query(
        "UPDATE print_items
         SET archived_at = $1, updated_at = $1
         WHERE id = ANY($2) AND stage = 'done' AND archived_at IS NULL",
    )
    .bind(now)
    .bind(ids)
    .execute(pool)
    .await?;
    Ok(res.rows_affected())
}

pub async fn list_blob_prune_candidates(pool: &PgPool) -> sqlx::Result<Vec<(String, String)>> {
    let rows = sqlx::query(
        "SELECT id, archived_at
         FROM print_items
         WHERE archived_at IS NOT NULL AND blobs_pruned_at IS NULL",
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|r| (r.get("id"), r.get("archived_at")))
        .collect())
}

pub async fn mark_item_blobs_pruned(
    pool: &PgPool,
    item_id: &str,
    snapshot: &BlobPruneSnapshot,
    now: &str,
) -> sqlx::Result<bool> {
    let mut tx = pool.begin().await?;

    let state = sqlx::query(
        "SELECT archived_at, blobs_pruned_at FROM print_items WHERE id = $1 FOR UPDATE",
    )
    .bind(item_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = state else {
        tx.rollback().await?;
        return Ok(false);
    };
    let archived_at: Option<String> = row.get("archived_at");
    let blobs_pruned_at: Option<String> = row.get("blobs_pruned_at");
    if archived_at.is_none() || blobs_pruned_at.is_some() {
        tx.rollback().await?;
        return Ok(false);
    }

    if !snapshot.file_ids.is_empty() {
        sqlx::query(
            "UPDATE item_files
             SET pruned_at = $1
             WHERE item_id = $2 AND id = ANY($3) AND pruned_at IS NULL",
        )
        .bind(now)
        .bind(item_id)
        .bind(&snapshot.file_ids)
        .execute(&mut *tx)
        .await?;
    }

    for (plate_id, thumb) in &snapshot.plate_thumbnails {
        sqlx::query(
            "UPDATE item_plates
             SET thumbnail_path = NULL
             WHERE item_id = $1 AND id = $2 AND thumbnail_path = $3",
        )
        .bind(item_id)
        .bind(plate_id)
        .bind(thumb)
        .execute(&mut *tx)
        .await?;
    }

    if let Some(ref thumb) = snapshot.item_thumbnail_path {
        sqlx::query(
            "UPDATE print_items
             SET thumbnail_path = NULL, updated_at = $1
             WHERE id = $2 AND thumbnail_path = $3",
        )
        .bind(now)
        .bind(item_id)
        .bind(thumb)
        .execute(&mut *tx)
        .await?;
    }

    let has_new_unpruned_files: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM item_files WHERE item_id = $1 AND pruned_at IS NULL)",
    )
    .bind(item_id)
    .fetch_one(&mut *tx)
    .await?;

    if has_new_unpruned_files {
        tx.commit().await?;
        return Ok(false);
    }

    let res = sqlx::query(
        "UPDATE print_items
         SET blobs_pruned_at = $1,
             updated_at = $1
         WHERE id = $2 AND archived_at IS NOT NULL AND blobs_pruned_at IS NULL",
    )
    .bind(now)
    .bind(item_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(res.rows_affected() > 0)
}

pub async fn update_plate(
    pool: &PgPool,
    item_id: &str,
    plate_id: &str,
    req: UpdatePlateRequest,
) -> sqlx::Result<bool> {
    let existing = sqlx::query(
        "SELECT status, quantity_target, quantity_printed FROM item_plates WHERE id = $1 AND item_id = $2",
    )
    .bind(plate_id)
    .bind(item_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = existing else {
        return Ok(false);
    };

    let status = req
        .status
        .filter(|s| matches!(s.as_str(), "pending" | "printing" | "done"))
        .unwrap_or_else(|| row.get("status"));
    let quantity_target = req
        .quantity_target
        .unwrap_or_else(|| row.get("quantity_target"))
        .max(1);
    let quantity_printed = req
        .quantity_printed
        .unwrap_or_else(|| row.get("quantity_printed"))
        .max(0);

    sqlx::query(
        "UPDATE item_plates SET status = $1, quantity_target = $2, quantity_printed = $3
         WHERE id = $4 AND item_id = $5",
    )
    .bind(status)
    .bind(quantity_target)
    .bind(quantity_printed)
    .bind(plate_id)
    .bind(item_id)
    .execute(pool)
    .await?;

    sqlx::query("UPDATE print_items SET updated_at = $1 WHERE id = $2")
        .bind(Utc::now().to_rfc3339())
        .bind(item_id)
        .execute(pool)
        .await?;

    Ok(true)
}

fn find_matching_manual_color_name(
    manual_rows: &[(String, Option<String>, Option<String>)],
    material: &str,
    color_hex: Option<&str>,
) -> Option<String> {
    let target_mat = normalize_material(material);
    manual_rows.iter().find_map(|(mat, hex, name)| {
        let trimmed = name.as_deref().map(str::trim).filter(|s| !s.is_empty())?;
        if normalize_material(mat) == target_mat && filament_colors_match(hex.as_deref(), color_hex)
        {
            Some(trimmed.to_string())
        } else {
            None
        }
    })
}

fn select_filaments_for_ams_match(filaments: &[ItemFilamentResponse]) -> Vec<ItemFilamentResponse> {
    let item_level: Vec<ItemFilamentResponse> = filaments
        .iter()
        .filter(|f| f.plate_id.is_none())
        .cloned()
        .collect();
    if item_level.is_empty() {
        deduplicate_filaments(filaments)
    } else {
        deduplicate_filaments(&item_level)
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn record_uploaded_file(
    pool: &PgPool,
    file_id: &str,
    item_id: &str,
    original_filename: &str,
    stored_path: &str,
    file_type: &str,
    file_size_bytes: i64,
    parsed_3mf: Option<&ParsedThreeMf>,
) -> sqlx::Result<()> {
    let now = Utc::now().to_rfc3339();
    let is_sliced = parsed_3mf.map(|p| p.is_sliced).unwrap_or(false);
    let meta_json = parsed_3mf.and_then(|p| serde_json::to_string(p).ok());

    sqlx::query(
        "INSERT INTO item_files (id, item_id, original_filename, stored_path, file_type, file_size_bytes, is_sliced, parsed_metadata_json, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(file_id)
    .bind(item_id)
    .bind(original_filename)
    .bind(stored_path)
    .bind(file_type)
    .bind(file_size_bytes)
    .bind(is_sliced)
    .bind(meta_json)
    .bind(&now)
    .execute(pool)
    .await?;

    if file_type == "image" {
        sqlx::query(
            "UPDATE print_items
             SET thumbnail_path = $1, blobs_pruned_at = NULL, updated_at = $2
             WHERE id = $3",
        )
        .bind(stored_path)
        .bind(&now)
        .bind(item_id)
        .execute(pool)
        .await?;
        return Ok(());
    }

    if let Some(parsed) = parsed_3mf {
        sqlx::query("DELETE FROM item_plates WHERE item_id = $1")
            .bind(item_id)
            .execute(pool)
            .await?;
        sqlx::query("DELETE FROM item_filaments WHERE item_id = $1 AND source = '3mf'")
            .bind(item_id)
            .execute(pool)
            .await?;

        for plate in &parsed.plates {
            let plate_id = Uuid::new_v4().to_string();
            sqlx::query(
                "INSERT INTO item_plates (id, item_id, file_id, plate_index, name, thumbnail_path, estimated_print_seconds, filament_grams, quantity_target, quantity_printed, status)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 1, 0, 'pending')",
            )
            .bind(&plate_id)
            .bind(item_id)
            .bind(file_id)
            .bind(plate.plate_index)
            .bind(&plate.name)
            .bind(&plate.thumbnail_filename)
            .bind(plate.estimated_print_seconds)
            .bind(plate.filament_grams)
            .execute(pool)
            .await?;
        }

        if !parsed.filaments.is_empty() {
            let manual_rows: Vec<(String, Option<String>, Option<String>)> = sqlx::query(
                "SELECT material, color_hex, color_name FROM item_filaments WHERE item_id = $1 AND source = 'manual'",
            )
            .bind(item_id)
            .fetch_all(pool)
            .await?
            .into_iter()
            .map(|r| (r.get("material"), r.get("color_hex"), r.get("color_name")))
            .collect();

            sqlx::query("DELETE FROM item_filaments WHERE item_id = $1 AND source = 'manual'")
                .bind(item_id)
                .execute(pool)
                .await?;

            for fil in &parsed.filaments {
                let color_name = find_matching_manual_color_name(
                    &manual_rows,
                    &fil.material,
                    fil.color_hex.as_deref(),
                );
                sqlx::query(
                    "INSERT INTO item_filaments (id, item_id, plate_id, material, color_hex, color_name, grams, source)
                     VALUES ($1, $2, NULL, $3, $4, $5, $6, '3mf')",
                )
                .bind(Uuid::new_v4().to_string())
                .bind(item_id)
                .bind(&fil.material)
                .bind(&fil.color_hex)
                .bind(color_name)
                .bind(fil.grams)
                .execute(pool)
                .await?;
            }
        }

        sqlx::query(
            "UPDATE print_items
             SET thumbnail_path = COALESCE($1, thumbnail_path),
                 estimated_print_seconds = COALESCE($2, estimated_print_seconds),
                 stage = CASE WHEN stage = 'idea' THEN 'ready' ELSE stage END,
                 blobs_pruned_at = NULL,
                 updated_at = $3
             WHERE id = $4",
        )
        .bind(&parsed.primary_thumbnail_filename)
        .bind(parsed.total_estimated_seconds)
        .bind(&now)
        .bind(item_id)
        .execute(pool)
        .await?;
    } else {
        sqlx::query("UPDATE print_items SET blobs_pruned_at = NULL, updated_at = $1 WHERE id = $2")
            .bind(&now)
            .bind(item_id)
            .execute(pool)
            .await?;
    }

    Ok(())
}

pub async fn get_file_record(
    pool: &PgPool,
    file_id: &str,
) -> sqlx::Result<Option<(String, String, String, Option<String>)>> {
    let row = sqlx::query(
        "SELECT original_filename, stored_path, file_type, pruned_at FROM item_files WHERE id = $1",
    )
    .bind(file_id)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|r| {
        (
            r.get("original_filename"),
            r.get("stored_path"),
            r.get("file_type"),
            r.get("pruned_at"),
        )
    }))
}

pub async fn get_latest_3mf_for_item(
    pool: &PgPool,
    item_id: &str,
) -> sqlx::Result<Option<(String, String)>> {
    let row = sqlx::query(
        "SELECT id, original_filename FROM item_files
         WHERE item_id = $1 AND file_type = '3mf' AND pruned_at IS NULL
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(item_id)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|r| (r.get("id"), r.get("original_filename"))))
}

struct MatchedJobItem {
    id: String,
    stage: String,
    quantity_target: i64,
    quantity_printed: i64,
    source: JobMatchSource,
}

async fn find_matching_item_for_job(
    pool: &PgPool,
    printer_id: &str,
    subtask_name: Option<&str>,
    gcode_file: Option<&str>,
) -> sqlx::Result<Option<MatchedJobItem>> {
    let rows = sqlx::query(
        "SELECT id, title, stage, printer_id, quantity_target, quantity_printed
         FROM print_items
         WHERE stage IN ('printing', 'ready')
         ORDER BY CASE stage WHEN 'printing' THEN 0 ELSE 1 END, updated_at DESC",
    )
    .fetch_all(pool)
    .await?;

    if rows.is_empty() {
        return Ok(None);
    }

    let item_ids: Vec<String> = rows.iter().map(|r| r.get("id")).collect();

    let file_rows = sqlx::query(
        "SELECT item_id, original_filename
         FROM item_files
         WHERE item_id = ANY($1) AND file_type != 'image'
         ORDER BY created_at DESC",
    )
    .bind(&item_ids)
    .fetch_all(pool)
    .await?;

    let mut files_by_item: HashMap<String, Vec<String>> = HashMap::new();
    for r in file_rows {
        let item_id: String = r.get("item_id");
        let filename: String = r.get("original_filename");
        files_by_item.entry(item_id).or_default().push(filename);
    }

    let plate_rows = sqlx::query(
        "SELECT item_id, name
         FROM item_plates
         WHERE item_id = ANY($1)
         ORDER BY plate_index ASC",
    )
    .bind(&item_ids)
    .fetch_all(pool)
    .await?;

    let mut plates_by_item: HashMap<String, Vec<String>> = HashMap::new();
    for r in plate_rows {
        let item_id: String = r.get("item_id");
        let name: String = r.get("name");
        plates_by_item.entry(item_id).or_default().push(name);
    }

    let candidates: Vec<JobMatchCandidate> = rows
        .iter()
        .map(|r| {
            let id: String = r.get("id");
            JobMatchCandidate {
                title: r.get("title"),
                stage: r.get("stage"),
                printer_id: r.get("printer_id"),
                filenames: files_by_item.remove(&id).unwrap_or_default(),
                plate_names: plates_by_item.remove(&id).unwrap_or_default(),
                id,
            }
        })
        .collect();

    let Some(result) = match_job_to_item(&candidates, printer_id, subtask_name, gcode_file) else {
        return Ok(None);
    };

    let matched_row = rows
        .into_iter()
        .find(|r| r.get::<String, _>("id") == result.item_id)
        .expect("matched item_id came from rows");

    Ok(Some(MatchedJobItem {
        id: matched_row.get("id"),
        stage: matched_row.get("stage"),
        quantity_target: matched_row.get("quantity_target"),
        quantity_printed: matched_row.get("quantity_printed"),
        source: result.source,
    }))
}

pub async fn record_print_start(
    pool: &PgPool,
    printer_id: &str,
    subtask_name: Option<&str>,
    gcode_file: Option<&str>,
) -> sqlx::Result<bool> {
    let Some(matched) =
        find_matching_item_for_job(pool, printer_id, subtask_name, gcode_file).await?
    else {
        return Ok(false);
    };

    if matched.stage != "ready" {
        return Ok(false);
    }

    let now = Utc::now().to_rfc3339();
    let res = sqlx::query(
        "UPDATE print_items
         SET stage = 'printing', updated_at = $1
         WHERE id = $2 AND stage = 'ready'",
    )
    .bind(&now)
    .bind(&matched.id)
    .execute(pool)
    .await?;

    let updated = res.rows_affected() > 0;
    if updated {
        tracing::info!(
            printer_id = %printer_id,
            item_id = %matched.id,
            match_source = ?matched.source,
            "Auto-moved ready print item to printing"
        );
    }
    Ok(updated)
}

pub async fn record_print_completion(
    pool: &PgPool,
    printer_id: &str,
    subtask_name: Option<&str>,
    gcode_file: Option<&str>,
) -> sqlx::Result<bool> {
    let Some(matched) =
        find_matching_item_for_job(pool, printer_id, subtask_name, gcode_file).await?
    else {
        return Ok(false);
    };

    let qty_printed = matched.quantity_printed + 1;
    let now = Utc::now().to_rfc3339();
    let new_stage = if qty_printed >= matched.quantity_target {
        "done".to_string()
    } else {
        matched.stage
    };
    let completed_at = if new_stage == "done" {
        Some(now.clone())
    } else {
        None
    };

    sqlx::query(
        "UPDATE print_items
         SET quantity_printed = $1, stage = $2, updated_at = $3, completed_at = COALESCE($4, completed_at)
         WHERE id = $5",
    )
    .bind(qty_printed)
    .bind(&new_stage)
    .bind(&now)
    .bind(completed_at)
    .bind(&matched.id)
    .execute(pool)
    .await?;

    sqlx::query(
        "INSERT INTO print_history (id, item_id, plate_id, printer_id, gcode_file_name, started_at, finished_at, outcome)
         VALUES ($1, $2, NULL, $3, $4, $5, $6, 'completed')",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&matched.id)
    .bind(printer_id)
    .bind(gcode_file.or(subtask_name))
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    tracing::info!(
        printer_id = %printer_id,
        item_id = %matched.id,
        match_source = ?matched.source,
        new_stage = %new_stage,
        "Recorded print completion"
    );

    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_serial_trims_and_uppercases() {
        assert_eq!(normalize_serial("  01p00a000000000  "), "01P00A000000000");
        assert_eq!(normalize_serial("22e8aj5a2201465\n"), "22E8AJ5A2201465");
        assert_eq!(normalize_serial("01P00A123456789"), "01P00A123456789");
        assert_eq!(normalize_serial("   "), "");
    }

    fn test_filament(
        id: &str,
        plate_id: Option<&str>,
        material: &str,
        color_hex: Option<&str>,
        source: &str,
    ) -> ItemFilamentResponse {
        ItemFilamentResponse {
            id: id.to_string(),
            item_id: "item-1".to_string(),
            plate_id: plate_id.map(str::to_string),
            material: material.to_string(),
            color_hex: color_hex.map(str::to_string),
            color_name: None,
            grams: Some(25.0),
            source: source.to_string(),
        }
    }

    #[test]
    fn find_matching_manual_color_name_matches_material_and_color() {
        let manual = vec![
            (
                "PLA Basic".to_string(),
                Some("#111111".to_string()),
                Some("Matte Black".to_string()),
            ),
            (
                "PETG".to_string(),
                Some("#FF0000".to_string()),
                Some("Signal Red".to_string()),
            ),
            ("TPU".to_string(), None, Some("   ".to_string())),
        ];

        assert_eq!(
            find_matching_manual_color_name(&manual, "PLA", Some("#151515")).as_deref(),
            Some("Matte Black")
        );
        assert_eq!(
            find_matching_manual_color_name(&manual, "PLA", None).as_deref(),
            Some("Matte Black")
        );
        assert_eq!(
            find_matching_manual_color_name(&manual, "PETG", Some("#0000FF")),
            None
        );
        assert_eq!(
            find_matching_manual_color_name(&manual, "TPU", Some("#00FF00")),
            None
        );
    }

    #[test]
    fn select_filaments_for_ams_match_deduplicates_legacy_rows() {
        let filaments = vec![
            test_filament("f-manual-dup", None, "PLA Basic", Some("#151515"), "manual"),
            test_filament("f-manual-extra", None, "PETG", Some("#00FF00"), "manual"),
            test_filament("f-3mf-item", None, "PLA", Some("#111111"), "3mf"),
            test_filament(
                "f-3mf-plate",
                Some("plate-1"),
                "PLA",
                Some("#111111"),
                "3mf",
            ),
        ];

        let selected = select_filaments_for_ams_match(&filaments);
        let ids: Vec<&str> = selected.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, vec!["f-manual-extra", "f-3mf-item"]);

        let single_color_dups = vec![
            test_filament("f-manual", None, "PLA", Some("#000000"), "manual"),
            test_filament("f-3mf", None, "PLA", Some("#000000"), "3mf"),
            test_filament("f-plate", Some("plate-1"), "PLA", Some("#000000"), "3mf"),
        ];
        let deduped = select_filaments_for_ams_match(&single_color_dups);
        assert_eq!(deduped.len(), 1);
        assert_eq!(deduped[0].id, "f-3mf");

        let manual_only = vec![test_filament("f-m", None, "PLA", Some("#000000"), "manual")];
        assert_eq!(select_filaments_for_ams_match(&manual_only).len(), 1);

        let plate_only = vec![test_filament(
            "f-p",
            Some("plate-1"),
            "PLA",
            Some("#000000"),
            "3mf",
        )];
        assert_eq!(select_filaments_for_ams_match(&plate_only).len(), 1);
    }

    #[tokio::test]
    async fn crud_reorder_and_autocomplete_flow() {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("Skipping Postgres integration test (TEST_DATABASE_URL not set)");
            return;
        };
        let pool = init_pool(&url).await.unwrap();

        let id = create_item(
            &pool,
            CreateItemRequest {
                title: "Gridfinity Bin".to_string(),
                notes: "2x3 base".to_string(),
                stage: Some("idea".to_string()),
                priority: Some("high".to_string()),
                source_url: Some("https://makerworld.com/en/models/42".to_string()),
                source_site: None,
                thumbnail_url: None,
                quantity_target: Some(2),
                printer_id: None,
                tags: vec!["desk".to_string()],
                estimated_print_seconds: Some(3600),
                filaments: vec![FilamentInput {
                    material: "PLA".to_string(),
                    color_hex: Some("#000000".to_string()),
                    color_name: Some("Black".to_string()),
                    grams: Some(40.0),
                }],
            },
            None,
        )
        .await
        .unwrap();

        let item = get_item(&pool, &id, &[], None).await.unwrap().unwrap();
        assert_eq!(item.title, "Gridfinity Bin");
        assert_eq!(item.source_site.as_deref(), Some("makerworld"));
        assert_eq!(item.quantity_target, 2);
        assert_eq!(item.filaments.len(), 1);

        assert!(reorder_item(
            &pool,
            ReorderItemRequest {
                item_id: id.clone(),
                stage: "printing".to_string(),
                position: 500.0,
            }
        )
        .await
        .unwrap());

        let printer = create_printer(
            &pool,
            CreatePrinterRequest {
                name: "My P2S".to_string(),
                model: Some("P2S".to_string()),
                serial: "01P00A000000000".to_string(),
                lan_ip: "192.168.1.100".to_string(),
                access_code: "12345678".to_string(),
                enabled: Some(true),
            },
        )
        .await
        .unwrap();

        assert!(
            record_print_completion(&pool, &printer.id, Some("Gridfinity Bin_plate_1"), None)
                .await
                .unwrap()
        );
        let after_one = get_item(&pool, &id, &[], None).await.unwrap().unwrap();
        assert_eq!(after_one.quantity_printed, 1);
        assert_eq!(after_one.stage, "printing");

        assert!(
            record_print_completion(&pool, &printer.id, Some("Gridfinity Bin_plate_1"), None)
                .await
                .unwrap()
        );
        let after_two = get_item(&pool, &id, &[], None).await.unwrap().unwrap();
        assert_eq!(after_two.quantity_printed, 2);
        assert_eq!(after_two.stage, "done");
        assert!(after_two.completed_at.is_some());

        let _ = delete_item(&pool, &id).await;
        let _ = delete_printer(&pool, &printer.id).await;
    }

    #[tokio::test]
    async fn start_and_finish_match_by_filename_plate_and_affinity() {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("Skipping Postgres integration test (TEST_DATABASE_URL not set)");
            return;
        };
        let pool = init_pool(&url).await.unwrap();

        let p1 = create_printer(
            &pool,
            CreatePrinterRequest {
                name: "Primary P2S".to_string(),
                model: Some("P2S".to_string()),
                serial: "01P00A000000001".to_string(),
                lan_ip: "192.168.1.50".to_string(),
                access_code: "12345678".to_string(),
                enabled: Some(true),
            },
        )
        .await
        .unwrap();

        let p2 = create_printer(
            &pool,
            CreatePrinterRequest {
                name: "Secondary P2S".to_string(),
                model: Some("P2S".to_string()),
                serial: "01P00A000000002".to_string(),
                lan_ip: "192.168.1.51".to_string(),
                access_code: "12345678".to_string(),
                enabled: Some(true),
            },
        )
        .await
        .unwrap();

        // 1. Filename match lifecycle: ready -> printing (start) -> done (finish)
        let coupon_id = create_item(
            &pool,
            CreateItemRequest {
                title: "Tolerance Gauge".to_string(),
                notes: String::new(),
                stage: Some("ready".to_string()),
                priority: None,
                source_url: None,
                source_site: None,
                thumbnail_url: None,
                quantity_target: Some(1),
                printer_id: Some(p1.id.clone()),
                tags: vec![],
                estimated_print_seconds: None,
                filaments: vec![],
            },
            None,
        )
        .await
        .unwrap();

        let coupon_3mf_id = Uuid::new_v4().to_string();
        record_uploaded_file(
            &pool,
            &coupon_3mf_id,
            &coupon_id,
            "fit_test_coupon_v5_fast_P2S_PLA.3mf",
            "stored-coupon.3mf",
            "3mf",
            1024,
            None,
        )
        .await
        .unwrap();

        // Image attachments must not match by filename
        let image_only_id = create_item(
            &pool,
            CreateItemRequest {
                title: "Photo Only Card".to_string(),
                notes: String::new(),
                stage: Some("ready".to_string()),
                priority: None,
                source_url: None,
                source_site: None,
                thumbnail_url: None,
                quantity_target: Some(1),
                printer_id: Some(p1.id.clone()),
                tags: vec![],
                estimated_print_seconds: None,
                filaments: vec![],
            },
            None,
        )
        .await
        .unwrap();
        record_uploaded_file(
            &pool,
            &Uuid::new_v4().to_string(),
            &image_only_id,
            "camera_snapshot_preview.png",
            "stored-img.png",
            "image",
            512,
            None,
        )
        .await
        .unwrap();

        assert!(
            !record_print_start(&pool, &p1.id, Some("camera_snapshot_preview"), None)
                .await
                .unwrap()
        );

        // Start by .3mf filename moves ready -> printing and does not insert print_history
        assert!(record_print_start(
            &pool,
            &p1.id,
            Some("fit_test_coupon_v5_fast_P2S_PLA"),
            Some("/data/Metadata/plate_1.gcode"),
        )
        .await
        .unwrap());

        let started_coupon = get_item(&pool, &coupon_id, &[], None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(started_coupon.stage, "printing");
        assert!(started_coupon.completed_at.is_none());

        let history_before_finish: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM print_history WHERE item_id = $1")
                .bind(&coupon_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(history_before_finish, 0);

        // Idempotent start: already printing returns Ok(false)
        assert!(
            !record_print_start(&pool, &p1.id, Some("fit_test_coupon_v5_fast_P2S_PLA"), None,)
                .await
                .unwrap()
        );

        // Completion transitions printing -> done, sets completed_at, inserts print_history
        assert!(record_print_completion(
            &pool,
            &p1.id,
            Some("fit_test_coupon_v5_fast_P2S_PLA"),
            Some("/data/Metadata/plate_1.gcode"),
        )
        .await
        .unwrap());

        let finished_coupon = get_item(&pool, &coupon_id, &[], None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(finished_coupon.stage, "done");
        assert_eq!(finished_coupon.quantity_printed, 1);
        assert!(finished_coupon.completed_at.is_some());

        let history_after_finish: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM print_history WHERE item_id = $1 AND outcome = 'completed'",
        )
        .bind(&coupon_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(history_after_finish, 1);

        // 2. Custom item_plates.name matches while generic "Plate 1" does not
        let plate_item_id = create_item(
            &pool,
            CreateItemRequest {
                title: "Modular Box".to_string(),
                notes: String::new(),
                stage: Some("ready".to_string()),
                priority: None,
                source_url: None,
                source_site: None,
                thumbnail_url: None,
                quantity_target: Some(1),
                printer_id: None,
                tags: vec![],
                estimated_print_seconds: None,
                filaments: vec![],
            },
            None,
        )
        .await
        .unwrap();

        let plate_file_id = Uuid::new_v4().to_string();
        record_uploaded_file(
            &pool,
            &plate_file_id,
            &plate_item_id,
            "modular_box_bundle.3mf",
            "stored-box.3mf",
            "3mf",
            2048,
            None,
        )
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO item_plates (id, item_id, file_id, plate_index, name, quantity_target, quantity_printed, status)
             VALUES ($1, $2, $3, 1, 'Plate 1', 1, 0, 'pending'),
                    ($4, $2, $3, 2, 'Electronics Cover', 1, 0, 'pending')",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(&plate_item_id)
        .bind(&plate_file_id)
        .bind(Uuid::new_v4().to_string())
        .execute(&pool)
        .await
        .unwrap();

        assert!(!record_print_start(&pool, &p1.id, Some("Plate 1"), None)
            .await
            .unwrap());
        assert!(
            record_print_start(&pool, &p1.id, Some("Electronics Cover"), None)
                .await
                .unwrap()
        );
        let plate_started = get_item(&pool, &plate_item_id, &[], None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(plate_started.stage, "printing");

        // 3. Printer affinity & printing > ready preference
        let unassigned_ready_id = create_item(
            &pool,
            CreateItemRequest {
                title: "Affinity Bracket".to_string(),
                notes: String::new(),
                stage: Some("ready".to_string()),
                priority: None,
                source_url: None,
                source_site: None,
                thumbnail_url: None,
                quantity_target: Some(1),
                printer_id: None,
                tags: vec![],
                estimated_print_seconds: None,
                filaments: vec![],
            },
            None,
        )
        .await
        .unwrap();
        let p1_ready_id = create_item(
            &pool,
            CreateItemRequest {
                title: "Affinity Bracket".to_string(),
                notes: String::new(),
                stage: Some("ready".to_string()),
                priority: None,
                source_url: None,
                source_site: None,
                thumbnail_url: None,
                quantity_target: Some(1),
                printer_id: Some(p1.id.clone()),
                tags: vec![],
                estimated_print_seconds: None,
                filaments: vec![],
            },
            None,
        )
        .await
        .unwrap();
        let p2_printing_id = create_item(
            &pool,
            CreateItemRequest {
                title: "Affinity Bracket".to_string(),
                notes: String::new(),
                stage: Some("printing".to_string()),
                priority: None,
                source_url: None,
                source_site: None,
                thumbnail_url: None,
                quantity_target: Some(1),
                printer_id: Some(p2.id.clone()),
                tags: vec![],
                estimated_print_seconds: None,
                filaments: vec![],
            },
            None,
        )
        .await
        .unwrap();

        // Reporting printer p1 picks p1's ready item over unassigned ready and p2's printing
        assert!(
            record_print_start(&pool, &p1.id, Some("Affinity Bracket"), None)
                .await
                .unwrap()
        );
        assert_eq!(
            get_item(&pool, &p1_ready_id, &[], None)
                .await
                .unwrap()
                .unwrap()
                .stage,
            "printing"
        );
        assert_eq!(
            get_item(&pool, &unassigned_ready_id, &[], None)
                .await
                .unwrap()
                .unwrap()
                .stage,
            "ready"
        );

        // Now both p1_ready_id (printing) and unassigned_ready_id (ready) exist;
        // a duplicate start for p1 matches p1's already-printing item and returns Ok(false).
        assert!(
            !record_print_start(&pool, &p1.id, Some("Affinity Bracket"), None)
                .await
                .unwrap()
        );
        assert_eq!(
            get_item(&pool, &unassigned_ready_id, &[], None)
                .await
                .unwrap()
                .unwrap()
                .stage,
            "ready"
        );
        assert_eq!(
            get_item(&pool, &p2_printing_id, &[], None)
                .await
                .unwrap()
                .unwrap()
                .stage,
            "printing"
        );

        for id in [
            coupon_id,
            image_only_id,
            plate_item_id,
            unassigned_ready_id,
            p1_ready_id,
            p2_printing_id,
        ] {
            let _ = sqlx::query("DELETE FROM print_history WHERE item_id = $1")
                .bind(&id)
                .execute(&pool)
                .await;
            let _ = delete_item(&pool, &id).await;
        }
        let _ = delete_printer(&pool, &p1.id).await;
        let _ = delete_printer(&pool, &p2.id).await;
    }

    #[tokio::test]
    async fn deduplicates_manual_and_3mf_filaments_on_write_and_read() {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("Skipping Postgres integration test (TEST_DATABASE_URL not set)");
            return;
        };
        let pool = init_pool(&url).await.unwrap();

        let id = create_item(
            &pool,
            CreateItemRequest {
                title: "Filament Dedupe Test".to_string(),
                notes: "".to_string(),
                stage: Some("idea".to_string()),
                priority: None,
                source_url: None,
                source_site: None,
                thumbnail_url: None,
                quantity_target: Some(1),
                printer_id: None,
                tags: vec![],
                estimated_print_seconds: None,
                filaments: vec![
                    FilamentInput {
                        material: "PLA".to_string(),
                        color_hex: Some("#112233".to_string()),
                        color_name: Some("Deep Navy".to_string()),
                        grams: Some(30.0),
                    },
                    FilamentInput {
                        material: "PLA Basic".to_string(),
                        color_hex: None,
                        color_name: None,
                        grams: None,
                    },
                    FilamentInput {
                        material: "PETG".to_string(),
                        color_hex: Some("#ffffff".to_string()),
                        color_name: None,
                        grams: Some(12.5),
                    },
                    FilamentInput {
                        material: "TPU".to_string(),
                        color_hex: Some("#FF0000".to_string()),
                        color_name: None,
                        grams: Some(10.0),
                    },
                ],
            },
            None,
        )
        .await
        .unwrap();

        let sample_bytes = crate::threemf::build_sample_sliced_3mf();
        let file_id = Uuid::new_v4().to_string();
        let parsed = crate::threemf::parse_3mf_bytes(&sample_bytes, &file_id).unwrap();
        record_uploaded_file(
            &pool,
            &file_id,
            &id,
            "sample.3mf",
            "sample.3mf",
            "3mf",
            sample_bytes.len() as i64,
            Some(&parsed),
        )
        .await
        .unwrap();

        let raw_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM item_filaments WHERE item_id = $1")
                .bind(&id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(raw_count, 2);

        let item = get_item(&pool, &id, &[], None).await.unwrap().unwrap();
        assert_eq!(item.filaments.len(), 2);
        assert!(item
            .filaments
            .iter()
            .all(|f| f.plate_id.is_none() && f.source == "3mf"));
        let pla = item
            .filaments
            .iter()
            .find(|f| f.material == "PLA" && f.color_hex.as_deref() == Some("#112233"))
            .unwrap();
        assert_eq!(pla.color_name.as_deref(), Some("Deep Navy"));
        assert!(item
            .filaments
            .iter()
            .any(|f| f.material == "PETG" && f.color_hex.as_deref() == Some("#FFFFFF")));
        assert_eq!(item.ams_match.matched_slots.len(), 2);

        // Legacy duplicated DB rows inserted directly are deduplicated on read
        for (mat, hex) in [
            ("PLA", Some("#112233")),
            ("PLA Basic", Some("#151515")),
            ("PETG", None),
            ("TPU", Some("#FF0000")),
        ] {
            sqlx::query(
                "INSERT INTO item_filaments (id, item_id, plate_id, material, color_hex, color_name, grams, source)
                 VALUES ($1, $2, NULL, $3, $4, NULL, NULL, 'manual')",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(&id)
            .bind(mat)
            .bind(hex)
            .execute(&pool)
            .await
            .unwrap();
        }

        let legacy_item = get_item(&pool, &id, &[], None).await.unwrap().unwrap();
        let legacy_item_level: Vec<&ItemFilamentResponse> = legacy_item
            .filaments
            .iter()
            .filter(|f| f.plate_id.is_none())
            .collect();
        assert_eq!(legacy_item_level.len(), 3);
        assert_eq!(legacy_item.ams_match.matched_slots.len(), 3);
        assert!(legacy_item_level.iter().any(|f| {
            f.source == "3mf" && f.material == "PLA" && f.color_hex.as_deref() == Some("#112233")
        }));
        assert!(legacy_item_level.iter().any(|f| {
            f.source == "3mf" && f.material == "PETG" && f.color_hex.as_deref() == Some("#FFFFFF")
        }));
        assert!(legacy_item_level.iter().any(|f| {
            f.source == "manual" && f.material == "TPU" && f.color_hex.as_deref() == Some("#FF0000")
        }));

        // Empty-metadata .3mf preserves existing manual rows
        let bare_id = create_item(
            &pool,
            CreateItemRequest {
                title: "Bare 3MF Test".to_string(),
                notes: "".to_string(),
                stage: Some("idea".to_string()),
                priority: None,
                source_url: None,
                source_site: None,
                thumbnail_url: None,
                quantity_target: Some(1),
                printer_id: None,
                tags: vec![],
                estimated_print_seconds: None,
                filaments: vec![FilamentInput {
                    material: "TPU".to_string(),
                    color_hex: Some("#FF0000".to_string()),
                    color_name: None,
                    grams: Some(10.0),
                }],
            },
            None,
        )
        .await
        .unwrap();

        let bare_parsed = ParsedThreeMf {
            is_sliced: false,
            primary_thumbnail_filename: None,
            total_estimated_seconds: None,
            plates: vec![],
            filaments: vec![],
            extracted_thumbnails: vec![],
        };
        record_uploaded_file(
            &pool,
            &Uuid::new_v4().to_string(),
            &bare_id,
            "bare.3mf",
            "bare.3mf",
            "3mf",
            128,
            Some(&bare_parsed),
        )
        .await
        .unwrap();

        let bare_item = get_item(&pool, &bare_id, &[], None).await.unwrap().unwrap();
        assert_eq!(bare_item.filaments.len(), 1);
        assert_eq!(bare_item.filaments[0].source, "manual");
        assert_eq!(bare_item.filaments[0].material, "TPU");

        let _ = delete_item(&pool, &id).await;
        let _ = delete_item(&pool, &bare_id).await;
    }

    #[test]
    fn escape_like_pattern_escapes_wildcards_and_backslash() {
        assert_eq!(escape_like_pattern("plain text"), "plain text");
        assert_eq!(
            escape_like_pattern("100%_test\\path"),
            "100\\%\\_test\\\\path"
        );
        assert_eq!(escape_like_pattern(""), "");
    }

    #[test]
    fn archived_filter_parses_case_insensitively() {
        assert_eq!(
            ArchivedFilter::parse("exclude"),
            Some(ArchivedFilter::Exclude)
        );
        assert_eq!(ArchivedFilter::parse("ONLY"), Some(ArchivedFilter::Only));
        assert_eq!(
            ArchivedFilter::parse(" Include "),
            Some(ArchivedFilter::Include)
        );
        assert_eq!(ArchivedFilter::parse("all"), None);
        assert_eq!(ArchivedFilter::parse(""), None);
    }

    #[tokio::test]
    async fn archive_unarchive_reprint_search_and_batch_parity() {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("Skipping Postgres integration test (TEST_DATABASE_URL not set)");
            return;
        };
        let admin_pool = PgPoolOptions::new()
            .max_connections(2)
            .connect(&url)
            .await
            .unwrap();
        let schema = format!("db_archive_test_{}", Uuid::new_v4().simple());
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA \"{schema}\"")))
            .execute(&admin_pool)
            .await
            .unwrap();
        let separator = if url.contains('?') { '&' } else { '?' };
        let scoped_url = format!("{url}{separator}options=-c%20search_path%3D{schema}");
        let pool = init_pool(&scoped_url).await.unwrap();

        let ready_id = create_item(
            &pool,
            CreateItemRequest {
                title: "Active Ready Item".to_string(),
                notes: "".to_string(),
                stage: Some("ready".to_string()),
                priority: None,
                source_url: None,
                source_site: None,
                thumbnail_url: None,
                quantity_target: Some(1),
                printer_id: None,
                tags: vec!["active".to_string()],
                estimated_print_seconds: None,
                filaments: vec![],
            },
            None,
        )
        .await
        .unwrap();

        assert_eq!(
            archive_item(&pool, &ready_id).await.unwrap(),
            ArchiveOutcome::NotDone
        );
        assert_eq!(
            archive_item(&pool, "non-existent").await.unwrap(),
            ArchiveOutcome::NotFound
        );

        let done_one_id = create_item(
            &pool,
            CreateItemRequest {
                title: "100% Bracket_V2".to_string(),
                notes: "Mount for workshop".to_string(),
                stage: Some("done".to_string()),
                priority: Some("high".to_string()),
                source_url: Some("https://makerworld.com/en/models/99".to_string()),
                source_site: None,
                thumbnail_url: None,
                quantity_target: Some(3),
                printer_id: None,
                tags: vec!["bracket".to_string()],
                estimated_print_seconds: Some(1200),
                filaments: vec![FilamentInput {
                    material: "PETG".to_string(),
                    color_hex: Some("#FF5500".to_string()),
                    color_name: Some("Signal Orange".to_string()),
                    grams: Some(35.0),
                }],
            },
            None,
        )
        .await
        .unwrap();

        let done_two_id = create_item(
            &pool,
            CreateItemRequest {
                title: "Gridfinity Divider".to_string(),
                notes: "Plain divider".to_string(),
                stage: Some("done".to_string()),
                priority: None,
                source_url: None,
                source_site: None,
                thumbnail_url: None,
                quantity_target: Some(1),
                printer_id: None,
                tags: vec!["desk".to_string()],
                estimated_print_seconds: None,
                filaments: vec![FilamentInput {
                    material: "PLA".to_string(),
                    color_hex: Some("#111111".to_string()),
                    color_name: None,
                    grams: Some(10.0),
                }],
            },
            None,
        )
        .await
        .unwrap();

        // Add print_history to done_one_id and verify reprint preserves it
        sqlx::query(
            "INSERT INTO print_history (id, item_id, plate_id, printer_id, gcode_file_name, started_at, finished_at, outcome)
             VALUES ($1, $2, NULL, NULL, 'bracket.gcode', '2026-01-01T00:00:00Z', '2026-01-01T01:00:00Z', 'completed')",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(&done_one_id)
        .execute(&pool)
        .await
        .unwrap();

        // Add a sample 3mf so files/plates/filaments batch-load matches get_item
        let sample_bytes = crate::threemf::build_sample_sliced_3mf();
        let file_id = Uuid::new_v4().to_string();
        let parsed = crate::threemf::parse_3mf_bytes(&sample_bytes, &file_id).unwrap();
        record_uploaded_file(
            &pool,
            &file_id,
            &done_one_id,
            "bracket.3mf",
            "bracket.3mf",
            "3mf",
            sample_bytes.len() as i64,
            Some(&parsed),
        )
        .await
        .unwrap();

        assert_eq!(
            archive_item(&pool, &done_one_id).await.unwrap(),
            ArchiveOutcome::Archived
        );
        let first_archived_at = get_item(&pool, &done_one_id, &[], None)
            .await
            .unwrap()
            .unwrap()
            .archived_at
            .unwrap();
        // Idempotent second call preserves original archived_at
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        assert_eq!(
            archive_item(&pool, &done_one_id).await.unwrap(),
            ArchiveOutcome::Archived
        );
        assert_eq!(
            get_item(&pool, &done_one_id, &[], None)
                .await
                .unwrap()
                .unwrap()
                .archived_at
                .as_deref(),
            Some(first_archived_at.as_str())
        );

        assert_eq!(
            archive_item(&pool, &done_two_id).await.unwrap(),
            ArchiveOutcome::Archived
        );

        // Default list_items excludes archived items
        let active = list_items(&pool, &[], None).await.unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, ready_id);

        // Archived=only and batch-loaded parity with get_item
        let archived_only = list_items_filtered(
            &pool,
            &ListItemsQuery {
                archived: ArchivedFilter::Only,
                ..Default::default()
            },
            &[],
            None,
        )
        .await
        .unwrap();
        assert_eq!(archived_only.len(), 2);
        let listed_one = archived_only.iter().find(|i| i.id == done_one_id).unwrap();
        let single_one = get_item(&pool, &done_one_id, &[], None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(listed_one.files.len(), single_one.files.len());
        assert_eq!(listed_one.plates.len(), single_one.plates.len());
        assert_eq!(listed_one.filaments.len(), single_one.filaments.len());
        assert_eq!(listed_one.archived_at, single_one.archived_at);

        // Archived=include returns all 3
        let all = list_items_filtered(
            &pool,
            &ListItemsQuery {
                archived: ArchivedFilter::Include,
                ..Default::default()
            },
            &[],
            None,
        )
        .await
        .unwrap();
        assert_eq!(all.len(), 3);

        // q search escapes % and _ literally and searches filament material
        let pct_search = list_items_filtered(
            &pool,
            &ListItemsQuery {
                archived: ArchivedFilter::Only,
                q: Some("100%".to_string()),
                ..Default::default()
            },
            &[],
            None,
        )
        .await
        .unwrap();
        assert_eq!(pct_search.len(), 1);
        assert_eq!(pct_search[0].id, done_one_id);

        let underscore_search = list_items_filtered(
            &pool,
            &ListItemsQuery {
                archived: ArchivedFilter::Only,
                q: Some("_V2".to_string()),
                ..Default::default()
            },
            &[],
            None,
        )
        .await
        .unwrap();
        assert_eq!(underscore_search.len(), 1);

        let material_search = list_items_filtered(
            &pool,
            &ListItemsQuery {
                archived: ArchivedFilter::Only,
                q: Some("petg".to_string()),
                ..Default::default()
            },
            &[],
            None,
        )
        .await
        .unwrap();
        assert_eq!(material_search.len(), 1);
        assert_eq!(material_search[0].id, done_one_id);

        // limit and offset pagination
        let page1 = list_items_filtered(
            &pool,
            &ListItemsQuery {
                archived: ArchivedFilter::Only,
                limit: Some(1),
                offset: Some(0),
                ..Default::default()
            },
            &[],
            None,
        )
        .await
        .unwrap();
        let page2 = list_items_filtered(
            &pool,
            &ListItemsQuery {
                archived: ArchivedFilter::Only,
                limit: Some(1),
                offset: Some(1),
                ..Default::default()
            },
            &[],
            None,
        )
        .await
        .unwrap();
        assert_eq!(page1.len(), 1);
        assert_eq!(page2.len(), 1);
        assert_ne!(page1[0].id, page2[0].id);

        // unarchive restores to done active board
        assert!(unarchive_item(&pool, &done_two_id).await.unwrap());
        let unarchived = get_item(&pool, &done_two_id, &[], None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(unarchived.stage, "done");
        assert!(unarchived.archived_at.is_none());

        // moving out of done via update_item or reorder_item clears archived_at
        assert_eq!(
            archive_item(&pool, &done_two_id).await.unwrap(),
            ArchiveOutcome::Archived
        );
        assert!(update_item(
            &pool,
            &done_two_id,
            UpdateItemRequest {
                title: None,
                notes: None,
                stage: Some("ready".to_string()),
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
                external_session_id: None,
                external_session_provider: None,
            }
        )
        .await
        .unwrap());
        assert!(get_item(&pool, &done_two_id, &[], None)
            .await
            .unwrap()
            .unwrap()
            .archived_at
            .is_none());

        sqlx::query("UPDATE print_items SET stage = 'done', archived_at = '2026-01-01T00:00:00Z' WHERE id = $1")
            .bind(&done_two_id)
            .execute(&pool)
            .await
            .unwrap();
        assert!(reorder_item(
            &pool,
            ReorderItemRequest {
                item_id: done_two_id.clone(),
                stage: "printing".to_string(),
                position: 500.0,
            }
        )
        .await
        .unwrap());
        assert!(get_item(&pool, &done_two_id, &[], None)
            .await
            .unwrap()
            .unwrap()
            .archived_at
            .is_none());

        // reprint_item moves archived item to ready, resets quantity_printed, clears completed_at/archived_at, preserves print_history
        assert!(reprint_item(&pool, &done_one_id).await.unwrap());
        let reprinted = get_item(&pool, &done_one_id, &[], None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(reprinted.stage, "ready");
        assert_eq!(reprinted.quantity_printed, 0);
        assert!(reprinted.completed_at.is_none());
        assert!(reprinted.archived_at.is_none());
        let history_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM print_history WHERE item_id = $1")
                .bind(&done_one_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(history_count, 1);

        // Re-uploading a .3mf or image to a pruned item clears blobs_pruned_at while keeping old pruned_at intact
        sqlx::query(
            "UPDATE print_items SET stage = 'done', archived_at = '2026-09-01T00:00:00Z', blobs_pruned_at = '2026-10-01T00:00:00Z' WHERE id = $1",
        )
        .bind(&done_one_id)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("UPDATE item_files SET pruned_at = '2026-10-01T00:00:00Z' WHERE id = $1")
            .bind(&file_id)
            .execute(&pool)
            .await
            .unwrap();

        let new_file_id = Uuid::new_v4().to_string();
        let new_parsed = crate::threemf::parse_3mf_bytes(&sample_bytes, &new_file_id).unwrap();
        record_uploaded_file(
            &pool,
            &new_file_id,
            &done_one_id,
            "reupload.3mf",
            "reupload.3mf",
            "3mf",
            sample_bytes.len() as i64,
            Some(&new_parsed),
        )
        .await
        .unwrap();

        let after_reupload = get_item(&pool, &done_one_id, &[], None)
            .await
            .unwrap()
            .unwrap();
        assert!(after_reupload.blobs_pruned_at.is_none());
        let old_file_row = after_reupload
            .files
            .iter()
            .find(|f| f.id == file_id)
            .unwrap();
        assert!(old_file_row.pruned_at.is_some());
        let new_file_row = after_reupload
            .files
            .iter()
            .find(|f| f.id == new_file_id)
            .unwrap();
        assert!(new_file_row.pruned_at.is_none());
        let candidates = list_blob_prune_candidates(&pool).await.unwrap();
        assert!(candidates.iter().any(|(id, _)| id == &done_one_id));

        // Image upload to a pruned item also clears blobs_pruned_at
        sqlx::query(
            "UPDATE print_items SET blobs_pruned_at = '2026-11-01T00:00:00Z' WHERE id = $1",
        )
        .bind(&done_one_id)
        .execute(&pool)
        .await
        .unwrap();
        let img_id = Uuid::new_v4().to_string();
        record_uploaded_file(
            &pool,
            &img_id,
            &done_one_id,
            "photo.png",
            "photo.png",
            "image",
            256,
            None,
        )
        .await
        .unwrap();
        let after_img = get_item(&pool, &done_one_id, &[], None)
            .await
            .unwrap()
            .unwrap();
        assert!(after_img.blobs_pruned_at.is_none());
        assert_eq!(
            after_img.thumbnail_url.as_deref(),
            Some("/api/thumbnails/photo.png")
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

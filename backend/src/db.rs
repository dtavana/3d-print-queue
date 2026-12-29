use chrono::Utc;
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::matching::{delta_e_76, evaluate_item_match, normalize_material};

const FILAMENT_COLOR_MATCH_DELTA_E: f64 = 18.0;
use crate::models::{
    AmsTray, CreateItemRequest, CreatePrinterRequest, FilamentInput, ItemFilamentResponse,
    ItemFileResponse, ItemPlateResponse, ItemPriority, ItemStage, PrintItemResponse,
    PrinterLiveState, PrinterRecord, PrinterResponse, ReorderItemRequest, UpdateItemRequest,
    UpdatePlateRequest, UpdatePrinterRequest,
};
use crate::scraper::detect_site;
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

pub async fn list_items(
    pool: &PgPool,
    trays: &[AmsTray],
    external_spool: Option<&AmsTray>,
) -> sqlx::Result<Vec<PrintItemResponse>> {
    let rows =
        sqlx::query("SELECT id FROM print_items ORDER BY stage ASC, position ASC, created_at DESC")
            .fetch_all(pool)
            .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let id: String = row.get("id");
        if let Some(item) = get_item(pool, &id, trays, external_spool).await? {
            out.push(item);
        }
    }
    Ok(out)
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
                external_session_id, external_session_provider, created_at, updated_at, completed_at
         FROM print_items WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };

    let files_rows = sqlx::query(
        "SELECT id, item_id, original_filename, stored_path, file_type, file_size_bytes, is_sliced, parsed_metadata_json, created_at
         FROM item_files WHERE item_id = $1 ORDER BY created_at DESC",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;

    let files: Vec<ItemFileResponse> = files_rows
        .into_iter()
        .map(|r| {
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
            }
        })
        .collect();

    let plates_rows = sqlx::query(
        "SELECT id, item_id, file_id, plate_index, name, thumbnail_path, estimated_print_seconds,
                filament_grams, quantity_target, quantity_printed, status
         FROM item_plates WHERE item_id = $1 ORDER BY plate_index ASC",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;

    let plates: Vec<ItemPlateResponse> = plates_rows
        .into_iter()
        .map(|r| {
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
        })
        .collect();

    let fil_rows = sqlx::query(
        "SELECT id, item_id, plate_id, material, color_hex, color_name, grams, source
         FROM item_filaments WHERE item_id = $1 ORDER BY id ASC",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;

    let filaments: Vec<ItemFilamentResponse> = fil_rows
        .into_iter()
        .map(|r| ItemFilamentResponse {
            id: r.get("id"),
            item_id: r.get("item_id"),
            plate_id: r.get("plate_id"),
            material: r.get("material"),
            color_hex: r.get("color_hex"),
            color_name: r.get("color_name"),
            grams: r.get("grams"),
            source: r.get("source"),
        })
        .collect();

    let tags_json: String = row.get("tags_json");
    let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
    let thumb_path: Option<String> = row.get("thumbnail_path");
    let match_input = select_filaments_for_ams_match(&filaments);
    let ams_match = evaluate_item_match(&match_input, trays, external_spool);

    Ok(Some(PrintItemResponse {
        id: row.get("id"),
        title: row.get("title"),
        notes: row.get("notes"),
        stage: row.get("stage"),
        position: row.get("position"),
        priority: row.get("priority"),
        source_url: row.get("source_url"),
        source_site: row.get("source_site"),
        thumbnail_url: thumb_path.map(|f| {
            if f.starts_with("http://") || f.starts_with("https://") {
                f
            } else {
                format!("/api/thumbnails/{f}")
            }
        }),
        quantity_target: row.get("quantity_target"),
        quantity_printed: row.get("quantity_printed"),
        printer_id: row.get("printer_id"),
        tags,
        estimated_print_seconds: row.get("estimated_print_seconds"),
        external_session_id: row.get("external_session_id"),
        external_session_provider: row.get("external_session_provider"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
        completed_at: row.get("completed_at"),
        files,
        plates,
        filaments,
        ams_match,
    }))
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
                external_session_id, external_session_provider, completed_at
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

    sqlx::query(
        "UPDATE print_items
         SET title = $1, notes = $2, stage = $3, position = $4, priority = $5,
             source_url = $6, source_site = $7, quantity_target = $8, quantity_printed = $9,
             printer_id = $10, tags_json = $11, estimated_print_seconds = $12,
             external_session_id = $13, external_session_provider = $14,
             updated_at = $15, completed_at = $16
         WHERE id = $17",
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
        "UPDATE print_items SET stage = $1, position = $2, updated_at = $3, completed_at = COALESCE($4, completed_at)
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

fn filament_colors_match(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(hex_a), Some(hex_b)) => {
            hex_a.eq_ignore_ascii_case(hex_b)
                || delta_e_76(hex_a, hex_b)
                    .map(|d| d <= FILAMENT_COLOR_MATCH_DELTA_E)
                    .unwrap_or(false)
        }
        _ => true,
    }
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
    let base = if item_level.is_empty() {
        filaments.to_vec()
    } else {
        item_level
    };

    let three_mf_rows: Vec<(String, Option<String>)> = base
        .iter()
        .filter(|f| f.source == "3mf")
        .map(|f| (normalize_material(&f.material), f.color_hex.clone()))
        .collect();
    if three_mf_rows.is_empty() {
        return base;
    }

    base.into_iter()
        .filter(|f| {
            if f.source != "manual" {
                return true;
            }
            let mat = normalize_material(&f.material);
            !three_mf_rows.iter().any(|(tm_mat, tm_hex)| {
                *tm_mat == mat && filament_colors_match(f.color_hex.as_deref(), tm_hex.as_deref())
            })
        })
        .collect()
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
        sqlx::query("UPDATE print_items SET thumbnail_path = $1, updated_at = $2 WHERE id = $3")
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
                 updated_at = $3
             WHERE id = $4",
        )
        .bind(&parsed.primary_thumbnail_filename)
        .bind(parsed.total_estimated_seconds)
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
) -> sqlx::Result<Option<(String, String, String)>> {
    let row = sqlx::query(
        "SELECT original_filename, stored_path, file_type FROM item_files WHERE id = $1",
    )
    .bind(file_id)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|r| {
        (
            r.get("original_filename"),
            r.get("stored_path"),
            r.get("file_type"),
        )
    }))
}

pub async fn get_latest_3mf_for_item(
    pool: &PgPool,
    item_id: &str,
) -> sqlx::Result<Option<(String, String)>> {
    let row = sqlx::query(
        "SELECT id, original_filename FROM item_files WHERE item_id = $1 AND file_type = '3mf'
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(item_id)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|r| (r.get("id"), r.get("original_filename"))))
}

pub async fn record_print_completion(
    pool: &PgPool,
    printer_id: &str,
    subtask_name: Option<&str>,
    gcode_file: Option<&str>,
) -> sqlx::Result<bool> {
    let needle = subtask_name
        .or(gcode_file)
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if needle.is_empty() {
        return Ok(false);
    }

    let rows = sqlx::query(
        "SELECT id, title, stage, quantity_target, quantity_printed
         FROM print_items WHERE stage IN ('printing', 'ready')
         ORDER BY CASE stage WHEN 'printing' THEN 0 ELSE 1 END, updated_at DESC",
    )
    .fetch_all(pool)
    .await?;

    let matched = rows.into_iter().find(|r| {
        let title: String = r.get("title");
        let t = title.to_ascii_lowercase();
        !t.is_empty() && (needle.contains(&t) || t.contains(&needle))
    });

    let Some(row) = matched else {
        return Ok(false);
    };

    let item_id: String = row.get("id");
    let qty_target: i64 = row.get("quantity_target");
    let qty_printed: i64 = row.get::<i64, _>("quantity_printed") + 1;
    let current_stage: String = row.get("stage");
    let now = Utc::now().to_rfc3339();
    let new_stage = if qty_printed >= qty_target {
        "done".to_string()
    } else {
        current_stage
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
    .bind(&item_id)
    .execute(pool)
    .await?;

    sqlx::query(
        "INSERT INTO print_history (id, item_id, plate_id, printer_id, gcode_file_name, started_at, finished_at, outcome)
         VALUES ($1, $2, NULL, $3, $4, $5, $6, 'completed')",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&item_id)
    .bind(printer_id)
    .bind(gcode_file.or(subtask_name))
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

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
}

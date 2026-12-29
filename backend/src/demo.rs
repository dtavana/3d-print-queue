use std::io::{Cursor, Write};

use chrono::Utc;
use sqlx::PgPool;
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use crate::models::{AmsTray, PrinterLiveState};
use crate::storage::BlobStore;

const DEMO_PRINTER_SERIAL: &str = "01P00A000000001";
const DEMO_PRINTER_IP: &str = "192.168.1.50";
const DEMO_ACCESS_CODE: &str = "00000000";

/// Returns simulated online Bambu Lab P2S telemetry for `DEMO_MODE=true`.
/// Never opens any network connection.
pub fn build_demo_live_state(printer_id: String) -> PrinterLiveState {
    PrinterLiveState {
        printer_id,
        online: true,
        last_seen_at: Some(Utc::now().to_rfc3339()),
        gcode_state: Some("RUNNING".to_string()),
        mc_percent: Some(64),
        mc_remaining_time: Some(32),
        layer_num: Some(142),
        total_layer_num: Some(220),
        subtask_name: Some("Multiboard Snap Connectors (x8)".to_string()),
        gcode_file: Some("multiboard_snaps_P2S_PETG.3mf".to_string()),
        nozzle_temper: Some(245.2),
        nozzle_target_temper: Some(245.0),
        bed_temper: Some(70.0),
        bed_target_temper: Some(70.0),
        chamber_temper: Some(36.4),
        cooling_fan_pct: Some(70),
        aux_fan_pct: Some(40),
        chamber_fan_pct: Some(60),
        speed_level: Some(2),
        nozzle_diameter: Some("0.4".to_string()),
        nozzle_type: Some("hardened_steel".to_string()),
        wifi_signal: Some("-52dBm".to_string()),
        ams_humidity: Some(2),
        ams_humidity_raw: Some(22),
        ams_temp: Some(26.5),
        active_tray_id: Some("2".to_string()),
        hms_alerts: Vec::new(),
        ams_trays: vec![
            AmsTray {
                slot_label: "AMS A1".to_string(),
                ams_id: Some(0),
                tray_id: 0,
                is_external: false,
                material: "PLA".to_string(),
                color_hex: Some("#111111".to_string()),
                remain_pct: Some(78),
                name: Some("Bambu PLA Basic Black".to_string()),
            },
            AmsTray {
                slot_label: "AMS A2".to_string(),
                ams_id: Some(0),
                tray_id: 1,
                is_external: false,
                material: "PLA".to_string(),
                color_hex: Some("#FFFFFF".to_string()),
                remain_pct: Some(62),
                name: Some("Bambu PLA Basic Jade White".to_string()),
            },
            AmsTray {
                slot_label: "AMS A3".to_string(),
                ams_id: Some(0),
                tray_id: 2,
                is_external: false,
                material: "PETG".to_string(),
                color_hex: Some("#FF5500".to_string()),
                remain_pct: Some(45),
                name: Some("Bambu PETG HF Orange".to_string()),
            },
            AmsTray {
                slot_label: "AMS A4".to_string(),
                ams_id: Some(0),
                tray_id: 3,
                is_external: false,
                material: "PLA".to_string(),
                color_hex: Some("#22C55E".to_string()),
                remain_pct: Some(90),
                name: Some("Bambu PLA Matte Grass Green".to_string()),
            },
        ],
        external_spool: Some(AmsTray {
            slot_label: "External".to_string(),
            ams_id: None,
            tray_id: 254,
            is_external: true,
            material: "TPU".to_string(),
            color_hex: Some("#1E293B".to_string()),
            remain_pct: Some(85),
            name: Some("Bambu TPU 95A HF Slate".to_string()),
        }),
        last_error: None,
    }
}

/// Builds a minimal valid `.3mf` ZIP archive for demo download / Bambu Studio handoff.
pub fn build_sample_threemf_bytes() -> anyhow::Result<Vec<u8>> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default();

        zip.start_file("[Content_Types].xml", opts)?;
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
</Types>"#,
        )?;

        zip.start_file("_rels/.rels", opts)?;
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>"#,
        )?;

        zip.start_file("3D/3dmodel.model", opts)?;
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
  <metadata name="Title">Gridfinity 2x3 Deep Organizer</metadata>
  <resources>
    <object id="1" type="model">
      <mesh>
        <vertices>
          <vertex x="0" y="0" z="0"/>
          <vertex x="84" y="0" z="0"/>
          <vertex x="84" y="126" z="0"/>
          <vertex x="0" y="126" z="0"/>
          <vertex x="0" y="0" z="42"/>
          <vertex x="84" y="0" z="42"/>
          <vertex x="84" y="126" z="42"/>
          <vertex x="0" y="126" z="42"/>
        </vertices>
        <triangles>
          <triangle v1="0" v2="2" v3="1"/>
          <triangle v1="0" v2="3" v3="2"/>
          <triangle v1="4" v2="5" v3="6"/>
          <triangle v1="4" v2="6" v3="7"/>
          <triangle v1="0" v2="1" v3="5"/>
          <triangle v1="0" v2="5" v3="4"/>
          <triangle v1="1" v2="2" v3="6"/>
          <triangle v1="1" v2="6" v3="5"/>
          <triangle v1="2" v2="3" v3="7"/>
          <triangle v1="2" v2="7" v3="6"/>
          <triangle v1="3" v2="0" v3="4"/>
          <triangle v1="3" v2="4" v3="7"/>
        </triangles>
      </mesh>
    </object>
  </resources>
  <build>
    <item objectid="1"/>
  </build>
</model>"#,
        )?;

        zip.finish()?;
    }
    Ok(buf.into_inner())
}

/// Seeds placeholder printer and sample queue items when both tables are empty.
pub async fn seed_if_empty(pool: &PgPool, storage: &BlobStore) -> anyhow::Result<()> {
    let item_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM print_items")
        .fetch_one(pool)
        .await?;
    let printer_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM printers")
        .fetch_one(pool)
        .await?;
    if item_count > 0 || printer_count > 0 {
        tracing::info!(
            item_count,
            printer_count,
            "DEMO_MODE enabled, but database is non-empty; skipping seed"
        );
        return Ok(());
    }

    let now = Utc::now().to_rfc3339();
    let printer_id = Uuid::new_v4().to_string();
    // enabled = false ensures MqttManager::start_all() never attempts a real TCP/MQTT connection.
    sqlx::query(
        "INSERT INTO printers (id, name, model, serial, lan_ip, access_code, enabled, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, FALSE, $7, $8)",
    )
    .bind(&printer_id)
    .bind("Demo Bambu P2S")
    .bind("P2S")
    .bind(DEMO_PRINTER_SERIAL)
    .bind(DEMO_PRINTER_IP)
    .bind(DEMO_ACCESS_CODE)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    struct SeedItem<'a> {
        title: &'a str,
        notes: &'a str,
        stage: &'a str,
        position: f64,
        priority: &'a str,
        source_url: Option<&'a str>,
        source_site: Option<&'a str>,
        quantity_target: i64,
        quantity_printed: i64,
        printer_id: Option<&'a str>,
        tags_json: &'a str,
        estimated_print_seconds: Option<i64>,
        completed_at: Option<&'a str>,
        filaments: &'a [(&'a str, &'a str, &'a str, f64)],
    }

    let seed_items = [
        SeedItem {
            title: "Under-Desk Headphone Hook",
            notes: "Clamp fits 28mm desk edge. Consider 4 wall loops for extra rigidity.",
            stage: "idea",
            position: 1000.0,
            priority: "low",
            source_url: Some("https://makerworld.com/en/models/100001"),
            source_site: Some("makerworld"),
            quantity_target: 1,
            quantity_printed: 0,
            printer_id: None,
            tags_json: r#"["desk","functional"]"#,
            estimated_print_seconds: Some(3900),
            completed_at: None,
            // ABS intentionally missing from demo AMS to exercise missing-filament badge.
            filaments: &[("ABS", "#334155", "Dark Gray", 42.0)],
        },
        SeedItem {
            title: "Rugged Cable Winder Case",
            notes: "Flexible hinge variant — great fit for TPU on the external spool.",
            stage: "idea",
            position: 2000.0,
            priority: "normal",
            source_url: Some("https://www.printables.com/model/100002"),
            source_site: Some("printables"),
            quantity_target: 2,
            quantity_printed: 0,
            printer_id: None,
            tags_json: r#"["travel","tpu"]"#,
            estimated_print_seconds: Some(5400),
            completed_at: None,
            // TPU matches external spool by material.
            filaments: &[("TPU", "#0F172A", "Slate", 31.5)],
        },
        SeedItem {
            title: "Gridfinity 2x3 Deep Organizer",
            notes: "Two-plate build with matching label tabs. Ready to send to Bambu Studio.",
            stage: "ready",
            position: 1000.0,
            priority: "high",
            source_url: Some("https://makerworld.com/en/models/100003"),
            source_site: Some("makerworld"),
            quantity_target: 1,
            quantity_printed: 0,
            printer_id: Some(&printer_id),
            tags_json: r#"["gridfinity","workshop"]"#,
            estimated_print_seconds: Some(11400),
            completed_at: None,
            // Populated as 3mf-sourced filaments below.
            filaments: &[],
        },
        SeedItem {
            title: "AMS Desiccant Dry Pod",
            notes: "Print with 15% Gyroid infill and keep slots crisp.",
            stage: "ready",
            position: 2000.0,
            priority: "normal",
            source_url: None,
            source_site: None,
            quantity_target: 4,
            quantity_printed: 1,
            printer_id: Some(&printer_id),
            tags_json: r#"["ams","maintenance"]"#,
            estimated_print_seconds: Some(4800),
            completed_at: None,
            // Exact AMS A4 match.
            filaments: &[("PLA", "#22C55E", "Grass Green", 28.0)],
        },
        SeedItem {
            title: "Multiboard Snap Connectors (x8)",
            notes: "Running now in PETG HF Orange from AMS A3.",
            stage: "printing",
            position: 1000.0,
            priority: "high",
            source_url: Some("https://thangs.com/designer/multiboard/100005"),
            source_site: Some("thangs"),
            quantity_target: 8,
            quantity_printed: 0,
            printer_id: Some(&printer_id),
            tags_json: r#"["multiboard","wall"]"#,
            estimated_print_seconds: Some(5400),
            completed_at: None,
            // Exact AMS A3 match.
            filaments: &[("PETG", "#FF5500", "Orange", 64.0)],
        },
        SeedItem {
            title: "Nozzle Wiper Mod Bracket",
            notes: "Installed and tested — zero stray wisps after purge.",
            stage: "done",
            position: 1000.0,
            priority: "normal",
            source_url: None,
            source_site: None,
            quantity_target: 1,
            quantity_printed: 1,
            printer_id: Some(&printer_id),
            tags_json: r#"["printer-mod","completed"]"#,
            estimated_print_seconds: Some(1800),
            completed_at: Some(&now),
            filaments: &[("PLA", "#111111", "Black", 14.0)],
        },
    ];

    let mut organizer_item_id: Option<String> = None;

    for item in seed_items {
        let item_id = Uuid::new_v4().to_string();
        if item.title == "Gridfinity 2x3 Deep Organizer" {
            organizer_item_id = Some(item_id.clone());
        }

        sqlx::query(
            "INSERT INTO print_items (
                id, title, notes, stage, position, priority, source_url, source_site, thumbnail_path,
                quantity_target, quantity_printed, printer_id, tags_json, estimated_print_seconds,
                created_at, updated_at, completed_at
            ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, NULL, $9, $10, $11, $12, $13, $14, $15, $16)",
        )
        .bind(&item_id)
        .bind(item.title)
        .bind(item.notes)
        .bind(item.stage)
        .bind(item.position)
        .bind(item.priority)
        .bind(item.source_url)
        .bind(item.source_site)
        .bind(item.quantity_target)
        .bind(item.quantity_printed)
        .bind(item.printer_id)
        .bind(item.tags_json)
        .bind(item.estimated_print_seconds)
        .bind(&now)
        .bind(&now)
        .bind(item.completed_at)
        .execute(pool)
        .await?;

        for (material, color_hex, color_name, grams) in item.filaments {
            sqlx::query(
                "INSERT INTO item_filaments (id, item_id, plate_id, material, color_hex, color_name, grams, source)
                 VALUES ($1, $2, NULL, $3, $4, $5, $6, 'manual')",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(&item_id)
            .bind(*material)
            .bind(*color_hex)
            .bind(*color_name)
            .bind(*grams)
            .execute(pool)
            .await?;
        }
    }

    if let Some(item_id) = organizer_item_id {
        let threemf_bytes = build_sample_threemf_bytes()?;
        let file_id = Uuid::new_v4().to_string();
        let stored_path = format!("files/{file_id}.3mf");
        let file_size = threemf_bytes.len() as i64;
        storage.put(&stored_path, threemf_bytes).await?;

        sqlx::query(
            "INSERT INTO item_files (id, item_id, original_filename, stored_path, file_type, file_size_bytes, is_sliced, parsed_metadata_json, created_at)
             VALUES ($1, $2, $3, $4, '3mf', $5, TRUE, NULL, $6)",
        )
        .bind(&file_id)
        .bind(&item_id)
        .bind("gridfinity_2x3_deep_organizer.3mf")
        .bind(&stored_path)
        .bind(file_size)
        .bind(&now)
        .execute(pool)
        .await?;

        let plate1_id = Uuid::new_v4().to_string();
        let plate2_id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO item_plates (id, item_id, file_id, plate_index, name, thumbnail_path, estimated_print_seconds, filament_grams, quantity_target, quantity_printed, status)
             VALUES ($1, $2, $3, 1, 'Main Bin (2x3)', NULL, 8400, 126.5, 1, 0, 'pending')",
        )
        .bind(&plate1_id)
        .bind(&item_id)
        .bind(&file_id)
        .execute(pool)
        .await?;

        sqlx::query(
            "INSERT INTO item_plates (id, item_id, file_id, plate_index, name, thumbnail_path, estimated_print_seconds, filament_grams, quantity_target, quantity_printed, status)
             VALUES ($1, $2, $3, 2, 'Label Tabs (x3)', NULL, 3000, 18.0, 1, 0, 'pending')",
        )
        .bind(&plate2_id)
        .bind(&item_id)
        .bind(&file_id)
        .execute(pool)
        .await?;

        // Exact AMS A1 + A2 match on the 3mf item and per-plate filaments.
        for (plate_id, material, color_hex, color_name, grams) in [
            (None, "PLA", "#111111", Some("Black"), 126.5),
            (None, "PLA", "#FFFFFF", Some("White"), 18.0),
            (Some(plate1_id.as_str()), "PLA", "#111111", None, 126.5),
            (Some(plate2_id.as_str()), "PLA", "#FFFFFF", None, 18.0),
        ] {
            sqlx::query(
                "INSERT INTO item_filaments (id, item_id, plate_id, material, color_hex, color_name, grams, source)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, '3mf')",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(&item_id)
            .bind(plate_id)
            .bind(material)
            .bind(color_hex)
            .bind(color_name)
            .bind(grams)
            .execute(pool)
            .await?;
        }
    }

    tracing::info!("Seeded DEMO_MODE sample printer, 6 queue items, and sample .3mf archive");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::postgres::PgPoolOptions;
    use zip::ZipArchive;

    #[test]
    fn demo_live_state_has_ams_and_telemetry() {
        let state = build_demo_live_state("demo-p1".to_string());
        assert!(state.online);
        assert_eq!(state.printer_id, "demo-p1");
        assert_eq!(state.gcode_state.as_deref(), Some("RUNNING"));
        assert_eq!(state.mc_percent, Some(64));
        assert_eq!(state.ams_trays.len(), 4);
        assert!(state.external_spool.is_some());
        assert_eq!(state.active_tray_id.as_deref(), Some("2"));
        assert_eq!(state.nozzle_temper, Some(245.2));
        assert_eq!(state.bed_temper, Some(70.0));
        assert_eq!(state.chamber_temper, Some(36.4));
    }

    #[test]
    fn sample_threemf_is_valid_zip() {
        let bytes = build_sample_threemf_bytes().unwrap();
        let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
        assert!(archive.by_name("3D/3dmodel.model").is_ok());
        assert!(archive.by_name("[Content_Types].xml").is_ok());
        assert!(archive.by_name("_rels/.rels").is_ok());
    }

    #[tokio::test]
    async fn seed_if_empty_populates_and_is_idempotent() {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("Skipping Postgres integration test (TEST_DATABASE_URL not set)");
            return;
        };

        let admin_pool = PgPoolOptions::new()
            .max_connections(2)
            .connect(&url)
            .await
            .unwrap();
        let schema = format!("demo_test_{}", Uuid::new_v4().simple());
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA \"{schema}\"")))
            .execute(&admin_pool)
            .await
            .unwrap();

        let separator = if url.contains('?') { '&' } else { '?' };
        let scoped_url = format!("{url}{separator}options=-c%20search_path%3D{schema}");
        let pool = crate::db::init_pool(&scoped_url).await.unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let storage = BlobStore::local(tmp.path()).unwrap();

        seed_if_empty(&pool, &storage).await.unwrap();
        // Second call must be a no-op.
        seed_if_empty(&pool, &storage).await.unwrap();

        let printer_rows: Vec<(bool,)> = sqlx::query_as("SELECT enabled FROM printers")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(printer_rows.len(), 1);
        assert!(!printer_rows[0].0);

        let item_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM print_items")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(item_count, 6);

        let stage_count: i64 = sqlx::query_scalar("SELECT COUNT(DISTINCT stage) FROM print_items")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(stage_count, 4);

        let stored_path: String = sqlx::query_scalar("SELECT stored_path FROM item_files LIMIT 1")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(storage.get(&stored_path).await.unwrap().is_some());

        pool.close().await;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP SCHEMA \"{schema}\" CASCADE"
        )))
        .execute(&admin_pool)
        .await
        .unwrap();
    }
}

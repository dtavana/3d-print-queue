use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use sqlx::PgPool;
use tokio::sync::broadcast;

use crate::config::AppConfig;
use crate::db;
use crate::models::ServerEvent;
use crate::storage::BlobStore;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RetentionReport {
    pub archived_count: u64,
    pub pruned_items: u64,
    pub pruned_blobs: u64,
}

/// Evaluates whether an RFC3339 timestamp is at least `days` old relative to `now`.
/// Returns `None` if the timestamp cannot be parsed.
pub fn is_older_than_days(timestamp_raw: &str, now: DateTime<Utc>, days: u32) -> Option<bool> {
    let parsed = DateTime::parse_from_rfc3339(timestamp_raw.trim()).ok()?;
    let cutoff = now - TimeDelta::days(i64::from(days));
    Some(parsed.with_timezone(&Utc) <= cutoff)
}

/// Returns `completed_at` when non-empty, falling back to `updated_at`.
pub fn archive_eligibility_timestamp<'a>(
    completed_at: Option<&'a str>,
    updated_at: &'a str,
) -> &'a str {
    completed_at
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(updated_at)
}

/// Deletes an item from the database and removes its associated blobs best-effort.
///
/// Collects blob keys before deleting the row (since `ON DELETE CASCADE` removes
/// `item_files` and `item_plates`). If the item does not exist, returns `Ok(false)`
/// and deletes no blobs. Individual blob deletion errors are logged as warnings so an
/// already-committed DB delete never fails with HTTP 500.
pub async fn delete_item_with_blobs(
    pool: &PgPool,
    storage: &BlobStore,
    item_id: &str,
) -> sqlx::Result<bool> {
    let keys = db::collect_item_blob_keys(pool, item_id).await?;
    let deleted = db::delete_item(pool, item_id).await?;
    if !deleted {
        return Ok(false);
    }

    delete_blob_keys_best_effort(storage, &keys, item_id).await;
    Ok(true)
}

async fn delete_blob_keys_best_effort(storage: &BlobStore, keys: &[String], item_id: &str) {
    for key in keys {
        if let Err(err) = storage.delete(key).await {
            tracing::warn!(
                item_id = %item_id,
                blob_key = %key,
                error = %err,
                "Failed to delete blob after item deletion"
            );
        }
    }
}

pub async fn run_sweep(
    pool: &PgPool,
    storage: &BlobStore,
    config: &AppConfig,
    now: DateTime<Utc>,
) -> anyhow::Result<RetentionReport> {
    run_sweep_with_ttls(
        pool,
        storage,
        config.archive_after_days,
        config.prune_blobs_after_days,
        now,
    )
    .await
}

pub async fn run_sweep_with_ttls(
    pool: &PgPool,
    storage: &BlobStore,
    archive_after_days: Option<u32>,
    prune_blobs_after_days: Option<u32>,
    now: DateTime<Utc>,
) -> anyhow::Result<RetentionReport> {
    let mut report = RetentionReport::default();
    let now_rfc3339 = now.to_rfc3339();

    if let Some(days) = archive_after_days {
        let candidates = db::list_archive_candidates(pool).await?;
        let mut to_archive = Vec::new();
        for (item_id, completed_at, updated_at) in candidates {
            let ts = archive_eligibility_timestamp(completed_at.as_deref(), &updated_at);
            match is_older_than_days(ts, now, days) {
                Some(true) => to_archive.push(item_id),
                Some(false) => {}
                None => {
                    tracing::warn!(
                        item_id = %item_id,
                        timestamp = %ts,
                        "Skipping auto-archive candidate with malformed timestamp"
                    );
                }
            }
        }
        if !to_archive.is_empty() {
            report.archived_count =
                db::mark_items_archived(pool, &to_archive, &now_rfc3339).await?;
        }
    }

    if let Some(days) = prune_blobs_after_days {
        let candidates = db::list_blob_prune_candidates(pool).await?;
        for (item_id, archived_at) in candidates {
            match is_older_than_days(&archived_at, now, days) {
                Some(true) => {}
                Some(false) => continue,
                None => {
                    tracing::warn!(
                        item_id = %item_id,
                        archived_at = %archived_at,
                        "Skipping blob prune candidate with malformed archived_at timestamp"
                    );
                    continue;
                }
            }

            let Some(snapshot) = db::collect_item_prune_snapshot(pool, &item_id).await? else {
                continue;
            };
            let mut all_deleted = true;
            for key in &snapshot.keys {
                if let Err(err) = storage.delete(key).await {
                    tracing::warn!(
                        item_id = %item_id,
                        blob_key = %key,
                        error = %err,
                        "Failed deleting blob during retention prune; will retry item on next sweep"
                    );
                    all_deleted = false;
                    break;
                }
            }
            if !all_deleted {
                continue;
            }

            if db::mark_item_blobs_pruned(pool, &item_id, &snapshot, &now_rfc3339).await? {
                report.pruned_items += 1;
                report.pruned_blobs += snapshot.keys.len() as u64;
            }
        }
    }

    Ok(report)
}

pub fn spawn_retention_task(
    pool: PgPool,
    storage: BlobStore,
    config: AppConfig,
    events_tx: broadcast::Sender<ServerEvent>,
) {
    if config.archive_after_days.is_none() && config.prune_blobs_after_days.is_none() {
        tracing::info!(
            "Retention sweep disabled (ARCHIVE_AFTER_DAYS and PRUNE_BLOBS_AFTER_DAYS are disabled)"
        );
        return;
    }

    let interval_secs = config.retention_sweep_interval_secs.max(60);
    tokio::spawn(async move {
        execute_and_notify(&pool, &storage, &config, &events_tx).await;

        let mut interval = tokio::time::interval(Duration::from_secs(interval_secs));
        interval.tick().await; // consume immediate t=0 tick so startup sweep isn't duplicated
        loop {
            interval.tick().await;
            execute_and_notify(&pool, &storage, &config, &events_tx).await;
        }
    });
}

async fn execute_and_notify(
    pool: &PgPool,
    storage: &BlobStore,
    config: &AppConfig,
    events_tx: &broadcast::Sender<ServerEvent>,
) {
    match run_sweep(pool, storage, config, Utc::now()).await {
        Ok(report) => {
            if report.archived_count > 0 || report.pruned_items > 0 {
                tracing::info!(
                    archived_count = report.archived_count,
                    pruned_items = report.pruned_items,
                    pruned_blobs = report.pruned_blobs,
                    "Retention sweep completed"
                );
                let _ = events_tx.send(ServerEvent::QueueUpdated {
                    reason: "retention_sweep".to_string(),
                });
            }
        }
        Err(err) => {
            tracing::error!(error = %err, "Retention sweep failed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_older_than_days_handles_offsets_fractional_seconds_and_malformed() {
        let now = DateTime::parse_from_rfc3339("2026-12-30T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);

        assert_eq!(
            is_older_than_days("2026-11-30T12:00:00Z", now, 30),
            Some(true)
        );
        assert_eq!(
            is_older_than_days("2026-11-30T12:00:00.123456Z", now, 30),
            Some(false)
        );
        assert_eq!(
            is_older_than_days("2026-11-30T14:00:00+02:00", now, 30),
            Some(true)
        );
        assert_eq!(
            is_older_than_days("2026-12-20T12:00:00Z", now, 30),
            Some(false)
        );
        assert_eq!(is_older_than_days("not-a-timestamp", now, 30), None);
        assert_eq!(is_older_than_days("", now, 30), None);
    }

    #[test]
    fn archive_eligibility_timestamp_prefers_completed_at_and_falls_back() {
        assert_eq!(
            archive_eligibility_timestamp(Some("2026-11-01T00:00:00Z"), "2026-12-01T00:00:00Z"),
            "2026-11-01T00:00:00Z"
        );
        assert_eq!(
            archive_eligibility_timestamp(Some("   "), "2026-12-01T00:00:00Z"),
            "2026-12-01T00:00:00Z"
        );
        assert_eq!(
            archive_eligibility_timestamp(None, "2026-12-01T00:00:00Z"),
            "2026-12-01T00:00:00Z"
        );
    }

    #[tokio::test]
    async fn delete_blob_keys_best_effort_removes_local_blobs() {
        let tmp = tempfile::tempdir().unwrap();
        let store = BlobStore::local(tmp.path()).unwrap();
        store.put("files/a.3mf", b"3mf".to_vec()).await.unwrap();
        store
            .put("thumbnails/b.png", b"png".to_vec())
            .await
            .unwrap();

        let keys = vec![
            "files/a.3mf".to_string(),
            "thumbnails/b.png".to_string(),
            "files/missing.3mf".to_string(),
        ];
        delete_blob_keys_best_effort(&store, &keys, "item-1").await;

        assert!(store.get("files/a.3mf").await.unwrap().is_none());
        assert!(store.get("thumbnails/b.png").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn sweep_and_delete_item_with_blobs_postgres_integration() {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("Skipping Postgres integration test (TEST_DATABASE_URL not set)");
            return;
        };
        use sqlx::postgres::PgPoolOptions;
        use uuid::Uuid;

        let admin_pool = PgPoolOptions::new()
            .max_connections(2)
            .connect(&url)
            .await
            .unwrap();
        let schema = format!("retention_test_{}", Uuid::new_v4().simple());
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA \"{schema}\"")))
            .execute(&admin_pool)
            .await
            .unwrap();
        let separator = if url.contains('?') { '&' } else { '?' };
        let scoped_url = format!("{url}{separator}options=-c%20search_path%3D{schema}");
        let pool = crate::db::init_pool(&scoped_url).await.unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let storage = BlobStore::local(tmp.path()).unwrap();

        let now = DateTime::parse_from_rfc3339("2026-12-30T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);

        // 1. Old done item -> gets archived by run_sweep
        let old_done_id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO print_items (id, title, stage, position, priority, created_at, updated_at, completed_at)
             VALUES ($1, 'Old Done', 'done', 1000, 'normal', '2026-11-01T00:00:00Z', '2026-11-01T00:00:00Z', '2026-11-01T00:00:00Z')",
        )
        .bind(&old_done_id)
        .execute(&pool)
        .await
        .unwrap();

        // 2. Recent done item -> stays unarchived
        let recent_done_id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO print_items (id, title, stage, position, priority, created_at, updated_at, completed_at)
             VALUES ($1, 'Recent Done', 'done', 2000, 'normal', '2026-12-20T00:00:00Z', '2026-12-20T00:00:00Z', '2026-12-20T00:00:00Z')",
        )
        .bind(&recent_done_id)
        .execute(&pool)
        .await
        .unwrap();

        // 3. Old ready item -> never auto-archived
        let old_ready_id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO print_items (id, title, stage, position, priority, created_at, updated_at)
             VALUES ($1, 'Old Ready', 'ready', 1000, 'normal', '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
        )
        .bind(&old_ready_id)
        .execute(&pool)
        .await
        .unwrap();

        // 4. Archived item old enough for blob pruning (with local + external thumbnails + 3mf + plate + print_history)
        let prune_item_id = Uuid::new_v4().to_string();
        let prune_file_id = Uuid::new_v4().to_string();
        let prune_plate_id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO print_items (id, title, stage, position, priority, thumbnail_path, created_at, updated_at, completed_at, archived_at)
             VALUES ($1, 'Prune Candidate', 'done', 3000, 'normal', 'local_thumb.png', '2026-08-01T00:00:00Z', '2026-08-01T00:00:00Z', '2026-08-01T00:00:00Z', '2026-09-01T00:00:00Z')",
        )
        .bind(&prune_item_id)
        .execute(&pool)
        .await
        .unwrap();

        storage
            .put("files/prune.3mf", b"3mf-data".to_vec())
            .await
            .unwrap();
        storage
            .put("thumbnails/local_thumb.png", b"thumb-data".to_vec())
            .await
            .unwrap();
        storage
            .put("thumbnails/plate1.png", b"plate-data".to_vec())
            .await
            .unwrap();
        storage
            .put("thumbnails/meta_primary.png", b"meta-data".to_vec())
            .await
            .unwrap();

        sqlx::query(
            "INSERT INTO item_files (id, item_id, original_filename, stored_path, file_type, file_size_bytes, is_sliced, parsed_metadata_json, created_at)
             VALUES ($1, $2, 'prune.3mf', 'prune.3mf', '3mf', 8, TRUE, $3, '2026-08-01T00:00:00Z')",
        )
        .bind(&prune_file_id)
        .bind(&prune_item_id)
        .bind(r#"{"primary_thumbnail_filename":"meta_primary.png","plates":[{"thumbnail_filename":"plate1.png"}]}"#)
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO item_plates (id, item_id, file_id, plate_index, name, thumbnail_path)
             VALUES ($1, $2, $3, 1, 'Plate 1', 'plate1.png')",
        )
        .bind(&prune_plate_id)
        .bind(&prune_item_id)
        .bind(&prune_file_id)
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO print_history (id, item_id, plate_id, printer_id, gcode_file_name, started_at, finished_at, outcome)
             VALUES ($1, $2, $3, NULL, 'prune.gcode', '2026-08-01T00:00:00Z', '2026-08-01T01:00:00Z', 'completed')",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(&prune_item_id)
        .bind(&prune_plate_id)
        .execute(&pool)
        .await
        .unwrap();

        // Also test an item with an external https:// thumbnail that should NOT be nulled
        let ext_item_id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO print_items (id, title, stage, position, priority, thumbnail_path, created_at, updated_at, completed_at, archived_at)
             VALUES ($1, 'External Thumb', 'done', 4000, 'normal', 'https://example.com/pic.png', '2026-08-01T00:00:00Z', '2026-08-01T00:00:00Z', '2026-08-01T00:00:00Z', '2026-09-01T00:00:00Z')",
        )
        .bind(&ext_item_id)
        .execute(&pool)
        .await
        .unwrap();

        let report = run_sweep_with_ttls(&pool, &storage, Some(30), Some(90), now)
            .await
            .unwrap();
        assert_eq!(report.archived_count, 1);
        assert_eq!(report.pruned_items, 2);
        assert_eq!(report.pruned_blobs, 4);

        let old_done = db::get_item(&pool, &old_done_id, &[], None)
            .await
            .unwrap()
            .unwrap();
        assert!(old_done.archived_at.is_some());
        assert!(db::get_item(&pool, &recent_done_id, &[], None)
            .await
            .unwrap()
            .unwrap()
            .archived_at
            .is_none());
        assert!(db::get_item(&pool, &old_ready_id, &[], None)
            .await
            .unwrap()
            .unwrap()
            .archived_at
            .is_none());

        // Pruned blobs deleted from BlobStore, DB metadata + print_history preserved
        assert!(storage.get("files/prune.3mf").await.unwrap().is_none());
        assert!(storage
            .get("thumbnails/local_thumb.png")
            .await
            .unwrap()
            .is_none());
        assert!(storage
            .get("thumbnails/plate1.png")
            .await
            .unwrap()
            .is_none());
        assert!(storage
            .get("thumbnails/meta_primary.png")
            .await
            .unwrap()
            .is_none());

        let pruned_item = db::get_item(&pool, &prune_item_id, &[], None)
            .await
            .unwrap()
            .unwrap();
        assert!(pruned_item.blobs_pruned_at.is_some());
        assert!(pruned_item.thumbnail_url.is_none());
        assert_eq!(pruned_item.files.len(), 1);
        assert!(pruned_item.files[0].pruned_at.is_some());
        assert!(pruned_item.plates[0].thumbnail_url.is_none());
        assert!(db::get_latest_3mf_for_item(&pool, &prune_item_id)
            .await
            .unwrap()
            .is_none());

        let ext_item = db::get_item(&pool, &ext_item_id, &[], None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            ext_item.thumbnail_url.as_deref(),
            Some("https://example.com/pic.png")
        );

        // 5. delete_item_with_blobs: deletes local blobs, preserves print_history (item_id = NULL)
        let del_item_id = Uuid::new_v4().to_string();
        let del_file_id = Uuid::new_v4().to_string();
        let del_plate_id = Uuid::new_v4().to_string();
        let del_hist_id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO print_items (id, title, stage, position, priority, thumbnail_path, created_at, updated_at)
             VALUES ($1, 'Delete Me', 'done', 5000, 'normal', 'del_thumb.png', '2026-12-01T00:00:00Z', '2026-12-01T00:00:00Z')",
        )
        .bind(&del_item_id)
        .execute(&pool)
        .await
        .unwrap();
        storage.put("files/del.3mf", b"del".to_vec()).await.unwrap();
        storage
            .put("thumbnails/del_thumb.png", b"dt".to_vec())
            .await
            .unwrap();
        storage
            .put("thumbnails/del_plate.png", b"dp".to_vec())
            .await
            .unwrap();
        storage
            .put("thumbnails/del_meta.png", b"dm".to_vec())
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO item_files (id, item_id, original_filename, stored_path, file_type, file_size_bytes, is_sliced, parsed_metadata_json, created_at)
             VALUES ($1, $2, 'del.3mf', 'files/del.3mf', '3mf', 3, TRUE, $3, '2026-12-01T00:00:00Z')",
        )
        .bind(&del_file_id)
        .bind(&del_item_id)
        .bind(r#"{"primary_thumbnail_filename":"del_meta.png","plates":[]}"#)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO item_plates (id, item_id, file_id, plate_index, name, thumbnail_path)
             VALUES ($1, $2, $3, 1, 'Plate 1', 'del_plate.png')",
        )
        .bind(&del_plate_id)
        .bind(&del_item_id)
        .bind(&del_file_id)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO print_history (id, item_id, plate_id, printer_id, gcode_file_name, started_at, finished_at, outcome)
             VALUES ($1, $2, $3, NULL, 'del.gcode', '2026-12-01T00:00:00Z', '2026-12-01T01:00:00Z', 'completed')",
        )
        .bind(&del_hist_id)
        .bind(&del_item_id)
        .bind(&del_plate_id)
        .execute(&pool)
        .await
        .unwrap();

        assert!(delete_item_with_blobs(&pool, &storage, &del_item_id)
            .await
            .unwrap());
        assert!(!delete_item_with_blobs(&pool, &storage, "missing-id")
            .await
            .unwrap());
        assert!(storage.get("files/del.3mf").await.unwrap().is_none());
        assert!(storage
            .get("thumbnails/del_thumb.png")
            .await
            .unwrap()
            .is_none());
        assert!(storage
            .get("thumbnails/del_plate.png")
            .await
            .unwrap()
            .is_none());
        assert!(storage
            .get("thumbnails/del_meta.png")
            .await
            .unwrap()
            .is_none());

        let hist_item_id: Option<Option<String>> =
            sqlx::query_scalar("SELECT item_id FROM print_history WHERE id = $1")
                .bind(&del_hist_id)
                .fetch_optional(&pool)
                .await
                .unwrap();
        assert_eq!(hist_item_id, Some(None));

        // 6. Snapshot-scoped pruning TOCTOU checks:
        //    (a) Concurrent unarchive before mark_item_blobs_pruned aborts marking and preserves blobs_pruned_at = NULL
        let race_unarch_id = Uuid::new_v4().to_string();
        let race_unarch_file = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO print_items (id, title, stage, position, priority, thumbnail_path, created_at, updated_at, completed_at, archived_at)
             VALUES ($1, 'Race Unarchive', 'done', 6000, 'normal', 'race_u.png', '2026-08-01T00:00:00Z', '2026-08-01T00:00:00Z', '2026-08-01T00:00:00Z', '2026-09-01T00:00:00Z')",
        )
        .bind(&race_unarch_id)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO item_files (id, item_id, original_filename, stored_path, file_type, file_size_bytes, is_sliced, created_at)
             VALUES ($1, $2, 'u.3mf', 'u.3mf', '3mf', 10, TRUE, '2026-08-01T00:00:00Z')",
        )
        .bind(&race_unarch_file)
        .bind(&race_unarch_id)
        .execute(&pool)
        .await
        .unwrap();

        let snap_u = db::collect_item_prune_snapshot(&pool, &race_unarch_id)
            .await
            .unwrap()
            .unwrap();
        assert!(db::unarchive_item(&pool, &race_unarch_id).await.unwrap());
        // Re-check snapshot returns None once unarchived
        assert!(db::collect_item_prune_snapshot(&pool, &race_unarch_id)
            .await
            .unwrap()
            .is_none());
        // Guarded mark_item_blobs_pruned also rejects it
        assert!(!db::mark_item_blobs_pruned(
            &pool,
            &race_unarch_id,
            &snap_u,
            "2026-12-30T12:00:00Z"
        )
        .await
        .unwrap());
        let unarch_after = db::get_item(&pool, &race_unarch_id, &[], None)
            .await
            .unwrap()
            .unwrap();
        assert!(unarch_after.blobs_pruned_at.is_none());
        assert!(unarch_after.files[0].pruned_at.is_none());
        assert_eq!(
            unarch_after.thumbnail_url.as_deref(),
            Some("/api/thumbnails/race_u.png")
        );

        //    (b) Concurrent upload after snapshot only marks the snapshotted old file and keeps new file/thumb + blobs_pruned_at = NULL
        let race_upload_id = Uuid::new_v4().to_string();
        let old_file_id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO print_items (id, title, stage, position, priority, thumbnail_path, created_at, updated_at, completed_at, archived_at)
             VALUES ($1, 'Race Upload', 'done', 7000, 'normal', 'old_thumb.png', '2026-08-01T00:00:00Z', '2026-08-01T00:00:00Z', '2026-08-01T00:00:00Z', '2026-09-01T00:00:00Z')",
        )
        .bind(&race_upload_id)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO item_files (id, item_id, original_filename, stored_path, file_type, file_size_bytes, is_sliced, created_at)
             VALUES ($1, $2, 'old.3mf', 'old.3mf', '3mf', 10, TRUE, '2026-08-01T00:00:00Z')",
        )
        .bind(&old_file_id)
        .bind(&race_upload_id)
        .execute(&pool)
        .await
        .unwrap();

        let snap_up = db::collect_item_prune_snapshot(&pool, &race_upload_id)
            .await
            .unwrap()
            .unwrap();
        let new_file_id = Uuid::new_v4().to_string();
        db::record_uploaded_file(
            &pool,
            &new_file_id,
            &race_upload_id,
            "new_thumb.png",
            "new_thumb.png",
            "image",
            20,
            None,
        )
        .await
        .unwrap();
        assert!(!db::mark_item_blobs_pruned(
            &pool,
            &race_upload_id,
            &snap_up,
            "2026-12-30T12:00:00Z"
        )
        .await
        .unwrap());
        let upload_after = db::get_item(&pool, &race_upload_id, &[], None)
            .await
            .unwrap()
            .unwrap();
        assert!(upload_after.blobs_pruned_at.is_none());
        assert_eq!(
            upload_after.thumbnail_url.as_deref(),
            Some("/api/thumbnails/new_thumb.png")
        );
        assert!(upload_after
            .files
            .iter()
            .find(|f| f.id == old_file_id)
            .unwrap()
            .pruned_at
            .is_some());
        assert!(upload_after
            .files
            .iter()
            .find(|f| f.id == new_file_id)
            .unwrap()
            .pruned_at
            .is_none());

        pool.close().await;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP SCHEMA \"{schema}\" CASCADE"
        )))
        .execute(&admin_pool)
        .await
        .unwrap();
    }
}

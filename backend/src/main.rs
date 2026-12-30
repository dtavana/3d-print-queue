mod api;
mod config;
mod db;
mod demo;
mod error;
mod matching;
mod mcp;
mod models;
mod mqtt;
mod prototype_hooks;
mod retention;
mod scraper;
mod storage;
mod studio;
mod threemf;

use std::net::SocketAddr;

use tokio::sync::broadcast;
use tracing_subscriber::EnvFilter;

use crate::api::{build_router, AppState};
use crate::config::AppConfig;
use crate::models::ServerEvent;
use crate::mqtt::MqttManager;
use crate::storage::BlobStore;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,printqueue_backend=debug")),
        )
        .init();

    let config = AppConfig::from_env()?;
    let pool = db::init_pool(&config.database_url).await?;
    let storage = BlobStore::from_config(&config)?;
    if config.demo_mode {
        demo::seed_if_empty(&pool, &storage).await?;
    }
    let (events_tx, _) = broadcast::channel::<ServerEvent>(128);
    let mqtt = MqttManager::new(pool.clone(), events_tx.clone());
    mqtt.start_all().await;
    if config.demo_mode {
        if let Ok(printers) = db::list_printers(&pool).await {
            if let Some(first) = printers.into_iter().next() {
                mqtt.inject_demo_state(demo::build_demo_live_state(first.id))
                    .await;
            }
        }
    }
    retention::spawn_retention_task(
        pool.clone(),
        storage.clone(),
        config.clone(),
        events_tx.clone(),
    );

    let addr = SocketAddr::from(([0, 0, 0, 0], config.port));
    let state = AppState {
        config,
        pool,
        storage,
        mqtt,
        events_tx,
    };

    let app = build_router(state);
    tracing::info!(%addr, "PrintQueue server listening");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

//! Future v2+ extension seam for launching CAD/slicing prototype sessions
//! from an Idea item — either via the local Antigravity `conversations` API
//! or a hosted multi-tenant Agent Substrate runtime.
//!
//! v1 persists `external_session_id` and `external_session_provider` on
//! `print_items` so sessions can be linked back to queue items cleanly without
//! changing the core data model.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrototypeSessionRequest {
    pub item_id: String,
    pub title: String,
    pub notes: String,
    pub preferred_materials: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrototypeSessionHandle {
    pub provider: String,
    pub session_id: String,
    pub url: Option<String>,
}

#[allow(dead_code)]
pub trait PrototypeSessionProvider: Send + Sync {
    fn provider_name(&self) -> &'static str;
    fn create_session(
        &self,
        req: PrototypeSessionRequest,
    ) -> anyhow::Result<PrototypeSessionHandle>;
}

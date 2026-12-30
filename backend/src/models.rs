use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ItemStage {
    Idea,
    Ready,
    Printing,
    Done,
}

impl ItemStage {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Idea => "idea",
            Self::Ready => "ready",
            Self::Printing => "printing",
            Self::Done => "done",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "idea" => Some(Self::Idea),
            "ready" => Some(Self::Ready),
            "printing" => Some(Self::Printing),
            "done" => Some(Self::Done),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ItemPriority {
    Low,
    Normal,
    High,
}

impl ItemPriority {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Normal => "normal",
            Self::High => "high",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "low" => Some(Self::Low),
            "normal" => Some(Self::Normal),
            "high" => Some(Self::High),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AmsTray {
    pub slot_label: String,
    pub ams_id: Option<u8>,
    pub tray_id: u8,
    pub is_external: bool,
    pub material: String,
    pub color_hex: Option<String>,
    pub remain_pct: Option<i32>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterLiveState {
    pub printer_id: String,
    pub online: bool,
    pub last_seen_at: Option<String>,
    pub gcode_state: Option<String>,
    pub mc_percent: Option<i32>,
    pub mc_remaining_time: Option<i32>,
    pub layer_num: Option<i32>,
    pub total_layer_num: Option<i32>,
    pub subtask_name: Option<String>,
    pub gcode_file: Option<String>,
    pub nozzle_temper: Option<f64>,
    pub nozzle_target_temper: Option<f64>,
    pub bed_temper: Option<f64>,
    pub bed_target_temper: Option<f64>,
    pub chamber_temper: Option<f64>,
    pub cooling_fan_pct: Option<i32>,
    pub aux_fan_pct: Option<i32>,
    pub chamber_fan_pct: Option<i32>,
    pub speed_level: Option<i32>,
    pub nozzle_diameter: Option<String>,
    pub nozzle_type: Option<String>,
    pub wifi_signal: Option<String>,
    pub ams_humidity: Option<i32>,
    pub ams_humidity_raw: Option<i32>,
    pub ams_temp: Option<f64>,
    pub active_tray_id: Option<String>,
    pub hms_alerts: Vec<String>,
    pub ams_trays: Vec<AmsTray>,
    pub external_spool: Option<AmsTray>,
    pub last_error: Option<String>,
}

impl PrinterLiveState {
    pub fn offline(printer_id: String) -> Self {
        Self {
            printer_id,
            online: false,
            last_seen_at: None,
            gcode_state: None,
            mc_percent: None,
            mc_remaining_time: None,
            layer_num: None,
            total_layer_num: None,
            subtask_name: None,
            gcode_file: None,
            nozzle_temper: None,
            nozzle_target_temper: None,
            bed_temper: None,
            bed_target_temper: None,
            chamber_temper: None,
            cooling_fan_pct: None,
            aux_fan_pct: None,
            chamber_fan_pct: None,
            speed_level: None,
            nozzle_diameter: None,
            nozzle_type: None,
            wifi_signal: None,
            ams_humidity: None,
            ams_humidity_raw: None,
            ams_temp: None,
            active_tray_id: None,
            hms_alerts: Vec::new(),
            ams_trays: Vec::new(),
            external_spool: None,
            last_error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterRecord {
    pub id: String,
    pub name: String,
    pub model: String,
    pub serial: String,
    pub lan_ip: String,
    pub access_code: String,
    pub enabled: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterResponse {
    pub id: String,
    pub name: String,
    pub model: String,
    pub serial: String,
    pub lan_ip: String,
    pub has_access_code: bool,
    pub enabled: bool,
    pub created_at: String,
    pub updated_at: String,
    pub live: Option<PrinterLiveState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemFileResponse {
    pub id: String,
    pub item_id: String,
    pub original_filename: String,
    pub file_type: String,
    pub file_size_bytes: i64,
    pub is_sliced: bool,
    pub parsed_metadata: Option<serde_json::Value>,
    pub download_url: String,
    pub created_at: String,
    pub pruned_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemPlateResponse {
    pub id: String,
    pub item_id: String,
    pub file_id: String,
    pub plate_index: i64,
    pub name: String,
    pub thumbnail_url: Option<String>,
    pub estimated_print_seconds: Option<i64>,
    pub filament_grams: Option<f64>,
    pub quantity_target: i64,
    pub quantity_printed: i64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemFilamentResponse {
    pub id: String,
    pub item_id: String,
    pub plate_id: Option<String>,
    pub material: String,
    pub color_hex: Option<String>,
    pub color_name: Option<String>,
    pub grams: Option<f64>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MatchKind {
    Exact,
    MaterialOnly,
    Missing,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchedFilamentSlot {
    pub filament_id: Option<String>,
    pub material: String,
    pub color_hex: Option<String>,
    pub match_kind: MatchKind,
    pub slot_label: Option<String>,
    pub matched_color_hex: Option<String>,
    pub delta_e: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AmsReadiness {
    ReadyExact,
    ReadyMaterial,
    SwapNeeded,
    Unspecified,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AmsMatchSummary {
    pub status: AmsReadiness,
    pub matched_slots: Vec<MatchedFilamentSlot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrintItemResponse {
    pub id: String,
    pub title: String,
    pub notes: String,
    pub stage: String,
    pub position: f64,
    pub priority: String,
    pub source_url: Option<String>,
    pub source_site: Option<String>,
    pub thumbnail_url: Option<String>,
    pub quantity_target: i64,
    pub quantity_printed: i64,
    pub printer_id: Option<String>,
    pub tags: Vec<String>,
    pub estimated_print_seconds: Option<i64>,
    pub external_session_id: Option<String>,
    pub external_session_provider: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub completed_at: Option<String>,
    pub archived_at: Option<String>,
    pub blobs_pruned_at: Option<String>,
    pub files: Vec<ItemFileResponse>,
    pub plates: Vec<ItemPlateResponse>,
    pub filaments: Vec<ItemFilamentResponse>,
    pub ams_match: AmsMatchSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilamentInput {
    pub material: String,
    pub color_hex: Option<String>,
    pub color_name: Option<String>,
    pub grams: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateItemRequest {
    pub title: String,
    #[serde(default)]
    pub notes: String,
    pub stage: Option<String>,
    pub priority: Option<String>,
    pub source_url: Option<String>,
    pub source_site: Option<String>,
    pub thumbnail_url: Option<String>,
    pub quantity_target: Option<i64>,
    pub printer_id: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub estimated_print_seconds: Option<i64>,
    #[serde(default)]
    pub filaments: Vec<FilamentInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateItemRequest {
    pub title: Option<String>,
    pub notes: Option<String>,
    pub stage: Option<String>,
    pub position: Option<f64>,
    pub priority: Option<String>,
    pub source_url: Option<String>,
    pub source_site: Option<String>,
    pub quantity_target: Option<i64>,
    pub quantity_printed: Option<i64>,
    pub printer_id: Option<String>,
    pub tags: Option<Vec<String>>,
    pub estimated_print_seconds: Option<i64>,
    pub filaments: Option<Vec<FilamentInput>>,
    pub external_session_id: Option<String>,
    pub external_session_provider: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReorderItemRequest {
    pub item_id: String,
    pub stage: String,
    pub position: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdatePlateRequest {
    pub status: Option<String>,
    pub quantity_target: Option<i64>,
    pub quantity_printed: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatePrinterRequest {
    pub name: String,
    pub model: Option<String>,
    pub serial: String,
    pub lan_ip: String,
    pub access_code: String,
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdatePrinterRequest {
    pub name: Option<String>,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub lan_ip: Option<String>,
    pub access_code: Option<String>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerEvent {
    Snapshot { printers: Vec<PrinterLiveState> },
    PrinterState { state: Box<PrinterLiveState> },
    QueueUpdated { reason: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StudioLinkResponse {
    pub studio_url: String,
    pub studio_url_mac: String,
    pub download_url: Option<String>,
    pub filename: Option<String>,
    pub expires_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArchivedFilter {
    #[default]
    Exclude,
    Only,
    Include,
}

impl ArchivedFilter {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "exclude" => Some(Self::Exclude),
            "only" => Some(Self::Only),
            "include" => Some(Self::Include),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ListItemsQuery {
    pub archived: ArchivedFilter,
    pub q: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    pub disable_default_limit: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadUrlResponse {
    pub item_id: String,
    pub file_name: String,
    pub upload_url: String,
    pub method: String,
    pub accepted_methods: Vec<String>,
    pub max_upload_bytes: usize,
    pub expires_at: i64,
}

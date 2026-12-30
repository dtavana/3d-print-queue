export type ItemStage = 'idea' | 'ready' | 'printing' | 'done'
export type ItemPriority = 'low' | 'normal' | 'high'
export type AmsReadiness = 'ready_exact' | 'ready_material' | 'swap_needed' | 'unspecified'
export type MatchKind = 'exact' | 'material_only' | 'missing'

export interface AmsTray {
  slot_label: string
  ams_id: number | null
  tray_id: number
  is_external: boolean
  material: string
  color_hex: string | null
  remain_pct: number | null
  name: string | null
}

export interface PrinterLiveState {
  printer_id: string
  online: boolean
  last_seen_at: string | null
  gcode_state: string | null
  mc_percent: number | null
  mc_remaining_time: number | null
  layer_num: number | null
  total_layer_num: number | null
  subtask_name: string | null
  gcode_file: string | null
  nozzle_temper: number | null
  nozzle_target_temper: number | null
  bed_temper: number | null
  bed_target_temper: number | null
  chamber_temper: number | null
  cooling_fan_pct: number | null
  aux_fan_pct: number | null
  chamber_fan_pct: number | null
  speed_level: number | null
  nozzle_diameter: string | null
  nozzle_type: string | null
  wifi_signal: string | null
  ams_humidity: number | null
  ams_humidity_raw?: number | null
  ams_temp: number | null
  active_tray_id: string | null
  hms_alerts: string[]
  ams_trays: AmsTray[]
  external_spool: AmsTray | null
  last_error: string | null
}

export interface Printer {
  id: string
  name: string
  model: string
  serial: string
  lan_ip: string
  has_access_code: boolean
  enabled: boolean
  created_at: string
  updated_at: string
  live: PrinterLiveState | null
}

export interface ItemFile {
  id: string
  item_id: string
  original_filename: string
  file_type: '3mf' | 'stl' | 'step' | 'image'
  file_size_bytes: number
  is_sliced: boolean
  parsed_metadata: unknown
  download_url: string
  created_at: string
  pruned_at?: string | null
}

export interface ItemPlate {
  id: string
  item_id: string
  file_id: string
  plate_index: number
  name: string
  thumbnail_url: string | null
  estimated_print_seconds: number | null
  filament_grams: number | null
  quantity_target: number
  quantity_printed: number
  status: 'pending' | 'printing' | 'done'
}

export interface ItemFilament {
  id: string
  item_id: string
  plate_id: string | null
  material: string
  color_hex: string | null
  color_name: string | null
  grams: number | null
  source: '3mf' | 'manual'
}

export interface MatchedFilamentSlot {
  filament_id: string | null
  material: string
  color_hex: string | null
  match_kind: MatchKind
  slot_label: string | null
  matched_color_hex: string | null
  delta_e: number | null
}

export interface AmsMatchSummary {
  status: AmsReadiness
  matched_slots: MatchedFilamentSlot[]
}

export interface PrintItem {
  id: string
  title: string
  notes: string
  stage: ItemStage
  position: number
  priority: ItemPriority
  source_url: string | null
  source_site: string | null
  thumbnail_url: string | null
  quantity_target: number
  quantity_printed: number
  printer_id: string | null
  tags: string[]
  estimated_print_seconds: number | null
  external_session_id: string | null
  external_session_provider: string | null
  created_at: string
  updated_at: string
  completed_at: string | null
  archived_at?: string | null
  blobs_pruned_at?: string | null
  files: ItemFile[]
  plates: ItemPlate[]
  filaments: ItemFilament[]
  ams_match: AmsMatchSummary
}

export interface ScrapedMetadata {
  url: string
  site: string
  title: string | null
  description: string | null
  image_url: string | null
}

export interface StudioLinkResponse {
  studio_url: string
  studio_url_mac?: string
  download_url: string | null
  filename: string | null
  expires_at: number | null
}

export interface FilamentInput {
  material: string
  color_hex?: string | null
  color_name?: string | null
  grams?: number | null
}

export interface CreateItemInput {
  title: string
  notes?: string
  stage?: ItemStage
  priority?: ItemPriority
  source_url?: string | null
  source_site?: string | null
  thumbnail_url?: string | null
  quantity_target?: number
  printer_id?: string | null
  tags?: string[]
  estimated_print_seconds?: number | null
  filaments?: FilamentInput[]
}

export type ServerEvent =
  | { type: 'snapshot'; printers: PrinterLiveState[] }
  | { type: 'printer_state'; state: PrinterLiveState }
  | { type: 'queue_updated'; reason: string }

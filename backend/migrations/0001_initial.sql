CREATE TABLE IF NOT EXISTS printers (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    model TEXT NOT NULL DEFAULT 'P2S',
    serial TEXT NOT NULL,
    lan_ip TEXT NOT NULL,
    access_code TEXT NOT NULL,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS print_items (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    notes TEXT NOT NULL DEFAULT '',
    stage TEXT NOT NULL DEFAULT 'idea' CHECK (stage IN ('idea', 'ready', 'printing', 'done')),
    position DOUBLE PRECISION NOT NULL DEFAULT 0,
    priority TEXT NOT NULL DEFAULT 'normal' CHECK (priority IN ('low', 'normal', 'high')),
    source_url TEXT,
    source_site TEXT,
    thumbnail_path TEXT,
    quantity_target BIGINT NOT NULL DEFAULT 1,
    quantity_printed BIGINT NOT NULL DEFAULT 0,
    printer_id TEXT REFERENCES printers(id) ON DELETE SET NULL,
    tags_json TEXT NOT NULL DEFAULT '[]',
    estimated_print_seconds BIGINT,
    external_session_id TEXT,
    external_session_provider TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    completed_at TEXT
);

CREATE INDEX IF NOT EXISTS idx_print_items_stage_position ON print_items(stage, position);
CREATE INDEX IF NOT EXISTS idx_print_items_printer ON print_items(printer_id);

CREATE TABLE IF NOT EXISTS item_files (
    id TEXT PRIMARY KEY,
    item_id TEXT NOT NULL REFERENCES print_items(id) ON DELETE CASCADE,
    original_filename TEXT NOT NULL,
    stored_path TEXT NOT NULL,
    file_type TEXT NOT NULL CHECK (file_type IN ('3mf', 'stl', 'step', 'image')),
    file_size_bytes BIGINT NOT NULL,
    is_sliced BOOLEAN NOT NULL DEFAULT FALSE,
    parsed_metadata_json TEXT,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_item_files_item ON item_files(item_id);

CREATE TABLE IF NOT EXISTS item_plates (
    id TEXT PRIMARY KEY,
    item_id TEXT NOT NULL REFERENCES print_items(id) ON DELETE CASCADE,
    file_id TEXT NOT NULL REFERENCES item_files(id) ON DELETE CASCADE,
    plate_index BIGINT NOT NULL,
    name TEXT NOT NULL,
    thumbnail_path TEXT,
    estimated_print_seconds BIGINT,
    filament_grams DOUBLE PRECISION,
    quantity_target BIGINT NOT NULL DEFAULT 1,
    quantity_printed BIGINT NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'printing', 'done'))
);

CREATE INDEX IF NOT EXISTS idx_item_plates_item ON item_plates(item_id);
CREATE INDEX IF NOT EXISTS idx_item_plates_file ON item_plates(file_id);

CREATE TABLE IF NOT EXISTS item_filaments (
    id TEXT PRIMARY KEY,
    item_id TEXT NOT NULL REFERENCES print_items(id) ON DELETE CASCADE,
    plate_id TEXT REFERENCES item_plates(id) ON DELETE CASCADE,
    material TEXT NOT NULL,
    color_hex TEXT,
    color_name TEXT,
    grams DOUBLE PRECISION,
    source TEXT NOT NULL DEFAULT 'manual' CHECK (source IN ('3mf', 'manual'))
);

CREATE INDEX IF NOT EXISTS idx_item_filaments_item ON item_filaments(item_id);
CREATE INDEX IF NOT EXISTS idx_item_filaments_plate ON item_filaments(plate_id);

CREATE TABLE IF NOT EXISTS print_history (
    id TEXT PRIMARY KEY,
    item_id TEXT REFERENCES print_items(id) ON DELETE SET NULL,
    plate_id TEXT REFERENCES item_plates(id) ON DELETE SET NULL,
    printer_id TEXT REFERENCES printers(id) ON DELETE SET NULL,
    gcode_file_name TEXT,
    started_at TEXT NOT NULL,
    finished_at TEXT,
    outcome TEXT NOT NULL CHECK (outcome IN ('completed', 'failed', 'cancelled'))
);

CREATE INDEX IF NOT EXISTS idx_print_history_item ON print_history(item_id);
CREATE INDEX IF NOT EXISTS idx_print_history_printer ON print_history(printer_id);

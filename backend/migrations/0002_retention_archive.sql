ALTER TABLE print_items ADD COLUMN IF NOT EXISTS archived_at TEXT;
ALTER TABLE print_items ADD COLUMN IF NOT EXISTS blobs_pruned_at TEXT;
ALTER TABLE item_files ADD COLUMN IF NOT EXISTS pruned_at TEXT;

CREATE INDEX IF NOT EXISTS idx_print_items_archived_at ON print_items(archived_at);
CREATE INDEX IF NOT EXISTS idx_print_items_stage_archived ON print_items(stage, archived_at);

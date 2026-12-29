import { useState } from 'react'
import {
  Box,
  CheckCircle2,
  Circle,
  Clock,
  Download,
  ExternalLink,
  Layers,
  Minus,
  Plus,
  Trash2,
  Upload,
} from 'lucide-react'
import { api } from '@/lib/api'
import { formatAmsBadgeLabel, formatBytes, formatDuration, STAGES } from '@/lib/ams'
import type { ItemStage, PrintItem } from '@/lib/types'
import { Badge } from './ui/badge'
import { Button } from './ui/button'
import { Dialog, DialogTitle, SheetContent } from './ui/dialog'
import { Textarea } from './ui/input'

interface ItemDetailSheetProps {
  item: PrintItem | null
  open: boolean
  onOpenChange: (open: boolean) => void
  onUpdated: (item: PrintItem) => void
  onDeleted: (itemId: string) => void
}

export function ItemDetailSheet({
  item,
  open,
  onOpenChange,
  onUpdated,
  onDeleted,
}: ItemDetailSheetProps) {
  const [notesDraft, setNotesDraft] = useState('')
  const [editingNotes, setEditingNotes] = useState(false)
  const [uploading, setUploading] = useState(false)
  const [studioStatus, setStudioStatus] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  if (!item) return null

  const amsLabel = formatAmsBadgeLabel(item.ams_match)
  const latestFile = item.files[0]
  const canOpenStudio = item.files.some((f) => f.file_type === '3mf') || Boolean(item.source_url)

  const handleOpenStudio = async () => {
    setError(null)
    setStudioStatus(null)
    try {
      const link = await api.createStudioLink(item.id)
      window.location.href = link.studio_url
      setStudioStatus('Launched Bambu Studio handoff link. Use Download below if blocked.')
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Could not build Bambu Studio link')
    }
  }

  const handleStageChange = async (stage: ItemStage) => {
    try {
      const updated = await api.updateItem(item.id, { stage })
      onUpdated(updated)
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to update stage')
    }
  }

  const handleQuantityChange = async (deltaPrinted: number, deltaTarget = 0) => {
    const nextPrinted = Math.max(0, item.quantity_printed + deltaPrinted)
    const nextTarget = Math.max(1, item.quantity_target + deltaTarget)
    try {
      const updated = await api.updateItem(item.id, {
        quantity_printed: nextPrinted,
        quantity_target: nextTarget,
        ...(nextPrinted >= nextTarget && item.stage !== 'done' ? { stage: 'done' } : {}),
      })
      onUpdated(updated)
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to update quantity')
    }
  }

  const handleTogglePlate = async (plateId: string, currentStatus: string) => {
    const next = currentStatus === 'done' ? 'pending' : 'done'
    try {
      const updated = await api.updatePlate(item.id, plateId, {
        status: next,
        quantity_printed: next === 'done' ? 1 : 0,
      })
      onUpdated(updated)
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to update plate')
    }
  }

  const handleUpload = async (file: File) => {
    setUploading(true)
    setError(null)
    try {
      const updated = await api.uploadFile(item.id, file)
      onUpdated(updated)
    } catch (e) {
      setError(e instanceof Error ? e.message : 'File upload failed')
    } finally {
      setUploading(false)
    }
  }

  const handleSaveNotes = async () => {
    try {
      const updated = await api.updateItem(item.id, { notes: notesDraft })
      onUpdated(updated)
      setEditingNotes(false)
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to save notes')
    }
  }

  const handleDelete = async () => {
    try {
      await api.deleteItem(item.id)
      onDeleted(item.id)
      onOpenChange(false)
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to delete item')
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <SheetContent>
        <div className="flex-1 overflow-y-auto p-5 space-y-5">
          <div className="pr-8 space-y-2">
            <div className="flex flex-wrap items-center gap-2">
              {amsLabel && (
                <Badge
                  variant={
                    item.ams_match.status === 'ready_exact'
                      ? 'success'
                      : item.ams_match.status === 'ready_material'
                        ? 'info'
                        : 'warning'
                  }
                >
                  {amsLabel}
                </Badge>
              )}
              {formatDuration(item.estimated_print_seconds) && (
                <Badge variant="outline">
                  <Clock className="h-3 w-3" /> {formatDuration(item.estimated_print_seconds)}
                </Badge>
              )}
            </div>
            <DialogTitle className="text-xl font-semibold leading-tight text-zinc-100">
              {item.title}
            </DialogTitle>
          </div>

          {item.thumbnail_url && (
            <div className="overflow-hidden rounded-xl border border-zinc-800 bg-zinc-900">
              <img
                src={item.thumbnail_url}
                alt={item.title}
                className="max-h-60 w-full object-contain"
              />
            </div>
          )}

          {/* Actions */}
          <div className="flex flex-wrap gap-2">
            <Button
              onClick={handleOpenStudio}
              disabled={!canOpenStudio}
              className="flex-1 min-w-[180px]"
            >
              <Box className="h-4 w-4" />
              Open in Bambu Studio
            </Button>
            {latestFile && (
              <Button variant="secondary" asChild>
                <a href={latestFile.download_url}>
                  <Download className="h-4 w-4" />
                  Download
                </a>
              </Button>
            )}
            {item.source_url && (
              <Button variant="outline" asChild>
                <a href={item.source_url} target="_blank" rel="noreferrer">
                  <ExternalLink className="h-4 w-4" />
                  Source
                </a>
              </Button>
            )}
          </div>

          {studioStatus && (
            <div className="rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-300">
              {studioStatus}
            </div>
          )}
          {error && (
            <div className="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-300">
              {error}
            </div>
          )}

          {/* Stage & Quantity */}
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-3 space-y-1.5">
              <div className="text-[11px] font-medium uppercase tracking-wide text-zinc-500">
                Stage
              </div>
              <select
                value={item.stage}
                onChange={(e) => handleStageChange(e.target.value as ItemStage)}
                className="h-9 w-full rounded-lg border border-zinc-800 bg-zinc-950 px-2.5 text-sm text-zinc-100"
              >
                {STAGES.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.label}
                  </option>
                ))}
              </select>
            </div>

            <div className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-3 space-y-1.5">
              <div className="text-[11px] font-medium uppercase tracking-wide text-zinc-500">
                Printed / Target
              </div>
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-1">
                  <Button
                    variant="outline"
                    size="icon"
                    className="h-8 w-8"
                    onClick={() => handleQuantityChange(-1)}
                  >
                    <Minus className="h-3.5 w-3.5" />
                  </Button>
                  <span className="min-w-[2.5rem] text-center text-sm font-semibold">
                    {item.quantity_printed}
                  </span>
                  <Button
                    variant="outline"
                    size="icon"
                    className="h-8 w-8"
                    onClick={() => handleQuantityChange(1)}
                  >
                    <Plus className="h-3.5 w-3.5" />
                  </Button>
                </div>
                <span className="text-zinc-500 text-xs">of {item.quantity_target}</span>
                <div className="flex items-center gap-1">
                  <Button
                    variant="ghost"
                    size="sm"
                    className="h-8 px-2 text-xs"
                    onClick={() => handleQuantityChange(0, -1)}
                  >
                    -1
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    className="h-8 px-2 text-xs"
                    onClick={() => handleQuantityChange(0, 1)}
                  >
                    +1
                  </Button>
                </div>
              </div>
            </div>
          </div>

          {/* Notes */}
          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <h3 className="text-xs font-medium uppercase tracking-wide text-zinc-500">Notes</h3>
              {!editingNotes && (
                <button
                  type="button"
                  className="text-xs text-emerald-400 hover:text-emerald-300 cursor-pointer"
                  onClick={() => {
                    setNotesDraft(item.notes)
                    setEditingNotes(true)
                  }}
                >
                  Edit
                </button>
              )}
            </div>
            {editingNotes ? (
              <div className="space-y-2">
                <Textarea value={notesDraft} onChange={(e) => setNotesDraft(e.target.value)} />
                <div className="flex justify-end gap-2">
                  <Button variant="ghost" size="sm" onClick={() => setEditingNotes(false)}>
                    Cancel
                  </Button>
                  <Button size="sm" onClick={handleSaveNotes}>
                    Save
                  </Button>
                </div>
              </div>
            ) : (
              <p className="rounded-xl border border-zinc-800/80 bg-zinc-900/40 p-3 text-sm text-zinc-300 whitespace-pre-wrap">
                {item.notes || 'No notes yet.'}
              </p>
            )}
          </div>

          {/* Filaments & Live AMS Mapping */}
          {item.ams_match.matched_slots.length > 0 && (
            <div className="space-y-2">
              <h3 className="text-xs font-medium uppercase tracking-wide text-zinc-500">
                Filaments & Live AMS Match
              </h3>
              <div className="space-y-1.5">
                {item.ams_match.matched_slots.map((slot, idx) => (
                  <div
                    key={`${slot.filament_id ?? idx}`}
                    className="flex items-center justify-between rounded-lg border border-zinc-800 bg-zinc-900/50 px-3 py-2 text-xs"
                  >
                    <div className="flex items-center gap-2">
                      <span
                        className="h-3 w-3 rounded-full border border-white/25"
                        style={{ backgroundColor: slot.color_hex ?? '#52525b' }}
                      />
                      <span className="font-medium text-zinc-200">{slot.material}</span>
                      {slot.color_hex && <span className="text-zinc-500">{slot.color_hex}</span>}
                    </div>
                    {slot.match_kind === 'exact' ? (
                      <Badge variant="success">{slot.slot_label}</Badge>
                    ) : slot.match_kind === 'material_only' ? (
                      <Badge variant="info">{slot.slot_label} (diff color)</Badge>
                    ) : (
                      <Badge variant="warning">Not loaded</Badge>
                    )}
                  </div>
                ))}
              </div>
            </div>
          )}

          {/* Plates */}
          {item.plates.length > 0 && (
            <div className="space-y-2">
              <h3 className="flex items-center gap-1.5 text-xs font-medium uppercase tracking-wide text-zinc-500">
                <Layers className="h-3.5 w-3.5" /> Plates ({item.plates.length})
              </h3>
              <div className="space-y-2">
                {item.plates.map((plate) => (
                  <div
                    key={plate.id}
                    className="flex items-center gap-3 rounded-xl border border-zinc-800 bg-zinc-900/50 p-2.5"
                  >
                    <button
                      type="button"
                      onClick={() => handleTogglePlate(plate.id, plate.status)}
                      className="text-zinc-400 hover:text-emerald-400 cursor-pointer shrink-0"
                    >
                      {plate.status === 'done' ? (
                        <CheckCircle2 className="h-5 w-5 text-emerald-400" />
                      ) : (
                        <Circle className="h-5 w-5" />
                      )}
                    </button>
                    {plate.thumbnail_url && (
                      <img
                        src={plate.thumbnail_url}
                        alt={plate.name}
                        className="h-11 w-11 rounded-md border border-zinc-800 bg-zinc-950 object-contain shrink-0"
                      />
                    )}
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-sm font-medium text-zinc-200">{plate.name}</p>
                      <p className="text-xs text-zinc-500">
                        Plate {plate.plate_index}
                        {formatDuration(plate.estimated_print_seconds)
                          ? ` · ${formatDuration(plate.estimated_print_seconds)}`
                          : ''}
                        {plate.filament_grams ? ` · ${plate.filament_grams.toFixed(1)}g` : ''}
                      </p>
                    </div>
                  </div>
                ))}
              </div>
            </div>
          )}

          {/* Attached Files */}
          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <h3 className="text-xs font-medium uppercase tracking-wide text-zinc-500">
                Files ({item.files.length})
              </h3>
              <label className="inline-flex items-center gap-1.5 text-xs text-emerald-400 hover:text-emerald-300 cursor-pointer">
                <Upload className="h-3.5 w-3.5" />
                {uploading ? 'Uploading...' : 'Attach .3mf / .stl'}
                <input
                  type="file"
                  accept=".3mf,.stl,.step,.stp,image/png,image/jpeg,image/webp"
                  className="hidden"
                  onChange={(e) => {
                    const f = e.target.files?.[0]
                    if (f) void handleUpload(f)
                  }}
                />
              </label>
            </div>
            {item.files.length === 0 ? (
              <p className="text-xs text-zinc-500">No files attached yet.</p>
            ) : (
              <div className="space-y-1.5">
                {item.files.map((f) => (
                  <div
                    key={f.id}
                    className="flex items-center justify-between rounded-lg border border-zinc-800 bg-zinc-900/50 px-3 py-2 text-xs"
                  >
                    <div className="min-w-0 pr-2">
                      <p className="truncate font-medium text-zinc-200">{f.original_filename}</p>
                      <p className="text-zinc-500">
                        .{f.file_type} · {formatBytes(f.file_size_bytes)}
                        {f.file_type === '3mf' ? (f.is_sliced ? ' · Sliced' : ' · Un-sliced') : ''}
                      </p>
                    </div>
                    <a
                      href={f.download_url}
                      className="text-emerald-400 hover:text-emerald-300 shrink-0"
                    >
                      Download
                    </a>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>

        <div className="flex items-center justify-between border-t border-zinc-800 bg-zinc-950 px-5 py-3">
          <Button variant="destructive" size="sm" onClick={handleDelete}>
            <Trash2 className="h-3.5 w-3.5" />
            Delete
          </Button>
          <Button variant="ghost" size="sm" onClick={() => onOpenChange(false)}>
            Close
          </Button>
        </div>
      </SheetContent>
    </Dialog>
  )
}

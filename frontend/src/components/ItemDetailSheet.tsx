import { useState } from 'react'
import {
  Archive,
  ArchiveRestore,
  Box,
  CheckCircle2,
  Circle,
  Clock,
  Download,
  ExternalLink,
  Layers,
  Minus,
  Plus,
  RotateCcw,
  Trash2,
  Upload,
} from 'lucide-react'
import { api } from '@/lib/api'
import { formatAmsBadgeLabel, formatBytes, formatDuration, STAGES } from '@/lib/ams'
import { selectStudioLink, type StudioScheme } from '@/lib/studio'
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
  const [studioLaunch, setStudioLaunch] = useState<{
    scheme: StudioScheme
    isMac: boolean
  } | null>(null)
  const [error, setError] = useState<string | null>(null)

  const resetKey = `${item?.id ?? ''}:${open}`
  const [prevResetKey, setPrevResetKey] = useState(resetKey)
  if (resetKey !== prevResetKey) {
    setPrevResetKey(resetKey)
    setStudioLaunch(null)
    setError(null)
  }

  if (!item) return null

  const amsLabel = formatAmsBadgeLabel(item.ams_match)
  const latestFile = item.files[0]
  const isArchived = Boolean(item.archived_at)
  const isPruned = Boolean(item.blobs_pruned_at)
  const hasNonPruned3mf = item.files.some((f) => f.file_type === '3mf' && !f.pruned_at)
  const canOpenStudio = hasNonPruned3mf || Boolean(item.source_url)
  const showItemThumbnail = Boolean(
    item.thumbnail_url &&
    (!isPruned ||
      item.thumbnail_url.startsWith('http://') ||
      item.thumbnail_url.startsWith('https://')),
  )

  const handleOpenStudio = async () => {
    setError(null)
    setStudioLaunch(null)
    try {
      const link = await api.createStudioLink(item.id)
      const target = selectStudioLink(link)
      setStudioLaunch({ scheme: target.scheme, isMac: target.isMac })
      window.location.href = target.url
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

  const handleArchive = async () => {
    setError(null)
    try {
      const updated = await api.archiveItem(item.id)
      onUpdated(updated)
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to archive item')
    }
  }

  const handleUnarchive = async () => {
    setError(null)
    try {
      const updated = await api.unarchiveItem(item.id)
      onUpdated(updated)
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to unarchive item')
    }
  }

  const handleReprint = async () => {
    setError(null)
    try {
      const updated = await api.reprintItem(item.id)
      onUpdated(updated)
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to reprint item')
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <SheetContent>
        <div className="flex-1 overflow-y-auto p-5 space-y-5">
          <div className="pr-8 space-y-2">
            <div className="flex flex-wrap items-center gap-2">
              {isArchived && <Badge variant="outline">Archived</Badge>}
              {isPruned && <Badge variant="warning">Files pruned</Badge>}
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
            <DialogTitle className="text-xl font-semibold leading-tight text-foreground">
              {item.title}
            </DialogTitle>
          </div>

          {showItemThumbnail && item.thumbnail_url && (
            <div className="overflow-hidden rounded-xl border border-border bg-muted">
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
            {latestFile && !latestFile.pruned_at && (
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
            {item.stage === 'done' && !isArchived && (
              <Button variant="outline" onClick={() => void handleArchive()}>
                <Archive className="h-4 w-4" />
                Archive
              </Button>
            )}
            {isArchived && (
              <>
                <Button variant="secondary" onClick={() => void handleUnarchive()}>
                  <ArchiveRestore className="h-4 w-4" />
                  Unarchive
                </Button>
                <Button variant="outline" onClick={() => void handleReprint()}>
                  <RotateCcw className="h-4 w-4" />
                  Reprint
                </Button>
              </>
            )}
          </div>

          {studioLaunch && (
            <div
              role="status"
              className="rounded-lg border border-success-border bg-success-surface px-3 py-2 text-xs text-success-foreground space-y-1.5"
            >
              <p className="font-medium">
                Sent to Bambu Studio via{' '}
                <code className="rounded bg-card px-1 py-0.5 font-mono text-[11px] text-foreground">
                  {studioLaunch.scheme}
                </code>
                {studioLaunch.scheme === 'bambustudioopen://' ? ' (macOS)' : ''}.
              </p>
              <details className="text-secondary-foreground">
                <summary className="cursor-pointer font-medium text-success-foreground hover:underline">
                  Nothing opened or download failed?
                </summary>
                <ul className="mt-1.5 list-disc space-y-1 pl-4 text-[11px] leading-relaxed text-secondary-foreground">
                  <li>
                    <strong className="text-foreground">OS scheme blocked or missing:</strong> Bambu
                    Studio may not be installed, the browser may have blocked the link, or another
                    slicer (e.g., OrcaSlicer) may own{' '}
                    <code className="rounded bg-card px-1 py-0.5 font-mono text-[10px] text-foreground">
                      {studioLaunch.scheme}
                    </code>
                    .
                  </li>
                  <li>
                    <strong className="text-foreground">Proxy auth (HTTP 401):</strong> Self-hosted
                    deployments behind an auth proxy must bypass auth for{' '}
                    <code className="rounded bg-card px-1 py-0.5 font-mono text-[10px] text-foreground">
                      /api/public/files/*/*
                    </code>{' '}
                    in Pangolin (or{' '}
                    <code className="rounded bg-card px-1 py-0.5 font-mono text-[10px] text-foreground">
                      /api/public/files/*
                    </code>{' '}
                    for prefix-based proxies) so Bambu Studio can fetch the expiring signed link
                    without browser cookies.
                  </li>
                  <li>
                    <strong className="text-foreground">Fallback:</strong> Use{' '}
                    <strong className="text-foreground">Download</strong> above and open the{' '}
                    <code className="rounded bg-card px-1 py-0.5 font-mono text-[10px] text-foreground">
                      .3mf
                    </code>{' '}
                    manually.
                  </li>
                </ul>
              </details>
            </div>
          )}
          {error && (
            <div className="rounded-lg border border-danger-border bg-danger-surface px-3 py-2 text-xs text-danger-foreground">
              {error}
            </div>
          )}

          {/* Stage & Quantity */}
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div className="rounded-xl border border-border bg-muted/50 p-3 space-y-1.5">
              <div className="text-[11px] font-medium uppercase tracking-wide text-muted-foreground">
                Stage
              </div>
              <select
                value={item.stage}
                onChange={(e) => handleStageChange(e.target.value as ItemStage)}
                className="h-9 w-full rounded-lg border border-border-strong bg-card px-2.5 text-sm text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/50"
              >
                {STAGES.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.label}
                  </option>
                ))}
              </select>
            </div>

            <div className="rounded-xl border border-border bg-muted/50 p-3 space-y-1.5">
              <div className="text-[11px] font-medium uppercase tracking-wide text-muted-foreground">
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
                <span className="text-muted-foreground text-xs">of {item.quantity_target}</span>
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
              <h3 className="text-xs font-medium uppercase tracking-wide text-muted-foreground">
                Notes
              </h3>
              {!editingNotes && (
                <button
                  type="button"
                  className="text-xs text-primary-text hover:underline cursor-pointer"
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
              <p className="rounded-xl border border-border/80 bg-muted/40 p-3 text-sm text-secondary-foreground whitespace-pre-wrap">
                {item.notes || 'No notes yet.'}
              </p>
            )}
          </div>

          {/* Filaments & Live AMS Mapping */}
          {item.ams_match.matched_slots.length > 0 && (
            <div className="space-y-2">
              <h3 className="text-xs font-medium uppercase tracking-wide text-muted-foreground">
                Filaments & Live AMS Match
              </h3>
              <div className="space-y-1.5">
                {item.ams_match.matched_slots.map((slot, idx) => (
                  <div
                    key={`${slot.filament_id ?? idx}`}
                    className="flex items-center justify-between rounded-lg border border-border bg-muted/50 px-3 py-2 text-xs"
                  >
                    <div className="flex items-center gap-2">
                      <span
                        className="h-3 w-3 rounded-full border border-swatch-border"
                        style={{ backgroundColor: slot.color_hex ?? '#52525b' }}
                      />
                      <span className="font-medium text-foreground">{slot.material}</span>
                      {slot.color_hex && (
                        <span className="text-muted-foreground">{slot.color_hex}</span>
                      )}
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
              <h3 className="flex items-center gap-1.5 text-xs font-medium uppercase tracking-wide text-muted-foreground">
                <Layers className="h-3.5 w-3.5" /> Plates ({item.plates.length})
              </h3>
              <div className="space-y-2">
                {item.plates.map((plate) => (
                  <div
                    key={plate.id}
                    className="flex items-center gap-3 rounded-xl border border-border bg-muted/50 p-2.5"
                  >
                    <button
                      type="button"
                      onClick={() => handleTogglePlate(plate.id, plate.status)}
                      className="text-muted-foreground hover:text-primary-text cursor-pointer shrink-0"
                    >
                      {plate.status === 'done' ? (
                        <CheckCircle2 className="h-5 w-5 text-primary-text" />
                      ) : (
                        <Circle className="h-5 w-5" />
                      )}
                    </button>
                    {plate.thumbnail_url &&
                      (!isPruned ||
                        plate.thumbnail_url.startsWith('http://') ||
                        plate.thumbnail_url.startsWith('https://')) && (
                        <img
                          src={plate.thumbnail_url}
                          alt={plate.name}
                          className="h-11 w-11 rounded-md border border-border bg-card object-contain shrink-0"
                        />
                      )}
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-sm font-medium text-foreground">{plate.name}</p>
                      <p className="text-xs text-muted-foreground">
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
              <h3 className="text-xs font-medium uppercase tracking-wide text-muted-foreground">
                Files ({item.files.length})
              </h3>
              <label className="inline-flex items-center gap-1.5 text-xs text-primary-text hover:underline cursor-pointer">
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
              <p className="text-xs text-muted-foreground">No files attached yet.</p>
            ) : (
              <div className="space-y-1.5">
                {item.files.map((f) => (
                  <div
                    key={f.id}
                    className="flex items-center justify-between rounded-lg border border-border bg-muted/50 px-3 py-2 text-xs"
                  >
                    <div className="min-w-0 pr-2">
                      <p className="truncate font-medium text-foreground">{f.original_filename}</p>
                      <p className="text-muted-foreground">
                        .{f.file_type} · {formatBytes(f.file_size_bytes)}
                        {f.file_type === '3mf' ? (f.is_sliced ? ' · Sliced' : ' · Un-sliced') : ''}
                      </p>
                    </div>
                    {f.pruned_at ? (
                      <span className="text-muted-foreground shrink-0">Pruned</span>
                    ) : (
                      <a
                        href={f.download_url}
                        className="text-primary-text hover:underline shrink-0"
                      >
                        Download
                      </a>
                    )}
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>

        <div className="flex items-center justify-between border-t border-border bg-card px-5 py-3">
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

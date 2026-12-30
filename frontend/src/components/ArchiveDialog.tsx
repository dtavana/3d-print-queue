import { useCallback, useEffect, useRef, useState } from 'react'
import { Archive, ArchiveRestore, Eye, RotateCcw, Search, Trash2 } from 'lucide-react'
import { api } from '@/lib/api'
import type { PrintItem } from '@/lib/types'
import { Badge } from './ui/badge'
import { Button } from './ui/button'
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from './ui/dialog'
import { Input } from './ui/input'

interface ArchiveDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  onSelectItem: (item: PrintItem) => void
  onUnarchived: (item: PrintItem) => void
  onReprinted: (item: PrintItem) => void
  onDeleted: (itemId: string) => void
}

function formatDateLabel(iso?: string | null): string | null {
  if (!iso) return null
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return null
  return new Intl.DateTimeFormat(undefined, {
    month: 'short',
    day: 'numeric',
    year: 'numeric',
  }).format(date)
}

function shouldShowThumbnail(item: PrintItem): boolean {
  if (!item.thumbnail_url) return false
  if (!item.blobs_pruned_at) return true
  return item.thumbnail_url.startsWith('http://') || item.thumbnail_url.startsWith('https://')
}

export function ArchiveDialog({
  open,
  onOpenChange,
  onSelectItem,
  onUnarchived,
  onReprinted,
  onDeleted,
}: ArchiveDialogProps) {
  const [items, setItems] = useState<PrintItem[]>([])
  const [searchQuery, setSearchQuery] = useState('')
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [busyId, setBusyId] = useState<string | null>(null)

  const fetchSeqRef = useRef(0)
  const latestFetchSeqRef = useRef(0)
  const latestAppliedSeqRef = useRef(0)
  const prevOpenRef = useRef(false)

  const fetchArchived = useCallback(async (q: string) => {
    const seq = ++fetchSeqRef.current
    latestFetchSeqRef.current = seq
    setLoading(true)
    setError(null)
    try {
      const trimmed = q.trim()
      const data = await api.listItems({
        archived: 'only',
        ...(trimmed ? { q: trimmed } : {}),
      })
      if (seq < latestAppliedSeqRef.current) return
      latestAppliedSeqRef.current = seq
      setItems(data)
    } catch (e) {
      if (seq < latestAppliedSeqRef.current) return
      latestAppliedSeqRef.current = seq
      setError(e instanceof Error ? e.message : 'Failed to load archived prints')
    } finally {
      if (seq === latestFetchSeqRef.current) {
        setLoading(false)
      }
    }
  }, [])

  useEffect(() => {
    if (!open) {
      prevOpenRef.current = false
      return
    }
    if (!prevOpenRef.current) {
      prevOpenRef.current = true
      void fetchArchived(searchQuery)
      return
    }
    const timer = window.setTimeout(() => {
      void fetchArchived(searchQuery)
    }, 250)
    return () => window.clearTimeout(timer)
  }, [open, searchQuery, fetchArchived])

  const handleUnarchive = async (item: PrintItem) => {
    setBusyId(item.id)
    setError(null)
    try {
      const updated = await api.unarchiveItem(item.id)
      latestAppliedSeqRef.current = ++fetchSeqRef.current
      setItems((prev) => prev.filter((i) => i.id !== item.id))
      onUnarchived(updated)
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to unarchive item')
    } finally {
      setBusyId(null)
    }
  }

  const handleReprint = async (item: PrintItem) => {
    setBusyId(item.id)
    setError(null)
    try {
      const updated = await api.reprintItem(item.id)
      latestAppliedSeqRef.current = ++fetchSeqRef.current
      setItems((prev) => prev.filter((i) => i.id !== item.id))
      onReprinted(updated)
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to reprint item')
    } finally {
      setBusyId(null)
    }
  }

  const handleDelete = async (item: PrintItem) => {
    setBusyId(item.id)
    setError(null)
    try {
      await api.deleteItem(item.id)
      latestAppliedSeqRef.current = ++fetchSeqRef.current
      setItems((prev) => prev.filter((i) => i.id !== item.id))
      onDeleted(item.id)
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to delete item')
    } finally {
      setBusyId(null)
    }
  }

  const trimmedQuery = searchQuery.trim()

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-3xl">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <Archive className="h-5 w-5 text-primary-text" />
            <span>Archived Prints</span>
          </DialogTitle>
          <DialogDescription>
            Completed prints archived manually or by retention policy. Unarchive to Done or reprint
            directly to Ready.
          </DialogDescription>
        </DialogHeader>

        <div className="space-y-4">
          <div className="relative">
            <Search
              aria-hidden="true"
              className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-subtle-foreground"
            />
            <Input
              type="search"
              aria-label="Search archived prints"
              placeholder="Search archived prints, materials, tags..."
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              className="pl-9"
            />
          </div>

          {error && (
            <div
              role="alert"
              className="rounded-lg border border-danger-border bg-danger-surface px-3 py-2 text-xs text-danger-foreground"
            >
              {error}
            </div>
          )}

          {loading && items.length === 0 ? (
            <div className="space-y-2.5" aria-busy="true">
              {[1, 2, 3].map((i) => (
                <div
                  key={i}
                  className="h-20 animate-pulse rounded-xl border border-border bg-muted/50"
                />
              ))}
            </div>
          ) : items.length === 0 ? (
            <div className="flex flex-col items-center justify-center rounded-xl border border-dashed border-border bg-muted/30 px-4 py-12 text-center">
              <Archive className="mb-2.5 h-8 w-8 text-muted-foreground" />
              <p className="text-sm font-medium text-foreground">
                {trimmedQuery
                  ? `No archived prints match "${trimmedQuery}"`
                  : 'No archived prints yet'}
              </p>
              <p className="mt-1 text-xs text-muted-foreground">
                {trimmedQuery
                  ? 'Try a different title, tag, or filament material.'
                  : 'Completed prints appear here after archiving.'}
              </p>
            </div>
          ) : (
            <ul
              aria-busy={loading}
              className={`space-y-2.5 transition-opacity ${loading ? 'opacity-70' : ''}`}
            >
              {items.map((item) => {
                const completedLabel = formatDateLabel(item.completed_at)
                const archivedLabel = formatDateLabel(item.archived_at)
                const materials = Array.from(new Set(item.filaments.map((f) => f.material)))
                const isBusy = busyId === item.id

                return (
                  <li
                    key={item.id}
                    className="flex flex-col gap-3 rounded-xl border border-border bg-muted/40 p-3 sm:flex-row sm:items-center sm:justify-between"
                  >
                    <div className="flex min-w-0 flex-1 items-start gap-3">
                      {shouldShowThumbnail(item) && item.thumbnail_url && (
                        <img
                          src={item.thumbnail_url}
                          alt={item.title}
                          className="h-14 w-14 shrink-0 rounded-lg border border-border bg-card object-cover"
                        />
                      )}
                      <div className="min-w-0 flex-1 space-y-1">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <h3 className="line-clamp-2 text-sm font-semibold text-foreground">
                            {item.title}
                          </h3>
                          {item.blobs_pruned_at && <Badge variant="warning">Files pruned</Badge>}
                        </div>

                        <div className="flex flex-wrap items-center gap-x-3 gap-y-0.5 text-[11px] text-muted-foreground">
                          {completedLabel && <span>Completed {completedLabel}</span>}
                          {archivedLabel && <span>Archived {archivedLabel}</span>}
                        </div>

                        {(materials.length > 0 || item.tags.length > 0) && (
                          <div className="flex flex-wrap items-center gap-1 pt-0.5">
                            {materials.slice(0, 3).map((mat) => (
                              <Badge key={mat} variant="default">
                                {mat}
                              </Badge>
                            ))}
                            {item.tags.slice(0, 3).map((tag) => (
                              <Badge key={tag} variant="outline">
                                #{tag}
                              </Badge>
                            ))}
                          </div>
                        )}
                      </div>
                    </div>

                    <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                      <Button
                        variant="secondary"
                        size="sm"
                        disabled={isBusy}
                        onClick={() => void handleUnarchive(item)}
                      >
                        <ArchiveRestore className="h-3.5 w-3.5" />
                        Unarchive
                      </Button>
                      <Button
                        variant="outline"
                        size="sm"
                        disabled={isBusy}
                        onClick={() => void handleReprint(item)}
                      >
                        <RotateCcw className="h-3.5 w-3.5" />
                        Reprint
                      </Button>
                      <Button
                        variant="ghost"
                        size="sm"
                        disabled={isBusy}
                        onClick={() => onSelectItem(item)}
                      >
                        <Eye className="h-3.5 w-3.5" />
                        Details
                      </Button>
                      <Button
                        variant="destructive"
                        size="sm"
                        disabled={isBusy}
                        onClick={() => void handleDelete(item)}
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                        Delete
                      </Button>
                    </div>
                  </li>
                )
              })}
            </ul>
          )}
        </div>
      </DialogContent>
    </Dialog>
  )
}

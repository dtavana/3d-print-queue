import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Archive, BookOpen, Box, LayoutGrid, List, Plus, Search, Sparkles } from 'lucide-react'
import { api, useLiveEvents } from './lib/api'
import { filterItems, parseShareParams, STAGES } from './lib/ams'
import { amsStateSignature, applyPendingMoves, type PendingMove } from './lib/queueSync'
import { useTheme } from './lib/theme'
import type { ItemStage, PrintItem, Printer, PrinterLiveState } from './lib/types'
import { PrinterStatusBar } from './components/PrinterStatusBar'
import { QueueBoard } from './components/QueueBoard'
import { PrintCard } from './components/PrintCard'
import { QuickCaptureDialog } from './components/QuickCaptureDialog'
import { ItemDetailSheet } from './components/ItemDetailSheet'
import { PrintersSettingsDialog } from './components/PrintersSettingsDialog'
import { DocsDialog } from './components/DocsDialog'
import { ArchiveDialog } from './components/ArchiveDialog'
import { ThemeToggle } from './components/ThemeToggle'
import { Button } from './components/ui/button'
import { Input } from './components/ui/input'
import { Switch } from './components/ui/controls'

export default function App() {
  const { preference, systemTheme, setPreference } = useTheme()
  const [items, setItems] = useState<PrintItem[]>([])
  const [printers, setPrinters] = useState<Printer[]>([])
  const [liveStates, setLiveStates] = useState<Record<string, PrinterLiveState>>({})
  const [loading, setLoading] = useState(true)
  const [loadError, setLoadError] = useState<string | null>(null)

  const [viewMode, setViewMode] = useState<'board' | 'list'>('board')
  const [query, setQuery] = useState('')
  const [stageFilter, setStageFilter] = useState<ItemStage | 'all'>('all')
  const [tagFilter, setTagFilter] = useState<string | null>(null)
  const [amsReadyOnly, setAmsReadyOnly] = useState(false)

  const [captureOpen, setCaptureOpen] = useState(false)
  const [sharePayload, setSharePayload] = useState<{
    url: string
    title: string
    notes: string
  } | null>(null)
  const [selectedItemId, setSelectedItemId] = useState<string | null>(null)
  const [selectedArchivedItem, setSelectedArchivedItem] = useState<PrintItem | null>(null)
  const [reopenArchiveOnDetailClose, setReopenArchiveOnDetailClose] = useState(false)
  const [archiveOpen, setArchiveOpen] = useState(false)
  const [settingsOpen, setSettingsOpen] = useState(false)
  const [docsOpen, setDocsOpen] = useState(false)

  const liveStatesRef = useRef<Record<string, PrinterLiveState>>({})
  const refreshSeqRef = useRef(0)
  const latestAppliedRefreshSeqRef = useRef(0)
  const pendingMovesRef = useRef<Map<string, PendingMove>>(new Map())
  const moveSeqRef = useRef(0)

  const refreshItems = useCallback(async () => {
    const seq = ++refreshSeqRef.current
    try {
      const data = await api.listItems()
      if (seq < latestAppliedRefreshSeqRef.current) return
      latestAppliedRefreshSeqRef.current = seq
      setItems(applyPendingMoves(data, pendingMovesRef.current))
      setLoadError(null)
    } catch (e) {
      setLoadError(e instanceof Error ? e.message : 'Failed to load queue')
    } finally {
      setLoading(false)
    }
  }, [])

  const refreshPrinters = useCallback(async () => {
    try {
      const data = await api.listPrinters()
      setPrinters(data)
      const next = { ...liveStatesRef.current }
      for (const p of data) {
        if (p.live) next[p.id] = p.live
      }
      liveStatesRef.current = next
      setLiveStates(next)
    } catch {
      // ignore background printer load failure
    }
  }, [])

  useEffect(() => {
    void refreshItems()
    void refreshPrinters()
  }, [refreshItems, refreshPrinters])

  // Handle PWA Web Share Target (/share?title=...&text=...&url=...)
  useEffect(() => {
    if (window.location.pathname === '/share') {
      const parsed = parseShareParams(window.location.search)
      if (parsed) {
        setSharePayload(parsed)
        setCaptureOpen(true)
      }
      window.history.replaceState({}, '', '/')
    }
  }, [])

  // Keyboard shortcut: 'N' opens Quick Capture
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return
      if (e.key === 'n' || e.key === 'N') {
        e.preventDefault()
        setCaptureOpen(true)
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [])

  useLiveEvents({
    onSnapshot: (list) => {
      const map: Record<string, PrinterLiveState> = {}
      for (const st of list) map[st.printer_id] = st
      liveStatesRef.current = map
      setLiveStates(map)
    },
    onPrinterState: (state) => {
      const prevSig = amsStateSignature(liveStatesRef.current[state.printer_id])
      const nextSig = amsStateSignature(state)
      liveStatesRef.current = { ...liveStatesRef.current, [state.printer_id]: state }
      setLiveStates((prev) => ({ ...prev, [state.printer_id]: state }))
      if (prevSig !== nextSig) {
        void refreshItems()
      }
    },
    onQueueUpdated: () => {
      void refreshItems()
    },
  })

  const allTags = useMemo(() => {
    const set = new Set<string>()
    for (const item of items) {
      for (const t of item.tags) set.add(t)
    }
    return Array.from(set).sort()
  }, [items])

  const filteredItems = useMemo(
    () =>
      filterItems(items, {
        query,
        stage: viewMode === 'board' ? 'all' : stageFilter,
        tag: tagFilter,
        amsReadyOnly,
      }),
    [items, query, stageFilter, tagFilter, amsReadyOnly, viewMode],
  )

  const selectedItem = useMemo(
    () => items.find((i) => i.id === selectedItemId) ?? selectedArchivedItem,
    [items, selectedItemId, selectedArchivedItem],
  )

  const upsertActiveItem = useCallback((item: PrintItem) => {
    latestAppliedRefreshSeqRef.current = ++refreshSeqRef.current
    setItems((prev) => {
      const exists = prev.some((i) => i.id === item.id)
      return exists ? prev.map((i) => (i.id === item.id ? item : i)) : [item, ...prev]
    })
  }, [])

  const removeActiveItem = useCallback((itemId: string) => {
    latestAppliedRefreshSeqRef.current = ++refreshSeqRef.current
    setItems((prev) => prev.filter((i) => i.id !== itemId))
  }, [])

  const queuedCount = useMemo(() => items.filter((i) => i.stage !== 'done').length, [items])
  const readyCount = useMemo(() => items.filter((i) => i.stage === 'ready').length, [items])

  const handleMoveItem = async (itemId: string, newStage: ItemStage, newPosition: number) => {
    const seq = ++moveSeqRef.current
    const now = new Date().toISOString()
    const pendingMove: PendingMove = {
      stage: newStage,
      position: newPosition,
      seq,
      updated_at: now,
      ...(newStage === 'done' ? { completed_at: now } : {}),
    }
    pendingMovesRef.current.set(itemId, pendingMove)
    setItems((prev) =>
      prev.map((i) =>
        i.id === itemId
          ? {
              ...i,
              stage: newStage,
              position: newPosition,
              updated_at: now,
              completed_at: newStage === 'done' ? now : i.completed_at,
            }
          : i,
      ),
    )
    try {
      await api.reorderItem(itemId, newStage, newPosition)
      if (pendingMovesRef.current.get(itemId)?.seq === seq) {
        pendingMovesRef.current.delete(itemId)
      }
    } catch {
      if (pendingMovesRef.current.get(itemId)?.seq === seq) {
        pendingMovesRef.current.delete(itemId)
      }
      void refreshItems()
    }
  }

  return (
    <div className="min-h-dvh bg-background text-foreground pb-20 sm:pb-8">
      {/* Top Navbar */}
      <header className="sticky top-0 z-30 border-b border-border/90 bg-header/90 backdrop-blur-md">
        <div className="mx-auto flex max-w-[1600px] items-center justify-between gap-3 px-4 py-3 sm:px-6">
          <div className="flex items-center gap-2.5">
            <div className="flex h-9 w-9 items-center justify-center rounded-xl bg-success-surface border border-success-border">
              <Box className="h-5 w-5 text-primary-text" />
            </div>
            <div>
              <h1 className="text-base font-semibold tracking-tight text-foreground leading-none">
                PrintQueue
              </h1>
              <p className="mt-0.5 text-[11px] text-muted-foreground">
                {queuedCount} queued · {readyCount} ready
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2">
            <div className="hidden sm:flex items-center rounded-lg border border-border bg-muted p-0.5">
              <button
                type="button"
                onClick={() => setViewMode('board')}
                className={`inline-flex items-center gap-1 rounded-md border px-2.5 py-1 text-xs font-medium cursor-pointer transition-colors ${
                  viewMode === 'board'
                    ? 'border-border bg-card text-foreground shadow-xs'
                    : 'border-transparent text-muted-foreground hover:text-foreground'
                }`}
              >
                <LayoutGrid className="h-3.5 w-3.5" /> Board
              </button>
              <button
                type="button"
                onClick={() => setViewMode('list')}
                className={`inline-flex items-center gap-1 rounded-md border px-2.5 py-1 text-xs font-medium cursor-pointer transition-colors ${
                  viewMode === 'list'
                    ? 'border-border bg-card text-foreground shadow-xs'
                    : 'border-transparent text-muted-foreground hover:text-foreground'
                }`}
              >
                <List className="h-3.5 w-3.5" /> List
              </button>
            </div>

            <ThemeToggle
              preference={preference}
              systemTheme={systemTheme}
              onChange={setPreference}
            />

            <Button
              variant="ghost"
              size="sm"
              onClick={() => setArchiveOpen(true)}
              aria-label="Open Archive"
            >
              <Archive className="h-4 w-4" />
              <span className="hidden sm:inline">Archive</span>
            </Button>

            <Button
              variant="ghost"
              size="sm"
              onClick={() => setDocsOpen(true)}
              aria-label="Open Docs"
            >
              <BookOpen className="h-4 w-4" />
              <span className="hidden sm:inline">Docs</span>
            </Button>

            <Button onClick={() => setCaptureOpen(true)} size="sm">
              <Plus className="h-4 w-4" />
              <span>Add Print</span>
            </Button>
          </div>
        </div>
      </header>

      {/* Live P2S & AMS Telemetry Bar */}
      <PrinterStatusBar
        printers={printers}
        liveStates={liveStates}
        onOpenSettings={() => setSettingsOpen(true)}
      />

      {/* Main Content */}
      <main className="mx-auto max-w-[1600px] px-4 py-5 sm:px-6 space-y-5">
        {/* Filter Bar */}
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-1 flex-wrap items-center gap-2 min-w-[240px]">
            <div className="relative flex-1 max-w-sm">
              <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-subtle-foreground" />
              <Input
                placeholder="Search prints, materials, tags..."
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                className="pl-9"
              />
            </div>

            {viewMode === 'list' && (
              <select
                value={stageFilter}
                onChange={(e) => setStageFilter(e.target.value as ItemStage | 'all')}
                className="h-9 rounded-lg border border-border-strong bg-muted px-3 text-xs text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/50"
              >
                <option value="all">All stages</option>
                {STAGES.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.label}
                  </option>
                ))}
              </select>
            )}

            {allTags.length > 0 && (
              <div className="flex flex-wrap items-center gap-1.5">
                {allTags.slice(0, 8).map((tag) => (
                  <button
                    key={tag}
                    type="button"
                    onClick={() => setTagFilter((prev) => (prev === tag ? null : tag))}
                    className={`rounded-full border px-2.5 py-1 text-[11px] font-medium transition-colors cursor-pointer ${
                      tagFilter === tag
                        ? 'border-success-border bg-success-surface text-success-foreground'
                        : 'border-border bg-card text-muted-foreground hover:border-border-strong hover:text-foreground'
                    }`}
                  >
                    #{tag}
                  </button>
                ))}
              </div>
            )}
          </div>

          <label className="inline-flex items-center gap-2.5 rounded-full border border-border bg-card px-3 py-1.5 text-xs font-medium text-secondary-foreground cursor-pointer">
            <Sparkles className="h-3.5 w-3.5 text-primary-text" />
            <span>AMS Ready Now</span>
            <Switch checked={amsReadyOnly} onCheckedChange={setAmsReadyOnly} />
          </label>
        </div>

        {loadError && (
          <div className="rounded-xl border border-danger-border bg-danger-surface p-4 text-sm text-danger-foreground">
            {loadError}
          </div>
        )}

        {loading ? (
          <div className="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-4">
            {[1, 2, 3, 4].map((i) => (
              <div
                key={i}
                className="h-64 animate-pulse rounded-2xl border border-border bg-column"
              />
            ))}
          </div>
        ) : items.length === 0 ? (
          <div className="flex flex-col items-center justify-center rounded-2xl border border-dashed border-border bg-column/60 px-6 py-20 text-center">
            <div className="mb-4 flex h-14 w-14 items-center justify-center rounded-2xl border border-border bg-card">
              <Box className="h-7 w-7 text-primary-text" />
            </div>
            <h2 className="text-lg font-semibold text-foreground">Queue empty</h2>
            <p className="mt-1 max-w-md text-sm text-muted-foreground">
              Add an idea, model URL, or .3mf/.stl/.step.
            </p>
            <Button className="mt-5" onClick={() => setCaptureOpen(true)}>
              <Plus className="h-4 w-4" /> Add print
            </Button>
          </div>
        ) : viewMode === 'board' ? (
          <QueueBoard
            items={filteredItems}
            onSelect={(item) => setSelectedItemId(item.id)}
            onMoveItem={handleMoveItem}
          />
        ) : (
          <div className="space-y-2">
            {filteredItems.map((item) => (
              <PrintCard
                key={item.id}
                item={item}
                compact
                onSelect={(it) => setSelectedItemId(it.id)}
              />
            ))}
          </div>
        )}
      </main>

      {/* Mobile Floating Action Button */}
      <button
        type="button"
        onClick={() => setCaptureOpen(true)}
        className="fixed bottom-5 right-5 z-40 flex h-14 w-14 items-center justify-center rounded-full bg-primary text-primary-foreground shadow-xl shadow-primary/20 sm:hidden active:scale-95 transition-transform cursor-pointer"
        aria-label="Add Print"
      >
        <Plus className="h-6 w-6" />
      </button>

      <QuickCaptureDialog
        open={captureOpen}
        onOpenChange={setCaptureOpen}
        initialShare={sharePayload}
        onCreated={(item) => {
          setItems((prev) => [item, ...prev])
          setSharePayload(null)
        }}
      />

      <ItemDetailSheet
        item={selectedItem}
        open={Boolean(selectedItem)}
        onOpenChange={(open) => {
          if (!open) {
            setSelectedItemId(null)
            setSelectedArchivedItem(null)
            if (reopenArchiveOnDetailClose) {
              setReopenArchiveOnDetailClose(false)
              setArchiveOpen(true)
            }
          }
        }}
        onUpdated={(updated) => {
          if (updated.archived_at) {
            removeActiveItem(updated.id)
            if (selectedItemId === updated.id) {
              setSelectedItemId(null)
            }
            if (selectedArchivedItem?.id === updated.id) {
              setSelectedArchivedItem(updated)
            }
          } else {
            upsertActiveItem(updated)
            if (selectedArchivedItem?.id === updated.id) {
              setSelectedArchivedItem(null)
              setSelectedItemId(updated.id)
            }
          }
        }}
        onDeleted={(id) => {
          removeActiveItem(id)
          if (selectedItemId === id) {
            setSelectedItemId(null)
          }
          if (selectedArchivedItem?.id === id) {
            setSelectedArchivedItem(null)
            if (reopenArchiveOnDetailClose) {
              setReopenArchiveOnDetailClose(false)
              setArchiveOpen(true)
            }
          }
        }}
      />

      <ArchiveDialog
        open={archiveOpen}
        onOpenChange={setArchiveOpen}
        onSelectItem={(item) => {
          setArchiveOpen(false)
          setReopenArchiveOnDetailClose(true)
          setSelectedArchivedItem(item)
        }}
        onUnarchived={(item) => {
          upsertActiveItem(item)
        }}
        onReprinted={(item) => {
          upsertActiveItem(item)
        }}
        onDeleted={(id) => {
          removeActiveItem(id)
        }}
      />

      <PrintersSettingsDialog
        open={settingsOpen}
        onOpenChange={setSettingsOpen}
        printers={printers}
        liveStates={liveStates}
        onRefresh={() => {
          void refreshPrinters()
        }}
      />

      <DocsDialog open={docsOpen} onOpenChange={setDocsOpen} />
    </div>
  )
}

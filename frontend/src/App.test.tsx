import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { ComponentProps } from 'react'
import { amsStateSignature, applyPendingMoves, type PendingMove } from './lib/queueSync'
import type { ItemStage, PrintItem, Printer, PrinterLiveState } from './lib/types'
import { api } from './lib/api'
import App from './App'
import type { QueueBoard as QueueBoardType } from './components/QueueBoard'

type MoveItemHandler = ComponentProps<typeof QueueBoardType>['onMoveItem']

let latestOnMoveItem: MoveItemHandler | null = null

vi.mock('./components/QueueBoard', async (importOriginal) => {
  const actual = await importOriginal<typeof import('./components/QueueBoard')>()
  return {
    ...actual,
    QueueBoard: (props: ComponentProps<typeof actual.QueueBoard>) => {
      latestOnMoveItem = props.onMoveItem
      return <actual.QueueBoard {...props} />
    },
  }
})

vi.mock('./lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('./lib/api')>()
  return {
    ...actual,
    api: {
      ...actual.api,
      listItems: vi.fn(),
      listPrinters: vi.fn(),
      reorderItem: vi.fn(),
      archiveItem: vi.fn(),
      unarchiveItem: vi.fn(),
      reprintItem: vi.fn(),
      deleteItem: vi.fn(),
    },
  }
})

type EventListenerFn = (event: MessageEvent) => void

class MockEventSource {
  static instances: MockEventSource[] = []
  private listeners = new Map<string, Set<EventListenerFn>>()
  closed = false
  url: string

  constructor(url: string) {
    this.url = url
    MockEventSource.instances.push(this)
  }

  addEventListener(type: string, listener: EventListenerFn) {
    if (!this.listeners.has(type)) {
      this.listeners.set(type, new Set())
    }
    this.listeners.get(type)!.add(listener)
  }

  removeEventListener(type: string, listener: EventListenerFn) {
    this.listeners.get(type)?.delete(listener)
  }

  emit(type: string, data: unknown) {
    const event = new MessageEvent(type, { data: JSON.stringify(data) })
    for (const listener of this.listeners.get(type) ?? []) {
      listener(event)
    }
  }

  close() {
    this.closed = true
  }
}

function makeItem(overrides: Partial<PrintItem> & Pick<PrintItem, 'id' | 'title'>): PrintItem {
  return {
    notes: '',
    stage: 'ready',
    position: 1000,
    priority: 'normal',
    source_url: null,
    source_site: null,
    thumbnail_url: null,
    quantity_target: 1,
    quantity_printed: 0,
    printer_id: 'printer-1',
    tags: [],
    estimated_print_seconds: null,
    external_session_id: null,
    external_session_provider: null,
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
    completed_at: null,
    files: [],
    plates: [],
    filaments: [],
    ams_match: { status: 'unspecified', matched_slots: [] },
    ...overrides,
  }
}

function makeLiveState(overrides: Partial<PrinterLiveState> = {}): PrinterLiveState {
  return {
    printer_id: 'printer-1',
    online: true,
    last_seen_at: '2026-12-29T22:00:00Z',
    gcode_state: 'RUNNING',
    mc_percent: 10,
    mc_remaining_time: 30,
    layer_num: 5,
    total_layer_num: 100,
    subtask_name: 'test_part',
    gcode_file: '/data/Metadata/plate_1.gcode',
    nozzle_temper: 220,
    nozzle_target_temper: 220,
    bed_temper: 55,
    bed_target_temper: 55,
    chamber_temper: null,
    cooling_fan_pct: 50,
    aux_fan_pct: 0,
    chamber_fan_pct: 0,
    speed_level: 2,
    nozzle_diameter: '0.4',
    nozzle_type: 'HS01',
    wifi_signal: '-45dBm',
    ams_humidity: 5,
    ams_humidity_raw: 11,
    ams_temp: 26,
    active_tray_id: '0',
    hms_alerts: [],
    ams_trays: [
      {
        slot_label: 'AMS A1',
        ams_id: 0,
        tray_id: 0,
        is_external: false,
        material: 'PLA',
        color_hex: '#161616',
        remain_pct: 80,
        name: 'Black PLA',
      },
    ],
    external_spool: null,
    last_error: null,
    ...overrides,
  }
}

function makePrinter(live: PrinterLiveState | null = makeLiveState()): Printer {
  return {
    id: 'printer-1',
    name: 'Bambu P2S',
    model: 'P2S',
    serial: '***0001',
    lan_ip: '192.168.1.50',
    has_access_code: true,
    enabled: true,
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
    live,
  }
}

function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (reason?: unknown) => void
  const promise = new Promise<T>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

function getColumnCount(container: HTMLElement, stage: ItemStage): number {
  const col = container.querySelector(`[data-stage="${stage}"]`) as HTMLElement
  const badge = col.querySelector('span.rounded-full') as HTMLElement
  return Number(badge.textContent?.trim())
}

describe('queueSync helpers', () => {
  it('ignores volatile telemetry and sorts trays deterministically', () => {
    const base = makeLiveState()
    const changedTelemetry = makeLiveState({
      nozzle_temper: 225,
      bed_temper: 60,
      mc_percent: 99,
      mc_remaining_time: 1,
      layer_num: 99,
      wifi_signal: '-60dBm',
      last_seen_at: '2026-12-29T23:59:59Z',
      ams_trays: [
        {
          slot_label: 'AMS A2',
          ams_id: 0,
          tray_id: 1,
          is_external: false,
          material: 'PETG',
          color_hex: '#FFFFFF',
          remain_pct: 50,
          name: 'White PETG',
        },
        {
          slot_label: 'AMS A1',
          ams_id: 0,
          tray_id: 0,
          is_external: false,
          material: 'PLA',
          color_hex: '#161616',
          remain_pct: 10,
          name: 'Renamed',
        },
      ],
    })
    const reorderedSameTrays = makeLiveState({
      ams_trays: [
        {
          slot_label: 'AMS A1',
          ams_id: 0,
          tray_id: 0,
          is_external: false,
          material: 'PLA',
          color_hex: '#161616',
          remain_pct: 90,
          name: 'Black PLA',
        },
        {
          slot_label: 'AMS A2',
          ams_id: 0,
          tray_id: 1,
          is_external: false,
          material: 'PETG',
          color_hex: '#FFFFFF',
          remain_pct: 50,
          name: 'White PETG',
        },
      ],
    })

    expect(amsStateSignature(undefined)).toBe('')
    expect(amsStateSignature(base)).toBe(
      amsStateSignature(makeLiveState({ mc_percent: 88, nozzle_temper: 190 })),
    )
    expect(amsStateSignature(changedTelemetry)).toBe(amsStateSignature(reorderedSameTrays))
    expect(amsStateSignature(base)).not.toBe(amsStateSignature(reorderedSameTrays))
    expect(amsStateSignature(base)).not.toBe(
      amsStateSignature(
        makeLiveState({
          external_spool: {
            slot_label: 'EXT',
            ams_id: null,
            tray_id: 254,
            is_external: true,
            material: 'TPU',
            color_hex: '#FF0000',
            remain_pct: 100,
            name: null,
          },
        }),
      ),
    )
  })

  it('overlays pending moves onto fetched items without mutating originals', () => {
    const items = [
      makeItem({ id: 'a', title: 'Item A', stage: 'ready', position: 1000 }),
      makeItem({ id: 'b', title: 'Item B', stage: 'idea', position: 2000 }),
    ]
    const pending = new Map<string, PendingMove>([
      ['a', { stage: 'printing', position: 500, seq: 1 }],
    ])

    const emptyResult = applyPendingMoves(items, new Map())
    expect(emptyResult).toBe(items)

    const overlaid = applyPendingMoves(items, pending)
    expect(overlaid[0]).toMatchObject({ id: 'a', stage: 'printing', position: 500 })
    expect(overlaid[1]).toBe(items[1])
    expect(items[0].stage).toBe('ready')
  })

  it('overlays optional updated_at and completed_at when present and leaves completed_at untouched when omitted', () => {
    const items = [
      makeItem({
        id: 'to-done',
        title: 'Moving To Done',
        stage: 'ready',
        updated_at: '2026-01-01T00:00:00Z',
        completed_at: null,
      }),
      makeItem({
        id: 'to-printing',
        title: 'Moving To Printing',
        stage: 'done',
        updated_at: '2026-01-01T00:00:00Z',
        completed_at: '2026-01-02T12:00:00Z',
      }),
    ]
    const pending = new Map<string, PendingMove>([
      [
        'to-done',
        {
          stage: 'done',
          position: 1000,
          seq: 1,
          updated_at: '2026-12-29T22:00:00Z',
          completed_at: '2026-12-29T22:00:00Z',
        },
      ],
      [
        'to-printing',
        {
          stage: 'printing',
          position: 1000,
          seq: 2,
          updated_at: '2026-12-29T22:05:00Z',
        },
      ],
    ])

    const overlaid = applyPendingMoves(items, pending)
    expect(overlaid[0]).toMatchObject({
      id: 'to-done',
      stage: 'done',
      position: 1000,
      updated_at: '2026-12-29T22:00:00Z',
      completed_at: '2026-12-29T22:00:00Z',
    })
    expect(overlaid[1]).toMatchObject({
      id: 'to-printing',
      stage: 'printing',
      position: 1000,
      updated_at: '2026-12-29T22:05:00Z',
      completed_at: '2026-01-02T12:00:00Z',
    })
  })
})

describe('App SSE refresh and optimistic move handling', () => {
  const originalEventSource = globalThis.EventSource
  const mockListItems = vi.mocked(api.listItems)
  const mockListPrinters = vi.mocked(api.listPrinters)
  const mockReorderItem = vi.mocked(api.reorderItem)
  const mockArchiveItem = vi.mocked(api.archiveItem)
  const mockUnarchiveItem = vi.mocked(api.unarchiveItem)
  const mockReprintItem = vi.mocked(api.reprintItem)
  const mockDeleteItem = vi.mocked(api.deleteItem)

  beforeEach(() => {
    window.localStorage.clear()
    latestOnMoveItem = null
    MockEventSource.instances = []
    vi.stubGlobal('EventSource', MockEventSource)
    mockListItems.mockReset()
    mockListPrinters.mockReset()
    mockReorderItem.mockReset()
    mockArchiveItem.mockReset()
    mockUnarchiveItem.mockReset()
    mockReprintItem.mockReset()
    mockDeleteItem.mockReset()
  })

  afterEach(() => {
    vi.stubGlobal('EventSource', originalEventSource)
  })

  it('skips item refresh for telemetry-only printer_state events and refreshes on AMS changes', async () => {
    const item = makeItem({ id: 'item-1', title: 'Fit Test Coupon', stage: 'ready' })
    mockListItems.mockResolvedValue([item])
    mockListPrinters.mockResolvedValue([makePrinter(makeLiveState())])

    render(<App />)

    await waitFor(() => expect(mockListItems).toHaveBeenCalledTimes(1))
    await waitFor(() => expect(MockEventSource.instances).toHaveLength(1))
    const es = MockEventSource.instances[0]

    // Snapshot seeds the baseline signature
    act(() => {
      es.emit('snapshot', { type: 'snapshot', printers: [makePrinterStateForTest()] })
    })
    expect(mockListItems).toHaveBeenCalledTimes(1)

    // Volatile telemetry ticks must NOT trigger listItems
    act(() => {
      es.emit('printer_state', {
        type: 'printer_state',
        state: makeLiveState({
          nozzle_temper: 221,
          bed_temper: 56,
          mc_percent: 42,
          mc_remaining_time: 12,
          layer_num: 15,
          wifi_signal: '-40dBm',
        }),
      })
    })
    expect(mockListItems).toHaveBeenCalledTimes(1)

    // Material change in AMS MUST trigger listItems
    act(() => {
      es.emit('printer_state', {
        type: 'printer_state',
        state: makeLiveState({
          ams_trays: [
            {
              slot_label: 'AMS A1',
              ams_id: 0,
              tray_id: 0,
              is_external: false,
              material: 'PETG',
              color_hex: '#161616',
              remain_pct: 80,
              name: 'Black PETG',
            },
          ],
        }),
      })
    })
    await waitFor(() => expect(mockListItems).toHaveBeenCalledTimes(2))
  })

  it('keeps optimistic move in Printing while stale queue_updated refresh resolves mid-flight', async () => {
    const readyItem = makeItem({ id: 'item-1', title: 'Fit Test Coupon', stage: 'ready' })
    const printingItem = { ...readyItem, stage: 'printing' as const, position: 1000 }

    const staleRefresh = deferred<PrintItem[]>()
    const reorderReq = deferred<{ ok: boolean }>()

    mockListItems
      .mockResolvedValueOnce([readyItem])
      .mockImplementationOnce(() => staleRefresh.promise)
      .mockResolvedValueOnce([printingItem])
    mockListPrinters.mockResolvedValue([makePrinter()])
    mockReorderItem.mockImplementationOnce(() => reorderReq.promise)

    const { container } = render(<App />)

    await waitFor(() => expect(getColumnCount(container, 'ready')).toBe(1))
    expect(getColumnCount(container, 'printing')).toBe(0)
    expect(latestOnMoveItem).toBeTruthy()

    const es = MockEventSource.instances[0]

    // 1. Trigger in-flight refresh that will return stale stage: 'ready'
    act(() => {
      es.emit('queue_updated', { type: 'queue_updated', reason: 'background' })
    })
    expect(mockListItems).toHaveBeenCalledTimes(2)

    // 2. Optimistically move item to 'printing' while both stale refresh & reorder are pending
    act(() => {
      latestOnMoveItem!('item-1', 'printing', 1000)
    })
    expect(getColumnCount(container, 'printing')).toBe(1)
    expect(getColumnCount(container, 'ready')).toBe(0)
    expect(mockReorderItem).toHaveBeenCalledWith('item-1', 'printing', 1000)

    // 3. Resolve stale refresh with stage: 'ready' — must NOT snap back to Ready!
    await act(async () => {
      staleRefresh.resolve([readyItem])
      await staleRefresh.promise
    })
    expect(getColumnCount(container, 'printing')).toBe(1)
    expect(getColumnCount(container, 'ready')).toBe(0)
    const printingCol = container.querySelector('[data-stage="printing"]') as HTMLElement
    expect(within(printingCol).getByText('Fit Test Coupon')).toBeTruthy()

    // 4. Resolve reorder request and emit authoritative queue_updated with stage: 'printing'
    await act(async () => {
      reorderReq.resolve({ ok: true })
      await reorderReq.promise
    })
    act(() => {
      es.emit('queue_updated', { type: 'queue_updated', reason: 'item_reordered' })
    })
    await waitFor(() => expect(mockListItems).toHaveBeenCalledTimes(3))
    expect(getColumnCount(container, 'printing')).toBe(1)
    expect(getColumnCount(container, 'ready')).toBe(0)
  })

  it('rolls back optimistic move and refreshes from server when reorderItem rejects', async () => {
    const readyItem = makeItem({ id: 'item-1', title: 'Fit Test Coupon', stage: 'ready' })
    const reorderReq = deferred<{ ok: boolean }>()

    mockListItems.mockResolvedValue([readyItem])
    mockListPrinters.mockResolvedValue([makePrinter()])
    mockReorderItem.mockImplementationOnce(() => reorderReq.promise)

    const { container } = render(<App />)
    await waitFor(() => expect(getColumnCount(container, 'ready')).toBe(1))

    act(() => {
      latestOnMoveItem!('item-1', 'printing', 1000)
    })
    expect(getColumnCount(container, 'printing')).toBe(1)

    await act(async () => {
      reorderReq.reject(new Error('network error'))
      await reorderReq.promise.catch(() => undefined)
    })

    await waitFor(() => expect(mockListItems).toHaveBeenCalledTimes(2))
    await waitFor(() => expect(getColumnCount(container, 'ready')).toBe(1))
    expect(getColumnCount(container, 'printing')).toBe(0)
  })

  it('ignores out-of-order older listItems responses', async () => {
    const initialItem = makeItem({ id: 'item-1', title: 'Fit Test Coupon', stage: 'ready' })
    const olderResp = deferred<PrintItem[]>()
    const newerResp = deferred<PrintItem[]>()

    mockListItems
      .mockResolvedValueOnce([initialItem])
      .mockImplementationOnce(() => olderResp.promise)
      .mockImplementationOnce(() => newerResp.promise)
    mockListPrinters.mockResolvedValue([makePrinter()])

    const { container } = render(<App />)
    await waitFor(() => expect(getColumnCount(container, 'ready')).toBe(1))

    const es = MockEventSource.instances[0]
    act(() => {
      es.emit('queue_updated', { type: 'queue_updated', reason: 'first' })
      es.emit('queue_updated', { type: 'queue_updated', reason: 'second' })
    })
    expect(mockListItems).toHaveBeenCalledTimes(3)

    // Newer response resolves first with stage: 'done'
    await act(async () => {
      newerResp.resolve([{ ...initialItem, stage: 'done' }])
      await newerResp.promise
    })
    expect(getColumnCount(container, 'done')).toBe(1)
    expect(getColumnCount(container, 'ready')).toBe(0)

    // Older response resolves afterwards with stale stage: 'ready' — must be ignored
    await act(async () => {
      olderResp.resolve([initialItem])
      await olderResp.promise
    })
    expect(getColumnCount(container, 'done')).toBe(1)
    expect(getColumnCount(container, 'ready')).toBe(0)
  })

  it('keeps newly moved item visible at top of truncated Done column during mid-flight stale SSE refresh', async () => {
    const baseMs = Date.now()
    const doneItems = Array.from({ length: 5 }, (_, idx) => {
      const ts = new Date(baseMs - (idx + 1) * 60_000).toISOString()
      return makeItem({
        id: `done-${idx + 1}`,
        title: `Completed Print ${idx + 1}`,
        stage: 'done',
        position: (idx + 1) * 1000,
        updated_at: ts,
        completed_at: ts,
      })
    })
    const readyItem = makeItem({ id: 'ready-1', title: 'Newly Finished Part', stage: 'ready' })
    const initialItems = [readyItem, ...doneItems]

    const staleRefresh = deferred<PrintItem[]>()
    const reorderReq = deferred<{ ok: boolean }>()

    mockListItems
      .mockResolvedValueOnce(initialItems)
      .mockImplementationOnce(() => staleRefresh.promise)
      .mockResolvedValueOnce([
        {
          ...readyItem,
          stage: 'done',
          position: 1000,
          updated_at: new Date(baseMs + 1000).toISOString(),
          completed_at: new Date(baseMs + 1000).toISOString(),
        },
        ...doneItems,
      ])
    mockListPrinters.mockResolvedValue([makePrinter()])
    mockReorderItem.mockImplementationOnce(() => reorderReq.promise)

    const { container } = render(<App />)

    await waitFor(() => expect(getColumnCount(container, 'ready')).toBe(1))
    expect(getColumnCount(container, 'done')).toBe(5)

    const es = MockEventSource.instances[0]

    // 1. Trigger in-flight SSE refresh that will resolve with stale stages
    act(() => {
      es.emit('queue_updated', { type: 'queue_updated', reason: 'background' })
    })
    expect(mockListItems).toHaveBeenCalledTimes(2)

    // 2. Move ready item to Done while stale refresh & reorder are pending
    act(() => {
      latestOnMoveItem!('ready-1', 'done', 1000)
    })

    const doneCol = container.querySelector('[data-stage="done"]') as HTMLElement
    expect(getColumnCount(container, 'done')).toBe(6)
    expect(getColumnCount(container, 'ready')).toBe(0)
    expect(within(doneCol).getByText('Newly Finished Part')).toBeTruthy()
    expect(within(doneCol).queryByText('Completed Print 5')).toBeNull()
    expect(within(doneCol).getByRole('button', { name: 'Show 1 more' })).toBeTruthy()

    // 3. Stale SSE refresh resolves mid-flight: item must stay at top of Done above fold
    await act(async () => {
      staleRefresh.resolve(initialItems)
      await staleRefresh.promise
    })

    expect(getColumnCount(container, 'done')).toBe(6)
    expect(getColumnCount(container, 'ready')).toBe(0)
    expect(within(doneCol).getByText('Newly Finished Part')).toBeTruthy()
    expect(within(doneCol).queryByText('Completed Print 5')).toBeNull()
    expect(within(doneCol).getByRole('button', { name: 'Show 1 more' })).toBeTruthy()
    const renderedTitles = Array.from(doneCol.querySelectorAll('h3')).map((el) => el.textContent)
    expect(renderedTitles[0]).toBe('Newly Finished Part')

    // 4. Authoritative reorder resolves & follow-up SSE refresh confirms state
    await act(async () => {
      reorderReq.resolve({ ok: true })
      await reorderReq.promise
    })
    act(() => {
      es.emit('queue_updated', { type: 'queue_updated', reason: 'item_reordered' })
    })
    await waitFor(() => expect(mockListItems).toHaveBeenCalledTimes(3))
    expect(getColumnCount(container, 'done')).toBe(6)
    expect(within(doneCol).getByText('Newly Finished Part')).toBeTruthy()
  })

  it('lazily fetches archived=only when Archive opens, archives Done item, and preserves unarchived/reprinted items across stale SSE refreshes', async () => {
    const activeIdea = makeItem({
      id: 'idea-active',
      title: 'Active Idea Part',
      stage: 'idea',
    })
    const activeDone = makeItem({
      id: 'done-active',
      title: 'Active Done Part',
      stage: 'done',
      completed_at: '2026-12-20T00:00:00Z',
    })
    const archivedDone = makeItem({
      id: 'arch-1',
      title: 'Old Archived Bracket',
      stage: 'done',
      completed_at: '2026-11-01T00:00:00Z',
      archived_at: '2026-12-01T00:00:00Z',
    })
    const prunedArchived = makeItem({
      id: 'arch-2',
      title: 'Pruned Archived Spool',
      stage: 'done',
      completed_at: '2026-10-01T00:00:00Z',
      archived_at: '2026-11-01T00:00:00Z',
      blobs_pruned_at: '2026-12-15T00:00:00Z',
    })

    const staleSseRefresh = deferred<PrintItem[]>()

    mockListItems.mockImplementation(async (params) => {
      if (params?.archived === 'only') {
        return [archivedDone, prunedArchived]
      }
      // First call: initial active items; Second call (triggered by stale SSE): stale active items
      if (mockListItems.mock.calls.filter((c) => !c[0]).length === 2) {
        return staleSseRefresh.promise
      }
      return [activeIdea, activeDone]
    })
    mockListPrinters.mockResolvedValue([makePrinter()])
    mockArchiveItem.mockResolvedValueOnce({
      ...activeDone,
      archived_at: '2026-12-29T12:00:00Z',
    })
    mockUnarchiveItem.mockResolvedValueOnce({
      ...archivedDone,
      archived_at: null,
    })
    mockReprintItem.mockResolvedValueOnce({
      ...prunedArchived,
      stage: 'ready',
      quantity_printed: 0,
      completed_at: null,
      archived_at: null,
    })

    const { container } = render(<App />)

    await waitFor(() => expect(getColumnCount(container, 'done')).toBe(1))
    expect(mockListItems).toHaveBeenCalledTimes(1)
    expect(mockListItems).toHaveBeenCalledWith()

    // 1. Archive active Done item from ItemDetailSheet
    fireEvent.click(screen.getByText('Active Done Part'))
    await waitFor(() => expect(screen.getByRole('button', { name: 'Archive' })).toBeTruthy())
    fireEvent.click(screen.getByRole('button', { name: 'Archive' }))

    await waitFor(() => expect(mockArchiveItem).toHaveBeenCalledWith('done-active'))
    await waitFor(() => expect(getColumnCount(container, 'done')).toBe(0))

    // 2. Open ArchiveDialog -> lazy fetches archived=only
    fireEvent.click(screen.getByRole('button', { name: 'Open Archive' }))
    await waitFor(() => {
      expect(mockListItems).toHaveBeenCalledWith({ archived: 'only' })
    })
    await waitFor(() => expect(screen.getByText('Old Archived Bracket')).toBeTruthy())
    expect(screen.getByText('Pruned Archived Spool')).toBeTruthy()

    // 3. Click Details on an archived item -> closes ArchiveDialog, opens ItemDetailSheet; closing returns to ArchiveDialog
    fireEvent.click(screen.getAllByRole('button', { name: 'Details' })[0])
    await waitFor(() => expect(screen.queryByText('Archived Prints')).toBeNull())
    expect(screen.getByRole('button', { name: 'Unarchive' })).toBeTruthy()
    fireEvent.click(screen.getAllByRole('button', { name: 'Close' })[0])
    await waitFor(() => expect(screen.getByText('Archived Prints')).toBeTruthy())

    // 4. Fire stale SSE queue_updated while unarchiving Old Archived Bracket
    const es = MockEventSource.instances[0]
    act(() => {
      es.emit('queue_updated', { type: 'queue_updated', reason: 'background' })
    })

    fireEvent.click(screen.getAllByRole('button', { name: 'Unarchive' })[0])
    await waitFor(() => expect(mockUnarchiveItem).toHaveBeenCalledWith('arch-1'))
    expect(getColumnCount(container, 'done')).toBe(1)

    // Resolving stale SSE refresh must NOT drop the unarchived item from Done
    await act(async () => {
      staleSseRefresh.resolve([activeIdea])
      await staleSseRefresh.promise
    })
    expect(getColumnCount(container, 'done')).toBe(1)

    // 5. Reprint pruned archived item -> moves to Ready column
    fireEvent.click(screen.getByRole('button', { name: 'Reprint' }))
    await waitFor(() => expect(mockReprintItem).toHaveBeenCalledWith('arch-2'))
    expect(getColumnCount(container, 'ready')).toBe(1)
    expect(within(screen.getByRole('dialog')).queryByText('Pruned Archived Spool')).toBeNull()
    const readyCol = container.querySelector('[data-stage="ready"]') as HTMLElement
    expect(within(readyCol).getByText('Pruned Archived Spool')).toBeTruthy()
  })
})

describe('App header queue summary', () => {
  const mockListItems = vi.mocked(api.listItems)
  const mockListPrinters = vi.mocked(api.listPrinters)

  beforeEach(() => {
    window.localStorage.clear()
    MockEventSource.instances = []
    vi.stubGlobal('EventSource', MockEventSource)
    vi.clearAllMocks()
    mockListPrinters.mockResolvedValue([makePrinter()])
  })

  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it('excludes done items when only completed prints exist', async () => {
    mockListItems.mockResolvedValueOnce([
      makeItem({
        id: 'done-1',
        title: 'Finished Print',
        stage: 'done',
        completed_at: '2026-12-29T20:00:00Z',
      }),
    ])

    const { container } = render(<App />)

    await waitFor(() => expect(getColumnCount(container, 'done')).toBe(1))
    const header = container.querySelector('header') as HTMLElement
    expect(within(header).getByText('0 queued · 0 ready')).toBeTruthy()
  })

  it('counts idea, ready, and printing items as queued while excluding done items', async () => {
    mockListItems.mockResolvedValueOnce([
      makeItem({ id: 'idea-1', title: 'Idea Part', stage: 'idea' }),
      makeItem({ id: 'ready-1', title: 'Ready Part', stage: 'ready' }),
      makeItem({ id: 'printing-1', title: 'Printing Part', stage: 'printing' }),
      makeItem({ id: 'done-1', title: 'Done One', stage: 'done' }),
      makeItem({ id: 'done-2', title: 'Done Two', stage: 'done' }),
    ])

    const { container } = render(<App />)

    await waitFor(() => expect(getColumnCount(container, 'done')).toBe(2))
    const header = container.querySelector('header') as HTMLElement
    expect(within(header).getByText('3 queued · 1 ready')).toBeTruthy()
  })
})

function makePrinterStateForTest(): PrinterLiveState {
  return makeLiveState()
}

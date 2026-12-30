import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { api } from '@/lib/api'
import type { PrintItem } from '@/lib/types'
import { ArchiveDialog } from './ArchiveDialog'

vi.mock('@/lib/api', () => ({
  api: {
    listItems: vi.fn(),
    unarchiveItem: vi.fn(),
    reprintItem: vi.fn(),
    deleteItem: vi.fn(),
  },
}))

function makeArchivedItem(
  id: string,
  title: string,
  overrides: Partial<PrintItem> = {},
): PrintItem {
  return {
    id,
    title,
    notes: '',
    stage: 'done',
    position: 1000,
    priority: 'normal',
    source_url: null,
    source_site: null,
    thumbnail_url: null,
    quantity_target: 1,
    quantity_printed: 1,
    printer_id: null,
    tags: ['workshop'],
    estimated_print_seconds: 1800,
    external_session_id: null,
    external_session_provider: null,
    created_at: '2026-10-01T00:00:00Z',
    updated_at: '2026-10-02T00:00:00Z',
    completed_at: '2026-10-02T00:00:00Z',
    archived_at: '2026-11-02T00:00:00Z',
    blobs_pruned_at: null,
    files: [],
    plates: [],
    filaments: [
      {
        id: `fil-${id}`,
        item_id: id,
        plate_id: null,
        material: 'PLA',
        color_hex: '#111111',
        color_name: 'Black',
        grams: 20,
        source: 'manual',
      },
    ],
    ams_match: { status: 'unspecified', matched_slots: [] },
    ...overrides,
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

describe('ArchiveDialog', () => {
  const mockListItems = vi.mocked(api.listItems)
  const mockUnarchiveItem = vi.mocked(api.unarchiveItem)
  const mockReprintItem = vi.mocked(api.reprintItem)
  const mockDeleteItem = vi.mocked(api.deleteItem)

  beforeEach(() => {
    mockListItems.mockReset()
    mockUnarchiveItem.mockReset()
    mockReprintItem.mockReset()
    mockDeleteItem.mockReset()
  })

  afterEach(() => {
    vi.useRealTimers()
    vi.restoreAllMocks()
  })

  it('does not fetch when closed and lazily fetches archived=only on open', async () => {
    const item = makeArchivedItem('arch-1', 'Nozzle Wiper Bracket', {
      blobs_pruned_at: '2026-12-15T00:00:00Z',
      thumbnail_url: '/api/thumbnails/stale.png',
    })
    mockListItems.mockResolvedValueOnce([item])

    const { rerender } = render(
      <ArchiveDialog
        open={false}
        onOpenChange={vi.fn()}
        onSelectItem={vi.fn()}
        onUnarchived={vi.fn()}
        onReprinted={vi.fn()}
        onDeleted={vi.fn()}
      />,
    )

    expect(mockListItems).not.toHaveBeenCalled()

    rerender(
      <ArchiveDialog
        open={true}
        onOpenChange={vi.fn()}
        onSelectItem={vi.fn()}
        onUnarchived={vi.fn()}
        onReprinted={vi.fn()}
        onDeleted={vi.fn()}
      />,
    )

    await waitFor(() => {
      expect(mockListItems).toHaveBeenCalledWith({ archived: 'only' })
    })
    expect(screen.getByText('Nozzle Wiper Bracket')).toBeTruthy()
    expect(screen.getByText('Files pruned')).toBeTruthy()
    // Local thumbnail must not render when blobs_pruned_at is set
    expect(document.querySelector('img[src="/api/thumbnails/stale.png"]')).toBeNull()
  })

  it('debounces search and ignores stale responses resolving out of order', async () => {
    vi.useFakeTimers()
    const gridDeferred = deferred<PrintItem[]>()
    const bracketDeferred = deferred<PrintItem[]>()

    mockListItems
      .mockResolvedValueOnce([makeArchivedItem('a1', 'Initial Item')])
      .mockImplementationOnce(() => gridDeferred.promise)
      .mockImplementationOnce(() => bracketDeferred.promise)

    render(
      <ArchiveDialog
        open={true}
        onOpenChange={vi.fn()}
        onSelectItem={vi.fn()}
        onUnarchived={vi.fn()}
        onReprinted={vi.fn()}
        onDeleted={vi.fn()}
      />,
    )

    await act(async () => {
      await Promise.resolve()
    })
    expect(screen.getByText('Initial Item')).toBeTruthy()

    const input = screen.getByRole('searchbox', { name: 'Search archived prints' })

    // Trigger first debounced query: "grid"
    fireEvent.change(input, { target: { value: 'grid' } })
    await act(async () => {
      vi.advanceTimersByTime(300)
    })
    expect(mockListItems).toHaveBeenLastCalledWith({ archived: 'only', q: 'grid' })

    // Trigger second debounced query: "bracket"
    fireEvent.change(input, { target: { value: 'bracket' } })
    await act(async () => {
      vi.advanceTimersByTime(300)
    })
    expect(mockListItems).toHaveBeenLastCalledWith({ archived: 'only', q: 'bracket' })

    // Newer "bracket" resolves first
    await act(async () => {
      bracketDeferred.resolve([makeArchivedItem('b1', 'Corner Bracket')])
      await bracketDeferred.promise
    })
    expect(screen.getByText('Corner Bracket')).toBeTruthy()

    // Older "grid" resolves later -> must be ignored
    await act(async () => {
      gridDeferred.resolve([makeArchivedItem('g1', 'Gridfinity Bin')])
      await gridDeferred.promise
    })
    expect(screen.getByText('Corner Bracket')).toBeTruthy()
    expect(screen.queryByText('Gridfinity Bin')).toBeNull()
  })

  it('shows distinct empty and no-matches states', async () => {
    vi.useFakeTimers()
    mockListItems.mockResolvedValueOnce([]).mockResolvedValueOnce([])

    render(
      <ArchiveDialog
        open={true}
        onOpenChange={vi.fn()}
        onSelectItem={vi.fn()}
        onUnarchived={vi.fn()}
        onReprinted={vi.fn()}
        onDeleted={vi.fn()}
      />,
    )

    await act(async () => {
      await Promise.resolve()
    })
    expect(screen.getByText('No archived prints yet')).toBeTruthy()

    const input = screen.getByRole('searchbox', { name: 'Search archived prints' })
    fireEvent.change(input, { target: { value: 'missing' } })
    await act(async () => {
      vi.advanceTimersByTime(300)
      await Promise.resolve()
    })

    expect(screen.getByText('No archived prints match "missing"')).toBeTruthy()
  })

  it('handles Unarchive, Reprint, Details, Delete, and API errors', async () => {
    const itemA = makeArchivedItem('arch-a', 'Item Alpha')
    const itemB = makeArchivedItem('arch-b', 'Item Beta')
    const itemC = makeArchivedItem('arch-c', 'Item Gamma')
    mockListItems.mockResolvedValueOnce([itemA, itemB, itemC])

    const unarchivedA = { ...itemA, archived_at: null }
    const reprintedB = {
      ...itemB,
      stage: 'ready' as const,
      quantity_printed: 0,
      completed_at: null,
      archived_at: null,
    }
    mockUnarchiveItem.mockResolvedValueOnce(unarchivedA)
    mockReprintItem.mockResolvedValueOnce(reprintedB)
    mockDeleteItem.mockRejectedValueOnce(new Error('Delete denied'))

    const onSelectItem = vi.fn()
    const onUnarchived = vi.fn()
    const onReprinted = vi.fn()
    const onDeleted = vi.fn()

    render(
      <ArchiveDialog
        open={true}
        onOpenChange={vi.fn()}
        onSelectItem={onSelectItem}
        onUnarchived={onUnarchived}
        onReprinted={onReprinted}
        onDeleted={onDeleted}
      />,
    )

    await waitFor(() => expect(screen.getByText('Item Alpha')).toBeTruthy())

    // Details on first row
    fireEvent.click(screen.getAllByRole('button', { name: 'Details' })[0])
    expect(onSelectItem).toHaveBeenCalledWith(itemA)

    // Unarchive Item Alpha
    fireEvent.click(screen.getAllByRole('button', { name: 'Unarchive' })[0])
    await waitFor(() => expect(onUnarchived).toHaveBeenCalledWith(unarchivedA))
    expect(screen.queryByText('Item Alpha')).toBeNull()

    // Reprint Item Beta
    fireEvent.click(screen.getAllByRole('button', { name: 'Reprint' })[0])
    await waitFor(() => expect(onReprinted).toHaveBeenCalledWith(reprintedB))
    expect(screen.queryByText('Item Beta')).toBeNull()

    // Delete error keeps Item Gamma visible and renders alert
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }))
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('Delete denied'))
    expect(screen.getByText('Item Gamma')).toBeTruthy()
    expect(onDeleted).not.toHaveBeenCalled()

    // Successful delete removes Item Gamma
    mockDeleteItem.mockResolvedValueOnce(undefined)
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }))
    await waitFor(() => expect(onDeleted).toHaveBeenCalledWith('arch-c'))
    expect(screen.queryByText('Item Gamma')).toBeNull()
  })

  it('does not resurrect a mutated row when an in-flight search resolves after unarchive', async () => {
    vi.useFakeTimers()
    const itemA = makeArchivedItem('arch-a', 'Bracket Alpha')
    const itemB = makeArchivedItem('arch-b', 'Bracket Beta')
    const inflightSearch = deferred<PrintItem[]>()

    mockListItems
      .mockResolvedValueOnce([itemA, itemB])
      .mockImplementationOnce(() => inflightSearch.promise)
    mockUnarchiveItem.mockResolvedValueOnce({ ...itemA, archived_at: null })

    render(
      <ArchiveDialog
        open={true}
        onOpenChange={vi.fn()}
        onSelectItem={vi.fn()}
        onUnarchived={vi.fn()}
        onReprinted={vi.fn()}
        onDeleted={vi.fn()}
      />,
    )

    await act(async () => {
      await Promise.resolve()
    })
    expect(screen.getByText('Bracket Alpha')).toBeTruthy()

    // Start debounced search that remains in-flight
    const input = screen.getByRole('searchbox', { name: 'Search archived prints' })
    fireEvent.change(input, { target: { value: 'Bracket' } })
    await act(async () => {
      vi.advanceTimersByTime(300)
    })

    // Unarchive Bracket Alpha while the search request is still pending
    await act(async () => {
      fireEvent.click(screen.getAllByRole('button', { name: 'Unarchive' })[0])
      await Promise.resolve()
    })
    expect(screen.queryByText('Bracket Alpha')).toBeNull()

    // Stale search resolves afterwards with [itemA, itemB] -> must NOT resurrect Bracket Alpha
    await act(async () => {
      inflightSearch.resolve([itemA, itemB])
      await inflightSearch.promise
    })
    expect(screen.queryByText('Bracket Alpha')).toBeNull()
    expect(screen.getByText('Bracket Beta')).toBeTruthy()
  })
})

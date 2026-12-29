import { DndContext } from '@dnd-kit/core'
import { SortableContext } from '@dnd-kit/sortable'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { DONE_COLLAPSED_KEY, DONE_MAX_VISIBLE_KEY } from '@/lib/doneColumn'
import type { ItemStage, PrintItem } from '@/lib/types'
import { PrintCard, PrintCardContent } from './PrintCard'
import {
  QueueBoard,
  computePositionForIndex,
  previewCrossColumnMove,
  resolveDropMove,
} from './QueueBoard'

function makeItem(overrides: Partial<PrintItem> & Pick<PrintItem, 'id' | 'title'>): PrintItem {
  return {
    notes: '',
    stage: 'idea',
    position: 1000,
    priority: 'normal',
    source_url: null,
    source_site: null,
    thumbnail_url: null,
    quantity_target: 1,
    quantity_printed: 0,
    printer_id: null,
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

function makeEightDoneItems(): PrintItem[] {
  // Deliberately give oldest items lower position numbers to verify Done sorts by recency, not position
  return Array.from({ length: 8 }, (_, idx) => {
    const num = idx + 1
    const day = String(num).padStart(2, '0')
    return makeItem({
      id: `done-${num}`,
      title: `Completed Print ${num}`,
      stage: 'done',
      position: num * 100,
      quantity_printed: 1,
      completed_at: `2026-02-${day}T12:00:00Z`,
      updated_at: `2026-02-${day}T12:00:00Z`,
    })
  })
}

function getDoneColumn(): HTMLElement {
  const col = document.querySelector('[data-stage="done"]')
  if (!col || !(col instanceof HTMLElement)) {
    throw new Error('Expected [data-stage="done"] element to be mounted')
  }
  return col
}

describe('computePositionForIndex', () => {
  it('returns 1000 for a single item in a column', () => {
    const a = makeItem({ id: 'a', title: 'A', position: 42 })
    expect(computePositionForIndex([a], 0)).toBe(1000)
  })

  it('decrements by 1000 when placing at index 0 (avoids halving toward 0)', () => {
    const moved = makeItem({ id: 'm', title: 'M', position: 999 })
    const first = makeItem({ id: 'b', title: 'B', position: 1000 })
    const second = makeItem({ id: 'c', title: 'C', position: 2000 })
    expect(computePositionForIndex([moved, first, second], 0)).toBe(0)

    const zeroFirst = makeItem({ id: 'b', title: 'B', position: 0 })
    expect(computePositionForIndex([moved, zeroFirst, second], 0)).toBe(-1000)
  })

  it('increments by 1000 when placing at the end of a column', () => {
    const first = makeItem({ id: 'a', title: 'A', position: 1000 })
    const second = makeItem({ id: 'b', title: 'B', position: 2500 })
    const moved = makeItem({ id: 'm', title: 'M', position: 100 })
    expect(computePositionForIndex([first, second, moved], 2)).toBe(3500)
  })

  it('averages adjacent neighbor positions when placing in the middle', () => {
    const first = makeItem({ id: 'a', title: 'A', position: 1000 })
    const moved = makeItem({ id: 'm', title: 'M', position: 5000 })
    const third = makeItem({ id: 'c', title: 'C', position: 2000 })
    expect(computePositionForIndex([first, moved, third], 1)).toBe(1500)
  })
})

describe('resolveDropMove', () => {
  const baseItems = [
    makeItem({ id: 'a', title: 'A', stage: 'ready', position: 1000 }),
    makeItem({ id: 'b', title: 'B', stage: 'ready', position: 2000 }),
    makeItem({ id: 'c', title: 'C', stage: 'ready', position: 3000 }),
    makeItem({ id: 'd', title: 'D', stage: 'idea', position: 1000 }),
    makeItem({ id: 'e', title: 'E', stage: 'idea', position: 2000 }),
  ]

  it('reorders upward within a column (index 2 -> 0 and index 2 -> 1)', () => {
    expect(resolveDropMove(baseItems, 'c', 'a', { stage: 'ready', index: 2 })).toEqual({
      itemId: 'c',
      stage: 'ready',
      position: 0,
    })

    expect(resolveDropMove(baseItems, 'c', 'b', { stage: 'ready', index: 2 })).toEqual({
      itemId: 'c',
      stage: 'ready',
      position: 1500,
    })
  })

  it('reorders downward within a column (index 0 -> 1 and index 0 -> 2)', () => {
    expect(resolveDropMove(baseItems, 'a', 'b', { stage: 'ready', index: 0 })).toEqual({
      itemId: 'a',
      stage: 'ready',
      position: 2500,
    })

    expect(resolveDropMove(baseItems, 'a', 'c', { stage: 'ready', index: 0 })).toEqual({
      itemId: 'a',
      stage: 'ready',
      position: 4000,
    })
  })

  it('moves across all four stages into empty columns and between existing items', () => {
    const stages: ItemStage[] = ['idea', 'ready', 'printing', 'done']
    for (const targetStage of stages) {
      const sourceStage: ItemStage = targetStage === 'idea' ? 'ready' : 'idea'
      const items = [makeItem({ id: 'x', title: 'X', stage: sourceStage, position: 1000 })]

      expect(
        resolveDropMove(items, 'x', `column:${targetStage}`, { stage: sourceStage, index: 0 }),
      ).toEqual({
        itemId: 'x',
        stage: targetStage,
        position: 1000,
      })
    }

    // Moving from idea into ready between A (1000) and B (2000) after previewCrossColumnMove
    const previewed = previewCrossColumnMove(baseItems, 'd', 'b', false)
    expect(resolveDropMove(previewed, 'd', 'd', { stage: 'idea', index: 0 })).toEqual({
      itemId: 'd',
      stage: 'ready',
      position: 1500,
    })

    // Direct cross-column drop onto an existing item without prior preview
    expect(resolveDropMove(baseItems, 'd', 'b', { stage: 'idea', index: 0 })).toEqual({
      itemId: 'd',
      stage: 'ready',
      position: 1500,
    })
  })

  it('returns null for a no-op drop back onto the original slot', () => {
    expect(resolveDropMove(baseItems, 'a', 'a', { stage: 'ready', index: 0 })).toBeNull()
    expect(resolveDropMove(baseItems, 'a', 'a')).toBeNull()
    expect(resolveDropMove(baseItems, 'a', 'column:ready', { stage: 'ready', index: 0 })).toBeNull()

    // Dragged out to another stage via preview, then dragged back to original slot
    const out = previewCrossColumnMove(baseItems, 'a', 'column:printing')
    const back = previewCrossColumnMove(out, 'a', 'b', false)
    expect(resolveDropMove(back, 'a', 'a', { stage: 'ready', index: 0 })).toBeNull()
  })

  it('ignores done -> done drops (card-to-card, card-to-column, and drag-out-and-back) while allowing done -> ready', () => {
    const doneAndReadyItems = [
      makeItem({
        id: 'd1',
        title: 'Done 1',
        stage: 'done',
        position: 1000,
        completed_at: '2026-02-02T12:00:00Z',
      }),
      makeItem({
        id: 'd2',
        title: 'Done 2',
        stage: 'done',
        position: 2000,
        completed_at: '2026-02-01T12:00:00Z',
      }),
      makeItem({ id: 'r1', title: 'Ready 1', stage: 'ready', position: 1000 }),
    ]

    // Card-to-card inside done
    expect(resolveDropMove(doneAndReadyItems, 'd1', 'd2', { stage: 'done', index: 0 })).toBeNull()
    expect(resolveDropMove(doneAndReadyItems, 'd1', 'd2')).toBeNull()

    // Card-to-column:done
    expect(
      resolveDropMove(doneAndReadyItems, 'd1', 'column:done', { stage: 'done', index: 0 }),
    ).toBeNull()

    // Dragged out to ready via preview, then dropped back onto done
    const draggedOut = previewCrossColumnMove(doneAndReadyItems, 'd1', 'r1', false)
    expect(resolveDropMove(draggedOut, 'd1', 'column:done', { stage: 'done', index: 0 })).toBeNull()
    expect(resolveDropMove(draggedOut, 'd1', 'd2', { stage: 'done', index: 0 })).toBeNull()

    // Moving done -> ready works normally
    expect(resolveDropMove(doneAndReadyItems, 'd1', 'r1', { stage: 'done', index: 0 })).toEqual({
      itemId: 'd1',
      stage: 'ready',
      position: 0,
    })
    expect(
      resolveDropMove(doneAndReadyItems, 'd1', 'column:ready', { stage: 'done', index: 0 }),
    ).toEqual({
      itemId: 'd1',
      stage: 'ready',
      position: 2000,
    })
  })
})

describe('previewCrossColumnMove', () => {
  const items = [
    makeItem({ id: 'a', title: 'A', stage: 'idea', position: 1000 }),
    makeItem({ id: 'b', title: 'B', stage: 'idea', position: 2000 }),
    makeItem({ id: 'c', title: 'C', stage: 'ready', position: 1000 }),
    makeItem({ id: 'd', title: 'D', stage: 'ready', position: 2000 }),
  ]

  it('moves a card between stages without duplicating or dropping items', () => {
    const movedAboveD = previewCrossColumnMove(items, 'a', 'd', false)
    expect(movedAboveD).not.toBe(items)
    expect(movedAboveD).toHaveLength(items.length)
    expect(new Set(movedAboveD.map((i) => i.id)).size).toBe(items.length)
    const movedA = movedAboveD.find((i) => i.id === 'a')
    expect(movedA).toMatchObject({ stage: 'ready', position: 1500 })

    const movedBelowD = previewCrossColumnMove(items, 'a', 'd', true)
    expect(movedBelowD.find((i) => i.id === 'a')).toMatchObject({
      stage: 'ready',
      position: 3000,
    })

    const movedEmpty = previewCrossColumnMove(items, 'a', 'column:printing')
    expect(movedEmpty.find((i) => i.id === 'a')).toMatchObject({
      stage: 'printing',
      position: 1000,
    })
  })

  it('returns the exact same reference when already in target stage or invalid', () => {
    expect(previewCrossColumnMove(items, 'a', 'b')).toBe(items)
    expect(previewCrossColumnMove(items, 'a', 'column:idea')).toBe(items)
    expect(previewCrossColumnMove(items, 'a', 'a')).toBe(items)
    expect(previewCrossColumnMove(items, 'a', '')).toBe(items)
  })
})

describe('PrintCard', () => {
  const sampleItem = makeItem({
    id: 'card-1',
    title: 'Gridfinity Bin',
    notes: 'Desk organizer',
    stage: 'ready',
    thumbnail_url: 'https://example.com/thumb.png',
  })

  it('makes the whole board card sortable without touch-none on root or nested buttons', () => {
    const onSelect = vi.fn()
    const { container } = render(
      <DndContext>
        <SortableContext items={[sampleItem.id]}>
          <PrintCard item={sampleItem} onSelect={onSelect} />
        </SortableContext>
      </DndContext>,
    )

    const card = container.querySelector('[aria-roledescription="sortable"]') as HTMLElement
    expect(card).toBeTruthy()
    expect(card.getAttribute('tabindex')).toBe('0')
    expect(card.className).not.toContain('touch-none')
    expect(card.className).toContain('select-none')

    // No nested <button> inside the sortable card root
    expect(card.querySelector('button')).toBeNull()

    // GripVertical handle is non-interactive aria-hidden span with touch-none
    const gripHandle = card.querySelector('span[aria-hidden="true"]') as HTMLElement
    expect(gripHandle).toBeTruthy()
    expect(gripHandle.className).toContain('touch-none')

    // Thumbnail image disables native HTML5 drag
    const img = screen.getByAltText('Gridfinity Bin')
    expect(img.getAttribute('draggable')).toBe('false')

    // Clicking the card triggers onSelect
    fireEvent.click(card)
    expect(onSelect).toHaveBeenCalledTimes(1)
    expect(onSelect).toHaveBeenCalledWith(sampleItem)
  })

  it('renders compact mode without sortable attributes outside DndContext', () => {
    const onSelect = vi.fn()
    const { container } = render(<PrintCard item={sampleItem} onSelect={onSelect} compact />)

    expect(container.querySelector('[aria-roledescription]')).toBeNull()
    const img = screen.getByAltText('Gridfinity Bin')
    expect(img.getAttribute('draggable')).toBe('false')

    fireEvent.click(screen.getByText('Gridfinity Bin'))
    expect(onSelect).toHaveBeenCalledWith(sampleItem)
  })

  it('renders PrintCardContent overlay variant outside DndContext without triggering onSelect', () => {
    const onSelect = vi.fn()
    const { container } = render(
      <PrintCardContent item={sampleItem} onSelect={onSelect} isOverlay />,
    )

    const card = container.firstElementChild as HTMLElement
    expect(card.className).toContain('ring-emerald-500/50')
    expect(card.getAttribute('aria-roledescription')).toBeNull()

    fireEvent.click(card)
    expect(onSelect).not.toHaveBeenCalled()
  })
})

describe('QueueBoard', () => {
  beforeEach(() => {
    localStorage.clear()
  })

  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('renders all four stage columns with data-stage and items sorted by position', () => {
    const items = [
      makeItem({ id: 'i2', title: 'Idea Two', stage: 'idea', position: 2000 }),
      makeItem({ id: 'i1', title: 'Idea One', stage: 'idea', position: 1000 }),
      makeItem({ id: 'r1', title: 'Ready One', stage: 'ready', position: 1000 }),
      makeItem({ id: 'd1', title: 'Done One', stage: 'done', position: 1000 }),
    ]

    const onSelect = vi.fn()
    const onMoveItem = vi.fn()
    const { container } = render(
      <QueueBoard items={items} onSelect={onSelect} onMoveItem={onMoveItem} />,
    )

    const ideaCol = container.querySelector('[data-stage="idea"]') as HTMLElement
    const readyCol = container.querySelector('[data-stage="ready"]') as HTMLElement
    const printingCol = container.querySelector('[data-stage="printing"]') as HTMLElement
    const doneCol = container.querySelector('[data-stage="done"]') as HTMLElement

    expect(ideaCol).toBeTruthy()
    expect(readyCol).toBeTruthy()
    expect(printingCol).toBeTruthy()
    expect(doneCol).toBeTruthy()

    const ideaTitles = within(ideaCol)
      .getAllByRole('heading', { level: 3 })
      .map((h) => h.textContent)
    expect(ideaTitles).toEqual(['Idea One', 'Idea Two'])

    expect(within(readyCol).getByText('Ready One')).toBeTruthy()
    expect(within(printingCol).getByText('Empty')).toBeTruthy()
    expect(within(doneCol).getByText('Done One')).toBeTruthy()

    fireEvent.click(within(readyCol).getByText('Ready One'))
    expect(onSelect).toHaveBeenCalledWith(expect.objectContaining({ id: 'r1' }))
  })

  it('breaks position ties by created_at descending (matching backend SQL order)', () => {
    const items = [
      makeItem({
        id: 'old',
        title: 'Older Item',
        stage: 'idea',
        position: 1000,
        created_at: '2026-01-01T00:00:00Z',
      }),
      makeItem({
        id: 'new',
        title: 'Newer Item',
        stage: 'idea',
        position: 1000,
        created_at: '2026-01-02T00:00:00Z',
      }),
    ]

    const { container } = render(
      <QueueBoard items={items} onSelect={vi.fn()} onMoveItem={vi.fn()} />,
    )
    const ideaCol = container.querySelector('[data-stage="idea"]') as HTMLElement
    const ideaTitles = within(ideaCol)
      .getAllByRole('heading', { level: 3 })
      .map((h) => h.textContent)
    expect(ideaTitles).toEqual(['Newer Item', 'Older Item'])
  })

  it('cancels keyboard drag on Escape without calling onMoveItem', async () => {
    const items = [
      makeItem({ id: 'a', title: 'Alpha', stage: 'idea', position: 1000 }),
      makeItem({ id: 'b', title: 'Beta', stage: 'ready', position: 1000 }),
    ]
    const onMoveItem = vi.fn()
    const { container } = render(
      <QueueBoard items={items} onSelect={vi.fn()} onMoveItem={onMoveItem} />,
    )

    const alphaCard = container.querySelector('[aria-roledescription="sortable"]') as HTMLElement
    await act(async () => {
      alphaCard.focus()
      fireEvent.keyDown(alphaCard, { key: ' ', code: 'Space' })
      fireEvent.keyDown(alphaCard, { key: 'ArrowRight', code: 'ArrowRight' })
      fireEvent.keyDown(alphaCard, { key: 'Escape', code: 'Escape' })
      await new Promise((resolve) => setTimeout(resolve, 10))
    })

    expect(onMoveItem).not.toHaveBeenCalled()
    const ideaCol = container.querySelector('[data-stage="idea"]') as HTMLElement
    expect(within(ideaCol).getByText('Alpha')).toBeTruthy()
  })
})

describe('QueueBoard Done column', () => {
  beforeEach(() => {
    localStorage.clear()
  })

  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('renders only 5 newest of 8 done items by default, displays badge 8, and shows "Show 3 more"', () => {
    const items = makeEightDoneItems()
    render(<QueueBoard items={items} onSelect={vi.fn()} onMoveItem={vi.fn()} />)

    const doneCol = getDoneColumn()
    expect(within(doneCol).getByText('Done')).toBeTruthy()
    expect(within(doneCol).getByText('8')).toBeTruthy()

    // Newest 5 (8, 7, 6, 5, 4) are visible in descending completion order
    const headings = within(doneCol)
      .getAllByRole('heading', { level: 3 })
      .map((h) => h.textContent)
    expect(headings).toEqual([
      'Completed Print 8',
      'Completed Print 7',
      'Completed Print 6',
      'Completed Print 5',
      'Completed Print 4',
    ])

    expect(within(doneCol).queryByText('Completed Print 3')).toBeNull()
    expect(within(doneCol).getByRole('button', { name: 'Show 3 more' })).toBeTruthy()
  })

  it('expands to all 8 items when clicking "Show 3 more" and collapses back on "Show less"', () => {
    const items = makeEightDoneItems()
    render(<QueueBoard items={items} onSelect={vi.fn()} onMoveItem={vi.fn()} />)

    const doneCol = getDoneColumn()
    fireEvent.click(within(doneCol).getByRole('button', { name: 'Show 3 more' }))

    const expandedHeadings = within(doneCol)
      .getAllByRole('heading', { level: 3 })
      .map((h) => h.textContent)
    expect(expandedHeadings).toEqual([
      'Completed Print 8',
      'Completed Print 7',
      'Completed Print 6',
      'Completed Print 5',
      'Completed Print 4',
      'Completed Print 3',
      'Completed Print 2',
      'Completed Print 1',
    ])
    expect(within(doneCol).getByRole('button', { name: 'Show less' })).toBeTruthy()

    fireEvent.click(within(doneCol).getByRole('button', { name: 'Show less' }))

    expect(within(doneCol).getAllByRole('heading', { level: 3 })).toHaveLength(5)
    expect(within(doneCol).queryByText('Completed Print 1')).toBeNull()
    expect(within(doneCol).getByRole('button', { name: 'Show 3 more' })).toBeTruthy()
  })

  it('opens Done settings popover, updates max visible cards, and persists to localStorage', () => {
    const items = makeEightDoneItems()
    render(<QueueBoard items={items} onSelect={vi.fn()} onMoveItem={vi.fn()} />)

    const doneCol = getDoneColumn()
    fireEvent.click(within(doneCol).getByRole('button', { name: 'Done column settings' }))

    expect(screen.getByText('Max visible cards')).toBeTruthy()
    expect(screen.getByText('Most recently completed first')).toBeTruthy()
    expect(screen.getByRole('button', { name: '5' }).getAttribute('aria-pressed')).toBe('true')

    fireEvent.click(screen.getByRole('button', { name: '3' }))

    expect(localStorage.getItem(DONE_MAX_VISIBLE_KEY)).toBe('3')
    expect(within(doneCol).getAllByRole('heading', { level: 3 })).toHaveLength(3)
    expect(within(doneCol).getByRole('button', { name: 'Show 5 more' })).toBeTruthy()

    // Re-open settings popover and select All
    fireEvent.click(within(doneCol).getByRole('button', { name: 'Done column settings' }))
    expect(screen.getByRole('button', { name: '3' }).getAttribute('aria-pressed')).toBe('true')
    fireEvent.click(screen.getByRole('button', { name: 'All' }))

    expect(localStorage.getItem(DONE_MAX_VISIBLE_KEY)).toBe('all')
    expect(within(doneCol).getAllByRole('heading', { level: 3 })).toHaveLength(8)
    expect(within(doneCol).queryByRole('button', { name: /Show .* more|Show less/ })).toBeNull()
  })

  it('collapses Done column while keeping header, total count badge, and droppable container mounted', () => {
    const items = makeEightDoneItems()
    render(<QueueBoard items={items} onSelect={vi.fn()} onMoveItem={vi.fn()} />)

    const doneCol = getDoneColumn()
    const collapseBtn = within(doneCol).getByRole('button', { name: 'Collapse Done column' })
    expect(collapseBtn.getAttribute('aria-expanded')).toBe('true')

    fireEvent.click(collapseBtn)

    expect(localStorage.getItem(DONE_COLLAPSED_KEY)).toBe('true')
    expect(doneCol.getAttribute('data-collapsed')).toBe('true')
    expect(
      within(doneCol)
        .getByRole('button', { name: 'Expand Done column' })
        .getAttribute('aria-expanded'),
    ).toBe('false')
    expect(within(doneCol).getByText('Done')).toBeTruthy()
    expect(within(doneCol).getByText('8')).toBeTruthy()
    expect(within(doneCol).getByText('Drop here to mark done')).toBeTruthy()
    expect(within(doneCol).queryAllByRole('heading', { level: 3 })).toHaveLength(0)
    expect(within(doneCol).queryByRole('button', { name: /Show .* more|Show less/ })).toBeNull()
  })

  it('restores persisted maxVisible and collapsed state on remount', () => {
    localStorage.setItem(DONE_MAX_VISIBLE_KEY, '3')
    localStorage.setItem(DONE_COLLAPSED_KEY, 'true')

    const items = makeEightDoneItems()
    render(<QueueBoard items={items} onSelect={vi.fn()} onMoveItem={vi.fn()} />)

    const doneCol = getDoneColumn()
    expect(doneCol.getAttribute('data-collapsed')).toBe('true')
    expect(within(doneCol).getByText('Drop here to mark done')).toBeTruthy()
    expect(within(doneCol).getByText('8')).toBeTruthy()

    // Expand and verify maxVisible=3 was restored
    fireEvent.click(within(doneCol).getByRole('button', { name: 'Expand Done column' }))
    expect(localStorage.getItem(DONE_COLLAPSED_KEY)).toBe('false')
    expect(within(doneCol).getAllByRole('heading', { level: 3 })).toHaveLength(3)
    expect(within(doneCol).getByRole('button', { name: 'Show 5 more' })).toBeTruthy()
  })

  it('shows Empty placeholder when expanded with 0 items and drop slot when collapsed with 0 items', () => {
    render(<QueueBoard items={[]} onSelect={vi.fn()} onMoveItem={vi.fn()} />)

    const doneCol = getDoneColumn()
    expect(within(doneCol).getByText('0')).toBeTruthy()
    expect(within(doneCol).getByText('Empty')).toBeTruthy()

    fireEvent.click(within(doneCol).getByRole('button', { name: 'Collapse Done column' }))
    expect(within(doneCol).getByText('0')).toBeTruthy()
    expect(within(doneCol).getByText('Drop here to mark done')).toBeTruthy()
  })
})

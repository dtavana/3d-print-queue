import { DndContext } from '@dnd-kit/core'
import { SortableContext } from '@dnd-kit/sortable'
import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import type { ItemFilament, PrintItem } from '@/lib/types'
import { PrintCard } from './PrintCard'

function makeFilament(overrides: Partial<ItemFilament>): ItemFilament {
  return {
    id: 'f1',
    item_id: 'item-1',
    plate_id: null,
    material: 'PLA',
    color_hex: '#112233',
    color_name: null,
    grams: 25,
    source: '3mf',
    ...overrides,
  }
}

function makeItem(filaments: ItemFilament[]): PrintItem {
  return {
    id: 'item-1',
    title: 'Bracket Assembly',
    notes: '',
    stage: 'ready',
    position: 1000,
    priority: 'normal',
    source_url: null,
    source_site: null,
    thumbnail_url: null,
    quantity_target: 1,
    quantity_printed: 0,
    printer_id: null,
    tags: [],
    estimated_print_seconds: 5400,
    external_session_id: null,
    external_session_provider: null,
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
    completed_at: null,
    files: [
      {
        id: 'file-1',
        item_id: 'item-1',
        original_filename: 'bracket.3mf',
        file_type: '3mf',
        file_size_bytes: 1024,
        is_sliced: true,
        parsed_metadata: null,
        download_url: '/api/files/file-1/download',
        created_at: '2026-01-01T00:00:00Z',
      },
    ],
    plates: [],
    filaments,
    ams_match: {
      status: 'ready_exact',
      matched_slots: [],
    },
  }
}

function renderCard(item: PrintItem, compact = false) {
  return render(
    <DndContext>
      <SortableContext items={[item.id]}>
        <PrintCard item={item} onSelect={vi.fn()} compact={compact} />
      </SortableContext>
    </DndContext>,
  )
}

describe('PrintCard filament deduplication', () => {
  const duplicateItemFilaments: ItemFilament[] = [
    makeFilament({ id: 'm1', material: 'PLA', color_hex: '#112233', source: 'manual' }),
    makeFilament({ id: 'm2', material: 'PLA Basic', color_hex: null, source: 'manual' }),
    makeFilament({ id: 't1', material: 'PLA', color_hex: '#112233', source: '3mf' }),
    makeFilament({ id: 't2', material: 'PETG', color_hex: '#FFFFFF', source: '3mf' }),
    makeFilament({ id: 'm3', material: 'TPU', color_hex: '#FF0000', source: 'manual' }),
  ]

  it('renders 3 unique filament chips in default board mode with no duplicate PLA chip', () => {
    renderCard(makeItem(duplicateItemFilaments), false)

    expect(screen.getAllByTitle(/^PLA/)).toHaveLength(1)
    expect(screen.getByTitle('PLA (#112233)')).toBeTruthy()
    expect(screen.getByTitle('PETG (#FFFFFF)')).toBeTruthy()
    expect(screen.getByTitle('TPU (#FF0000)')).toBeTruthy()
  })

  it('renders 3 unique filament swatch dots in compact mode with no duplicates', () => {
    renderCard(makeItem(duplicateItemFilaments), true)

    expect(screen.getAllByTitle(/^PLA/)).toHaveLength(1)
    expect(screen.getByTitle('PLA')).toBeTruthy()
    expect(screen.getByTitle('PETG')).toBeTruthy()
    expect(screen.getByTitle('TPU')).toBeTruthy()
  })

  it('collapses duplicate plate-level filaments before slicing when no item-level rows exist', () => {
    const plateOnlyFilaments: ItemFilament[] = [
      makeFilament({ id: 'p1', plate_id: 'pl-1', material: 'PLA', color_hex: '#112233' }),
      makeFilament({ id: 'p2', plate_id: 'pl-2', material: 'PLA', color_hex: '#112233' }),
      makeFilament({ id: 'p3', plate_id: 'pl-3', material: 'PLA', color_hex: '#112233' }),
      makeFilament({ id: 'p4', plate_id: 'pl-4', material: 'PLA', color_hex: '#112233' }),
      makeFilament({ id: 'p5', plate_id: 'pl-5', material: 'PETG', color_hex: '#FFFFFF' }),
    ]

    renderCard(makeItem(plateOnlyFilaments), false)

    expect(screen.getAllByTitle(/^PLA/)).toHaveLength(1)
    expect(screen.getByTitle('PLA (#112233)')).toBeTruthy()
    expect(screen.getByTitle('PETG (#FFFFFF)')).toBeTruthy()
  })
})

import { describe, expect, it } from 'vitest'
import { filterItems, formatAmsBadgeLabel, formatDuration, parseShareParams } from './ams'
import type { PrintItem } from './types'

function makeItem(overrides: Partial<PrintItem>): PrintItem {
  return {
    id: '1',
    title: 'Gridfinity Bin',
    notes: 'desk organizer',
    stage: 'ready',
    position: 1000,
    priority: 'normal',
    source_url: null,
    source_site: 'makerworld',
    thumbnail_url: null,
    quantity_target: 1,
    quantity_printed: 0,
    printer_id: null,
    tags: ['desk'],
    estimated_print_seconds: 3600,
    external_session_id: null,
    external_session_provider: null,
    created_at: '',
    updated_at: '',
    completed_at: null,
    files: [],
    plates: [],
    filaments: [
      {
        id: 'f1',
        item_id: '1',
        plate_id: null,
        material: 'PLA',
        color_hex: '#000000',
        color_name: null,
        grams: 20,
        source: '3mf',
      },
    ],
    ams_match: {
      status: 'ready_exact',
      matched_slots: [
        {
          filament_id: 'f1',
          material: 'PLA',
          color_hex: '#000000',
          match_kind: 'exact',
          slot_label: 'AMS A1',
          matched_color_hex: '#000000',
          delta_e: 0,
        },
      ],
    },
    ...overrides,
  }
}

describe('ams helpers', () => {
  it('formats durations cleanly', () => {
    expect(formatDuration(1800)).toBe('30m')
    expect(formatDuration(3600)).toBe('1h')
    expect(formatDuration(5400)).toBe('1h 30m')
    expect(formatDuration(null)).toBeNull()
  })

  it('formats AMS badge labels', () => {
    const exact = makeItem({})
    expect(formatAmsBadgeLabel(exact.ams_match)).toBe('Ready · A1')

    const swap = makeItem({ ams_match: { status: 'swap_needed', matched_slots: [] } })
    expect(formatAmsBadgeLabel(swap.ams_match)).toBe('Swap Needed')
  })

  it('filters by AMS ready toggle, tag, and search query', () => {
    const ready = makeItem({ id: '1', title: 'Cable Clip', tags: ['desk'] })
    const swap = makeItem({
      id: '2',
      title: 'Outdoor Mount',
      tags: ['garden'],
      ams_match: { status: 'swap_needed', matched_slots: [] },
    })

    expect(
      filterItems([ready, swap], { query: '', stage: 'all', tag: null, amsReadyOnly: true }),
    ).toHaveLength(1)
    expect(
      filterItems([ready, swap], {
        query: 'outdoor',
        stage: 'all',
        tag: null,
        amsReadyOnly: false,
      }),
    ).toHaveLength(1)
    expect(
      filterItems([ready, swap], { query: '', stage: 'all', tag: 'garden', amsReadyOnly: false }),
    ).toHaveLength(1)
  })

  it('parses PWA share target query params', () => {
    const parsed = parseShareParams(
      '?title=Cool+Stand&text=Check+this+https%3A%2F%2Fmakerworld.com%2Fen%2Fmodels%2F99',
    )
    expect(parsed?.url).toBe('https://makerworld.com/en/models/99')
    expect(parsed?.title).toBe('Cool Stand')
  })
})

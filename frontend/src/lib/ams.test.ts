import { describe, expect, it } from 'vitest'
import {
  filterItems,
  formatAmsBadgeLabel,
  formatAmsEnv,
  formatDuration,
  getAmsDrynessLabel,
  isAmsHumidityWarning,
  parseShareParams,
} from './ams'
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

  it('maps AMS humidity index to dryness labels', () => {
    expect(getAmsDrynessLabel(5)).toBe('Dry')
    expect(getAmsDrynessLabel(4)).toBe('Good')
    expect(getAmsDrynessLabel(3)).toBe('Moderate')
    expect(getAmsDrynessLabel(2)).toBe('Wet')
    expect(getAmsDrynessLabel(1)).toBe('Wet')
    expect(getAmsDrynessLabel(0)).toBeNull()
    expect(getAmsDrynessLabel(6)).toBeNull()
    expect(getAmsDrynessLabel(null)).toBeNull()
    expect(getAmsDrynessLabel(undefined)).toBeNull()
  })

  it('formats AMS environment string across combinations', () => {
    // Both index and raw present
    expect(formatAmsEnv({ ams_humidity: 5, ams_humidity_raw: 12, ams_temp: null })).toBe(
      'Dry (12% RH)',
    )
    expect(formatAmsEnv({ ams_humidity: 5, ams_humidity_raw: 12, ams_temp: 27.8 })).toBe(
      'Dry (12% RH) · 27.8°C',
    )
    expect(formatAmsEnv({ ams_humidity: 2, ams_humidity_raw: 58, ams_temp: 28.4 })).toBe(
      'Wet (58% RH) · 28.4°C',
    )

    // Only ams_humidity present (null or omitted raw)
    expect(formatAmsEnv({ ams_humidity: 5, ams_humidity_raw: null, ams_temp: null })).toBe(
      'Dry (5/5 dryness)',
    )
    expect(formatAmsEnv({ ams_humidity: 4, ams_temp: null })).toBe('Good (4/5 dryness)')
    expect(formatAmsEnv({ ams_humidity: 3, ams_humidity_raw: undefined, ams_temp: null })).toBe(
      'Moderate (3/5 dryness)',
    )
    expect(formatAmsEnv({ ams_humidity: 1, ams_humidity_raw: null, ams_temp: null })).toBe(
      'Wet (1/5 dryness)',
    )

    // Only ams_humidity_raw present (including 0)
    expect(formatAmsEnv({ ams_humidity: null, ams_humidity_raw: 12, ams_temp: null })).toBe(
      '12% RH',
    )
    expect(formatAmsEnv({ ams_humidity: null, ams_humidity_raw: 0, ams_temp: null })).toBe('0% RH')
    expect(formatAmsEnv({ ams_humidity: null, ams_humidity_raw: 55, ams_temp: 26.0 })).toBe(
      '55% RH · 26.0°C',
    )

    // Out-of-range ams_humidity fallback
    expect(formatAmsEnv({ ams_humidity: 0, ams_humidity_raw: 12, ams_temp: null })).toBe('12% RH')
    expect(formatAmsEnv({ ams_humidity: 6, ams_humidity_raw: null, ams_temp: null })).toBe(
      '6/5 dryness',
    )

    // Only temperature or all null
    expect(formatAmsEnv({ ams_humidity: null, ams_humidity_raw: null, ams_temp: 27.5 })).toBe(
      '27.5°C',
    )
    expect(formatAmsEnv({ ams_humidity: null, ams_humidity_raw: null, ams_temp: null })).toBeNull()
    expect(formatAmsEnv({ ams_humidity: null, ams_temp: null })).toBeNull()
  })

  it('detects AMS humidity warning threshold boundaries', () => {
    expect(isAmsHumidityWarning({ ams_humidity: 2, ams_humidity_raw: null })).toBe(true)
    expect(isAmsHumidityWarning({ ams_humidity: 3, ams_humidity_raw: null })).toBe(false)
    expect(isAmsHumidityWarning({ ams_humidity: 5, ams_humidity_raw: null })).toBe(false)

    expect(isAmsHumidityWarning({ ams_humidity: null, ams_humidity_raw: 50 })).toBe(true)
    expect(isAmsHumidityWarning({ ams_humidity: null, ams_humidity_raw: 49 })).toBe(false)
    expect(isAmsHumidityWarning({ ams_humidity: null, ams_humidity_raw: 0 })).toBe(false)

    expect(isAmsHumidityWarning({ ams_humidity: 5, ams_humidity_raw: 50 })).toBe(true)
    expect(isAmsHumidityWarning({ ams_humidity: 2, ams_humidity_raw: 12 })).toBe(true)
    expect(isAmsHumidityWarning({ ams_humidity: null, ams_humidity_raw: null })).toBe(false)
    expect(isAmsHumidityWarning({ ams_humidity: null })).toBe(false)
  })
})

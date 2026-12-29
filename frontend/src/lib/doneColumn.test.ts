import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  DONE_COLLAPSED_KEY,
  DONE_MAX_VISIBLE_DEFAULT,
  DONE_MAX_VISIBLE_KEY,
  loadDoneCollapsed,
  loadDoneMaxVisible,
  saveDoneCollapsed,
  saveDoneMaxVisible,
  sortDoneItems,
} from './doneColumn'
import type { PrintItem } from './types'

function makeDoneItem(overrides: Partial<PrintItem>): PrintItem {
  return {
    id: 'item-1',
    title: 'Test Print',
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

describe('doneColumn helpers', () => {
  beforeEach(() => {
    localStorage.clear()
  })

  afterEach(() => {
    vi.restoreAllMocks()
  })

  describe('sortDoneItems', () => {
    it('sorts descending by completed_at and falls back to updated_at then created_at', () => {
      const noTimestamps = makeDoneItem({
        id: 'no-ts',
        completed_at: null,
        updated_at: '',
        created_at: '',
      })
      const olderByUpdated = makeDoneItem({
        id: 'older-updated',
        completed_at: null,
        updated_at: '2026-01-02T00:00:00Z',
        created_at: '2026-01-01T00:00:00Z',
      })
      const newerByCreatedFallback = makeDoneItem({
        id: 'created-fallback',
        completed_at: null,
        updated_at: '',
        created_at: '2026-01-04T00:00:00Z',
      })
      const invalidCompletedFallsBack = makeDoneItem({
        id: 'invalid-completed-fallback',
        completed_at: 'not-a-date',
        updated_at: '2026-01-06T00:00:00Z',
        created_at: '2026-01-01T00:00:00Z',
      })
      const newestByCompleted = makeDoneItem({
        id: 'newest',
        completed_at: '2026-01-10T12:00:00Z',
        updated_at: '2026-01-01T00:00:00Z',
      })

      const input = [
        noTimestamps,
        olderByUpdated,
        newerByCreatedFallback,
        invalidCompletedFallsBack,
        newestByCompleted,
      ]
      const sorted = sortDoneItems(input)

      expect(sorted.map((i) => i.id)).toEqual([
        'newest',
        'invalid-completed-fallback',
        'created-fallback',
        'older-updated',
        'no-ts',
      ])
      // Must not mutate input array
      expect(input.map((i) => i.id)).toEqual([
        'no-ts',
        'older-updated',
        'created-fallback',
        'invalid-completed-fallback',
        'newest',
      ])
    })

    it('sinks missing or invalid timestamps without NaN and tie-breaks by position then id', () => {
      const invalid = makeDoneItem({
        id: 'z-invalid',
        completed_at: 'not-a-date',
        updated_at: '',
        created_at: 'also-invalid',
        position: 2000,
      })
      const missing = makeDoneItem({
        id: 'a-missing',
        completed_at: null,
        updated_at: '',
        created_at: '',
        position: 1000,
      })
      const invalidSamePosB = makeDoneItem({
        id: 'b-invalid',
        completed_at: 'invalid',
        updated_at: 'bad-date',
        created_at: '',
        position: 2000,
      })
      const validTieA = makeDoneItem({
        id: 'tie-b',
        completed_at: '2026-02-01T10:00:00Z',
        position: 500,
      })
      const validTieB = makeDoneItem({
        id: 'tie-a',
        completed_at: '2026-02-01T10:00:00Z',
        position: 500,
      })
      const validTiePos = makeDoneItem({
        id: 'tie-earlier-pos',
        completed_at: '2026-02-01T10:00:00Z',
        position: 100,
      })

      const sorted = sortDoneItems([
        invalid,
        missing,
        invalidSamePosB,
        validTieA,
        validTieB,
        validTiePos,
      ])

      expect(sorted.map((i) => i.id)).toEqual([
        'tie-earlier-pos',
        'tie-a',
        'tie-b',
        'a-missing',
        'b-invalid',
        'z-invalid',
      ])
    })
  })

  describe('loadDoneMaxVisible / saveDoneMaxVisible', () => {
    it('defaults to 5 and parses valid integers and all', () => {
      expect(loadDoneMaxVisible()).toBe(DONE_MAX_VISIBLE_DEFAULT)

      saveDoneMaxVisible(3)
      expect(localStorage.getItem(DONE_MAX_VISIBLE_KEY)).toBe('3')
      expect(loadDoneMaxVisible()).toBe(3)

      saveDoneMaxVisible(10)
      expect(loadDoneMaxVisible()).toBe(10)

      saveDoneMaxVisible('all')
      expect(localStorage.getItem(DONE_MAX_VISIBLE_KEY)).toBe('all')
      expect(loadDoneMaxVisible()).toBe('all')
    })

    it('rejects invalid stored values and falls back to 5', () => {
      for (const bad of ['0', '-2', 'abc', '3.5', '', ' 5', '5px']) {
        localStorage.setItem(DONE_MAX_VISIBLE_KEY, bad)
        expect(loadDoneMaxVisible()).toBe(5)
      }
    })

    it('handles localStorage throwing without crashing', () => {
      vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
        throw new DOMException('Blocked', 'SecurityError')
      })
      vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
        throw new DOMException('Blocked', 'QuotaExceededError')
      })

      expect(loadDoneMaxVisible()).toBe(5)
      expect(() => saveDoneMaxVisible(10)).not.toThrow()
    })
  })

  describe('loadDoneCollapsed / saveDoneCollapsed', () => {
    it('defaults to false and persists true/false', () => {
      expect(loadDoneCollapsed()).toBe(false)

      saveDoneCollapsed(true)
      expect(localStorage.getItem(DONE_COLLAPSED_KEY)).toBe('true')
      expect(loadDoneCollapsed()).toBe(true)

      saveDoneCollapsed(false)
      expect(localStorage.getItem(DONE_COLLAPSED_KEY)).toBe('false')
      expect(loadDoneCollapsed()).toBe(false)

      localStorage.setItem(DONE_COLLAPSED_KEY, 'anything-else')
      expect(loadDoneCollapsed()).toBe(false)
    })

    it('handles localStorage throwing without crashing', () => {
      vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
        throw new DOMException('Blocked', 'SecurityError')
      })
      vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
        throw new DOMException('Blocked', 'QuotaExceededError')
      })

      expect(loadDoneCollapsed()).toBe(false)
      expect(() => saveDoneCollapsed(true)).not.toThrow()
    })
  })
})

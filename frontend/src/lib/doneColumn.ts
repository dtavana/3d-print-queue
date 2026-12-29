import type { PrintItem } from './types'

export const DONE_MAX_VISIBLE_KEY = 'printqueue.done.maxVisible'
export const DONE_COLLAPSED_KEY = 'printqueue.done.collapsed'
export const DONE_MAX_VISIBLE_DEFAULT = 5
export const DONE_MAX_VISIBLE_PRESETS = [3, 5, 10, 20, 'all'] as const

export type DoneMaxVisible = number | 'all'

export function loadDoneMaxVisible(): DoneMaxVisible {
  try {
    if (typeof window === 'undefined') return DONE_MAX_VISIBLE_DEFAULT
    const raw = window.localStorage.getItem(DONE_MAX_VISIBLE_KEY)
    if (raw === null) return DONE_MAX_VISIBLE_DEFAULT
    if (raw === 'all') return 'all'
    if (!/^\d+$/.test(raw)) return DONE_MAX_VISIBLE_DEFAULT
    const parsed = Number.parseInt(raw, 10)
    if (!Number.isSafeInteger(parsed) || parsed < 1) {
      return DONE_MAX_VISIBLE_DEFAULT
    }
    return parsed
  } catch {
    return DONE_MAX_VISIBLE_DEFAULT
  }
}

export function saveDoneMaxVisible(value: DoneMaxVisible): void {
  try {
    if (typeof window === 'undefined') return
    window.localStorage.setItem(DONE_MAX_VISIBLE_KEY, String(value))
  } catch {
    // Ignore storage quota or security errors
  }
}

export function loadDoneCollapsed(): boolean {
  try {
    if (typeof window === 'undefined') return false
    return window.localStorage.getItem(DONE_COLLAPSED_KEY) === 'true'
  } catch {
    return false
  }
}

export function saveDoneCollapsed(collapsed: boolean): void {
  try {
    if (typeof window === 'undefined') return
    window.localStorage.setItem(DONE_COLLAPSED_KEY, String(collapsed))
  } catch {
    // Ignore storage quota or security errors
  }
}

function parseDoneTimestamp(item: PrintItem): number {
  for (const raw of [item.completed_at, item.updated_at, item.created_at]) {
    if (!raw) continue
    const ts = Date.parse(raw)
    if (Number.isFinite(ts)) return ts
  }
  return 0
}

export function sortDoneItems(items: PrintItem[]): PrintItem[] {
  return [...items].sort((a, b) => {
    const tsDiff = parseDoneTimestamp(b) - parseDoneTimestamp(a)
    if (tsDiff !== 0) return tsDiff
    const posDiff = a.position - b.position
    if (posDiff !== 0) return posDiff
    return a.id.localeCompare(b.id)
  })
}

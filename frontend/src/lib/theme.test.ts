import { act, renderHook } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  applyTheme,
  getSystemTheme,
  parseThemePreference,
  readStoredTheme,
  resolveTheme,
  THEME_META_COLORS,
  THEME_STORAGE_KEY,
  useTheme,
  writeStoredTheme,
} from './theme'

function createMockMatchMedia(initialDark: boolean) {
  let matches = initialDark
  const listeners = new Set<(event: MediaQueryListEvent) => void>()

  const mql = {
    get matches() {
      return matches
    },
    media: '(prefers-color-scheme: dark)',
    onchange: null,
    addEventListener: vi.fn((type: string, cb: EventListenerOrEventListenerObject) => {
      if (type === 'change' && typeof cb === 'function') {
        listeners.add(cb as (event: MediaQueryListEvent) => void)
      }
    }),
    removeEventListener: vi.fn((type: string, cb: EventListenerOrEventListenerObject) => {
      if (type === 'change' && typeof cb === 'function') {
        listeners.delete(cb as (event: MediaQueryListEvent) => void)
      }
    }),
    addListener: vi.fn(),
    removeListener: vi.fn(),
    dispatchEvent: vi.fn(),
  }

  const triggerChange = (nextDark: boolean) => {
    matches = nextDark
    const event = { matches: nextDark, media: mql.media } as MediaQueryListEvent
    for (const cb of listeners) {
      cb(event)
    }
  }

  return { mql, triggerChange }
}

describe('theme helpers', () => {
  beforeEach(() => {
    localStorage.clear()
    document.head.innerHTML = `
      <meta name="color-scheme" content="light dark" />
      <meta name="theme-color" content="#ffffff" />
    `
  })

  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('parses theme preferences safely', () => {
    expect(parseThemePreference('light')).toBe('light')
    expect(parseThemePreference('dark')).toBe('dark')
    expect(parseThemePreference('system')).toBe('system')
    expect(parseThemePreference(null)).toBe('system')
    expect(parseThemePreference(undefined)).toBe('system')
    expect(parseThemePreference('')).toBe('system')
    expect(parseThemePreference('sepia')).toBe('system')
  })

  it('reads and writes stored theme and removes key for system', () => {
    expect(readStoredTheme()).toBe('system')

    writeStoredTheme('dark')
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe('dark')
    expect(readStoredTheme()).toBe('dark')

    writeStoredTheme('light')
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe('light')
    expect(readStoredTheme()).toBe('light')

    writeStoredTheme('system')
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBeNull()
    expect(readStoredTheme()).toBe('system')
  })

  it('never throws when localStorage is blocked', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new DOMException('Blocked', 'SecurityError')
    })
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new DOMException('Blocked', 'QuotaExceededError')
    })
    vi.spyOn(Storage.prototype, 'removeItem').mockImplementation(() => {
      throw new DOMException('Blocked', 'SecurityError')
    })

    expect(readStoredTheme()).toBe('system')
    expect(() => writeStoredTheme('dark')).not.toThrow()
    expect(() => writeStoredTheme('system')).not.toThrow()
  })

  it('resolves and applies meta tags without mutating localStorage', () => {
    expect(resolveTheme('system', 'dark')).toBe('dark')
    expect(resolveTheme('light', 'dark')).toBe('light')

    const schemeMeta = document.querySelector('meta[name="color-scheme"]')
    const themeMeta = document.querySelector('meta[name="theme-color"]')

    expect(applyTheme('dark', 'light')).toBe('dark')
    expect(schemeMeta?.getAttribute('content')).toBe('dark')
    expect(themeMeta?.getAttribute('content')).toBe(THEME_META_COLORS.dark)
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBeNull()

    expect(applyTheme('light', 'dark')).toBe('light')
    expect(schemeMeta?.getAttribute('content')).toBe('light')
    expect(themeMeta?.getAttribute('content')).toBe(THEME_META_COLORS.light)

    expect(applyTheme('system', 'dark')).toBe('dark')
    expect(schemeMeta?.getAttribute('content')).toBe('light dark')
    expect(themeMeta?.getAttribute('content')).toBe(THEME_META_COLORS.dark)
  })

  it('detects system theme via matchMedia', () => {
    const { mql } = createMockMatchMedia(true)
    vi.stubGlobal(
      'matchMedia',
      vi.fn(() => mql),
    )
    expect(getSystemTheme()).toBe('dark')
  })
})

describe('useTheme hook', () => {
  beforeEach(() => {
    localStorage.clear()
    document.head.innerHTML = `
      <meta name="color-scheme" content="light dark" />
      <meta name="theme-color" content="#ffffff" />
    `
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
  })

  it('tracks OS matchMedia changes in system mode and updates meta tags', () => {
    const { mql, triggerChange } = createMockMatchMedia(false)
    vi.stubGlobal(
      'matchMedia',
      vi.fn(() => mql),
    )

    const { result } = renderHook(() => useTheme())
    expect(result.current.preference).toBe('system')
    expect(result.current.systemTheme).toBe('light')
    expect(result.current.resolvedTheme).toBe('light')

    act(() => {
      triggerChange(true)
    })

    expect(result.current.systemTheme).toBe('dark')
    expect(result.current.resolvedTheme).toBe('dark')
    expect(document.querySelector('meta[name="theme-color"]')?.getAttribute('content')).toBe(
      THEME_META_COLORS.dark,
    )
    expect(document.querySelector('meta[name="color-scheme"]')?.getAttribute('content')).toBe(
      'light dark',
    )
  })

  it('preserves explicit light/dark override even when OS changes to match it', () => {
    const { mql, triggerChange } = createMockMatchMedia(false)
    vi.stubGlobal(
      'matchMedia',
      vi.fn(() => mql),
    )
    localStorage.setItem(THEME_STORAGE_KEY, 'dark')

    const { result } = renderHook(() => useTheme())
    expect(result.current.preference).toBe('dark')
    expect(result.current.resolvedTheme).toBe('dark')

    act(() => {
      triggerChange(true)
    })

    expect(result.current.preference).toBe('dark')
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe('dark')

    act(() => {
      triggerChange(false)
    })

    expect(result.current.preference).toBe('dark')
    expect(result.current.resolvedTheme).toBe('dark')
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe('dark')
  })

  it('updates in-memory theme immediately even if localStorage throws', () => {
    const { mql } = createMockMatchMedia(false)
    vi.stubGlobal(
      'matchMedia',
      vi.fn(() => mql),
    )
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new DOMException('Blocked', 'SecurityError')
    })

    const { result } = renderHook(() => useTheme())
    act(() => {
      result.current.setPreference('dark')
    })

    expect(result.current.preference).toBe('dark')
    expect(result.current.resolvedTheme).toBe('dark')
    expect(document.querySelector('meta[name="color-scheme"]')?.getAttribute('content')).toBe(
      'dark',
    )
  })

  it('syncs theme across tabs via window storage events', () => {
    const { mql } = createMockMatchMedia(false)
    vi.stubGlobal(
      'matchMedia',
      vi.fn(() => mql),
    )

    const { result } = renderHook(() => useTheme())

    act(() => {
      window.dispatchEvent(
        new StorageEvent('storage', {
          key: 'unrelated-key',
          newValue: 'dark',
        }),
      )
    })
    expect(result.current.preference).toBe('system')

    act(() => {
      window.dispatchEvent(
        new StorageEvent('storage', {
          key: THEME_STORAGE_KEY,
          newValue: 'dark',
        }),
      )
    })
    expect(result.current.preference).toBe('dark')
    expect(result.current.resolvedTheme).toBe('dark')

    act(() => {
      window.dispatchEvent(
        new StorageEvent('storage', {
          key: null,
          newValue: null,
        }),
      )
    })
    expect(result.current.preference).toBe('system')
  })
})

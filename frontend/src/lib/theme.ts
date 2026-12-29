import { useCallback, useEffect, useState } from 'react'

export type ThemePreference = 'light' | 'dark' | 'system'
export type ResolvedTheme = 'light' | 'dark'

export const THEME_STORAGE_KEY = 'printqueue-theme'

export const THEME_META_COLORS: Record<ResolvedTheme, string> = {
  light: '#ffffff',
  dark: '#09090b',
}

export function parseThemePreference(raw: string | null | undefined): ThemePreference {
  if (raw === 'light' || raw === 'dark') {
    return raw
  }
  return 'system'
}

export function readStoredTheme(): ThemePreference {
  try {
    if (typeof localStorage === 'undefined') {
      return 'system'
    }
    return parseThemePreference(localStorage.getItem(THEME_STORAGE_KEY))
  } catch {
    return 'system'
  }
}

export function writeStoredTheme(pref: ThemePreference): void {
  try {
    if (typeof localStorage === 'undefined') {
      return
    }
    if (pref === 'system') {
      localStorage.removeItem(THEME_STORAGE_KEY)
    } else {
      localStorage.setItem(THEME_STORAGE_KEY, pref)
    }
  } catch {
    // Ignore storage errors (private browsing, blocked site data, quota)
  }
}

export function getSystemTheme(): ResolvedTheme {
  if (
    typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-color-scheme: dark)').matches
  ) {
    return 'dark'
  }
  return 'light'
}

export function resolveTheme(pref: ThemePreference, systemTheme: ResolvedTheme): ResolvedTheme {
  return pref === 'system' ? systemTheme : pref
}

export function applyTheme(
  pref: ThemePreference,
  systemTheme: ResolvedTheme = getSystemTheme(),
): ResolvedTheme {
  const resolved = resolveTheme(pref, systemTheme)
  if (typeof document !== 'undefined') {
    const schemeContent = pref === 'system' ? 'light dark' : pref
    const schemeMeta = document.querySelector('meta[name="color-scheme"]')
    if (schemeMeta) {
      schemeMeta.setAttribute('content', schemeContent)
    }
    const themeMeta = document.querySelector('meta[name="theme-color"]')
    if (themeMeta) {
      themeMeta.setAttribute('content', THEME_META_COLORS[resolved])
    }
  }
  return resolved
}

export function useTheme() {
  const [preference, setPreferenceState] = useState<ThemePreference>(() => readStoredTheme())
  const [systemTheme, setSystemTheme] = useState<ResolvedTheme>(() => getSystemTheme())

  const resolvedTheme = resolveTheme(preference, systemTheme)

  useEffect(() => {
    applyTheme(preference, systemTheme)
  }, [preference, systemTheme])

  useEffect(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
      return
    }
    const mql = window.matchMedia('(prefers-color-scheme: dark)')
    const onChange = (event: MediaQueryListEvent) => {
      setSystemTheme(event.matches ? 'dark' : 'light')
    }
    if (typeof mql.addEventListener === 'function') {
      mql.addEventListener('change', onChange)
      return () => mql.removeEventListener('change', onChange)
    }
    return undefined
  }, [])

  useEffect(() => {
    if (typeof window === 'undefined') {
      return
    }
    const onStorage = (event: StorageEvent) => {
      if (event.key === THEME_STORAGE_KEY || event.key === null) {
        setPreferenceState(parseThemePreference(event.newValue))
      }
    }
    window.addEventListener('storage', onStorage)
    return () => window.removeEventListener('storage', onStorage)
  }, [])

  const setPreference = useCallback((next: ThemePreference) => {
    writeStoredTheme(next)
    setPreferenceState(next)
  }, [])

  return {
    preference,
    resolvedTheme,
    systemTheme,
    setPreference,
  }
}

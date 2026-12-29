import { fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { THEME_STORAGE_KEY, useTheme } from '@/lib/theme'
import { ThemeToggle } from './ThemeToggle'

function ThemeToggleHarness() {
  const { preference, systemTheme, setPreference } = useTheme()
  return <ThemeToggle preference={preference} systemTheme={systemTheme} onChange={setPreference} />
}

describe('ThemeToggle', () => {
  beforeEach(() => {
    localStorage.clear()
    document.head.innerHTML = `
      <meta name="color-scheme" content="light dark" />
      <meta name="theme-color" content="#ffffff" />
    `
    vi.stubGlobal(
      'matchMedia',
      vi.fn(() => ({
        matches: false,
        media: '(prefers-color-scheme: dark)',
        onchange: null,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
        addListener: vi.fn(),
        removeListener: vi.fn(),
        dispatchEvent: vi.fn(),
      })),
    )
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
  })

  it('renders trigger with accessible label reflecting preference and system theme', () => {
    const onChange = vi.fn()
    const { rerender } = render(
      <ThemeToggle preference="system" systemTheme="dark" onChange={onChange} />,
    )
    expect(screen.getByRole('button', { name: 'Theme: System (dark)' })).toBeTruthy()

    rerender(<ThemeToggle preference="light" systemTheme="dark" onChange={onChange} />)
    expect(screen.getByRole('button', { name: 'Theme: Light' })).toBeTruthy()

    rerender(<ThemeToggle preference="dark" systemTheme="light" onChange={onChange} />)
    expect(screen.getByRole('button', { name: 'Theme: Dark' })).toBeTruthy()
  })

  it('opens popover with Light, Dark, and System options and live hint', () => {
    const onChange = vi.fn()
    render(<ThemeToggle preference="system" systemTheme="dark" onChange={onChange} />)

    fireEvent.click(screen.getByRole('button', { name: 'Theme: System (dark)' }))

    const radiogroup = screen.getByRole('radiogroup', { name: 'Color theme' })
    expect(radiogroup).toBeTruthy()

    const lightOption = screen.getByRole('radio', { name: 'Light' })
    const darkOption = screen.getByRole('radio', { name: 'Dark' })
    const systemOption = screen.getByRole('radio', { name: /System/i })

    expect(lightOption.getAttribute('aria-checked')).toBe('false')
    expect(darkOption.getAttribute('aria-checked')).toBe('false')
    expect(systemOption.getAttribute('aria-checked')).toBe('true')
    expect(systemOption.textContent).toContain('Currently dark')
  })

  it('calls onChange and closes popover when selecting an option', () => {
    const onChange = vi.fn()
    render(<ThemeToggle preference="light" systemTheme="light" onChange={onChange} />)

    fireEvent.click(screen.getByRole('button', { name: 'Theme: Light' }))
    fireEvent.click(screen.getByRole('radio', { name: 'Dark' }))

    expect(onChange).toHaveBeenCalledWith('dark')
    expect(screen.queryByRole('radiogroup', { name: 'Color theme' })).toBeNull()
  })

  it('persists and clears localStorage when integrated with useTheme', () => {
    render(<ThemeToggleHarness />)

    fireEvent.click(screen.getByRole('button', { name: 'Theme: System (light)' }))
    expect(screen.getByRole('radio', { name: /System/i }).textContent).toContain('Currently light')

    fireEvent.click(screen.getByRole('radio', { name: 'Dark' }))
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe('dark')
    expect(screen.getByRole('button', { name: 'Theme: Dark' })).toBeTruthy()

    fireEvent.click(screen.getByRole('button', { name: 'Theme: Dark' }))
    expect(screen.getByRole('radio', { name: 'Dark' }).getAttribute('aria-checked')).toBe('true')
    fireEvent.click(screen.getByRole('radio', { name: 'Light' }))
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe('light')
    expect(screen.getByRole('button', { name: 'Theme: Light' })).toBeTruthy()

    fireEvent.click(screen.getByRole('button', { name: 'Theme: Light' }))
    fireEvent.click(screen.getByRole('radio', { name: /System/i }))
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBeNull()
    expect(screen.getByRole('button', { name: 'Theme: System (light)' })).toBeTruthy()
  })
})

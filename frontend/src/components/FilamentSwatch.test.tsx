import { render } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { FilamentSwatch } from './FilamentSwatch'

describe('FilamentSwatch', () => {
  it('renders provided colorHex including black with swatch styling classes', () => {
    const { container } = render(<FilamentSwatch colorHex="#000000" />)
    const swatch = container.firstElementChild as HTMLElement

    expect(swatch).toBeTruthy()
    expect(swatch.style.backgroundColor).toBe('rgb(0, 0, 0)')
    expect(swatch.className).toContain('filament-swatch')
    expect(swatch.className).toContain('border-swatch-border')
    expect(swatch.className).toContain('h-3 w-3')
    expect(swatch.getAttribute('aria-hidden')).toBe('true')
  })

  it('falls back to neutral zinc when colorHex is null or undefined', () => {
    const { container, rerender } = render(<FilamentSwatch colorHex={null} />)
    let swatch = container.firstElementChild as HTMLElement
    expect(swatch.style.backgroundColor).toBe('rgb(82, 82, 91)')

    rerender(<FilamentSwatch colorHex={undefined} />)
    swatch = container.firstElementChild as HTMLElement
    expect(swatch.style.backgroundColor).toBe('rgb(82, 82, 91)')
  })

  it('supports sm and md size variants', () => {
    const { container, rerender } = render(<FilamentSwatch colorHex="#ffffff" size="sm" />)
    let swatch = container.firstElementChild as HTMLElement
    expect(swatch.className).toContain('h-2.5 w-2.5')

    rerender(<FilamentSwatch colorHex="#ffffff" size="md" />)
    swatch = container.firstElementChild as HTMLElement
    expect(swatch.className).toContain('h-3 w-3')
  })

  it('omits aria-hidden when a title is provided', () => {
    const { container } = render(<FilamentSwatch colorHex="#10b981" title="PETG" />)
    const swatch = container.firstElementChild as HTMLElement

    expect(swatch.getAttribute('title')).toBe('PETG')
    expect(swatch.getAttribute('aria-hidden')).toBeNull()
  })
})

import { describe, expect, it } from 'vitest'
import { isMacOS, selectStudioLink } from './studio'
import type { StudioLinkResponse } from './types'

describe('isMacOS', () => {
  it('returns true when userAgentData.platform is macOS', () => {
    expect(
      isMacOS({
        userAgentData: { platform: 'macOS' },
        platform: 'Linux x86_64',
        userAgent: 'Mozilla/5.0 (X11; Linux x86_64)',
      }),
    ).toBe(true)
  })

  it('returns true for MacIntel and MacARM64 platform values', () => {
    expect(isMacOS({ platform: 'MacIntel' })).toBe(true)
    expect(isMacOS({ platform: 'MacARM64' })).toBe(true)
  })

  it('falls back to userAgent for desktop macOS when platform is absent', () => {
    expect(
      isMacOS({
        userAgent:
          'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/130.0.0.0',
      }),
    ).toBe(true)
  })

  it('returns false for iOS devices even when userAgent contains Mac OS X', () => {
    expect(
      isMacOS({
        userAgent:
          'Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148',
      }),
    ).toBe(false)
    expect(
      isMacOS({
        userAgent:
          'Mozilla/5.0 (iPad; CPU OS 17_5 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148',
      }),
    ).toBe(false)
  })

  it('returns false for Windows, Linux, and undefined navigator', () => {
    expect(
      isMacOS({ platform: 'Win32', userAgent: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)' }),
    ).toBe(false)
    expect(
      isMacOS({ platform: 'Linux x86_64', userAgent: 'Mozilla/5.0 (X11; Linux x86_64)' }),
    ).toBe(false)
    expect(isMacOS(undefined)).toBe(false)
  })
})

describe('selectStudioLink', () => {
  const fullLink: StudioLinkResponse = {
    studio_url: 'bambustudio://open?file=https%3A%2F%2Fprints.example.com%2Fpart.3mf',
    studio_url_macos: 'bambustudioopen://https%3A%2F%2Fprints.example.com%2Fpart.3mf',
    download_url: '/api/files/file-1/download',
    filename: 'part.3mf',
    expires_at: 1700000900,
  }

  it('selects studio_url_macos on macOS when present', () => {
    expect(selectStudioLink(fullLink, true)).toEqual({
      url: fullLink.studio_url_macos,
      scheme: 'bambustudioopen://',
      isMac: true,
    })
  })

  it('falls back to studio_url on macOS when studio_url_macos is missing', () => {
    const legacyLink: StudioLinkResponse = {
      studio_url: fullLink.studio_url,
      download_url: fullLink.download_url,
      filename: fullLink.filename,
      expires_at: fullLink.expires_at,
    }
    expect(selectStudioLink(legacyLink, true)).toEqual({
      url: fullLink.studio_url,
      scheme: 'bambustudio://',
      isMac: true,
    })
  })

  it('selects studio_url on Windows and Linux', () => {
    expect(selectStudioLink(fullLink, false)).toEqual({
      url: fullLink.studio_url,
      scheme: 'bambustudio://',
      isMac: false,
    })
  })
})

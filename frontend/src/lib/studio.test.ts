import { describe, expect, it } from 'vitest'
import { isMacPlatform, selectStudioLink, selectStudioUrl } from './studio'

const SAMPLE_LINK = {
  studio_url: 'bambustudio://open?file=https%3A%2F%2Fprints.example.test%2Fpart.3mf&name=part.3mf',
  studio_url_mac: 'bambustudioopen://https%3A%2F%2Fprints.example.test%2Fpart.3mf&name=part.3mf',
}

describe('isMacPlatform', () => {
  it('prefers userAgentData.platform when present', () => {
    expect(
      isMacPlatform({
        platform: 'Linux x86_64',
        userAgent: 'Mozilla/5.0 (X11; Linux x86_64)',
        userAgentData: { platform: 'macOS' },
      }),
    ).toBe(true)
    expect(
      isMacPlatform({
        platform: 'MacIntel',
        userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0)',
        userAgentData: { platform: 'Windows' },
      }),
    ).toBe(false)
  })

  it('returns true for macOS desktop browsers', () => {
    expect(
      isMacPlatform({
        platform: 'MacIntel',
        userAgent:
          'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/120.0.0.0 Safari/537.36',
      }),
    ).toBe(true)
    expect(
      isMacPlatform({
        platform: '',
        userAgent:
          'Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0) AppleWebKit/605.1.15 Safari/605.1.15',
      }),
    ).toBe(true)
  })

  it('returns false for Windows and Linux', () => {
    expect(
      isMacPlatform({
        platform: 'Win32',
        userAgent: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/120.0.0.0',
      }),
    ).toBe(false)
    expect(
      isMacPlatform({
        platform: 'Linux x86_64',
        userAgent: 'Mozilla/5.0 (X11; Linux x86_64) Gecko/20100101 Firefox/121.0',
      }),
    ).toBe(false)
  })

  it('returns false for iOS and iPadOS devices', () => {
    expect(
      isMacPlatform({
        platform: 'iPhone',
        userAgent: 'Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15',
      }),
    ).toBe(false)
    expect(
      isMacPlatform({
        platform: 'iPad',
        userAgent: 'Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) AppleWebKit/605.1.15',
      }),
    ).toBe(false)
  })
})

describe('selectStudioLink', () => {
  it('returns macOS scheme and url when studio_url_mac is present', () => {
    const mac = {
      platform: 'MacIntel',
      userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0) AppleWebKit/605.1.15',
    }
    expect(selectStudioLink(SAMPLE_LINK, mac)).toEqual({
      url: SAMPLE_LINK.studio_url_mac,
      scheme: 'bambustudioopen://',
      isMac: true,
    })
  })

  it('falls back to studio_url on macOS when studio_url_mac is omitted', () => {
    const mac = {
      platform: 'MacIntel',
      userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0) AppleWebKit/605.1.15',
    }
    expect(selectStudioLink({ studio_url: SAMPLE_LINK.studio_url }, mac)).toEqual({
      url: SAMPLE_LINK.studio_url,
      scheme: 'bambustudio://',
      isMac: true,
    })
  })

  it('returns bambustudio:// on Windows and Linux', () => {
    const windows = {
      platform: 'Win32',
      userAgent: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/120.0.0.0',
    }
    expect(selectStudioLink(SAMPLE_LINK, windows)).toEqual({
      url: SAMPLE_LINK.studio_url,
      scheme: 'bambustudio://',
      isMac: false,
    })
  })
})

describe('selectStudioUrl', () => {
  it('picks studio_url_mac on macOS when present', () => {
    const mac = {
      platform: 'MacIntel',
      userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0) AppleWebKit/605.1.15',
    }
    expect(selectStudioUrl(SAMPLE_LINK, mac)).toBe(SAMPLE_LINK.studio_url_mac)
  })

  it('falls back to studio_url on macOS when studio_url_mac is omitted', () => {
    const mac = {
      platform: 'MacIntel',
      userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0) AppleWebKit/605.1.15',
    }
    expect(selectStudioUrl({ studio_url: SAMPLE_LINK.studio_url }, mac)).toBe(
      SAMPLE_LINK.studio_url,
    )
  })

  it('picks studio_url on Windows, Linux, and iOS', () => {
    const windows = {
      platform: 'Win32',
      userAgent: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/120.0.0.0',
    }
    const linux = {
      platform: 'Linux x86_64',
      userAgent: 'Mozilla/5.0 (X11; Linux x86_64) Firefox/121.0',
    }
    const iphone = {
      platform: 'iPhone',
      userAgent: 'Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) Safari/605.1.15',
    }
    expect(selectStudioUrl(SAMPLE_LINK, windows)).toBe(SAMPLE_LINK.studio_url)
    expect(selectStudioUrl(SAMPLE_LINK, linux)).toBe(SAMPLE_LINK.studio_url)
    expect(selectStudioUrl(SAMPLE_LINK, iphone)).toBe(SAMPLE_LINK.studio_url)
  })
})
